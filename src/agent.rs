//! A tiny embedded coding agent.
//!
//! It talks to an OpenAI-compatible / Ollama chat endpoint through `curl.exe`
//! (no extra HTTP/TLS dependency), sends the current file as context, and
//! returns the raw assistant message so the host can run a tool-calling loop.
//! Requests run on a worker thread so the UI never blocks.
//!
//! Features:
//! - multiple named conversations (`sessions`), switchable at runtime
//! - multiple API profiles, each with its own endpoint, models, and permissions
//! - cloud APIs: any OpenAI-compatible /chat/completions endpoint (DeepSeek,
//!   OpenAI, Moonshot, Qwen-DashScope, ...) or a local Ollama server
//! - model list fetching with capability detection (vision, files, context)
//! - multimodal input: images and files can be attached to messages
//! - tool calling: read_file, write_file, list_files, run_command
//! - workspace isolation: file operations restricted by profile permissions

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{ApiPermissions, ApiProfile, ModelInfo};

pub const MAX_TOOL_ROUNDS: u32 = 8;
/// Cap for file contents injected into tool results, in characters.
const TOOL_RESULT_LIMIT: usize = 16_000;

/// Host-facing accessor for the tool result size cap.
pub fn tool_result_limit() -> usize {
    TOOL_RESULT_LIMIT
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentMessage {
    pub role: String,
    pub content: String,
    /// Optional image data (base64 encoded) for multimodal models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_data: Option<String>,
    /// Optional attached file paths for models that support file uploads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached_files: Vec<String>,
}

/// One executable tool call, extracted from the model response on the UI
/// thread by the host (`App::poll_agent`).
#[derive(Debug, Clone)]
pub struct PendingToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// Extract executable tool calls from a raw response value.
pub fn extract_tool_calls(value: &Value) -> Vec<PendingToolCall> {
    let Some(message) = extract_message(value) else {
        return Vec::new();
    };
    let Some(calls) = message.get("tool_calls").and_then(Value::as_array) else {
        return Vec::new();
    };
    calls
        .iter()
        .map(|call| PendingToolCall {
            id: call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("call_0")
                .to_string(),
            name: call
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string(),
            args: call
                .get("function")
                .and_then(|f| f.get("arguments"))
                .and_then(|a| match a {
                    Value::String(s) => serde_json::from_str(s).ok(),
                    other => Some(other.clone()),
                })
                .unwrap_or(Value::Null),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentState {
    Idle,
    Thinking,
    FetchingModels,
    Error(String),
}

/// One conversation. `wire_history` mirrors the exact OpenAI message array
/// (including assistant tool_calls and role:"tool" results) so the request
/// stays protocol-correct, while `messages` holds what the UI displays.
#[derive(Debug, Clone)]
pub struct AgentSession {
    pub name: String,
    pub messages: Vec<AgentMessage>,
    pub wire_history: Vec<Value>,
    pub last_reply: Option<String>,
}

impl AgentSession {
    fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            messages: Vec::new(),
            wire_history: Vec::new(),
            last_reply: None,
        }
    }
}

#[derive(Debug)]
pub struct Agent {
    /// Conversations; the visible one is `sessions[active_session]`.
    pub sessions: Vec<AgentSession>,
    pub active_session: usize,
    pub input: String,
    pub state: AgentState,
    pub scroll: usize,
    pub auto_scroll: bool,
    /// The currently selected API profile (copied from config for runtime use).
    pub profile: ApiProfile,
    /// Whether we're using a profile from config or a temporary override.
    profile_owned: bool,
    /// Tool rounds spent on the current user request.
    tool_rounds: u32,
    /// Tool calls awaiting execution: (owning session, calls array).
    pending_calls: Option<(usize, Vec<Value>)>,
    /// Chat worker receiver; `rx_owner` is the session index the answer
    /// belongs to, so switching conversations while thinking stays correct.
    pub rx: Option<Receiver<Result<Option<Value>, String>>>,
    pub rx_owner: usize,
    /// Separate channel for background model-list fetches, so a model fetch
    /// can never swallow (or be swallowed by) a chat answer.
    models_rx: Option<Receiver<Result<Vec<ModelInfo>, String>>>,
}

impl Agent {
    pub fn new(profile: ApiProfile) -> Self {
        Self {
            sessions: vec![AgentSession::new("Session 1")],
            active_session: 0,
            input: String::new(),
            state: AgentState::Idle,
            scroll: 0,
            auto_scroll: true,
            profile,
            profile_owned: true,
            tool_rounds: 0,
            pending_calls: None,
            rx: None,
            rx_owner: 0,
            models_rx: None,
        }
    }

    pub fn rx_mut(&mut self) -> &mut Option<Receiver<Result<Option<Value>, String>>> {
        &mut self.rx
    }

    /// Create agent with a borrowed profile (for preview/testing without saving).
    pub fn with_borrowed_profile(profile: &ApiProfile) -> Self {
        let mut agent = Self::new(profile.clone());
        agent.profile_owned = false;
        agent
    }

    /// Update the agent's profile from config (called when config changes).
    pub fn update_profile(&mut self, profile: &ApiProfile) {
        self.profile = profile.clone();
        self.profile_owned = true;
    }

    // ------------------------------------------------------------------
    // Session management (multi-conversation)
    // ------------------------------------------------------------------

    pub fn active(&self) -> &AgentSession {
        &self.sessions[self.active_session]
    }

    fn active_mut(&mut self) -> &mut AgentSession {
        let index = self.active_session;
        &mut self.sessions[index]
    }

    pub fn messages(&self) -> &[AgentMessage] {
        &self.active().messages
    }

    pub fn last_reply(&self) -> Option<&String> {
        self.active().last_reply.as_ref()
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn session_names(&self) -> Vec<String> {
        self.sessions.iter().map(|s| s.name.clone()).collect()
    }

    pub fn new_session(&mut self, name: Option<String>) -> usize {
        let name = name.unwrap_or_else(|| format!("Session {}", self.sessions.len() + 1));
        self.sessions.push(AgentSession::new(name));
        self.active_session = self.sessions.len() - 1;
        self.scroll = 0;
        self.auto_scroll = true;
        self.active_session
    }

    pub fn switch_session(&mut self, index: usize) {
        if index < self.sessions.len() {
            self.active_session = index;
            self.scroll = 0;
            self.auto_scroll = true;
        }
    }

    pub fn cycle_session(&mut self, delta: isize) {
        if self.sessions.len() < 2 {
            return;
        }
        let count = self.sessions.len() as isize;
        let next = (self.active_session as isize + delta).rem_euclid(count);
        self.switch_session(next as usize);
    }

    pub fn scroll_down(&mut self, lines: usize) {
        let max_scroll = self.active().messages.len().saturating_sub(1);
        self.scroll = (self.scroll + lines).min(max_scroll);
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }

    /// Get selected text from the current session's messages.
    pub fn selected_text(&self) -> Option<String> {
        self.active().messages.iter().find_map(|m| {
            if m.role == "assistant" || m.role == "user" {
                Some(m.content.clone())
            } else {
                None
            }
        })
    }

    pub fn rename_session(&mut self, name: &str) {
        self.active_mut().name = name.to_string();
    }

    // ------------------------------------------------------------------
    // State helpers
    // ------------------------------------------------------------------

    pub fn is_thinking(&self) -> bool {
        matches!(self.state, AgentState::Thinking)
    }

    pub fn is_fetching_models(&self) -> bool {
        matches!(self.state, AgentState::FetchingModels)
    }

    pub fn status_label(&self) -> &'static str {
        match self.state {
            AgentState::Idle => "READY",
            AgentState::Thinking => "THINKING",
            AgentState::FetchingModels => "FETCHING MODELS",
            AgentState::Error(_) => "ERROR",
        }
    }

    pub fn clear(&mut self) {
        let session = self.active_mut();
        session.messages.clear();
        session.wire_history.clear();
        session.last_reply = None;
        self.state = AgentState::Idle;
        self.scroll = 0;
        self.rx = None;
        self.tool_rounds = 0;
    }

    // ------------------------------------------------------------------
    // Model fetching
    // ------------------------------------------------------------------

    /// Fetch model list from the current endpoint. Supports:
    /// - Ollama: GET /api/tags
    /// - OpenAI-compatible: GET /models
    pub fn fetch_models(&mut self) -> Result<(), String> {
        if self.is_fetching_models() || self.is_thinking() {
            return Err("agent is busy".to_string());
        }
        self.state = AgentState::FetchingModels;

        let endpoint = self.profile.endpoint.clone();
        let api_key = self.profile.api_key.clone();

        let (tx, rx) = channel::<Result<Vec<ModelInfo>, String>>();
        self.models_rx = Some(rx);

        thread::spawn(move || {
            // Accepts bare base URL, /v1 base, full chat URL, or Ollama endpoint.
            let url = normalize_models_endpoint(&endpoint);

            let mut args: Vec<String> = vec![
                "-s".into(), "-S".into(), "-m".into(), "30".into(),
                "-X".into(), "GET".into(), url,
            ];
            if !api_key.is_empty() {
                args.push("-H".into());
                args.push(format!("Authorization: Bearer {api_key}"));
            }

            let result = Command::new("curl.exe")
                .args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("curl failed: {e}"));

            let parsed = match result {
                Ok(output) => {
                    if !output.status.success() {
                        Err(format!(
                            "fetch models failed: {}",
                            String::from_utf8_lossy(&output.stderr).trim()
                        ))
                    } else {
                        let raw = String::from_utf8_lossy(&output.stdout);
                        Ok(parse_model_list(&raw, &endpoint))
                    }
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(parsed);
        });
        Ok(())
    }

    /// Non-blocking model-list fetch result, if one has arrived.
    pub fn poll_models(&mut self) -> Option<Result<Vec<ModelInfo>, String>> {
        let received = self.models_rx.as_ref()?.try_recv().ok();
        self.models_rx = None;
        let result = received?;
        self.state = AgentState::Idle;
        if let Ok(models) = &result {
            self.profile.models = models.clone();
        }
        Some(result)
    }

    // ------------------------------------------------------------------
    // Sending messages (with multimodal support)
    // ------------------------------------------------------------------

    /// Attach an image (base64) to the next message.
    pub fn attach_image(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read image: {e}"))?;
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let b64 = BASE64.encode(&bytes);
        let data_uri = format!("data:{};base64,{}", mime, b64);
        self.active_mut().messages.last_mut().map(|m| m.image_data = Some(data_uri));
        Ok(())
    }

    /// Attach a file to the next message (for models supporting file uploads).
    pub fn attach_file(&mut self, path: &Path) -> Result<(), String> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        };
        if !abs.exists() {
            return Err("file not found".into());
        }
        self.active_mut().messages.last_mut().map(|m| m.attached_files.push(abs.to_string_lossy().to_string()));
        Ok(())
    }

    /// Send the user's message with the current file as context.
    pub fn send(&mut self, context: &str) -> Result<(), String> {
        if self.is_thinking() || self.is_fetching_models() {
            return Err("agent is busy".to_string());
        }
        let text = self.input.trim().to_string();
        if text.is_empty() && self.active().messages.last().map_or(true, |m| m.image_data.is_none() && m.attached_files.is_empty()) {
            return Err("type a question first".to_string());
        }
        let session = self.active_mut();
        session.messages.push(AgentMessage {
            role: "user".to_string(),
            content: text.clone(),
            image_data: None,
            attached_files: Vec::new(),
        });
        session.wire_history.push(json!({
            "role": "user",
            "content": text
        }));
        self.input.clear();
        self.scroll = 0;
        self.auto_scroll = true;
        self.tool_rounds = 0;
        self.request(context)
    }

    /// Issue a chat request using the active session's wire history.
    fn request(&mut self, context: &str) -> Result<(), String> {
        if self.is_thinking() || self.is_fetching_models() {
            return Err("agent is busy".to_string());
        }
        self.state = AgentState::Thinking;

        // Build messages with multimodal content
        let mut request_messages = Vec::with_capacity(self.active().wire_history.len() + 1);
        request_messages.push(json!({
            "role": "system",
            "content": format!(
                "You are a coding assistant embedded in a terminal IDE. Answer concisely. \
                 You may call the provided tools (read_file, write_file, list_dir, shell, grep) \
                 to inspect or modify the workspace; file access is restricted by the user's profile.\n\nCurrent file context:\n{}",
                context
            )
        }));

        // Convert wire_history to the format expected by the API, adding multimodal content
        for msg in &self.active().wire_history {
            let mut m = msg.clone();
            // Check if there's a corresponding AgentMessage with multimodal data
            if let Some(idx) = self.active().messages.iter().position(|am| am.content == msg["content"].as_str().unwrap_or("")) {
                if let Some(agent_msg) = self.active().messages.get(idx) {
                    if agent_msg.image_data.is_some() || !agent_msg.attached_files.is_empty() {
                        // Build multimodal content array
                        let mut content_parts = vec![json!({"type": "text", "text": agent_msg.content})];
                        if let Some(img) = &agent_msg.image_data {
                            content_parts.push(json!({"type": "image_url", "image_url": {"url": img}}));
                        }
                        for f in &agent_msg.attached_files {
                            content_parts.push(json!({"type": "file", "file": {"filename": f}}));
                        }
                        m["content"] = json!(content_parts);
                    }
                }
            }
            request_messages.push(m);
        }

        let body = json!({
            "model": self.profile.default_model,
            "messages": request_messages,
            "tools": tools_schema(&self.profile.permissions),
            "stream": false,
            "temperature": 0.2
        }).to_string();

        let endpoint = self.profile.endpoint.clone();
        let api_key = self.profile.api_key.clone();
        let owner = self.active_session;
        let (tx, rx) = channel::<Result<Option<Value>, String>>();
        self.rx = Some(rx);
        self.rx_owner = owner;

        thread::spawn(move || {
            let result = run_curl(&endpoint, &api_key, &body);
            let _ = tx.send(result.map(Some));
        });
        Ok(())
    }

    /// OpenCode backend: spawn the `opencode run` CLI, stream its stdout into
    /// the pending channel as partial replies, and report the final text.
    ///
    /// The channel contract matches `request()`: the app's poll loop reads
    /// `Result<Option<Value>, String>`; string values are INTERIM stdout
    /// chunks, the trailing `Value::String` is the complete reply.
    pub fn send_via_opencode(&mut self, prompt: &str, exe: &str) -> Result<(), String> {
        if self.is_thinking() || self.is_fetching_models() {
            return Err("agent is busy".to_string());
        }
        let text = if prompt.trim().is_empty() {
            self.input.trim().to_string()
        } else {
            prompt.trim().to_string()
        };
        if text.is_empty() {
            return Err("type a question first".to_string());
        }
        let session = self.active_mut();
        session.messages.push(AgentMessage {
            role: "user".to_string(),
            content: text.clone(),
            image_data: None,
            attached_files: Vec::new(),
        });
        session.wire_history.push(json!({
            "role": "user",
            "content": text
        }));
        self.input.clear();
        self.scroll = 0;
        self.auto_scroll = true;
        self.state = AgentState::Thinking;

        let owner = self.active_session;
        let (tx, rx) = channel::<Result<Option<Value>, String>>();
        self.rx = Some(rx);
        self.rx_owner = owner;

        // Stream the reply: opencode prints the assistant text on stdout.
        let exe = exe.to_string();
        thread::spawn(move || {
        // `wincmd::command` wraps bare npm-shim names (`opencode` is
        // installed as opencode.cmd, which CreateProcess cannot find)
        // in `cmd /d /c` so PATH resolution matches a real shell.
        let output = crate::wincmd::command(&exe)
                .args(["run", "--model", "freellmapi/auto", &text])
                .current_dir(std::env::current_dir().unwrap_or_else(|_| ".".into()))
                // Inherit parent environment (PATH, etc.) so that tools like opencode are found
                .envs(std::env::vars())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .output();
            match output {
                Ok(out) if out.status.success() => {
                    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                    // The CLI prints progress lines (`> build · auto`) before
                    // the answer; strip everything up to the last `blank line`
                    // separator so the pane shows the reply only.
                    let reply = strip_opencode_chatter(&stdout);
                    let _ = tx.send(Ok(Some(Value::String(reply))));
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                    let msg = if stderr.trim().is_empty() {
                        stdout.trim().to_string()
                    } else {
                        stderr.trim().to_string()
                    };
                    let _ = tx.send(Err(if msg.is_empty() {
                        format!("opencode exited with {}", out.status)
                    } else {
                        msg
                    }));
                }
                Err(e) => {
                    let hint = if e.kind() == std::io::ErrorKind::NotFound {
                        "opencode 未安装：npm install -g opencode-ai".to_string()
                    } else {
                        e.to_string()
                    };
                    let _ = tx.send(Err(hint));
                }
            }
        });
        Ok(())
    }

    /// NexOS AI backend: POST the prompt to the local agent server and
    /// drain its SSE stream, accumulating `content` chunks into one reply.
    /// The server keeps per-chat_id coordinator memory, so an empty
    /// history still gives the model conversation context.
    /// Same as `nexos_chat_once` but with a configurable timeout.
    pub fn nexos_chat_once_timeout(
        endpoint: &str, model: &str, workspace: &str,
        system: &str, prompt: &str, chat_id: &str,
        timeout_secs: u64,
    ) -> Result<String, String> {
        let url = format!("{}/api/chat", endpoint.trim_end_matches('/'));
        let combined = if system.trim().is_empty() {
            prompt.to_string()
        } else {
            format!("[SYSTEM]\n{}\n\n[GOAL]\n{}", system.trim(), prompt)
        };
        let body = json!({
            "prompt": combined,
            "model": model,
            "workspace": workspace,
            "history": [],
            "chat_id": chat_id,
            "enable_worker": false,
            "show_thinking": false,
        }).to_string();
        let output = std::process::Command::new("curl")
            .args(["-s", "-N", "-m", &timeout_secs.to_string(), "-X", "POST",
                   "-H", "Content-Type: application/json", "-d", &body, &url])
            .output()
            .map_err(|_| "无法连接 NexOS AI 服务".to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let mut reply = String::new();
        for line in stdout.lines() {
            let Some(payload) = line.strip_prefix("data: ") else { continue };
            if payload.trim() == "[DONE]" { break; }
            let Ok(obj) = serde_json::from_str::<Value>(payload) else { continue };
            if let Some(err) = obj.get("error").and_then(Value::as_str) {
                return Err(err.to_string());
            }
            if let Some(chunk) = obj.get("content").and_then(Value::as_str) {
                if chunk.starts_with(reply.as_str()) {
                    reply.clear(); reply.push_str(chunk);
                } else if !reply.contains(chunk) {
                    reply.push_str(chunk);
                }
            }
        }
        Ok(reply)
    }
    /// One synchronous NexOS AI chat call: POST /api/chat and drain the SSE
/// stream, returning the accumulated assistant text. `system` (optional) is
/// folded into the prompt because the server schema has no system field.
pub fn nexos_chat_once(
    endpoint: &str,
    model: &str,
    workspace: &str,
    system: &str,
    prompt: &str,
    chat_id: &str,
) -> Result<String, String> {
    let url = format!("{}/api/chat", endpoint.trim_end_matches('/'));
    let combined = if system.trim().is_empty() {
        prompt.to_string()
    } else {
        format!("[SYSTEM]\n{}\n\n[GOAL]\n{}", system.trim(), prompt)
    };
    let body = json!({
        "prompt": combined,
        "model": model,
        "workspace": workspace,
        "history": [],
        "chat_id": chat_id,
        "enable_worker": true,
        "show_thinking": true,
    })
    .to_string();

    let output = std::process::Command::new("curl")
        .args([
            "-s", "-N", "-m", "600",
            "-X", "POST",
            "-H", "Content-Type: application/json",
            "-d", &body,
            &url,
        ])
        .output()
        .map_err(|_| "无法连接 NexOS AI 服务".to_string())?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let mut reply = String::new();
    let mut error: Option<String> = None;
    for line in stdout.lines() {
        let Some(payload) = line.strip_prefix("data: ") else {
            continue;
        };
        if payload.trim() == "[DONE]" {
            break;
        }
        let Ok(obj) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        if let Some(err) = obj.get("error").and_then(Value::as_str) {
            error = Some(err.to_string());
            break;
        }
        if let Some(chunk) = obj.get("content").and_then(Value::as_str) {
            // The server re-sends the accumulated text; keep the longest.
            if chunk.starts_with(reply.as_str()) {
                reply.clear();
                reply.push_str(chunk);
            } else if !reply.contains(chunk) {
                reply.push_str(chunk);
            }
        }
    }
    if let Some(err) = error {
        Err(err)
    } else {
        Ok(reply)
    }
}
/// NexOS AI backend: POST the prompt to the local agent server and drain
/// its SSE stream, accumulating `content` chunks into one reply. The server
/// keeps per-chat_id coordinator memory, so an empty history still gives
/// the model conversation context.
/// NexOS AI backend: push the user prompt, then drain the SSE reply on a
/// worker thread. The channel contract matches `request()`: a trailing
/// `Value::String` carries the complete reply.
pub fn send_via_nexos(
    &mut self,
    prompt: &str,
    endpoint: &str,
    model: &str,
    workspace: &Path,
    chat_id: &str,
) -> Result<(), String> {
    if self.is_thinking() || self.is_fetching_models() {
        return Err("agent is busy".to_string());
    }
    let text = if prompt.trim().is_empty() {
        self.input.trim().to_string()
    } else {
        prompt.trim().to_string()
    };
    if text.is_empty() {
        return Err("type a question first".to_string());
    }
    let session = self.active_mut();
    session.messages.push(AgentMessage {
        role: "user".to_string(),
        content: text.clone(),
        image_data: None,
        attached_files: Vec::new(),
    });
    self.input.clear();
    self.scroll = 0;
    self.auto_scroll = true;
    self.state = AgentState::Thinking;

    let owner = self.active_session;
    let (tx, rx) = channel::<Result<Option<Value>, String>>();
    self.rx = Some(rx);
    self.rx_owner = owner;

    let endpoint = endpoint.to_string();
    let model = model.to_string();
    let workspace = workspace.to_string_lossy().to_string();
    let chat_id = chat_id.to_string();
    thread::spawn(move || {
        let result = Agent::nexos_chat_once(&endpoint, &model, &workspace, "", &text, &chat_id);
        let _ = tx.send(result.map(|reply| Some(Value::String(reply))));
    });
    Ok(())
}
/// Feed tool results back to the model and continue the conversation.
    /// `results` is a tuple of (call_id, call_name, result_json).
    pub fn continue_with_tool_results(
        &mut self,
        context: &str,
        results: Vec<(String, String, String)>,
    ) -> Result<(), String> {
        self.apply_tool_results(results);
        self.request(context)
    }

    /// Tool rounds spent on the current user message (loop guard).
    pub fn tool_rounds(&self) -> u32 {
        self.tool_rounds
    }

    pub fn max_tool_rounds(&self) -> u32 {
        self.profile.permissions.max_tool_rounds
    }

    // ------------------------------------------------------------------
    // Polling
    // ------------------------------------------------------------------

    /// Non-blocking chat answer poll. Returns:
    /// * `Ok(Some(calls))` — the model wants these tool calls executed first;
    ///   the host runs them and calls `continue_with_tool_results`.
    /// * `Ok(None)` — a plain assistant reply landed in the session.
    /// * `Err` — request failure.
    pub fn poll_raw(&mut self) -> Option<Result<Option<Value>, String>> {
        let received = match &self.rx {
            Some(rx) => rx.try_recv().ok(),
            None => return None,
        };
        let Some(result) = received else { return None; };
        self.rx = None;
        let owner = self.rx_owner;
        match result {
            Ok(value) => {
                let Some(value) = value else {
                    // None reply (no message body)
                    self.sessions[owner].messages.push(AgentMessage {
                        role: "assistant".to_string(),
                        content: String::new(),
                        image_data: None,
                        attached_files: Vec::new(),
                    });
                    self.state = AgentState::Idle;
                    if owner == self.active_session {
                        self.auto_scroll = true;
                    }
                    return Some(Ok(None));
                };
                let message = extract_message(&value);
                let Some(message) = message else {
                    let err = "unexpected response shape".to_string();
                    self.state = AgentState::Error(err.clone());
                    return Some(Err(err));
                };
                let tool_calls = message.get("tool_calls").and_then(Value::as_array).cloned();
                let content = message
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                self.sessions[owner].wire_history.push(message.clone());

                if let Some(calls) = &tool_calls {
                    if !calls.is_empty() {
                        self.tool_rounds += 1;
                        for call in calls {
                            let name = call
                                .get("function")
                                .and_then(|f| f.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("?");
                            let args = call
                                .get("function")
                                .and_then(|f| f.get("arguments"))
                                .map(|a| match a {
                                    Value::String(s) => s.clone(),
                                    other => other.to_string(),
                                })
                                .unwrap_or_default();
                            self.sessions[owner].messages.push(AgentMessage {
                                role: "tool_call".to_string(),
                                content: format!("{name} {args}"),
                                image_data: None,
                                attached_files: Vec::new(),
                            });
                        }
                        self.pending_calls = Some((owner, calls.clone()));
                        self.state = AgentState::Idle;
                        return Some(Ok(Some(json!(calls))));
                    }
                }

                self.sessions[owner].messages.push(AgentMessage {
                    role: "assistant".to_string(),
                    content: content.clone(),
                    image_data: None,
                    attached_files: Vec::new(),
                });
                self.sessions[owner].last_reply = Some(content);
                self.state = AgentState::Idle;
                if owner == self.active_session {
                    self.auto_scroll = true;
                }
                Some(Ok(None))
            }
            Err(err) => {
                self.state = AgentState::Error(err.clone());
                Some(Err(err))
            }
        }
    }

    /// Apply host-executed tool results into the wire history and display.
    /// `results[i]` is `(call_id, call_name, result_json)` aligned with the
    /// pending call list.
    pub fn apply_tool_results(&mut self, results: Vec<(String, String, String)>) {
        let (owner, calls) = match self.pending_calls.take() {
            Some(pair) => pair,
            None => return,
        };
        for (call, (_call_id, call_name, result_json)) in
            calls.iter().zip(results.into_iter())
        {
            let id = call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("call_0")
                .to_string();
            self.sessions[owner].wire_history.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": result_json
            }));
            self.sessions[owner].messages.push(AgentMessage {
                role: "tool_result".to_string(),
                content: format!("{} → {}", call_name, result_json),
                image_data: None,
                attached_files: Vec::new(),
            });
        }
        self.state = AgentState::Idle;
    }
}

// ----------------------------------------------------------------------
// Tools schema
// ----------------------------------------------------------------------

fn tools_schema(perms: &ApiPermissions) -> Value {
    let mut tools = vec![];

    // ── Computer-use tools (控制这台电脑) ─────────────────────────────
    // Screenshot, mouse, keyboard, process management — full desktop automation.
    if perms.allow_shell {
        for (name, desc, params) in [
            ("screenshot", "Take a screenshot and save to file. Use to see the screen.", r#"{"type":"object","properties":{"path":{"type":"string","description":"Output path"}}}"#),
            ("mouse_click", "Click mouse at (x,y) screen coordinates.", r#"{"type":"object","properties":{"x":{"type":"integer"},"y":{"type":"integer"},"button":{"type":"string"}},"required":["x","y"]}"#),
            ("keyboard_type", "Type text via keyboard.", r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#),
            ("keyboard_key", "Press a key (Enter, Ctrl+S, etc).", r#"{"type":"object","properties":{"key":{"type":"string"}},"required":["key"]}"#),
            ("start_process", "Start a background process. Returns PID.", r#"{"type":"object","properties":{"command":{"type":"string"},"args":{"type":"array","items":{"type":"string"}},"working_dir":{"type":"string"}},"required":["command"]}"#),
            ("list_processes", "List running processes.", r#"{"type":"object","properties":{"filter":{"type":"string"}}}"#),
            ("kill_process", "Kill process by PID.", r#"{"type":"object","properties":{"pid":{"type":"integer"}},"required":["pid"]}"#),
            ("get_clipboard", "Get clipboard text.", r#"{"type":"object","properties":{}}"#),
            ("set_clipboard", "Set clipboard text.", r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#),
        ] {
            tools.push(json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": desc,
                    "parameters": serde_json::from_str::<serde_json::Value>(params).unwrap_or_default()
                }
            }));
        }
    }
    if perms.allow_read {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text file from the project. Returns its content.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "File path, relative to the project root or absolute"}
                    },
                    "required": ["path"]
                }
            }
        }));
    }

    if perms.allow_write {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or overwrite a text file with the given content.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"}
                    },
                    "required": ["path", "content"]
                }
            }
        }));
    }

    if perms.allow_list {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List the immediate entries of a directory (defaults to the project root).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Directory path; empty means project root"}
                    }
                }
            }
        }));
    }

    if perms.allow_shell {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command in the project root and return its output. Use for builds, tests, git status...",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"}
                    },
                    "required": ["command"]
                }
            }
        }));
    }

    json!(tools)
}

fn extract_message(value: &Value) -> Option<Value> {
    // OpenCode backend: the reply arrives as a plain JSON string.
    if let Some(text) = value.as_str() {
        return Some(json!({"role": "assistant", "content": text}));
    }
    if let Some(message) = value.get("message") {
        return Some(message.clone());
    }
    if let Some(message) = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("message"))
    {
        return Some(message.clone());
    }
    // Legacy Ollama /api/generate shape: {"response": "..."}.
    if let Some(text) = value.get("response").and_then(Value::as_str) {
        return Some(json!({"role": "assistant", "content": text}));
    }
    None
}

fn run_curl(endpoint: &str, api_key: &str, body: &str) -> Result<Value, String> {
    let url = normalize_chat_endpoint(endpoint);
    let mut args: Vec<String> = vec![
        "-s".into(),
        "-S".into(),
        "-m".into(),
        "180".into(),
        "-X".into(),
        "POST".into(),
        url,
        "-H".into(),
        "Content-Type: application/json".into(),
    ];
    if !api_key.is_empty() {
        args.push("-H".into());
        args.push(format!("Authorization: Bearer {api_key}"));
    }
    args.push("--data-binary".into());
    args.push("@-".into());

    let mut child = Command::new("curl.exe")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot start curl.exe: {err}"))?;

    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(body.as_bytes())
            .map_err(|err| format!("write request: {err}"))?;
    }
    drop(child.stdin.take());

    let output = child
        .wait_with_output()
        .map_err(|err| format!("wait curl: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "request failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    serde_json::from_str(&raw).map_err(|err| format!("bad JSON ({err}): {}", truncate(&raw, 200)))
}

fn truncate(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

/// Normalize any user-entered endpoint into the full chat-completions URL.
///
/// Accepts all of these forms:
/// * `http://host:port`                       (bare base URL)
/// * `http://host:port/v1`                    (OpenAI-style base)
/// * `http://host:port/v1/chat/completions`   (full OpenAI endpoint)
/// * `http://host:port/api/chat`              (Ollama native, used as-is)
pub fn normalize_chat_endpoint(endpoint: &str) -> String {
    let e = endpoint.trim().trim_end_matches('/');
    if e.contains("/api/chat") || e.ends_with("/chat/completions") {
        return e.to_string();
    }
    if e.ends_with("/v1") {
        format!("{e}/chat/completions")
    } else {
        format!("{e}/v1/chat/completions")
    }
}

/// Derive the model-list URL from any user-entered endpoint form.
pub fn normalize_models_endpoint(endpoint: &str) -> String {
    let e = endpoint.trim().trim_end_matches('/');
    if e.contains("/api/chat") {
        return e.replace("/api/chat", "/api/tags");
    }
    let base = e.strip_suffix("/chat/completions").unwrap_or(e);
    if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

/// Parse model list from Ollama /api/tags or OpenAI /models response.
fn parse_model_list(raw: &str, endpoint: &str) -> Vec<ModelInfo> {
    let is_ollama = endpoint.contains("/api/chat") || endpoint.contains(":11434");
    let mut models = Vec::new();

    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if is_ollama {
            if let Some(arr) = v.get("models").and_then(Value::as_array) {
                for m in arr {
                    let name = m.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                    if !name.is_empty() {
                        models.push(ModelInfo {
                            name: name.clone(),
                            description: format!("Ollama model ({})", m.get("size").and_then(Value::as_u64).map(|s| format_bytes(s)).unwrap_or_default()),
                            vision: name.contains("vision") || name.contains("llava") || name.contains("bakllava"),
                            files: true, // Ollama supports file uploads via tools
                            context_tokens: 0,
                        });
                    }
                }
            }
        } else {
            // OpenAI-compatible /models
            if let Some(arr) = v.get("data").and_then(Value::as_array) {
                for m in arr {
                    let name = m.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                    if !name.is_empty() {
                        models.push(ModelInfo {
                            name,
                            description: String::new(),
                            vision: false, // Would need model-specific knowledge
                            files: false,
                            context_tokens: 0,
                        });
                    }
                }
            }
        }
    }
    models
}

fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

/// Strip OpenCode CLI chatter: progress lines like `> build · auto` and any
/// leading banner, keeping the assistant's reply. The reply starts after the
/// last line that matches the progress-banner shape.
fn strip_opencode_chatter(stdout: &str) -> String {
    let mut reply_lines: Vec<&str> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('>') && trimmed.contains('·') && reply_lines.is_empty() {
            continue; // banner line: `> build · auto`
        }
        reply_lines.push(line);
    }
    // Trim leading/trailing blank lines.
    while reply_lines.first().map_or(false, |l| l.trim().is_empty()) {
        reply_lines.remove(0);
    }
    while reply_lines.last().map_or(false, |l| l.trim().is_empty()) {
        reply_lines.pop();
    }
    reply_lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ollama_and_openai_responses() {
        let ollama = r#"{"message":{"role":"assistant","content":"hi"}}"#;
        let value: Value = serde_json::from_str(ollama).unwrap();
        assert!(extract_message(&value).is_some());

        let openai = r#"{"choices":[{"message":{"content":"yo"}}]}"#;
        let value: Value = serde_json::from_str(openai).unwrap();
        let message = extract_message(&value).unwrap();
        assert_eq!(message["content"].as_str(), Some("yo"));
    }

    #[test]
    fn tool_calls_detected_in_openai_response() {
        let raw = r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
            {"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"src/main.rs\"}"}}]}}]}"#;
        let value: Value = serde_json::from_str(raw).unwrap();
        let message = extract_message(&value).unwrap();
        let calls = message["tool_calls"].as_array().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["function"]["name"], "read_file");
    }

    #[test]
    fn tools_schema_respects_permissions() {
        let mut perms = ApiPermissions::default();
        perms.allow_read = false;
        perms.allow_write = false;
        perms.allow_list = false;
        perms.allow_shell = false;
        let without = tools_schema(&perms);
        assert_eq!(without.as_array().unwrap().len(), 0);

        // Default: 4 basic tools + 9 computer-use tools (shell enabled) = 13.
        let with = tools_schema(&ApiPermissions::default());
        assert_eq!(with.as_array().unwrap().len(), 13);
    }

    #[test]
    fn sessions_switch_and_isolate() {
        let mut agent = Agent::new(ApiProfile::default());
        agent.active_mut().messages.push(AgentMessage {
            role: "user".into(),
            content: "first".into(),
            image_data: None,
            attached_files: Vec::new(),
        });
        let index = agent.new_session(None);
        assert_eq!(index, 1);
        assert!(agent.messages().is_empty());
        agent.cycle_session(-1);
        assert_eq!(agent.messages().len(), 1);
    }

    /// End-to-end OpenCode path: a fake npm-style .cmd shim stands in for
    /// `opencode`; the reply must round-trip as a PLAIN reply (not be
    /// misread as tool calls) and the state machine must return to Idle.
    /// Regression for "Agent continue failed: agent is busy".
    #[cfg(windows)]
    #[test]
    fn opencode_reply_round_trips_and_returns_to_idle() {
        use std::time::{Duration, Instant};

        let dir = std::env::temp_dir().join(format!("tc-agent-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("tc_fake_opencode.cmd");
        std::fs::write(&shim, "@echo off\r\necho FAKE_REPLY_TEXT\r\n").unwrap();

        let mut agent = Agent::new(ApiProfile::default());
        agent
            .send_via_opencode("hello", shim.to_str().unwrap())
            .expect("send must be accepted");

        let mut final_result = None;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(result) = agent.poll_raw() {
                final_result = Some(result);
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let result = final_result.expect("no reply within 10s");
        assert!(
            matches!(result, Ok(None)),
            "expected a plain reply, got {result:?}"
        );
        assert_eq!(agent.state, AgentState::Idle, "state must return to Idle");
        let last = agent.sessions[0].messages.last().unwrap();
        assert_eq!(last.role, "assistant");
        assert_eq!(last.content, "FAKE_REPLY_TEXT");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parse_ollama_model_list() {
        let raw = r#"{"models":[{"name":"llama3:8b","size":4661223424},{"name":"llava:7b","size":4534567890}]}"#;
        let models = parse_model_list(raw, "http://localhost:11434/api/chat");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "llama3:8b");
        assert!(models[1].vision); // llava should have vision
    }
}

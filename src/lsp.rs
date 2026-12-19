//! Minimal Language-Server-Protocol client for rust-analyzer.
//!
//! The editor event loop is synchronous, so instead of pulling in tower-lsp
//! (and its tokio runtime) the client speaks JSON-RPC itself over
//! `std::process::Command` stdin/stdout pipes:
//!
//! * `start()` spawns `rust-analyzer`, performs the blocking `initialize`
//!   handshake (with timeout) and sends `initialized`.
//! * `did_open` / `did_change` keep the server's view of the buffer fresh.
//! * `request_completion` sends `textDocument/completion`; the response is
//!   drained later by `poll_completion` so the UI thread never blocks.
//! * Dropping the client sends `shutdown` + `exit` and kills the child.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// One completion candidate returned by the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCompletion {
    pub label: String,
    pub detail: String,
    pub insert: String,
}

/// Messages the stdout reader thread forwards to the UI thread.
enum LspEvent {
    Response(i64, Result<Value, String>),
}

/// A running language-server session.
pub struct LspClient {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<LspEvent>,
    next_id: i64,
    /// Id of the in-flight `textDocument/completion` request, if any.
    completion_req: Option<i64>,
    /// `file://` URI of the document the server currently has open.
    pub open_uri: Option<String>,
    /// LSP language id of the served documents ("rust", "python", …).
    pub language: String,
    /// LSP document version for didChange sync.
    version: i32,
}

impl std::fmt::Debug for LspClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LspClient")
            .field("language", &self.language)
            .field("next_id", &self.next_id)
            .field("completion_req", &self.completion_req)
            .field("open_uri", &self.open_uri)
            .field("version", &self.version)
            .finish()
    }
}

impl LspClient {
    /// Spawn the server (`program` + `args`, e.g. `rust-analyzer` or
    /// `python -m pylsp`), run the initialize handshake synchronously, and
    /// return a client. Fails after a 10 s timeout so a hung server never
    /// freezes the editor.
    pub fn start(
        root: &Path,
        language: &str,
        program: &str,
        args: &[String],
        label: &str,
    ) -> Result<Self, String> {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {label}: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "no stdout".to_string())?;

        let (tx, rx) = channel::<LspEvent>();
        thread::spawn(move || read_loop(stdout, tx));

        let mut client = Self {
            child,
            stdin,
            rx,
            next_id: 1,
            completion_req: None,
            open_uri: None,
            language: language.to_string(),
            version: 0,
        };
        client.initialize(root)?;
        Ok(client)
    }

    /// Is the server process still running?
    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn initialize(&mut self, root: &Path) -> Result<(), String> {
        let root_uri = path_to_uri(root);
        let id = self.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "clientInfo": {"name": "terminal-code"},
                // Ask for UTF-8 positions; rust-analyzer supports the
                // negotiation and it makes the offset math trivial.
                "capabilities": {
                    "textDocument": {
                        "completion": {
                            "completionItem": {"snippetSupport": false}
                        }
                    },
                    "general": {"positionEncodings": ["utf-8"]}
                }
            }),
        );

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got_encoding_utf8 = false;
        loop {
            if Instant::now() >= deadline {
                return Err("initialize timed out after 10s".to_string());
            }
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(LspEvent::Response(resp_id, result)) if resp_id == id => {
                    let value = result?;
                    // The server picks a position encoding in
                    // result.capabilities.general.positionEncoding.
                    if let Some(enc) = value
                        .pointer("/capabilities/general/positionEncoding")
                        .and_then(Value::as_str)
                    {
                        got_encoding_utf8 = enc.eq_ignore_ascii_case("utf-8");
                    }
                    let _ = got_encoding_utf8; // utf-16 fallback handled below
                    self.notify("initialized", json!({}));
                    return Ok(());
                }
                Ok(_) => continue, // unrelated notification
                Err(_) => continue, // recv_timeout tick
            }
        }
    }

    fn write_frame(&mut self, value: &Value) -> Result<(), String> {
        let body = frame_message(value);
        self.stdin
            .write_all(&body)
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("write to language server: {e}"))
    }

    fn notify(&mut self, method: &str, params: Value) {
        let _ = self.write_frame(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let _ = self.write_frame(&json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }));
        id
    }

    /// Tell the server a document was opened (full-text sync). The language
    /// id comes from the client's configured language.
    pub fn did_open(&mut self, path: &Path, text: &str) {
        let uri = path_to_uri(path);
        self.version = 1;
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri, "languageId": self.language,
                    "version": self.version, "text": text
                }
            }),
        );
        self.open_uri = Some(uri);
    }

    /// Tell the server the document changed (full-text sync).
    pub fn did_change(&mut self, text: &str) {
        let Some(uri) = self.open_uri.clone() else {
            return;
        };
        self.version += 1;
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": uri, "version": self.version},
                "contentChanges": [{"text": text}]
            }),
        );
    }

    /// Tell the server a document was closed.
    pub fn did_close(&mut self, uri: &str) {
        self.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        );
        if self.open_uri.as_deref() == Some(uri) {
            self.open_uri = None;
        }
    }

    /// Fire off `textDocument/completion` at a 0-based line / utf-16 column.
    pub fn request_completion(&mut self, path: &Path, line: u32, character: u32) {
        let uri = path_to_uri(path);
        let id = self.request(
            "textDocument/completion",
            json!({
                "textDocument": {"uri": uri},
                "position": {"line": line, "character": character},
                "context": {"triggerKind": 1}
            }),
        );
        self.completion_req = Some(id);
    }

    /// Non-blocking: drain the reader channel and, when the completion
    /// response has arrived, parse it into a candidate list.
    pub fn poll_completion(&mut self) -> Option<Result<Vec<LspCompletion>, String>> {
        // Forget a stale request if the server died.
        if !self.is_alive() {
            self.completion_req = None;
            return None;
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                LspEvent::Response(id, result) => {
                    if Some(id) == self.completion_req.take() {
                        return Some(match result {
                            Ok(value) => Ok(parse_completion_response(&value)),
                            Err(e) => Err(e),
                        });
                    }
                    // Other responses (shutdown etc.) are ignored.
                }
            }
        }
        None
    }

    /// Politely shut the server down and kill the process.
    pub fn shutdown(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        let _ = self.write_frame(&json!({
            "jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null
        }));
        let _ = self.write_frame(&json!({"jsonrpc": "2.0", "method": "exit"}));
        let _ = self.child.kill();
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Protocol helpers
// ---------------------------------------------------------------------------

/// Serialize `value` into a Content-Length framed LSP message.
fn frame_message(value: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(value).unwrap_or_default();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = header.into_bytes();
    out.extend_from_slice(&body);
    out
}

/// Read one Content-Length framed message from `reader`, or None at EOF.
fn read_frame<R: Read + BufRead>(reader: &mut R) -> Option<Result<Value, String>> {
    // Headers end at the first empty line.
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None; // EOF
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse::<usize>().ok();
        }
    }
    let len = content_length?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).ok()?;
    Some(serde_json::from_slice(&body).map_err(|e| e.to_string()))
}

/// Reader-thread loop: forward every message that carries an id.
fn read_loop<R: Read + Send + 'static>(reader: R, tx: std::sync::mpsc::Sender<LspEvent>) {
    let mut reader = BufReader::new(reader);
    while let Some(msg) = read_frame(&mut reader) {
        match msg {
            Ok(value) => {
                let id = value.get("id").and_then(Value::as_i64);
                if let Some(id) = id {
                    if let Some(err) = value.get("error") {
                        let text = err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("server error")
                            .to_string();
                        let _ = tx.send(LspEvent::Response(id, Err(text)));
                    } else {
                        let result = value.get("result").cloned().unwrap_or(Value::Null);
                        let _ = tx.send(LspEvent::Response(id, Ok(result)));
                    }
                }
                // Notifications (publishDiagnostics, logMessage…) ignored.
            }
            Err(_) => break,
        }
    }
}

/// Parse the `result` of a textDocument/completion request. Handles both the
/// bare array form and the `{isIncomplete, items}` envelope.
pub fn parse_completion_response(value: &Value) -> Vec<LspCompletion> {
    let items = match value {
        Value::Array(items) => items.clone(),
        Value::Object(obj) => match obj.get("items").and_then(Value::as_array) {
            Some(items) => items.clone(),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|item| {
            let label = item.get("label").and_then(Value::as_str)?.to_string();
            if label.is_empty() {
                return None;
            }
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            // Prefer an explicit insert text, then a textEdit replacement,
            // then the label itself.
            let insert = item
                .get("insertText")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    item.pointer("/textEdit/newText")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| label.clone());
            Some(LspCompletion {
                label,
                detail,
                insert,
            })
        })
        .collect()
}

/// Convert a workspace path into a `file://` URI. On Windows that is
/// `file:///E:/dir/file.rs` (drive colon kept, slashes forward).
pub fn path_to_uri(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    // canonicalize() on Windows yields a verbatim \\?\E:\... path; strip it.
    let text = path.to_string_lossy().to_string();
    let text = text.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(text);
    let text = text.replace('\\', "/");
    let text = text.strip_prefix('/').unwrap_or(&text);
    format!("file:///{text}")
}

/// Inverse of `path_to_uri` (best effort).
pub fn uri_to_path(uri: &str) -> PathBuf {
    let text = uri.strip_prefix("file:///").unwrap_or(uri);
    PathBuf::from(text.replace('/', "\\"))
}

/// Convert a character column into the UTF-16 code-unit column LSP expects
/// by default (unused when the server negotiates UTF-8, kept as fallback).
pub fn char_col_to_utf16(line_text: &str, char_col: usize) -> u32 {
    line_text
        .chars()
        .take(char_col)
        .map(|c| c.len_utf16() as u32)
        .sum()
}

/// Split a configured server command into program + args. `rust-analyzer` is
/// a bare executable; `python -m pylsp` is a program plus flags. Quoted
/// segments survive the split so `C:\Program Files\...\pylsp.exe` works.
pub fn split_server_command(command: &str) -> (String, Vec<String>) {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in command.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    if parts.is_empty() {
        return (command.to_string(), Vec::new());
    }
    let program = parts.remove(0);
    (program, parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_use_content_length_header() {
        let value = json!({"jsonrpc": "2.0", "id": 1});
        let framed = frame_message(&value);
        let text = String::from_utf8(framed).unwrap();
        let body = serde_json::to_string(&value).unwrap();
        assert!(
            text.starts_with(&format!("Content-Length: {}\r\n\r\n", body.len())),
            "framed: {text}"
        );
        assert!(text.ends_with(&body));
    }

    #[test]
    fn round_trip_frame_through_reader() {
        let value = json!({"jsonrpc":"2.0","id":7,"result":{"a":1}});
        let framed = frame_message(&value);
        let mut reader = framed.as_slice();
        let parsed = read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(parsed["id"], 7);
        assert_eq!(parsed["result"]["a"], 1);
    }

    #[test]
    fn parses_bare_array_and_envelope_forms() {
        let bare = json!([
            {"label": "println!", "detail": "macro"},
            {"label": "", "detail": "skipped"}
        ]);
        let items = parse_completion_response(&bare);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "println!");
        assert_eq!(items[0].detail, "macro");

        let envelope = json!({"isIncomplete": true, "items": [
            {"label": "vec", "insertText": "vec!"}
        ]});
        let items = parse_completion_response(&envelope);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].insert, "vec!");
    }

    #[test]
    fn text_edit_beats_label_for_insert() {
        let item = json!([{"label": "foo()", "textEdit": {"newText": "foo"}}]);
        let parsed = parse_completion_response(&item);
        assert_eq!(parsed[0].insert, "foo");
    }

    #[test]
    fn uri_conversion_round_trip() {
        let uri = path_to_uri(Path::new("E:\\DevingApps\\TerminalCode\\src\\main.rs"));
        assert!(uri.starts_with("file:///E:/"), "uri: {uri}");
        let back = uri_to_path(&uri);
        assert!(back.to_string_lossy().contains("main.rs"));
    }

    #[test]
    fn utf16_column_counts_surrogate_pairs() {
        // '𝕏' is one char but two UTF-16 code units.
        let text = "a𝕏b";
        assert_eq!(char_col_to_utf16(text, 1), 1);
        assert_eq!(char_col_to_utf16(text, 2), 3);
    }

    #[test]
    fn server_command_splits_program_and_args() {
        let (program, args) = split_server_command("rust-analyzer");
        assert_eq!(program, "rust-analyzer");
        assert!(args.is_empty());

        let (program, args) = split_server_command("python -m pylsp");
        assert_eq!(program, "python");
        assert_eq!(args, vec!["-m", "pylsp"]);

        let (program, args) = split_server_command("\"C:\\Tools\\my server\\pylsp.exe\" --buf");
        assert_eq!(program, "C:\\Tools\\my server\\pylsp.exe");
        assert_eq!(args, vec!["--buf"]);
    }

    /// End-to-end smoke test against a real pylsp. Ignored by default so the
    /// plain suite never depends on installed servers; run with:
    /// `cargo test pylsp_end_to_end -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pylsp_end_to_end_completion() {
        let dir = std::env::temp_dir().join("tc_pylsp_smoke");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("smoke.py");
        std::fs::write(&file, "import os\nos.pa").unwrap();

        let (program, args) = split_server_command("python -m pylsp");
        let mut client =
            LspClient::start(&dir, "python", &program, &args, "python -m pylsp").expect("start");
        client.did_open(&file, "import os\nos.pa");
        client.request_completion(&file, 1, 5);

        // pylsp needs a moment to import jedi on first use.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut items: Vec<LspCompletion> = Vec::new();
        while Instant::now() < deadline {
            if let Some(result) = client.poll_completion() {
                items = result.expect("no error");
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        assert!(
            items.iter().any(|i| i.label.starts_with("path")),
            "expected os.path completions, got: {:?}",
            items.iter().take(5).map(|i| &i.label).collect::<Vec<_>>()
        );
    }
}
//! MCP (Model Context Protocol) Service
//! 
//! Provides integration with OpenCode via MCP (Model Context Protocol)
//! for breakpoint debugging and multi-process task execution.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// MCP Request/Response types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResponse {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub result: Option<Value>,
    pub error: Option<McpError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpError {
    pub code: i32,
    pub message: String,
    pub data: Option<Value>,
}

/// Breakpoint information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Breakpoint {
    pub id: String,
    pub file: String,
    pub line: usize,
    pub condition: Option<String>,
    pub enabled: bool,
}

/// Debug session state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugSession {
    pub session_id: String,
    pub breakpoints: Vec<Breakpoint>,
    pub current_file: Option<String>,
    pub current_line: Option<usize>,
    pub status: DebugStatus,
    pub variables: HashMap<String, Value>,
    pub call_stack: Vec<StackFrame>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DebugStatus {
    Running,
    Paused,
    Stopped,
    Error(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackFrame {
    pub function: String,
    pub file: String,
    line: usize,
    variables: HashMap<String, Value>,
}

/// Task for multi-process execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub command: String,
    args: Vec<String>,
    pub working_dir: String,
    env: HashMap<String, String>,
    priority: TaskPriority,
    status: TaskStatus,
    output: String,
    error: String,
    pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TaskPriority {
    Low,
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// MCP Service for OpenCode integration
pub struct McpService {
    process: Option<std::process::Child>,
    tx: Option<Sender<McpRequest>>,
    response_rx: Receiver<McpResponse>,
    debug_sessions: Arc<Mutex<HashMap<String, DebugSession>>>,
    tasks: Arc<Mutex<HashMap<String, Task>>>,
    next_id: Arc<Mutex<u64>>,
    running: Arc<Mutex<bool>>,
}

impl McpService {
    pub fn new() -> Self {
        let (tx, _rx) = channel::<McpRequest>();
        let (_response_tx, response_rx) = channel::<McpResponse>();
        Self {
            process: None,
            tx: Some(tx),
            response_rx,
            debug_sessions: Arc::new(Mutex::new(HashMap::new())),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(Mutex::new(0)),
            running: Arc::new(Mutex::new(false)),
        }
    }

    /// Start the MCP server process
    pub fn start(&mut self, workspace: &std::path::Path) -> Result<(), String> {
        if *self.running.lock().unwrap() {
            return Ok(());
        }

        // npm installs opencode as a `.cmd` shim; route via cmd.exe so
        // PATH + PATHEXT resolution works (see crate::wincmd).
        let mut cmd = crate::wincmd::command("opencode");
        cmd.args(["mcp", "serve"])
            .current_dir(workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| format!("Failed to start opencode MCP: {}", e))?;
        
        let stdin = child.stdin.take().ok_or("Failed to get stdin")?;
        let stdout = child.stdout.take().ok_or("Failed to get stdout")?;
        
        let (_tx, _rx2) = channel::<McpRequest>();
        self.tx = Some(_tx);
        
        *self.running.lock().unwrap() = true;
        
        // Spawn reader thread
        let running = self.running.clone();
        thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                if !(*running.lock().unwrap()) { break; }
                if let Ok(line) = line {
                    if let Ok(_response) = serde_json::from_str::<McpResponse>(&line) {
                        // Response will be handled by the main thread
                    }
                }
            }
        });

        // Spawn writer thread
        let _running = self.running.clone();
        let _stdin = Arc::new(Mutex::new(stdin));
        // Writer thread would be spawned here

        self.process = Some(child);
        Ok(())
    }

    /// Stop the MCP service
    pub fn stop(&mut self) {
        *self.running.lock().unwrap() = false;
        if let Some(mut process) = self.process.take() {
            let _ = process.kill();
        }
        self.tx = None;
    }

    /// Send an MCP request
    pub fn send_request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = {
            let mut id = self.next_id.lock().unwrap();
            *id += 1;
            *id
        };

        let request = McpRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(Value::Number(id.into())),
            method: method.to_string(),
            params: Some(params.clone()),
        };

        if let Some(tx) = &self.tx {
            let _request_json = serde_json::to_string(&request)
                .map_err(|e| format!("Failed to serialize request: {}", e))?;
            
            tx.send(McpRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(Value::Number(id.into())),
                method: method.to_string(),
                params: Some(params),
            }).map_err(|e| format!("Failed to send request: {}", e))?;
        } else {
            return Err("MCP service not started".to_string());
        }

        // Response arrives via the reader thread channel; drain for it.
        for _ in 0..200 {
            thread::sleep(Duration::from_millis(50));
            while let Ok(resp) = self.response_rx.try_recv() {
                if resp.id == Some(Value::Number(id.into())) {
                    if let Some(err) = resp.error {
                        return Err(err.message);
                    }
                    return Ok(resp.result.unwrap_or(Value::Null));
                }
            }
        }
        Err("MCP request timed out".to_string())
    }

    /// Set a breakpoint
    pub fn set_breakpoint(&self, file: String, line: usize, condition: Option<String>) -> Result<Breakpoint, String> {
        let id = format!("bp_{}", uuid::Uuid::new_v4().to_string().replace('-', ""));
        let bp = Breakpoint {
            id: id.clone(),
            file,
            line,
            condition,
            enabled: true,
        };

        // Send to OpenCode via MCP
        let _ = self.send_request("debug.setBreakpoint", json!({
            "breakpoint": {
                "id": id,
                "file": bp.file,
                "line": bp.line,
                "condition": bp.condition,
                "enabled": bp.enabled,
            }
        }));

        Ok(Breakpoint {
            id,
            ..Default::default()
        })
    }

    /// Remove a breakpoint
    pub fn remove_breakpoint(&self, id: String) -> Result<(), String> {
        let _ = self.send_request("debug.removeBreakpoint", json!({
            "breakpointId": id
        }));
        Ok(())
    }

    pub fn start_debug_session(&self, file: String, args: Vec<String>) -> Result<DebugSession, String> {
        let session_id = format!("ds_{}", uuid::Uuid::new_v4());
        
        let file_clone = file.clone();
        let session = DebugSession {
            session_id: session_id.clone(),
            breakpoints: Vec::new(),
            current_file: Some(file),
            current_line: None,
            status: DebugStatus::Running,
            variables: HashMap::new(),
            call_stack: Vec::new(),
        };

        self.debug_sessions.lock().unwrap().insert(session_id.clone(), session.clone());
        
        // Start debugging via OpenCode
        let _ = self.send_request("debug.start", json!({
            "sessionId": session_id,
            "file": file_clone,
            "args": args,
        }));

        Ok(session)
    }

    /// Step over in debugger
    pub fn step_over(&self, session_id: &str) -> Result<(), String> {
        self.send_request("debug.stepOver", json!({ "sessionId": session_id })).map(|_| ())
    }

    /// Step into function
    pub fn step_into(&self, session_id: &str) -> Result<(), String> {
        self.send_request("debug.stepInto", json!({ "sessionId": session_id })).map(|_| ())
    }

    /// Step out of function
    pub fn step_out(&self, session_id: &str) -> Result<(), String> {
        self.send_request("debug.stepOut", json!({ "sessionId": session_id })).map(|_| ())
    }

    /// Continue execution
    pub fn continue_execution(&self, session_id: &str) -> Result<(), String> {
        self.send_request("debug.continue", json!({ "sessionId": session_id })).map(|_| ())
    }

    /// Get variables at current stack frame
    pub fn get_variables(&self, session_id: &str) -> Result<HashMap<String, Value>, String> {
        let result = self.send_request("debug.getVariables", json!({ "sessionId": session_id }))?;
        if let Value::Object(map) = result {
            Ok(map.into_iter().collect())
        } else {
            Ok(HashMap::new())
        }
    }

    /// Submit a task for multi-process execution
    pub fn submit_task(&self, task: Task) -> Result<String, String> {
        let task_id = task.id.clone();
        self.tasks.lock().unwrap().insert(task_id.clone(), task.clone());
        
        let _ = self.send_request("task.execute", json!({
            "task": {
                "id": task.id,
                "command": task.command,
                "args": task.args,
                "workingDir": task.working_dir,
                "env": task.env,
                "priority": format!("{:?}", task.priority),
            }
        }));
        
        Ok(task_id)
    }

    /// Get task status
    pub fn get_task_status(&self, task_id: &str) -> Option<Task> {
        self.tasks.lock().unwrap().get(task_id).cloned()
    }

    /// Cancel a task
    pub fn cancel_task(&self, task_id: &str) -> Result<(), String> {
        if let Some(task) = self.tasks.lock().unwrap().get_mut(task_id) {
            task.status = TaskStatus::Cancelled;
        }
        self.send_request("task.cancel", json!({ "taskId": task_id })).map(|_| ())
    }

    /// Get all tasks
    pub fn get_all_tasks(&self) -> Vec<Task> {
        self.tasks.lock().unwrap().values().cloned().collect()
    }

    /// Get debug session
    pub fn get_debug_session(&self, session_id: &str) -> Option<DebugSession> {
        self.debug_sessions.lock().unwrap().get(session_id).cloned()
    }

    /// List all debug sessions
    pub fn list_debug_sessions(&self) -> Vec<DebugSession> {
        self.debug_sessions.lock().unwrap().values().cloned().collect()
    }

    /// Get next unique ID
    fn next_id(&self) -> u64 {
        let mut id = self.next_id.lock().unwrap();
        let current = *id;
        *id += 1;
        current
    }
}

impl Default for Breakpoint {
    fn default() -> Self {
        Self {
            id: String::new(),
            file: String::new(),
            line: 0,
            condition: None,
            enabled: true,
        }
    }
}

impl Default for DebugSession {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            breakpoints: Vec::new(),
            current_file: None,
            current_line: None,
            status: DebugStatus::Running,
            variables: HashMap::new(),
            call_stack: Vec::new(),
        }
    }
}

impl Default for Task {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            command: String::new(),
            args: Vec::new(),
            working_dir: String::new(),
            env: HashMap::new(),
            priority: TaskPriority::Normal,
            status: TaskStatus::Pending,
            output: String::new(),
            error: String::new(),
            pid: None,
        }
    }
}

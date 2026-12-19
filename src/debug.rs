//! Run / debug sessions.
//!
//! Two modes are supported:
//! * `Run` — execute a shell command, stream stdout/stderr into the console.
//! * `Python` — drive `python -m pdb` over pipes so breakpoints, continue and
//!   single stepping actually work for Python files. The current line reported
//!   by pdb is forwarded to the editor as a debug highlight.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Stdout,
    Stderr,
    Info,
    Error,
}

#[derive(Debug, Clone)]
pub struct OutputLine {
    pub kind: OutputKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugStatus {
    Idle,
    Running,
    Paused,
    Exited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugKind {
    Run,
    Python,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugButton {
    Run,
    Debug,
    Stop,
    Pause,
    Continue,
    StepOver,
    StepIn,
    StepInto,
    StepOut,
    Clear,
}

pub enum DebugMsg {
    Out(OutputKind, String),
    Paused(Option<usize>),
    Exited(Option<i32>),
    Pause,
    StepInto,
    Continue,
    Stop,
    StepOver,
    StepIn,
    StepOut,
    Output(String),
    Breakpoint { path: std::path::PathBuf, line: usize },
    Status(DebugStatus),
    Stopped,
}

#[derive(Debug)]
pub struct DebugSession {
    pub kind: DebugKind,
    pub command: String,
    pub status: DebugStatus,
    pub output: Vec<OutputLine>,
    pub scroll: usize,
    pub auto_scroll: bool,
    pub current_line: Option<usize>,
    pub file: Option<std::path::PathBuf>,
    pub child: Option<Child>,
    pub stdin: Option<ChildStdin>,
    pub rx: Option<Receiver<DebugMsg>>,
}

impl DebugSession {
    pub fn new() -> Self {
        let mut session = Self {
            kind: DebugKind::Run,
            command: String::new(),
            status: DebugStatus::Idle,
            output: Vec::new(),
            scroll: 0,
            auto_scroll: true,
            current_line: None,
            file: None,
            child: None,
            stdin: None,
            rx: None,
        };
        session.push_info("Debug console ready. Use Run / Debug in the toolbar.");
        session
    }

    pub fn is_active(&self) -> bool {
        matches!(self.status, DebugStatus::Running | DebugStatus::Paused)
    }

    pub fn status_label(&self) -> &'static str {
        match self.status {
            DebugStatus::Idle => "IDLE",
            DebugStatus::Running => "RUNNING",
            DebugStatus::Paused => "PAUSED",
            DebugStatus::Exited => "EXITED",
        }
    }

    pub fn push_line(&mut self, kind: OutputKind, text: String) {
        self.output.push(OutputLine { kind, text });
        if self.output.len() > 4000 {
            self.output.drain(0..1000);
        }
    }

    pub fn push_info(&mut self, text: impl Into<String>) {
        self.push_line(OutputKind::Info, text.into());
    }

    pub fn clear(&mut self) {
        self.output.clear();
        self.scroll = 0;
        self.auto_scroll = true;
    }

    fn reset(&mut self, kind: DebugKind, command: String) {
        self.kill_child();
        self.kind = kind;
        self.command = command.clone();
        self.status = DebugStatus::Running;
        self.output.clear();
        self.scroll = 0;
        self.auto_scroll = true;
        self.current_line = None;
        self.rx = None;
        self.stdin = None;
        self.push_info(format!("$ {command}"));
    }

    fn kill_child(&mut self) {
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Run an arbitrary program with an argument vector (no shell involved).
    pub fn start_program(
        &mut self,
        program: &str,
        args: &[String],
        cwd: Option<&Path>,
        display: &str,
    ) -> std::io::Result<()> {
        self.reset(DebugKind::Run, display.to_string());
        if let Some(dir) = cwd {
            if dir.exists() {
                self.file = Some(dir.to_path_buf());
            }
        }
        let mut cmd = Command::new(program);
        cmd.args(args);
        if let Some(dir) = cwd {
            if dir.exists() {
                cmd.current_dir(dir);
            }
        }
        self.finish_spawn(cmd)
    }

    fn finish_spawn(&mut self, mut cmd: Command) -> std::io::Result<()> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.push_line(OutputKind::Error, format!("Failed to start: {err}"));
                self.status = DebugStatus::Exited;
                return Err(err);
            }
        };
        let (tx, rx) = channel();
        if let Some(out) = child.stdout.take() {
            spawn_pump(out, OutputKind::Stdout, tx.clone());
        }
        if let Some(err) = child.stderr.take() {
            spawn_pump(err, OutputKind::Stderr, tx);
        }
        self.child = Some(child);
        self.rx = Some(rx);
        Ok(())
    }

    /// Start a Python debug session with `pdb`.
    pub fn start_python(
        &mut self,
        python: &str,
        file: &Path,
        breakpoints: &[usize],
    ) -> std::io::Result<()> {
        let dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| file.to_string_lossy().to_string());
        self.reset(DebugKind::Python, format!("{python} -m pdb {name}"));
        self.file = Some(file.to_path_buf());

        let mut cmd = Command::new(python);
        cmd.arg("-u")
            .arg("-m")
            .arg("pdb")
            .arg(&name)
            .current_dir(&dir)
            .env("PYTHONUNBUFFERED", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.push_line(OutputKind::Error, format!("Failed to start Python: {err}"));
                self.status = DebugStatus::Exited;
                return Err(err);
            }
        };
        self.stdin = child.stdin.take();
        let (tx, rx) = channel();
        if let Some(out) = child.stdout.take() {
            spawn_pdb_pump(out, tx.clone());
        }
        if let Some(err) = child.stderr.take() {
            spawn_pump(err, OutputKind::Stderr, tx);
        }
        self.child = Some(child);
        self.rx = Some(rx);

        for line in breakpoints {
            let _ = self.write_stdin(&format!("break {line}"));
        }
        Ok(())
    }

    fn write_stdin(&mut self, command: &str) -> std::io::Result<()> {
        if let Some(stdin) = &mut self.stdin {
            stdin.write_all(command.as_bytes())?;
            stdin.write_all(b"\n")?;
            stdin.flush()?;
        }
        Ok(())
    }

    /// Send a pdb command (continue / next / step / break ...).
    pub fn send_pdb(&mut self, command: &str) {
        if self.kind != DebugKind::Python {
            return;
        }
        let _ = self.write_stdin(command);
        self.push_info(format!("(pdb) {command}"));
        if command == "c" || command == "n" || command == "s" || command == "r" {
            self.status = DebugStatus::Running;
        }
    }

    /// Send a debug button action.
    pub fn stop(&mut self) {
        if self.kind == DebugKind::Python {
            let _ = self.write_stdin("q");
        }
        self.kill_child();
        self.status = DebugStatus::Exited;
        self.current_line = None;
        self.push_info("Process stopped.");
    }

    /// Send a generic debug message.
    pub fn send(&mut self, _msg: DebugMsg) {
        // Not implemented for self-send; handled by caller
    }

    /// Start a debug/run session with a RunSpec and embedded terminal.
    pub fn start(&mut self, spec: crate::app::RunSpec, _term: &mut crate::terminal::EmbeddedTerminal) {
        let _ = self.start_program(&spec.command, &spec.args, Some(&spec.cwd), &spec.command_line());
    }

    /// Non-blocking drain of pending messages plus child reaping.
    pub fn poll(&mut self) -> Vec<DebugMsg> {
        let mut messages = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(message) = rx.try_recv() {
                messages.push(message);
            }
        }

        let mut exit_code = None;
        if let Some(child) = &mut self.child {
            if let Ok(Some(status)) = child.try_wait() {
                exit_code = Some(status.code());
            }
        }
        if let Some(code) = exit_code {
            self.child = None;
            if self.status != DebugStatus::Exited {
                self.status = DebugStatus::Exited;
                self.current_line = None;
                messages.push(DebugMsg::Exited(code));
            }
        }
        messages
    }
}

fn spawn_pump<R: Read + Send + 'static>(mut reader: R, kind: OutputKind, tx: Sender<DebugMsg>) {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let raw: Vec<u8> = pending.drain(..=pos).collect();
                        let text = String::from_utf8_lossy(&raw[..raw.len() - 1])
                            .trim_end_matches('\r')
                            .to_string();
                        let _ = tx.send(DebugMsg::Out(kind, text));
                    }
                }
                Err(_) => break,
            }
        }
        if !pending.is_empty() {
            let text = String::from_utf8_lossy(&pending).to_string();
            let _ = tx.send(DebugMsg::Out(kind, text));
        }
    });
}

fn spawn_pdb_pump<R: Read + Send + 'static>(mut reader: R, tx: Sender<DebugMsg>) {
    thread::spawn(move || {
        let mut byte = [0u8; 1];
        let mut buf: Vec<u8> = Vec::new();
        let mut pending_line: Option<usize> = None;
        loop {
            match reader.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    buf.push(byte[0]);
                    if byte[0] == b'\n' {
                        let text = String::from_utf8_lossy(&buf).trim_end().to_string();
                        buf.clear();
                        if text.is_empty() {
                            continue;
                        }
                        if let Some(line) = parse_location(&text) {
                            pending_line = Some(line);
                        }
                        let _ = tx.send(DebugMsg::Out(OutputKind::Stdout, text));
                    } else if buf.ends_with(b"(Pdb) ") {
                        let raw = String::from_utf8_lossy(&buf).to_string();
                        let cleaned = raw.trim().to_string();
                        if !cleaned.is_empty() && cleaned != "(Pdb)" {
                            let _ = tx.send(DebugMsg::Out(OutputKind::Stdout, cleaned));
                        }
                        buf.clear();
                        let _ = tx.send(DebugMsg::Paused(pending_line.take()));
                    }
                }
                Err(_) => break,
            }
        }
        if !buf.is_empty() {
            let text = String::from_utf8_lossy(&buf).to_string();
            let _ = tx.send(DebugMsg::Out(OutputKind::Stdout, text));
        }
    });
}

/// Parse a pdb location line such as `> C:\a\b.py(12)func()`.
fn parse_location(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('>') {
        return None;
    }
    let open = trimmed.find('(')?;
    let close = open + trimmed[open..].find(')')?;
    trimmed[open + 1..close].trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn runs_a_process_and_captures_output() {
        let mut session = DebugSession::new();
        #[cfg(windows)]
        {
            session
                .start_program(
                    "cmd.exe",
                    &[
                        "/C".to_string(),
                        "echo".to_string(),
                        "hello_terminal_code".to_string(),
                    ],
                    None,
                    "echo",
                )
                .unwrap();
        }
        #[cfg(not(windows))]
        {
            session
                .start_program(
                    "sh",
                    &["-c".to_string(), "echo hello_terminal_code".to_string()],
                    None,
                    "echo",
                )
                .unwrap();
        }
        let mut text = String::new();
        for _ in 0..100 {
            for msg in session.poll() {
                if let DebugMsg::Out(_, line) = msg {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
            if text.contains("hello_terminal_code") {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(text.contains("hello_terminal_code"));
        session.stop();
    }

    #[test]
    fn python_run_accepts_spaces_in_path() {
        let dir = std::env::current_dir().unwrap().join("target");
        let file = dir.join("run space test.py");
        std::fs::write(&file, "print('space_ok')\n").unwrap();
        let mut session = DebugSession::new();
        if session
            .start_program(
                "python",
                &["-u".to_string(), file.to_string_lossy().to_string()],
                Some(&dir),
                "python -u \"run space test.py\"",
            )
            .is_err()
        {
            let _ = std::fs::remove_file(&file);
            return;
        }
        let mut text = String::new();
        for _ in 0..100 {
            for message in session.poll() {
                if let DebugMsg::Out(_, line) = message {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
            if text.contains("space_ok") {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        session.stop();
        let _ = std::fs::remove_file(&file);
        assert!(text.contains("space_ok"), "python run output: {text:?}");
    }

    #[test]
    fn parses_pdb_locations() {
        assert_eq!(parse_location("> C:\\work\\a.py(12)func()"), Some(12));
        assert_eq!(parse_location("> /home/a.py(3)<module>()"), Some(3));
        assert_eq!(parse_location("-> print(x)"), None);
    }

    #[test]
    fn python_debugger_stops_at_breakpoint() {
        let dir = std::env::current_dir().unwrap().join("target");
        let file = dir.join("pdb_hit_test.py");
        std::fs::write(
            &file,
            "def add(a, b):\n    c = a + b\n    return c\n\nprint(add(1, 2))\n",
        )
        .unwrap();

        let mut session = DebugSession::new();
        if session.start_python("python", &file, &[3]).is_err() {
            // Python is not available in this environment; nothing to assert.
            let _ = std::fs::remove_file(&file);
            return;
        }

        let mut started = false;
        let mut paused_at = None;
        for _ in 0..200 {
            for message in session.poll() {
                match message {
                    DebugMsg::Paused(Some(1)) if !started => {
                        started = true;
                        session.send_pdb("c");
                    }
                    DebugMsg::Paused(Some(line)) if started => paused_at = Some(line),
                    _ => {}
                }
            }
            if paused_at.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        session.stop();
        let _ = std::fs::remove_file(&file);
        assert_eq!(paused_at, Some(3), "python debugger did not stop at line 3");
    }
}

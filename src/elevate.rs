//! Elevated embedded shell: the app stays non-elevated (so its UI keeps the
//! nice Windows Terminal styling), while the shell inside the embedded
//! terminal runs as administrator.
//!
//! Architecture (the gsudo pattern):
//!
//! ```text
//! app (non-elevated) ──PTY──> launcher (non-elevated) ──TCP──> relay (elevated) ──own PTY──> powershell (elevated)
//!                              │ ShellExecuteW "runas"        │ inherits admin
//!                              └── pops the UAC prompt        └── FreeConsole (no ugly window)
//! ```
//!
//! * The app hosts a localhost TCP listener and writes the launcher command
//!   into the PTY (`write_line` presses Enter automatically).
//! * The launcher pops UAC via `ShellExecuteW` with the `runas` verb, then
//!   bridges its own stdin/stdout (the PTY console) to the socket.
//! * The relay (elevated) runs its OWN pseudo-console so PowerShell keeps
//!   full fidelity (PSReadLine, colours, progress bars) and pumps both sides.
//!
//! Framing: every message is `[u32 length][opcode][payload]` where opcode
//! 0x00 = auth token, 0x01 = data, 0x02 = resize(cols:u16, rows:u16).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

pub const OP_AUTH: u8 = 0x00;
pub const OP_DATA: u8 = 0x01;
pub const OP_RESIZE: u8 = 0x02;

/// Messages the host thread reports back to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevateEvent {
    /// The elevated shell connected; UAC was accepted.
    Connected,
    /// The user declined the UAC prompt (or it failed); a normal shell is
    /// still available in the pane.
    Failed(String),
}

/// Commands the UI can send to the host thread.
#[derive(Debug)]
pub enum ElevateCmd {
    Resize(u16, u16),
    /// Close the listener / drop the session.
    Shutdown,
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Generate a per-session token from sources an outside process cannot
/// predict from the command line alone (localhost socket + UAC gate is the
/// real boundary; this just prevents casual cross-talk).
pub fn generate_token() -> String {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in std::process::id().to_le_bytes().iter().chain(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_le_bytes())
            .unwrap_or([0; 16])
            .iter(),
    ) {
        state ^= *byte as u64;
        state = state.wrapping_mul(0x1000_0000_01b3);
    }
    // Stretch to exactly 16 hex chars (mask to 32 bits per chunk so the
    // zero-padded width is guaranteed).
    let mut out = String::with_capacity(16);
    for i in 0..2 {
        out.push_str(&format!("{:08x}", (state.rotate_left(i * 17) as u32) as u64));
    }
    out
}

fn write_msg<W: Write>(stream: &mut W, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let len = (1 + payload.len()) as u32;
    stream.write_all(&len.to_le_bytes())?;
    stream.write_all(&[opcode])?;
    stream.write_all(payload)
}

fn read_msg(
    reader: &mut dyn Read,
    buf: &mut Vec<u8>,
) -> Option<Result<(u8, Vec<u8>), String>> {
    let mut len_bytes = [0u8; 4];
    reader.read_exact(&mut len_bytes).ok()?;
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len == 0 || len > 4 * 1024 * 1024 {
        return Some(Err(format!("bad frame length {len}")));
    }
    buf.clear();
    let mut chunk = vec![0u8; len];
    if reader.read_exact(&mut chunk).is_err() {
        return Some(Err("connection closed mid-frame".to_string()));
    }
    buf.extend_from_slice(&chunk);
    let opcode = buf[0];
    let payload = buf[1..].to_vec();
    Some(Ok((opcode, payload)))
}

fn resize_payload(cols: u16, rows: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(4);
    out.extend_from_slice(&cols.to_le_bytes());
    out.extend_from_slice(&rows.to_le_bytes());
    out
}

/// The command typed into the PTY that starts the launcher. PowerShell
/// syntax (`& 'exe' args`); the default shell is PowerShell per config.
pub fn launcher_command(exe: &Path, port: u16, token: &str) -> String {
    format!(
        "& '{}' --pty-relay {port} {token}",
        exe.to_string_lossy().replace('\'', "''")
    )
}

// ---------------------------------------------------------------------------
// App side: host the listener and report events
// ---------------------------------------------------------------------------

/// Spawn the host thread. It accepts ONE elevated relay connection, verifies
/// the token, then pumps resize commands until shutdown. Data never flows
/// through the app: launcher↔relay own the whole byte path inside the PTY.
pub fn start_host(
    token: String,
    cmd_rx: std::sync::mpsc::Receiver<ElevateCmd>,
    event_tx: Sender<ElevateEvent>,
) -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    std::thread::spawn(move || {
        // Accept with a generous timeout: the UAC prompt can sit for a while.
        listener.set_nonblocking(true).ok();
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() > deadline {
                        let _ = event_tx.send(ElevateEvent::Failed(
                            "等了两分钟没有等到提权终端连接".to_string(),
                        ));
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                    // Pick up shutdown requests while waiting.
                    if let Ok(ElevateCmd::Shutdown) = cmd_rx.try_recv() {
                        return;
                    }
                }
                Err(_) => return,
            }
        };
        // Handshake: relay must present the token first.
        let mut buf = Vec::new();
        match read_msg(&mut stream, &mut buf) {
            Some(Ok((OP_AUTH, got))) if got == token.as_bytes() => {
                let _ = event_tx.send(ElevateEvent::Connected);
            }
            Some(Ok(_)) => {
                let _ = event_tx.send(ElevateEvent::Failed("握手令牌不匹配".to_string()));
                return;
            }
            other => {
                let msg = match other {
                    Some(Err(e)) => e,
                    _ => "连接中断".to_string(),
                };
                let _ = event_tx.send(ElevateEvent::Failed(msg));
                return;
            }
        }
        // Relay resize commands until the socket closes.
        stream.set_nonblocking(true).ok();
        loop {
            match cmd_rx.try_recv() {
                Ok(ElevateCmd::Resize(cols, rows)) => {
                    stream.set_nonblocking(false).ok();
                    let _ = write_msg(&mut stream, OP_RESIZE, &resize_payload(cols, rows));
                    stream.set_nonblocking(true).ok();
                }
                Ok(ElevateCmd::Shutdown) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    });
    Some(port)
}

// ---------------------------------------------------------------------------
// Launcher side (runs non-elevated INSIDE the PTY)
// ---------------------------------------------------------------------------

/// Entry point for `--pty-relay <port> <token>`:
/// 1. pops UAC on the relay exe,
/// 2. bridges PTY console stdin/stdout to the app-hosted socket.
pub fn run_launcher(port: u16, token: &str) -> i32 {
    // Raw console mode: ConPTY line-input/echo would double-echo and buffer
    // input; disable both so keystrokes flow through byte-by-byte.
    set_console_raw_mode();

    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            eprintln!("cannot locate own exe: {e}");
            return 1;
        }
    };
    match shell_execute_runas(&exe, &format!("--pty-relay-elevated {port} {token}")) {
        Ok(()) => {}
        Err(ElevationOutcome::Declined) => {
            println!("[terminal-code] UAC 已取消 —— 继续使用普通权限终端。");
            return 0;
        }
        Err(ElevationOutcome::Error(msg)) => {
            println!("[terminal-code] UAC 请求失败：{msg}");
            return 1;
        }
    }

    // Connect to the app-hosted socket (the elevated relay will too).
    let stream = match TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            println!("[terminal-code] 连接宿主失败：{e}");
            return 1;
        }
    };
    let stream = stream;
    // Say hello with the token so the host can accept us... but wait: the
    // HOST expects the token from the elevated relay (one connection only).
    // The launcher is just a pipe and never talks to the app directly.

    // Bridge: stdout ← socket, socket ← stdin. Two threads + main loop.
    let mut read_half = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => {
            println!("[terminal-code] socket clone failed: {e}");
            return 1;
        }
    };
    let mut write_half = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => {
            println!("[terminal-code] socket clone failed: {e}");
            return 1;
        }
    };

    // stdout ← socket reader thread.
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let stdout = std::io::stdout();
        let mut stdout = stdout.lock();
        loop {
            match read_msg(&mut read_half, &mut buf) {
                Some(Ok((OP_DATA, data))) => {
                    if stdout.write_all(&data).is_err() || stdout.flush().is_err() {
                        return;
                    }
                }
                Some(Ok((OP_RESIZE, _))) => continue, // irrelevant to launcher
                Some(Ok(_)) => continue,
                Some(Err(_)) | None => return,
            }
        }
    });

    // socket ← stdin (main thread).
    let stdin = std::io::stdin();
    let mut stdin = stdin.lock();
    let mut chunk = [0u8; 4096];
    loop {
        match stdin.read(&mut chunk) {
            Ok(0) => break, // console EOF
            Ok(n) => {
                if write_msg(&mut write_half, OP_DATA, &chunk[..n]).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let _ = out_thread.join();
    0
}

// ---------------------------------------------------------------------------
// Relay side (runs ELEVATED, own pseudo-console)
// ---------------------------------------------------------------------------

/// Entry point for `--pty-relay-elevated <port> <token> <cwd>`:
/// detach the flash console, connect back, run an elevated PowerShell inside
/// its own PTY and bridge everything.
pub fn run_relay(_port: u16, token: &str, cwd: &Path) -> i32 {
    #[cfg(windows)]
    unsafe {
        // Drop the console window ShellExecuteW created for us.
        winapi::um::wincon::FreeConsole();
    }

    let mut stream = match TcpStream::connect_timeout(
        &"127.0.0.1".parse().expect("static ip"),
        Duration::from_secs(30),
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[terminal-code relay] connect failed: {e}");
            return 1;
        }
    };
    if write_msg(&mut stream, OP_AUTH, token.as_bytes()).is_err() {
        return 1;
    }

    // Own pseudo-console for the elevated PowerShell (full fidelity).
    let pty_system = portable_pty::native_pty_system();
    let pair = match pty_system.openpty(portable_pty::PtySize {
        rows: 30,
        cols: 110,
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("[terminal-code relay] openpty failed: {e}");
            return 1;
        }
    };
    let mut command = portable_pty::CommandBuilder::new("powershell.exe");
    command.args(["-NoLogo", "-NoProfile"]);
    if cwd.exists() {
        command.cwd(cwd);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let mut child = match pair.slave.spawn_command(command) {
        Ok(child) => child,
        Err(e) => {
            eprintln!("[terminal-code relay] spawn powershell failed: {e}");
            return 1;
        }
    };
    drop(pair.slave); // keep only the master side

    let mut master = match pair.master.try_clone_reader() {
        Ok(reader) => reader,
        Err(e) => {
            eprintln!("[terminal-code relay] pty reader failed: {e}");
            return 1;
        }
    };
    let mut writer = match pair.master.take_writer() {
        Ok(writer) => writer,
        Err(e) => {
            eprintln!("[terminal-code relay] pty writer failed: {e}");
            return 1;
        }
    };
    let mut peer = stream.try_clone().expect("socket clone");

    // pty output → socket (data frames).
    let out_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match master.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    if write_msg(&mut stream, OP_DATA, &buf[..n]).is_err() {
                        return;
                    }
                }
            }
        }
    });

    // socket → pty input, plus resize controls.
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let mut header = [0u8; 4];
        if peer.read_exact(&mut header).is_err() {
            break;
        }
        let len = u32::from_le_bytes(header) as usize;
        if len == 0 || len > 4 * 1024 * 1024 {
            break;
        }
        let mut frame = vec![0u8; len];
        if peer.read_exact(&mut frame).is_err() {
            break;
        }
        match frame[0] {
            OP_DATA => {
                if writer.write_all(&frame[1..]).is_err() || writer.flush().is_err() {
                    break;
                }
            }
            OP_RESIZE if frame.len() >= 5 => {
                let cols = u16::from_le_bytes([frame[1], frame[2]]);
                let rows = u16::from_le_bytes([frame[3], frame[4]]);
                let _ = pair.master.resize(portable_pty::PtySize {
                    rows: rows as u16,
                    cols: cols as u16,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
            _ => {}
        }
    }
    pending.clear();
    let _ = child.kill();
    let _ = out_thread.join();
    0
}

// ---------------------------------------------------------------------------
// Win32 helpers
// ---------------------------------------------------------------------------

enum ElevationOutcome {
    Declined,
    Error(String),
}

/// `ShellExecuteW` with the `runas` verb: pops the UAC prompt for `exe`.
#[cfg(windows)]
fn shell_execute_runas(exe: &Path, params: &str) -> Result<(), ElevationOutcome> {
    use std::os::windows::ffi::OsStrExt;

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }

    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params_w = wide(params);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let dir = wide(&cwd.to_string_lossy());

    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params_w.as_ptr(),
            dir.as_ptr(),
            1, // SW_SHOWNORMAL
        )
    };
    if code > 32 {
        Ok(())
    } else if code == 1223 {
        Err(ElevationOutcome::Declined) // ERROR_CANCELLED
    } else {
        Err(ElevationOutcome::Error(format!(
            "ShellExecuteW code {code}"
        )))
    }
}

#[cfg(not(windows))]
fn shell_execute_runas(_exe: &Path, _params: &str) -> Result<(), ElevationOutcome> {
    Err(ElevationOutcome::Error("UAC is Windows-only".into()))
}

/// Put the launcher's console (our PTY) into raw byte mode: no line editing,
/// no local echo — otherwise ConPTY would double-echo and line-buffer input.
#[cfg(windows)]
fn set_console_raw_mode() {
    use winapi::um::consoleapi::{GetConsoleMode, SetConsoleMode};
    use winapi::um::processenv::GetStdHandle;
    use winapi::um::winbase::{STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    use winapi::um::wincon::{
        ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_VIRTUAL_TERMINAL_INPUT,
    };

    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(input, &mut mode) != 0 {
            let raw = mode
                & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT)
                | ENABLE_VIRTUAL_TERMINAL_INPUT;
            SetConsoleMode(input, raw);
        }
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(output, &mut mode) != 0 {
            SetConsoleMode(output, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(not(windows))]
fn set_console_raw_mode() {}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_codec_round_trip() {
        let mut wire = Vec::new();
        write_msg(&mut wire, OP_DATA, b"hello").unwrap();
        write_msg(&mut wire, OP_RESIZE, &resize_payload(110, 30)).unwrap();
        let mut reader = std::io::Cursor::new(wire);
        let mut acc = Vec::new();
        let first = read_msg(&mut reader, &mut acc).unwrap().unwrap();
        assert_eq!(first.0, OP_DATA);
        assert_eq!(first.1, b"hello".to_vec());
        let second = read_msg(&mut reader, &mut acc).unwrap().unwrap();
        assert_eq!(second.0, OP_RESIZE);
        assert_eq!(second.1.len(), 4);
        let cols = u16::from_le_bytes([second.1[0], second.1[1]]);
        let rows = u16::from_le_bytes([second.1[2], second.1[3]]);
        assert_eq!((cols, rows), (110, 30));
    }

    #[test]
    fn launcher_command_quotes_spaces() {
        let cmd = launcher_command(Path::new("E:\\My Tools\\tc.exe"), 1234, "tok");
        assert!(cmd.starts_with("& 'E:\\My Tools\\tc.exe'"));
        assert!(cmd.contains("--pty-relay 1234 tok"));
    }

    #[test]
    fn token_is_nonempty_and_varies() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
    }
}
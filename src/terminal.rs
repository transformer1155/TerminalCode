//! Embedded terminal: a real PTY (ConPTY on Windows) rendered with `vt100`.
//!
//! A reader thread pumps raw bytes from the PTY into a channel; the UI thread
//! feeds them into the `vt100::Parser` and paints the resulting cell grid.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;

const DEFAULT_ROWS: u16 = 20;
const DEFAULT_COLS: u16 = 80;

#[derive(Debug, Clone)]
pub enum TerminalEvent {
    Resize(u16, u16),
    Exit(Option<i32>),
}

pub struct EmbeddedTerminal {
    pub parser: vt100::Parser,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    rx: Receiver<Vec<u8>>,
    rows: u16,
    cols: u16,
    pub title: String,
    pub running: bool,
}

impl std::fmt::Debug for EmbeddedTerminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedTerminal")
            .field("rows", &self.rows)
            .field("cols", &self.cols)
            .field("title", &self.title)
            .field("running", &self.running)
            .finish()
    }
}

impl EmbeddedTerminal {
    pub fn spawn(shell: &str, args: &[String], cwd: Option<&Path>) -> std::io::Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: DEFAULT_ROWS,
                cols: DEFAULT_COLS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| std::io::Error::other(format!("openpty: {err}")))?;

        let mut command = CommandBuilder::new(shell);
        for arg in args {
            command.arg(arg);
        }
        if let Some(dir) = cwd {
            if dir.exists() {
                command.cwd(dir);
            }
        }
        // Inherit parent process environment (PATH, etc.) so that tools like opencode are found
        for (key, value) in std::env::vars() {
            command.env(key, value);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|err| std::io::Error::other(format!("spawn shell: {err}")))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| std::io::Error::other(format!("pty reader: {err}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| std::io::Error::other(format!("pty writer: {err}")))?;
        let master = pair.master;
        drop(pair.slave);

        let (tx, rx) = channel();
        thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if tx.send(buffer[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            parser: vt100::Parser::new(DEFAULT_ROWS, DEFAULT_COLS, 2000),
            master,
            writer,
            child,
            rx,
            rows: DEFAULT_ROWS,
            cols: DEFAULT_COLS,
            title: shell.to_string(),
            running: true,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    pub fn write_str(&mut self, text: &str) {
        self.write(text.as_bytes());
    }

    /// Write a command line to the PTY and press Enter for the user, so
    /// F5 / toolbar "Run" executes immediately instead of leaving the
    /// command sitting at the shell prompt.
    pub fn write_line(&mut self, text: &str) {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'\r');
        self.write(&bytes);
    }

            /// Drain pending PTY output into the terminal emulator.
    /// Returns an event if the terminal has resized or exited.
    pub fn poll(&mut self) -> Option<TerminalEvent> {
        while let Ok(bytes) = self.rx.try_recv() {
            self.parser.process(&bytes);
        }
        if self.running {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.running = false;
                let code: i32 = status.exit_code() as i32;
                return Some(TerminalEvent::Exit(Some(code)));
            }
        }
        // Check if terminal was resized
        let (rows, cols) = self.parser.screen().size();
        if rows != self.rows || cols != self.cols {
            self.rows = rows;
            self.cols = cols;
            return Some(TerminalEvent::Resize(rows, cols));
        }
        None
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let rows = rows.max(2);
        let cols = cols.max(10);
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
        self.parser.set_size(rows, cols);
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        self.running = false;
    }
}

impl Drop for EmbeddedTerminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn vt_color(color: vt100::Color, fallback: Color) -> Color {
    match color {
        vt100::Color::Default => fallback,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Paint the terminal screen into `area`. Returns the (row, col) of the
/// terminal cursor relative to the area when the cursor is visible.
///
/// `selection` is an optional ((row, col), (row, col)) pair in terminal-local
/// coordinates; cells inside it get the reverse colour so the user can see
/// what Copy will grab.
pub fn render(
    frame: &mut Frame,
    terminal: &EmbeddedTerminal,
    area: Rect,
    default_fg: Color,
    default_bg: Color,
    selection: Option<((u16, u16), (u16, u16))>,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let screen = terminal.parser.screen();
    let buffer = frame.buffer_mut();
    let sel = selection.map(|(a, b)| {
        let (ar, ac) = a;
        let (br, bc) = b;
        if (ar, ac) <= (br, bc) {
            (ar, ac, br, bc)
        } else {
            (br, bc, ar, ac)
        }
    });
    for row in 0..area.height {
        for col in 0..area.width {
            if let Some(cell) = screen.cell(row, col) {
                let symbol = cell.contents();
                if symbol.is_empty() {
                    continue;
                }
                let mut style = Style::default()
                    .fg(vt_color(cell.fgcolor(), default_fg))
                    .bg(vt_color(cell.bgcolor(), default_bg));
                let mut modifier = Modifier::empty();
                if cell.bold() {
                    modifier |= Modifier::BOLD;
                }
                if cell.italic() {
                    modifier |= Modifier::ITALIC;
                }
                if cell.underline() {
                    modifier |= Modifier::UNDERLINED;
                }
                if cell.inverse() {
                    modifier |= Modifier::REVERSED;
                }
                if let Some((sr, sc, er, ec)) = sel {
                    if row >= sr && row <= er && (row > sr || col >= sc) && (row < er || col <= ec) {
                        // Selection highlight: reverse fg/bg.
                        let fg = style.fg.unwrap_or(default_fg);
                        let bg = style.bg.unwrap_or(default_bg);
                        style = style.fg(bg).bg(fg).add_modifier(Modifier::BOLD);
                    }
                }
                style = style.add_modifier(modifier);
                let x = area.x + col;
                let y = area.y + row;
                let target = &mut buffer[(x, y)];
                target.set_symbol(&symbol);
                target.set_style(style);
            }
        }
    }
    if screen.hide_cursor() {
        None
    } else {
        let (row, col) = screen.cursor_position();
        Some((col, row))
    }
}

/// Extract the text inside a terminal-local selection rectangle
/// ((row, col), (row, col)), trimming trailing spaces per line.
pub fn selection_text(terminal: &EmbeddedTerminal, a: (u16, u16), b: (u16, u16)) -> String {
    let screen = terminal.parser.screen();
    let (rows, cols) = screen.size();
    let (rows, cols) = (rows as usize, cols as usize);
    let ((ar, ac), (br, bc)) = if a <= b { (a, b) } else { (b, a) };
    let ar = (ar as usize).min(rows.saturating_sub(1));
    let br = (br as usize).min(rows.saturating_sub(1));
    let ac = (ac as usize).min(cols.saturating_sub(1));
    let bc = (bc as usize).min(cols.saturating_sub(1));
    let mut out = String::new();
    for row in ar..=br {
        let start = if row == ar { ac } else { 0 };
        let end = if row == br { bc + 1 } else { cols };
        let mut line = String::new();
        for col in start..end.min(cols) {
            if let Some(cell) = screen.cell(row as u16, col as u16) {
                line.push_str(&cell.contents());
            }
        }
        // Trim trailing spaces so box-drawn output copies cleanly.
        let trimmed = line.trim_end();
        out.push_str(trimmed);
        if row != br {
            out.push('\n');
        }
    }
    out
}

/// Is the CURRENT process running with administrator rights?
/// Works by asking Windows for the Administators group membership of our
/// token — no external processes, no side effects.
/// Is the CURRENT process running with administrator rights? Uses the
/// Windows token API (no child processes, no side effects).
#[cfg(windows)]
pub fn current_process_is_elevated() -> bool {
    
    use winapi::um::securitybaseapi::{AllocateAndInitializeSid, CheckTokenMembership, FreeSid};
    use winapi::um::winnt::{
        SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, SECURITY_NT_AUTHORITY,
        SID_IDENTIFIER_AUTHORITY,
    };

    unsafe {
        let mut admin_sid: *mut winapi::ctypes::c_void = std::ptr::null_mut();
        let authority = SID_IDENTIFIER_AUTHORITY { Value: SECURITY_NT_AUTHORITY };
        let ok = AllocateAndInitializeSid(
            &authority as *const SID_IDENTIFIER_AUTHORITY as *mut _,
            2,
            SECURITY_BUILTIN_DOMAIN_RID as u32,
            DOMAIN_ALIAS_RID_ADMINS as u32,
            0, 0, 0, 0, 0, 0,
            &mut admin_sid,
        );
        if ok == 0 {
            return false;
        }
        let mut is_member = 0i32;
        let member = CheckTokenMembership(std::ptr::null_mut(), admin_sid, &mut is_member);
        FreeSid(admin_sid);
        member != 0 && is_member != 0
    }
}

/// Non-Windows: never elevated.
#[cfg(not(windows))]
pub fn current_process_is_elevated() -> bool {
    false
}

/// Encode a crossterm key event into the byte sequence a PTY expects.
pub fn key_to_bytes(key: &KeyEvent) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let mut bytes = match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                let lower = c.to_ascii_lowercase();
                let value = match lower {
                    'a'..='z' => (lower as u8) - b'a' + 1,
                    ' ' | '@' => 0,
                    '[' => 27,
                    '\\' => 28,
                    ']' => 29,
                    '^' => 30,
                    '_' => 31,
                    _ => return None,
                };
                vec![value]
            } else {
                let mut text = String::new();
                text.push(c);
                text.into_bytes()
            }
        }
        KeyCode::Enter => vec![b'\r'],
        KeyCode::Tab => {
            if shift {
                b"\x1b[Z".to_vec()
            } else {
                vec![b'\t']
            }
        }
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::F(n) => match n {
            1 => b"\x1bOP".to_vec(),
            2 => b"\x1bOQ".to_vec(),
            3 => b"\x1bOR".to_vec(),
            4 => b"\x1bOS".to_vec(),
            5 => b"\x1b[15~".to_vec(),
            6 => b"\x1b[17~".to_vec(),
            7 => b"\x1b[18~".to_vec(),
            8 => b"\x1b[19~".to_vec(),
            9 => b"\x1b[20~".to_vec(),
            10 => b"\x1b[21~".to_vec(),
            11 => b"\x1b[23~".to_vec(),
            12 => b"\x1b[24~".to_vec(),
            _ => return None,
        },
        _ => return None,
    };
    if alt {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pty_runs_a_command_and_parses_output() {
        let (program, args) = if cfg!(windows) {
            (
                "cmd.exe",
                vec!["/C".to_string(), "echo pty_hello".to_string()],
            )
        } else {
            ("sh", vec!["-c".to_string(), "echo pty_hello".to_string()])
        };
        let mut terminal = EmbeddedTerminal::spawn(program, &args, None).unwrap();
        let mut contents = String::new();
        for _ in 0..100 {
            terminal.poll();
            contents = terminal.parser.screen().contents();
            if contents.contains("pty_hello") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        terminal.kill();
        assert!(
            contents.contains("pty_hello"),
            "terminal contents: {contents:?}"
        );
    }

    #[test]
    fn key_encoding_covers_control_and_arrows() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(key_to_bytes(&ctrl_c), Some(vec![3]));
        let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(key_to_bytes(&up), Some(b"\x1b[A".to_vec()));
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(key_to_bytes(&enter), Some(vec![b'\r']));
    }
}

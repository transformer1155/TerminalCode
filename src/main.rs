//! Terminal IDE — entry point and event loop.
//!
//! The loop is synchronous: drain crossterm events (keys, mouse, paste),
//! dispatch into `App`, redraw. `tokio` remains a dependency for future async
//! work; the MVP event loop does not need it.

// 骨架阶段：部分模块 API 为后续阶段预留（任务看板扩展、修复循环深化、
// 模板生态），dead_code 在此统一放行；测试覆盖不受影响。
#![allow(dead_code)]

mod agent;
mod app;
mod commands;
mod browser;
mod completion;
mod config;
mod contracts;
mod debug;
mod elevate;
mod editor;
mod file_tree;
mod image_view;
mod lsp;
mod orchestrator;
mod markdown;
mod sandbox;
mod snippets;
mod syntax;
mod mcp;
mod template_engine;
mod terminal;
mod theme;
mod types;
mod ui;
mod wincmd;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use app::App;
use config::Config;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();

    // `--nested` marks a process launched by the Windows Terminal relay below:
    // it runs in place and is not treated as a file argument.
    let mut nested = false;
    args.retain(|arg| {
        if arg == "--nested" {
            nested = true;
            false
        } else {
            true
        }
    });

    // Double-click launcher: when started bare from Explorer the app would
    // otherwise open in the legacy conhost window. Relay into Windows
    // Terminal instead so the exe opens in a real terminal. Any argument
    // (file open, --open-terminal, --nested) skips the relay.
    #[cfg(windows)]
    if !nested && args.is_empty() && !already_in_terminal() {
        if relay_into_windows_terminal() {
            return;
        }
        // wt.exe unavailable: fall through and run in the host console.
    }

    // Utility entry point: `terminal-code --open-terminal [dir]` opens the
    // system terminal at `dir` (or the current directory) and exits. The same
    // code path is used by the in-app Terminal button / Ctrl+`.
    // Hidden modes for the elevated-shell plumbing (see elevate.rs).
    if args.first().map(String::as_str) == Some("--pty-relay") {
        let port: u16 = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
        let token = args.get(2).cloned().unwrap_or_default();
        let code = elevate::run_launcher(port, &token);
        std::process::exit(code);
    }
    if args.first().map(String::as_str) == Some("--pty-relay-elevated") {
        let port: u16 = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
        let token = args.get(2).cloned().unwrap_or_default();
        let cwd = args
            .get(3)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let code = elevate::run_relay(port, &token, &cwd);
        std::process::exit(code);
    }

    if args.first().map(|arg| arg.as_str()) == Some("--open-terminal") {
        let dir = args
            .get(1)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        match app::spawn_terminal_at(&dir) {
            Ok(()) => {
                println!("opened system terminal at {}", dir.display());
                return;
            }
            Err(err) => {
                eprintln!("terminal-code: could not open system terminal: {err}");
                std::process::exit(1);
            }
        }
    }

    let target = args.first().map(PathBuf::from);
    if let Err(err) = run(target) {
        eprintln!("terminal-code: fatal error: {err}");
        std::process::exit(1);
    }
}

/// True when the process already runs inside a real terminal, so a bare
/// launch should stay in place instead of opening a new window.
#[cfg(windows)]
fn already_in_terminal() -> bool {
    // Windows Terminal sets WT_SESSION; VS Code and other hosts set
    // TERM_PROGRAM. Both mean the user launched us from a shell.
    std::env::var_os("WT_SESSION").is_some()
        || std::env::var_os("TERM_PROGRAM").is_some()
        || std::env::var_os("TERMINAL_CODE_NESTED").is_some()
}

/// Spawn the editor inside Windows Terminal in the current directory.
/// Returns true when the relay was handed off successfully.
#[cfg(windows)]
fn relay_into_windows_terminal() -> bool {
    use std::process::Command;

    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(_) => return false,
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut command = Command::new("wt.exe");
    // `--` ends option parsing: everything after it is the command line, so
    // a quoted exe path containing spaces ("C:\Program Files\...") survives
    // WT's re-parsing instead of being split at the first space.
    command.arg("-d").arg(&cwd).arg("--").arg(&exe).arg("--nested");
    // Mark the child's environment as well, in case WT drops the argument.
    command.env("TERMINAL_CODE_NESTED", "1");
    command.spawn().is_ok()
}

fn run(target: Option<PathBuf>) -> io::Result<()> {
    // terminal-code is a themed, graphical-style TUI: its colours come from the
    // active theme, so the host's `NO_COLOR` convention would strip the whole
    // interface. Drop it before initialising the terminal.
    std::env::remove_var("NO_COLOR");

    let mut app = App::new(Config::load_default());
    if let Some(path) = target {
        // A directory argument opens a workspace: its `.settings` layout is
        // restored and the embedded terminal starts in that folder. A file
        // argument opens in a tab as before.
        app.open_path(&path);
    }
    // Start with the embedded terminal visible (spawned lazily here, after the
    // optional file argument has set the working directory).
    app.ensure_terminal();
    app.dock_visible = true;
    app.dock_tab = crate::types::DockTab::Terminal;
    // The embedded terminal is the primary surface at startup: give it
    // keyboard focus so the user can start typing immediately.
    app.focus = crate::types::Focus::Terminal;

    // Elevated embedded shell: the app stays non-elevated (pretty Windows
// Terminal styling), while the shell inside the pane runs as administrator.
    // The app hosts a localhost socket, writes the launcher command into the
    // PTY, and the launcher pops UAC via ShellExecuteW "runas".
    #[cfg(windows)]
    if crate::terminal::current_process_is_elevated() {
        app.set_info("终端：管理员权限 ✓");
    } else if app.config.elevate_terminal {
        app.kick_off_terminal_elevation();
    }

    install_panic_hook();
    enable_raw_mode()?;

    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = event_loop(&mut terminal, &mut app);

    app.shutdown();
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture,
        DisableBracketedPaste
    )?;
    terminal.show_cursor()?;

    result
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> io::Result<()> {
    let mut needs_draw = true;
    let mut last_slow_poll = std::time::Instant::now();

    loop {
        // ── Fast polls (every iteration) ─────────────────────────────
        app.poll_terminal();
        app.poll_debug();
        app.poll_agent_terminal();

        // ── Slow polls (every ~200ms) ────────────────────────────────
        let now = std::time::Instant::now();
        if now.duration_since(last_slow_poll) >= Duration::from_millis(200) {
            app.poll_lsp();
            app.poll_elevate();
            app.poll_factory();
            app.poll_agent();
            app.poll_ghost();
        app.poll_project_words();
            app.poll_llm_completion_merge();
        app.poll_picker();
            last_slow_poll = now;
            needs_draw = true;
        }

        // ── Draw only when something changed ─────────────────────────
        if needs_draw {
            terminal.draw(|frame| ui::render(frame, app))?;
            needs_draw = false;
        }

        // ── Wait for events (up to 50ms, then re-poll) ───────────────
        let mut has_events = false;
        loop {
            let timeout = if has_events {
                Duration::from_millis(0) // drain remaining events immediately
            } else {
                Duration::from_millis(50) // wait up to 50ms for the next event
            };
            if !event::poll(timeout)? {
                break;
            }
            has_events = true;
            match event::read()? {
                Event::Key(key) => {
                    if key.kind == KeyEventKind::Press {
                        commands::dispatch(app, key);
                        needs_draw = true;
                    }
                }
                Event::Mouse(mouse) => {
                    app.handle_mouse(mouse);
                    needs_draw = true;
                }
                Event::Paste(_) => {
                    app.handle_paste();
                    needs_draw = true;
                }
                Event::Resize(_, _) => {
                    needs_draw = true;
                }
                _ => {}
            }
            if app.should_quit {
                break;
            }
        }

        if app.should_quit {
            break;
        }
    }
    Ok(())
}
/// Restore the terminal if we ever panic mid-frame, so the user's shell is not
/// left in raw mode / mouse-capture mode with an alternate screen active.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            LeaveAlternateScreen,
            DisableMouseCapture,
            DisableBracketedPaste
        );
        previous(info);
    }));
}

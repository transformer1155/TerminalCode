//! Commands, menus and key dispatch.
//!
//! All user actions converge on the same `Command` enum, whether they come
//! from a keybinding, the toolbar, the menu bar, a context menu or the
//! command palette.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use std::time::{Duration, Instant};

use crate::app::{App, DialogKind};
use crate::types::{Focus, Menu};
use crate::editor::Mode;
use crate::ui::settings_fields;

/// ConPTY delivers pasted text as a burst of synthetic key events. Keys
/// arriving faster than this window are treated as a paste: insert silently,
/// never rebuild the completion popup per character.
const PASTE_BURST_WINDOW: Duration = Duration::from_millis(8);

/// Insert a printable char, suppressing the completion popup while a paste
/// burst is in progress. Returns true when the key was a burst member.
fn is_paste_burst(app: &mut App) -> bool {
    let now = Instant::now();
    let burst = app
        .last_char_at
        .map(|t| now.duration_since(t) < PASTE_BURST_WINDOW)
        .unwrap_or(false);
    app.last_char_at = Some(now);
    burst
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Save,
    SaveAs,
    NewFile,
    OpenFile,
    OpenFolder,
    NewFolder,
    Rename,
    Delete,
    OpenInNewWindow,
    Quit,
    RunFile,
    DebugFile,
    StopDebug,
    ContinueDebug,
    StepOver,
    StepIn,
    StepOut,
    ClearDebug,
    ToggleBreakpoint,
    ToggleFileTree,
    ToggleDebugPanel,
    ToggleTerminalPanel,
    ToggleAgent,
    ToggleTheme,
    GotoDefinition,
    Settings,
    CycleViewMode,
    ResetViewMode,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    OpenSystemTerminal,
    OpenTerminalHere,
    AgentSend,
    AgentInsert,
    AgentClear,
    ShowPalette,
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
    GotoLine,
    RefreshTree,
    TreeActivate,
    FocusEditor,
    FocusTree,
    ToggleMode,
    ShowHelp,
    TogglePreview,
    AgentAttachImage,
    AgentAttachFile,
    AgentFetchModels,
    AgentNextProfile,
    AgentPrevProfile,
    AgentNewProfile,
    AgentDeleteProfile,
    CloseTab,
    NewTab,
    AgentNewSession,
    AgentNextSession,
    AgentPrevSession,
    SaveWorkspace,
    LoadWorkspace,
    RenameTreeEntry,
    OpenSelectedFolder,
    OpenWorkspace,
}

pub struct PaletteEntry {
    pub label: &'static str,
    pub shortcut: &'static str,
    pub command: Command,
}

pub const PALETTE: &[PaletteEntry] = &[
    PaletteEntry {
        label: "Save File",
        shortcut: "Ctrl+S",
        command: Command::Save,
    },
    PaletteEntry {
        label: "Save As...",
        shortcut: "Ctrl+Shift+S",
        command: Command::SaveAs,
    },
    PaletteEntry {
        label: "New File",
        shortcut: "Ctrl+N",
        command: Command::NewFile,
    },
    PaletteEntry {
        label: "Open File...",
        shortcut: "Ctrl+O",
        command: Command::OpenFile,
    },
    PaletteEntry {
        label: "Open Folder in New Window...",
        shortcut: "Ctrl+Shift+O",
        command: Command::OpenFolder,
    },
    PaletteEntry {
        label: "Go to Line...",
        shortcut: "Ctrl+G",
        command: Command::GotoLine,
    },
    PaletteEntry {
        label: "Run File",
        shortcut: "F5",
        command: Command::RunFile,
    },
    PaletteEntry {
        label: "Debug File (Python)",
        shortcut: "F6",
        command: Command::DebugFile,
    },
    PaletteEntry {
        label: "Stop Debugger",
        shortcut: "Shift+F5",
        command: Command::StopDebug,
    },
    PaletteEntry {
        label: "Continue",
        shortcut: "F8",
        command: Command::ContinueDebug,
    },
    PaletteEntry {
        label: "Step Over",
        shortcut: "F10",
        command: Command::StepOver,
    },
    PaletteEntry {
        label: "Step Into",
        shortcut: "F11",
        command: Command::StepIn,
    },
    PaletteEntry {
        label: "Step Out",
        shortcut: "Shift+F11",
        command: Command::StepOut,
    },
    PaletteEntry {
        label: "Clear Debug Console",
        shortcut: "",
        command: Command::ClearDebug,
    },
    PaletteEntry {
        label: "Toggle Breakpoint",
        shortcut: "F9",
        command: Command::ToggleBreakpoint,
    },
    PaletteEntry {
        label: "Toggle Explorer",
        shortcut: "Ctrl+B",
        command: Command::ToggleFileTree,
    },
    PaletteEntry {
        label: "Toggle Debug Console",
        shortcut: "Ctrl+J",
        command: Command::ToggleDebugPanel,
    },
    PaletteEntry {
        label: "Toggle Embedded Terminal",
        shortcut: "Ctrl+`",
        command: Command::ToggleTerminalPanel,
    },
    PaletteEntry {
        label: "Toggle Agent Sidebar",
        shortcut: "Ctrl+Shift+A",
        command: Command::ToggleAgent,
    },
    PaletteEntry {
        label: "View: Cycle Text / Markdown / Image",
        shortcut: "Ctrl+Shift+V",
        command: Command::CycleViewMode,
    },
    PaletteEntry {
        label: "View: Toggle Edit / Preview",
        shortcut: "Ctrl+Shift+P",
        command: Command::TogglePreview,
    },
    PaletteEntry {
        label: "New Tab",
        shortcut: "Ctrl+T",
        command: Command::NewTab,
    },
    PaletteEntry {
        label: "Close Tab",
        shortcut: "Ctrl+W",
        command: Command::CloseTab,
    },
    PaletteEntry {
        label: "Agent: New Conversation",
        shortcut: "Ctrl+Shift+N",
        command: Command::AgentNewSession,
    },
    PaletteEntry {
        label: "Agent: Next Conversation",
        shortcut: "Ctrl+]",
        command: Command::AgentNextSession,
    },
    PaletteEntry {
        label: "Agent: Previous Conversation",
        shortcut: "Ctrl+[",
        command: Command::AgentPrevSession,
    },
    PaletteEntry {
        label: "Save Window Layout (.settings)",
        shortcut: "Ctrl+Shift+S",
        command: Command::SaveWorkspace,
    },
    PaletteEntry {
        label: "Load Window Layout (.settings)",
        shortcut: "",
        command: Command::LoadWorkspace,
    },
    PaletteEntry {
        label: "Rename File/Folder in Explorer",
        shortcut: "F2",
        command: Command::RenameTreeEntry,
    },
    PaletteEntry {
        label: "Open Folder in New Tab",
        shortcut: "Ctrl+Shift+O",
        command: Command::OpenSelectedFolder,
    },
    PaletteEntry {
        label: "Open Workspace in New Window...",
        shortcut: "Ctrl+Alt+O",
        command: Command::OpenWorkspace,
    },
    PaletteEntry {
        label: "View: Reset to Auto",
        shortcut: "Ctrl+Alt+V",
        command: Command::ResetViewMode,
    },
    PaletteEntry {
        label: "Image: Zoom In",
        shortcut: "+",
        command: Command::ZoomIn,
    },
    PaletteEntry {
        label: "Image: Zoom Out",
        shortcut: "-",
        command: Command::ZoomOut,
    },
    PaletteEntry {
        label: "Image: Reset Zoom",
        shortcut: "0",
        command: Command::ResetZoom,
    },
    PaletteEntry {
        label: "Agent: Send Message",
        shortcut: "Enter",
        command: Command::AgentSend,
    },
    PaletteEntry {
        label: "Agent: Insert Last Reply",
        shortcut: "Ctrl+I",
        command: Command::AgentInsert,
    },
    PaletteEntry {
        label: "Agent: Clear Conversation",
        shortcut: "",
        command: Command::AgentClear,
    },
    PaletteEntry {
        label: "Agent: Attach Image",
        shortcut: "",
        command: Command::AgentAttachImage,
    },
    PaletteEntry {
        label: "Agent: Attach File",
        shortcut: "",
        command: Command::AgentAttachFile,
    },
    PaletteEntry {
        label: "Agent: Fetch Models",
        shortcut: "",
        command: Command::AgentFetchModels,
    },
    PaletteEntry {
        label: "Agent: Next Profile",
        shortcut: "",
        command: Command::AgentNextProfile,
    },
    PaletteEntry {
        label: "Agent: Previous Profile",
        shortcut: "",
        command: Command::AgentPrevProfile,
    },
    PaletteEntry {
        label: "Agent: New Profile",
        shortcut: "",
        command: Command::AgentNewProfile,
    },
    PaletteEntry {
        label: "Agent: Delete Profile",
        shortcut: "",
        command: Command::AgentDeleteProfile,
    },
    PaletteEntry {
        label: "Toggle Theme",
        shortcut: "Ctrl+T",
        command: Command::ToggleTheme,
    },
    PaletteEntry {
        label: "Settings...",
        shortcut: "Ctrl+,",
        command: Command::Settings,
    },
    PaletteEntry {
        label: "Open System Terminal",
        shortcut: "Ctrl+`",
        command: Command::OpenSystemTerminal,
    },
    PaletteEntry {
        label: "Open Terminal Here",
        shortcut: "",
        command: Command::OpenTerminalHere,
    },
    PaletteEntry {
        label: "Switch Insert / Normal",
        shortcut: "Ctrl+M",
        command: Command::ToggleMode,
    },
    PaletteEntry {
        label: "Undo",
        shortcut: "Ctrl+Z",
        command: Command::Undo,
    },
    PaletteEntry {
        label: "Redo",
        shortcut: "Ctrl+Y",
        command: Command::Redo,
    },
    PaletteEntry {
        label: "Select All",
        shortcut: "Ctrl+A",
        command: Command::SelectAll,
    },
    PaletteEntry {
        label: "Command Palette",
        shortcut: "Ctrl+P",
        command: Command::ShowPalette,
    },
    PaletteEntry {
        label: "Quit",
        shortcut: "Ctrl+Q",
        command: Command::Quit,
    },
];

pub fn palette_items(query: &str) -> Vec<(&'static str, Command)> {
    let lower = query.to_lowercase();
    PALETTE
        .iter()
        .filter(|entry| {
            lower.is_empty()
                || entry.label.to_lowercase().contains(&lower)
                || entry.shortcut.to_lowercase().contains(&lower)
        })
        .map(|entry| (entry.label, entry.command))
        .collect()
}

fn item(label: &str, shortcut: &str, command: Command, enabled: bool) -> crate::types::MenuItemInfo {
    crate::types::MenuItemInfo {
        label: label.to_string(),
        shortcut: shortcut.to_string(),
        command,
        enabled,
    }
}

pub fn menu_items(menu: Menu) -> Vec<crate::types::MenuItemInfo> {
    match menu {
        Menu::File => vec![
            item("New File", "Ctrl+N", Command::NewFile, true),
            item("Open File...", "Ctrl+O", Command::OpenFile, true),
            item("Open Folder...", "Ctrl+Shift+O", Command::OpenFolder, true),
            item("Open Workspace...", "Ctrl+Alt+O", Command::OpenWorkspace, true),
            item("Save", "Ctrl+S", Command::Save, true),
            item("Save As...", "Ctrl+Shift+S", Command::SaveAs, true),
            item("Quit", "Ctrl+Q", Command::Quit, true),
        ],
        Menu::Edit => vec![
            item("Undo", "Ctrl+Z", Command::Undo, true),
            item("Redo", "Ctrl+Y", Command::Redo, true),
            item("Cut", "Ctrl+X", Command::Cut, true),
            item("Copy", "Ctrl+C", Command::Copy, true),
            item("Paste", "Ctrl+V", Command::Paste, true),
            item("Select All", "Ctrl+A", Command::SelectAll, true),
            item("Go to Line...", "Ctrl+G", Command::GotoLine, true),
        ],
        Menu::View => vec![
            item("Toggle Explorer", "Ctrl+B", Command::ToggleFileTree, true),
            item(
                "Toggle Debug Console",
                "Ctrl+J",
                Command::ToggleDebugPanel,
                true,
            ),
            item(
                "Toggle Embedded Terminal",
                "Ctrl+`",
                Command::ToggleTerminalPanel,
                true,
            ),
            item("Toggle Agent", "Ctrl+Shift+A", Command::ToggleAgent, true),
            item(
                "Cycle View Mode",
                "Ctrl+Shift+V",
                Command::CycleViewMode,
                true,
            ),
            item("Reset View Mode", "Ctrl+Alt+V", Command::ResetViewMode, true),
            item("Zoom In", "+", Command::ZoomIn, true),
            item("Zoom Out", "-", Command::ZoomOut, true),
            item("Reset Zoom", "0", Command::ResetZoom, true),
            item("Toggle Theme", "Ctrl+T", Command::ToggleTheme, true),
            item("Settings", "Ctrl+,", Command::Settings, true),
            item(
                "Open System Terminal",
                "Ctrl+Alt+T",
                Command::OpenSystemTerminal,
                true,
            ),
            item("Focus Editor", "", Command::FocusEditor, true),
            item("Focus Explorer", "", Command::FocusTree, true),
            item("Command Palette", "Ctrl+P", Command::ShowPalette, true),
        ],
        Menu::Run => vec![
            item("Run File", "F5", Command::RunFile, true),
            item("Toggle Breakpoint", "F9", Command::ToggleBreakpoint, true),
            item("Clear Console", "", Command::ClearDebug, true),
        ],
        Menu::Debug => vec![
            item("Debug File (Python)", "F6", Command::DebugFile, true),
            item("Continue", "F8", Command::ContinueDebug, true),
            item("Step Over", "F10", Command::StepOver, true),
            item("Step Into", "F11", Command::StepIn, true),
            item("Step Out", "Shift+F11", Command::StepOut, true),
            item("Stop", "Shift+F5", Command::StopDebug, true),
        ],
        Menu::Help => vec![item("Keyboard Shortcuts", "", Command::ShowHelp, true)],
        Menu::Go => vec![
            item("Go to Line...", "Ctrl+G", Command::GotoLine, true),
            item("Go to Definition", "F12", Command::GotoDefinition, true),
        ],
        Menu::Terminal => vec![
            item("New Terminal", "Ctrl+Shift+T", Command::ToggleTerminalPanel, true),
            item("Open System Terminal", "Ctrl+Shift+Enter", Command::OpenSystemTerminal, true),
        ],
    }
}

pub fn editor_context_items(has_selection: bool) -> Vec<crate::types::MenuItemInfo> {
    vec![
        item("Undo", "Ctrl+Z", Command::Undo, true),
        item("Redo", "Ctrl+Y", Command::Redo, true),
        item("Cut", "Ctrl+X", Command::Cut, has_selection),
        item("Copy", "Ctrl+C", Command::Copy, true),
        item("Paste", "Ctrl+V", Command::Paste, true),
        item("Select All", "Ctrl+A", Command::SelectAll, true),
        item("Go to Line...", "Ctrl+G", Command::GotoLine, true),
        item("Toggle Breakpoint", "F9", Command::ToggleBreakpoint, true),
        item("Run File", "F5", Command::RunFile, true),
    ]
}

pub fn tree_context_items() -> Vec<crate::types::MenuItemInfo> {
    vec![
        item("Open / Expand", "Enter", Command::TreeActivate, true),
        item("Open Folder in New Window", "Ctrl+Shift+O", Command::OpenSelectedFolder, true),
        item("Open Workspace in New Window", "Ctrl+Alt+O", Command::OpenWorkspace, true),
        item("Rename", "F2", Command::RenameTreeEntry, true),
        item("Open Terminal Here", "", Command::OpenTerminalHere, true),
        item("New File", "Ctrl+N", Command::NewFile, true),
        item("Save Window Layout", "Ctrl+Shift+S", Command::SaveWorkspace, true),
        item("Refresh Explorer", "Ctrl+R", Command::RefreshTree, true),
    ]
}

pub fn execute(app: &mut App, command: Command) {
    match command {
        Command::Save => { app.save(); },
        Command::SaveAs => app.begin_dialog(DialogKind::SaveAs),
        Command::NewFile => app.new_file(),
        Command::OpenFile => app.open_file_picker(),
        Command::OpenFolder => app.open_folder_picker(),
        Command::OpenWorkspace => app.open_workspace_picker(),
        Command::Quit => app.request_quit(),
        Command::RunFile => app.run_file(),
        Command::DebugFile => app.debug_file(),
        Command::StopDebug => app.debug_button(crate::debug::DebugButton::Stop),
        Command::ContinueDebug => app.debug_button(crate::debug::DebugButton::Continue),
        Command::StepOver => app.debug_button(crate::debug::DebugButton::StepOver),
        Command::StepIn => app.debug_button(crate::debug::DebugButton::StepIn),
        Command::StepOut => app.debug_button(crate::debug::DebugButton::StepOut),
        Command::ClearDebug => app.debug_button(crate::debug::DebugButton::Clear),
        Command::ToggleBreakpoint => app.toggle_breakpoint(),
        Command::ToggleFileTree => app.toggle_tree(),
        Command::ToggleDebugPanel => app.toggle_debug_panel(),
        Command::ToggleTerminalPanel => app.toggle_terminal_panel(),
        Command::ToggleAgent => app.toggle_agent_panel(),
        Command::CycleViewMode => app.cycle_view_mode(),
        Command::ResetViewMode => app.reset_view_mode(),
        Command::TogglePreview => app.toggle_preview(),
        Command::NewTab => app.new_file(),
        Command::CloseTab => app.close_tab(app.active_tab),
        Command::AgentNewSession => {
            app.agent.new_session(None);
            app.agent_visible = true;
            app.focus = Focus::Agent;
        }
        Command::AgentNextSession => app.agent.cycle_session(1),
        Command::AgentPrevSession => app.agent.cycle_session(-1),
        Command::SaveWorkspace => app.save_workspace(),
        Command::LoadWorkspace => app.load_workspace(),
        Command::RenameTreeEntry => app.begin_tree_rename(),
        Command::OpenSelectedFolder => app.open_selected_folder(),
        Command::ZoomIn => app.zoom_in(),
        Command::ZoomOut => app.zoom_out(),
        Command::ResetZoom => app.reset_zoom(),
        Command::ToggleTheme => app.toggle_theme(),
        Command::Settings => app.begin_dialog(DialogKind::Settings),
        Command::OpenSystemTerminal => app.open_system_terminal(),
        Command::OpenTerminalHere => app.open_terminal_here(),
        Command::AgentSend => app.send_agent_message(),
        Command::AgentInsert => app.insert_agent_reply(),
        Command::AgentClear => {
            app.agent.clear();
            app.set_info("Agent conversation cleared");
        }
        Command::AgentAttachImage => {
            if let Some(path) = app.pick_image() {
                if let Err(e) = app.agent.attach_image(&path) {
                    app.set_error(format!("Attach image: {e}"));
                } else {
                    app.set_info("Image attached to next message");
                }
            }
        }
        Command::AgentAttachFile => {
            if let Some(path) = app.pick_file() {
                if let Err(e) = app.agent.attach_file(&path) {
                    app.set_error(format!("Attach file: {e}"));
                } else {
                    app.set_info("File attached to next message");
                }
            }
        }
        Command::AgentFetchModels => {
            if let Err(e) = app.agent.fetch_models() {
                app.set_error(e);
            } else {
                app.set_info("Fetching models...");
            }
        }
        Command::AgentNextProfile => {
            app.cycle_agent_profile(1);
        }
        Command::AgentPrevProfile => {
            app.cycle_agent_profile(-1);
        }
        Command::AgentNewProfile => {
            app.new_agent_profile();
        }
        Command::AgentDeleteProfile => {
            app.delete_agent_profile();
        }
        Command::ShowPalette => app.open_palette(),
        Command::Copy => app.copy(),
        Command::Cut => app.cut(),
        Command::Paste => app.paste(),
        Command::SelectAll => app.editor.select_all(),
        Command::Undo => app.editor.undo(),
        Command::Redo => app.editor.redo(),
        Command::GotoLine => app.begin_dialog(DialogKind::GotoLine),
        Command::RefreshTree => {
            app.file_tree.rebuild();
            app.refresh_completion_index();
            app.set_info("Explorer refreshed");
        }
        Command::TreeActivate => {
            if let Some(path) = app.file_tree.activate_selected() {
                app.open_path(&path);
            }
        }
        Command::FocusEditor => app.focus = Focus::Editor,
        Command::FocusTree => app.focus = Focus::FileTree,
        Command::ToggleMode => app.toggle_editor_mode(),
        Command::ShowHelp => app.set_info(
            "Ctrl+P commands · F5 run · F6 debug Python · F9 breakpoint · Ctrl+Space completion",
        ),
        Command::NewFolder => {
            app.file_tree.new_folder();
        }
        Command::Rename => {
            app.begin_tree_rename();
        }
        Command::Delete => {
            app.delete_selected_file();
        }
        Command::OpenInNewWindow => {
            app.open_selected_folder();
        }
        Command::GotoDefinition => {
            // TODO: implement goto definition
            app.set_info("Goto definition not yet implemented");
        }
    }
}

pub fn dispatch(app: &mut App, key: KeyEvent) {
    // ── TUI file/folder picker
    if app.picker.is_some() {
        match key.code {
            KeyCode::Esc => app.picker_cancel(),
            KeyCode::Up => app.picker_up(),
            KeyCode::Down => app.picker_down(),
            KeyCode::Backspace => app.picker_back(),
            KeyCode::Enter => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    app.picker_confirm();
                } else {
                    app.picker_enter();
                }
            }
            _ => {}
        }
        return;
    }
    // ── Ghost text (幽灵文本): Tab accepts, any other key dismisses ────
    if let Some(ghost) = &app.ghost {
        if app.focus == Focus::Editor
            && app.editor.cursor_line == ghost.line
            && app.editor.cursor_col == ghost.col
            && key.code == KeyCode::Tab
        {
            app.accept_ghost();
            return;
        }
        app.ghost = None;
    }
    // ── SecurityGate approval cards (三道闸门) capture keys first ──────
    if !app.sandbox.lock().unwrap().is_empty() {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                app.decide_pending(crate::sandbox::Decision::Allow);
                return;
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                app.decide_pending(crate::sandbox::Decision::AllowAll);
                return;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                app.decide_pending(crate::sandbox::Decision::Deny);
                return;
            }
            KeyCode::Char('d') | KeyCode::Char('D') => {
                app.approval_diff_view = !app.approval_diff_view;
                return;
            }
            _ => {}
        }
    }
    // Overlays capture input first.
    if app.dialog.is_some() {
        handle_dialog(app, key);
        return;
    }
    if app.palette_open {
        handle_palette(app, key);
        return;
    }
    if app.completion.is_some() {
        if handle_completion(app, key) {
            return;
        }
    }
    if app.context_menu.is_some() && key.code == KeyCode::Esc {
        app.context_menu = None;
        return;
    }
    if app.menu_open.is_some() && key.code == KeyCode::Esc {
        app.menu_open = None;
        return;
    }
    if app.menu_open.is_some() {
        app.menu_open = None;
    }

    if app.focus == Focus::Terminal {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q'))
        {
            app.request_quit();
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Tab {
            app.focus = Focus::Editor;
            return;
        }
        // Terminal clipboard shortcuts (Ctrl+C stays a literal SIGINT for the
        // PTY, matching real terminal behaviour).
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
        {
            app.copy();
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::Char('v') | KeyCode::Char('V'))
        {
            app.paste();
            return;
        }
        if let Some(bytes) = crate::terminal::key_to_bytes(&key) {
            app.terminal_write(&bytes);
        }
        return;
    }

    if app.focus == Focus::Agent {
        // OpenCode mode: the panel hosts the OpenCode TUI in its own
        // terminal. Two escape hatches stay with the app; every other key
        // is forwarded verbatim into the TUI.
        if app.opencode_mode() {
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            if ctrl && matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')) {
                app.request_quit();
                return;
            }
            if ctrl && key.code == KeyCode::Tab {
                app.focus = Focus::Editor;
                return;
            }
            if let Some(bytes) = crate::terminal::key_to_bytes(&key) {
                app.agent_terminal_write(&bytes);
            }
            return;
        }
        handle_agent(app, key);
        return;
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) {
        handle_control(app, key);
        return;
    }

    if let KeyCode::F(n) = key.code {
        handle_function_key(app, n, key.modifiers);
        return;
    }

    // F2 in the file tree edits the selected entry's name in place.
    if key.code == KeyCode::Char('r') && app.focus == Focus::FileTree && key.modifiers.is_empty() {
        app.begin_tree_rename();
        return;
    }

    if key.code == KeyCode::Tab {
        match app.focus {
            Focus::Editor => {
                app.editor.insert_str("    ");
            }
            Focus::FileTree => app.focus = Focus::Editor,
            Focus::Terminal => {}
            Focus::Agent => app.agent.input.push_str("    "),
            _ => {}
        }
        return;
    }

    match app.focus {
        Focus::Editor => handle_editor(app, key),
        Focus::FileTree => handle_tree(app, key),
        Focus::CommandPalette | Focus::Dialog | Focus::Terminal | Focus::Agent => {}
    }
}

fn handle_control(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('q') | KeyCode::Char('Q') => app.request_quit(),
        KeyCode::Char('S') => app.begin_dialog(DialogKind::SaveAs),
        KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.begin_dialog(DialogKind::SaveAs)
        }
        KeyCode::Char('s') => { app.save(); },
        KeyCode::Char('n') | KeyCode::Char('N') => app.new_file(),
        KeyCode::Char('o') | KeyCode::Char('O') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.open_folder_picker()
        }
        KeyCode::Char('o') | KeyCode::Char('O') if key.modifiers.contains(KeyModifiers::ALT) => {
            app.open_workspace_picker()
        }
        KeyCode::Char('o') | KeyCode::Char('O') => app.open_file_picker(),
        KeyCode::Char('g') | KeyCode::Char('G') => app.begin_dialog(DialogKind::GotoLine),
        KeyCode::Char('b') | KeyCode::Char('B') => app.toggle_tree(),
        KeyCode::Char('j') | KeyCode::Char('J') => app.toggle_debug_panel(),
        KeyCode::Char('t') | KeyCode::Char('T') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.toggle_theme()
        }
        KeyCode::Char(',') => app.begin_dialog(DialogKind::Settings),
        KeyCode::Char('t') | KeyCode::Char('T') => app.new_file(),
        KeyCode::Char('w') | KeyCode::Char('W') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.save_workspace()
        }
        KeyCode::Char('w') | KeyCode::Char('W') => app.close_tab(app.active_tab),
        KeyCode::Char('p') | KeyCode::Char('P') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.toggle_preview()
        }
        KeyCode::Char('p') | KeyCode::Char('P') => app.open_palette(),
        KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.toggle_agent_panel()
        }
        KeyCode::Char('v') if key.modifiers.contains(KeyModifiers::ALT) => {
            app.reset_view_mode()
        }
        KeyCode::Char('V') if key.modifiers.contains(KeyModifiers::SHIFT) => {
            app.cycle_view_mode()
        }
        KeyCode::Char('`') => app.toggle_terminal_panel(),
        KeyCode::Char(']') | KeyCode::Char('}') => app.agent.cycle_session(1),
        KeyCode::Char('[') | KeyCode::Char('{') => app.agent.cycle_session(-1),
        KeyCode::Char('m') | KeyCode::Char('M') => app.toggle_editor_mode(),
        KeyCode::Char('r') | KeyCode::Char('R') => {
            app.file_tree.rebuild();
            app.refresh_completion_index();
            app.set_info("Explorer refreshed");
        }
        KeyCode::Char('z') | KeyCode::Char('Z') => app.editor.undo(),
        KeyCode::Char('y') | KeyCode::Char('Y') => app.editor.redo(),
        KeyCode::Char('=') | KeyCode::Char('+') => app.zoom_in(),
        KeyCode::Char('-') | KeyCode::Char('_') => app.zoom_out(),
        KeyCode::Char('0') => app.reset_zoom(),
        KeyCode::Char('c') | KeyCode::Char('C') => app.copy(),
        KeyCode::Char('x') | KeyCode::Char('X') => app.cut(),
        KeyCode::Char('a') => app.editor.select_all(),
        KeyCode::Char(' ') | KeyCode::Char('\0') => app.trigger_completion(),
        KeyCode::Tab => app.toggle_focus(),
        _ => {}
    }
}

fn handle_function_key(app: &mut App, number: u8, modifiers: KeyModifiers) {
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    match (number, shift) {
        (2, _) => app.begin_tree_rename(),
        (5, false) => app.run_file(),
        (5, true) => app.debug_button(crate::debug::DebugButton::Stop),
        (6, _) => app.debug_file(),
        (7, _) => {
            app.show_board = !app.show_board;
            if app.show_board && app.factory_board.is_none() {
                app.set_info("任务看板：暂无工厂批次 — 在智能体面板输入 /factory <目标> 启动");
            }
        }
        (4, _) => app.toggle_agent_backend(),
        (8, _) => app.debug_button(crate::debug::DebugButton::Continue),
        (9, _) => app.toggle_breakpoint(),
        (10, _) => app.debug_button(crate::debug::DebugButton::StepOver),
        (11, false) => app.debug_button(crate::debug::DebugButton::StepIn),
        (11, true) => app.debug_button(crate::debug::DebugButton::StepOut),
        _ => {}
    }
}

fn extend(key: &KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::SHIFT)
}

fn handle_agent(app: &mut App, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('i') | KeyCode::Char('I') => app.insert_agent_reply(),
            KeyCode::Char('l') | KeyCode::Char('L') => {
                app.agent.clear();
                app.set_info("Agent conversation cleared");
            }
            KeyCode::Char('c') | KeyCode::Char('C') => app.agent.input.clear(),
            KeyCode::Tab => app.focus = Focus::Editor,
            _ => {}
        }
        return;
    }
    match key.code {
        KeyCode::Esc => app.focus = Focus::Editor,
        KeyCode::Enter => {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.contains(KeyModifiers::ALT)
            {
                // Ctrl+Enter / Alt+Enter: send message
                app.send_agent_message();
            } else {
                // Enter: insert newline (multi-line editing)
                app.agent.input.push('\n');
            }
        }
        KeyCode::Backspace => {
            app.agent.input.pop();
        }
        KeyCode::Up => {
            // Multi-line: move cursor up within the input text
            let input = &app.agent.input;
            if let Some(pos) = input.rfind('\n') {
                if pos + 1 < input.len() {
                    // There's a previous line, truncate to it
                    app.agent.input.truncate(pos);
                }
            }
        }
        KeyCode::Down => {
            // No-op for now (single cursor at end)
        }
        KeyCode::Tab => app.agent.input.push_str("    "),
        KeyCode::Char(c) => app.agent.input.push(c),
        _ => {}
    }
}

fn handle_editor(app: &mut App, key: KeyEvent) {
    let page = app.viewport_height.max(1);
    match app.editor.mode {
        Mode::Insert => match key.code {
            KeyCode::Esc => {
                app.editor.mode = Mode::Normal;
                app.completion = None;
            }
            KeyCode::Enter => {
                let line = app.editor.line_text(app.editor.cursor_line);
                let indent: String = line
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                if indent.is_empty() {
                    app.editor.newline();
                } else {
                    app.editor.insert_str(&format!("\n{indent}"));
                }
            }
            KeyCode::Backspace => {
                app.editor.backspace();
                app.last_edit_at = Some(Instant::now());
                app.trigger_completion();
            }
            KeyCode::Delete => app.editor.delete(),
            KeyCode::Left => app.editor.move_left(extend(&key)),
            KeyCode::Right => app.editor.move_right(extend(&key)),
            KeyCode::Up => app.editor.move_up(extend(&key)),
            KeyCode::Down => app.editor.move_down(extend(&key)),
            KeyCode::Home => app.editor.home(extend(&key)),
            KeyCode::End => app.editor.end(extend(&key)),
            KeyCode::PageUp => app.editor.page_up(page.saturating_sub(1).into(), extend(&key)),
            KeyCode::PageDown => app.editor.page_down(page.saturating_sub(1).into(), extend(&key)),
            KeyCode::Char(c) => {
                // Image view zoom shortcuts are only meaningful there.
                if matches!(app.view_mode(), crate::syntax::ViewMode::Image)
                    && (c == '=' || c == '+' || c == '-' || c == '_' || c == '0')
                {
                    match c {
                        '=' | '+' => app.zoom_in(),
                        '-' | '_' => app.zoom_out(),
                        _ => app.reset_zoom(),
                    }
                    app.completion = None;
                    return;
                }
                app.editor.insert_char(c);
                app.last_edit_at = Some(Instant::now());
                // Paste bursts (ConPTY key-event paste) insert silently and
                // instantly: no completion popup per character.
                if is_paste_burst(app) || c.is_whitespace() {
                    app.completion = None;
                } else {
                    app.trigger_completion();
                }
            }
            _ => {}
        },
        Mode::Normal => match key.code {
            KeyCode::Char('i') => app.editor.mode = Mode::Insert,
            KeyCode::Char('a') => {
                app.editor.move_right(false);
                app.editor.mode = Mode::Insert;
            }
            KeyCode::Char('o') => {
                app.editor.end(false);
                app.editor.newline();
                app.editor.mode = Mode::Insert;
            }
            KeyCode::Char('h') | KeyCode::Left => app.editor.move_left(extend(&key)),
            KeyCode::Char('j') | KeyCode::Down => app.editor.move_down(extend(&key)),
            KeyCode::Char('k') | KeyCode::Up => app.editor.move_up(extend(&key)),
            KeyCode::Char('l') | KeyCode::Right => app.editor.move_right(extend(&key)),
            KeyCode::Char('0') | KeyCode::Home => app.editor.home(extend(&key)),
            KeyCode::Char('$') | KeyCode::End => app.editor.end(extend(&key)),
            KeyCode::Char('x') | KeyCode::Delete => app.editor.delete(),
            KeyCode::Enter => app.editor.newline(),
            KeyCode::PageUp => app.editor.page_up(page.saturating_sub(1).into(), extend(&key)),
            KeyCode::PageDown => app.editor.page_down(page.saturating_sub(1).into(), extend(&key)),
            KeyCode::Esc => {}
            _ => {}
        },
    }
}

fn handle_tree(app: &mut App, key: KeyEvent) {
    // In-place rename owns all keys while active.
    if app.tree_rename.is_some() {
        match key.code {
            KeyCode::Enter => app.commit_tree_rename(true),
            KeyCode::Esc => app.commit_tree_rename(false),
            KeyCode::Backspace => app.tree_rename_backspace(),
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.tree_rename_input(c)
            }
            _ => {}
        }
        return;
    }
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => app.file_tree.move_up(),
        KeyCode::Down | KeyCode::Char('j') => app.file_tree.move_down(),
        KeyCode::Char('g') => app.file_tree.select_first(),
        KeyCode::Char('G') => app.file_tree.select_last(),
        KeyCode::Enter => {
            if let Some(path) = app.file_tree.activate_selected() {
                app.open_path(&path);
            }
        }
        KeyCode::Right | KeyCode::Char('l') => app.file_tree.expand_selected(),
        KeyCode::Left | KeyCode::Char('h') => app.file_tree.collapse_selected(),
        KeyCode::Esc => app.focus = Focus::Editor,
        _ => {}
    }
}

fn handle_palette(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => app.close_palette(),
        KeyCode::Up => app.palette_move(-1),
        KeyCode::Down => app.palette_move(1),
        KeyCode::Enter => app.palette_run_selected(),
        KeyCode::Backspace => {
            app.palette_query.pop();
            app.palette_selected = 0;
        }
        KeyCode::Char(c) => {
            if !key.modifiers.contains(KeyModifiers::CONTROL) {
                app.palette_query.push(c);
                app.palette_selected = 0;
            }
        }
        _ => {}
    }
}

/// Returns true when the key was consumed by the completion popup.
fn handle_completion(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc => {
            app.completion = None;
            true
        }
        KeyCode::Up => {
            app.completion_move(-1);
            true
        }
        KeyCode::Down => {
            app.completion_move(1);
            true
        }
        KeyCode::Enter | KeyCode::Tab => {
            app.apply_completion();
            true
        }
        KeyCode::Backspace => {
            app.editor.backspace();
            app.trigger_completion();
            true
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.editor.insert_char(c);
            // During a paste burst (pasted text streaming in as key events
            // with the popup open) keep inserting silently.
            if is_paste_burst(app) || c.is_whitespace() {
                app.completion = None;
            } else {
                app.trigger_completion();
            }
            true
        }
        _ => {
            app.completion = None;
            false
        }
    }
}

fn handle_dialog(app: &mut App, key: KeyEvent) {
    // The Settings dialog is a multi-field form, not a single text input.
    if app.dialog.as_ref().map(|d| d.kind) == Some(crate::app::DialogKind::Settings) {
        handle_settings_dialog(app, key);
        return;
    }
    match key.code {
        KeyCode::Esc => app.cancel_dialog(),
        KeyCode::Left | KeyCode::BackTab => app.dialog_move(-1),
        KeyCode::Right | KeyCode::Tab => app.dialog_move(1),
        KeyCode::Enter => app.dialog_confirm(),
        KeyCode::Backspace => app.dialog_backspace(),
        KeyCode::Char(c) => {
            if !key.modifiers.contains(KeyModifiers::CONTROL) {
                app.dialog_input_char(c);
            }
        }
        _ => {}
    }
}

fn handle_settings_dialog(app: &mut App, key: KeyEvent) {
    let fields = settings_fields(app);
    let Some(dialog) = app.dialog.as_ref() else {
        return;
    };
    let field_count = fields.len();
    let selected = dialog.selected;
    let button = dialog.button;
    let is_bool = fields.get(selected).map(|f| f.2).unwrap_or(false);
    let button_count = dialog.kind.buttons().len();

    match key.code {
        KeyCode::Esc => app.cancel_dialog(),
        KeyCode::Up => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = selected.saturating_sub(1);
            }
        }
        KeyCode::Down => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = (selected + 1).min(field_count.saturating_sub(1));
            }
        }
        KeyCode::PageUp => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = selected.saturating_sub(10);
            }
        }
        KeyCode::PageDown => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = (selected + 10).min(field_count.saturating_sub(1));
            }
        }
        KeyCode::Home => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = 0;
            }
        }
        KeyCode::End => {
            if let Some(d) = app.dialog.as_mut() {
                d.selected = field_count.saturating_sub(1);
            }
        }
        KeyCode::Left | KeyCode::BackTab => {
            if let Some(d) = app.dialog.as_mut() {
                d.button = button.saturating_sub(1);
            }
        }
        KeyCode::Right | KeyCode::Tab => {
            if let Some(d) = app.dialog.as_mut() {
                d.button = (button + 1).min(button_count.saturating_sub(1));
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            if is_bool {
                app.toggle_settings_bool(selected);
            } else {
                app.dialog_confirm();
            }
        }
        KeyCode::Backspace => {
            if !is_bool {
                app.edit_settings_field(selected, "");
            }
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            if is_bool {
                let on = matches!(c, 't' | 'T' | 'y' | 'Y' | '1' | '+' | ' ');
                app.set_settings_bool(selected, on);
            } else {
                let current = fields.get(selected).map(|f| f.1.clone()).unwrap_or_default();
                app.edit_settings_field(selected, &format!("{current}{c}"));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
        dispatch(app, KeyEvent::new(code, modifiers));
    }

    #[test]
    fn typing_goes_into_the_buffer() {
        let mut app = App::new(Config::default());
        press(&mut app, KeyCode::Char('h'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('i'), KeyModifiers::NONE);
        // Auto-completion may be open after two characters; dismiss it so the
        // Enter below inserts a newline instead of accepting a suggestion.
        app.completion = None;
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('!'), KeyModifiers::SHIFT);
        assert!(app.editor.rope.to_string().starts_with("hi\n!"));
    }

    #[test]
    fn tab_inserts_indentation_in_editor() {
        let mut app = App::new(Config::default());
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(app.editor.rope.to_string(), "    ");
    }

    #[test]
    fn ctrl_s_on_untitled_opens_save_dialog_and_writes_file() {
        let mut app = App::new(Config::default());
        app.editor.insert_char('x');
        press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert!(app.dialog.is_some());

        let path = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("terminal_code_dispatch_test.txt");
        let _ = std::fs::remove_file(&path);
        if let Some(dialog) = app.dialog.as_mut() {
            dialog.input = path.to_string_lossy().to_string();
        }
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x");
        assert!(!app.editor.modified);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ctrl_shift_s_opens_save_as() {
        let mut app = App::new(Config::default());
        press(&mut app, KeyCode::Char('S'), KeyModifiers::CONTROL);
        assert!(app.dialog.is_some());
    }

    #[test]
    fn quit_with_unsaved_changes_opens_dialog() {
        let mut app = App::new(Config::default());
        app.editor.insert_char('x');
        press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
        assert!(app.dialog.is_some());
        assert!(!app.should_quit);
    }

    #[test]
    fn palette_enter_runs_selected_command() {
        let mut app = App::new(Config::default());
        press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
        assert!(app.palette_open);
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(!app.palette_open);
    }

    #[test]
    fn completion_accepts_first_match() {
        let mut app = App::new(Config::default());
        app.editor.insert_str("printer");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        app.editor.insert_str("pri");
        app.trigger_completion();
        let expected = app
            .completion
            .as_ref()
            .and_then(|completion| completion.selected_item().cloned())
            .expect("completion item");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app
            .editor
            .line_text(1)
            .starts_with(&expected));
    }

    #[test]
    fn settings_dialog_edits_and_saves_endpoint() {
        let mut app = App::new(Config::default());
        press(&mut app, KeyCode::Char(','), KeyModifiers::CONTROL);
        assert!(app.dialog.is_some());
        assert_eq!(
            app.dialog.as_ref().unwrap().kind,
            crate::app::DialogKind::Settings
        );
        assert!(app.settings_draft.is_some());

        // Field 0 is the agent endpoint; type a new value.
        app.edit_settings_field(0, "http://127.0.0.1:9999/v1/chat");
        // Confirm (button 0 = Save & Close).
        app.dialog.as_mut().unwrap().button = 0;
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);

        assert_eq!(
            app.config.agent_endpoint,
            "http://127.0.0.1:9999/v1/chat"
        );
        assert_eq!(app.agent.profile.endpoint, "http://127.0.0.1:9999/v1/chat");
        assert!(app.settings_draft.is_none());
    }

    #[test]
    fn settings_dialog_colour_override_rebuilds_theme() {
        let mut app = App::new(Config::default());
        let before = app.theme.accent;
        app.begin_dialog(crate::app::DialogKind::Settings);
        // Field 14 is UI accent.
        app.edit_settings_field(14, "#ff00ff");
        app.dialog.as_mut().unwrap().button = 0;
        app.dialog_confirm();
        assert_eq!(app.config.ui_accent, "#ff00ff");
        assert_ne!(app.theme.accent, before);
    }

    #[test]
    fn settings_cancel_keeps_config_unchanged() {
        let mut app = App::new(Config::default());
        let original = app.config.agent_model.clone();
        app.begin_dialog(crate::app::DialogKind::Settings);
        app.edit_settings_field(1, "should-not-stick");
        // Button 2 = Cancel.
        app.dialog.as_mut().unwrap().button = 2;
        app.dialog_confirm();
        assert_eq!(app.config.agent_model, original);
        assert!(app.settings_draft.is_none());
    }
}

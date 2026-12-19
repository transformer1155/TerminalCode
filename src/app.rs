use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ratatui::layout::{Rect, Position};

use crate::agent::Agent;
use crate::commands::Command;
use crate::config::{Config, WorkspaceSettings};
use crate::debug::{DebugButton, DebugMsg, DebugSession};
use crate::editor::{Editor, Mode};
use crate::file_tree::{FileTree};
use crate::image_view::ImageView;
use crate::lsp::LspClient;
use crate::syntax::{Language, ViewMode, view_mode_for};
use crate::terminal::EmbeddedTerminal;
use crate::theme::Theme;
use crate::types::{Focus, LayoutRects, SashKind, HoverTarget, DockTab, Menu, ContextMenu, Completion};

/// Inline LLM suggestion painted after the cursor (ghost text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhostText {
    pub line: usize,
    pub col: usize,
    pub text: String,
}
 
/// Tab metadata for the tab bar. The live buffer always lives in
/// `App::editor` (single-buffer design, see README); a Tab is only a
/// display snapshot plus per-file preview state.
#[derive(Debug)]
pub struct Tab {
    pub path: Option<PathBuf>,
    pub modified: bool,
    pub preview_forced: Option<bool>,
    pub image_view: Option<ImageView>,
    pub markdown_selection: Option<((usize, usize), (usize, usize))>,
    pub markdown_rendered: Vec<String>,
}

impl Tab {
    fn snapshot(editor: &Editor) -> Self {
        Self {
            path: editor.path.clone(),
            modified: editor.modified,
            preview_forced: None,
            image_view: None,
            markdown_selection: None,
            markdown_rendered: Vec::new(),
        }
    }
}

/// Dialog kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    Quit,
    SaveAs,
    GotoLine,
    Settings,
    ConfirmDelete,
}

impl DialogKind {
    pub fn buttons(&self) -> &'static [&'static str] {
        match self {
            DialogKind::Quit => &["Save & Quit", "Quit Without Saving", "Cancel"],
            DialogKind::SaveAs => &["Save", "Cancel"],
            DialogKind::GotoLine => &["Go", "Cancel"],
            DialogKind::Settings => &["Save & Close", "Revert", "Cancel"],
            DialogKind::ConfirmDelete => &["Delete", "Cancel"],
        }
    }

    pub fn is_text(&self) -> bool {
        matches!(self, DialogKind::SaveAs | DialogKind::GotoLine)
    }

    pub fn title(&self) -> &'static str {
        match self {
            DialogKind::Quit => "Quit",
            DialogKind::SaveAs => "Save As",
            DialogKind::GotoLine => "Go to Line",
            DialogKind::Settings => "Settings",
            DialogKind::ConfirmDelete => "Confirm Delete",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            DialogKind::Quit => "Save & Quit",
            DialogKind::SaveAs => "Save As",
            DialogKind::GotoLine => "Go to Line",
            DialogKind::Settings => "Settings",
            DialogKind::ConfirmDelete => "Confirm Delete",
        }
    }
}

/// Dialog state.
#[derive(Debug)]
pub struct Dialog {
    pub kind: DialogKind,
    pub input: String,
    pub selected: usize,
    pub button: usize,
}

/// TUI file/folder picker state (replaces the PowerShell dialog).
#[derive(Debug, Clone)]
pub struct FilePicker {
    pub mode: PickMode,
    pub dir: PathBuf,
    pub entries: Vec<(String, bool)>,
    pub selected: usize,
    pub filter: String,
    pub result: Option<PathBuf>,
    /// True when listing all available disk drives (C:\, D:\, …).
    pub showing_drives: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickMode { File, Folder }

/// Settings draft used while the Settings dialog is open.
///
/// Field indices must stay in sync with `ui::settings_fields`:
/// 0 endpoint, 1 model, 2 api key, 3 shell toggle, 14 ui_accent.
#[derive(Debug, Default, Clone)]
pub struct SettingsDraft {
    pub profile_endpoint: String,
    pub profile_model: String,
    pub profile_api_key: String,
    pub profile_allow_shell: bool,
    // Global config fields
    pub shell_command: String,
    pub shell_args: String,
    pub python_command: String,
    pub tab_width: String,
    pub file_tree_width: String,
    pub agent_width: String,
    pub debug_panel_height: String,
    pub theme: String,
    pub ui_bg: String,
    pub ui_fg: String,
    pub ui_accent: String,
    pub ui_accent_alt: String,
    pub ui_selection: String,
    pub ui_panel_bg: String,
    pub ui_border: String,
    pub ui_border_focus: String,
    pub ui_error: String,
    pub ui_warning: String,
    pub ui_success: String,
    pub ui_comment: String,
    pub ui_keyword: String,
    pub ui_string: String,
    pub ui_number: String,
    pub show_hints: bool,
}

impl SettingsDraft {
    pub fn from_config(config: &Config) -> Self {
        let profile = config.active_profile();
        Self {
            profile_endpoint: profile.endpoint.clone(),
            profile_model: profile.default_model.clone(),
            profile_api_key: profile.api_key.clone(),
            profile_allow_shell: profile.permissions.allow_shell,
            shell_command: config.shell_command.clone(),
            shell_args: config.shell_args.clone(),
            python_command: config.python_command.clone(),
            tab_width: config.tab_width.to_string(),
            file_tree_width: config.file_tree_width.to_string(),
            agent_width: config.agent_width.to_string(),
            debug_panel_height: config.debug_panel_height.to_string(),
            theme: config.theme.clone(),
            ui_bg: config.ui_bg.clone(),
            ui_fg: config.ui_fg.clone(),
            ui_accent: config.ui_accent.clone(),
            ui_accent_alt: config.ui_accent_alt.clone(),
            ui_selection: config.ui_selection.clone(),
            ui_panel_bg: config.ui_panel_bg.clone(),
            ui_border: config.ui_border.clone(),
            ui_border_focus: config.ui_border_focus.clone(),
            ui_error: config.ui_error.clone(),
            ui_warning: config.ui_warning.clone(),
            ui_success: config.ui_success.clone(),
            ui_comment: config.ui_comment.clone(),
            ui_keyword: config.ui_keyword.clone(),
            ui_string: config.ui_string.clone(),
            ui_number: config.ui_number.clone(),
            show_hints: config.show_hints,
        }
    }
}

/// Main application state.
#[derive(Debug)]
pub struct App {
    pub agent: Agent,
    pub editor: Editor,
    pub file_tree: FileTree,
    pub focus: Focus,
    pub previous_focus: Focus,
    pub palette_open: bool,
    pub palette_selected: usize,
    pub palette_query: String,
    pub palette_items: Vec<Command>,
    pub dialog: Option<Dialog>,
    pub settings_draft: Option<SettingsDraft>,
    pub status: Option<String>,
    pub status_is_error: bool,
    pub quit_after_save: bool,
    pub should_quit: bool,
    pub viewport_height: u16,
    pub theme: Theme,
    pub layout: LayoutRects,
    pub hover: HoverTarget,
    pub menu_open: Option<Menu>,
    pub context_menu: Option<ContextMenu>,
    pub completion: Option<Completion>,
    pub debug: DebugSession,
    pub dock_visible: bool,
    pub dock_tab: DockTab,
    pub terminal: Option<EmbeddedTerminal>,
    pub agent_visible: bool,
    pub tree_visible: bool,
    pub breakpoints: BTreeMap<PathBuf, Vec<usize>>,
    pub clipboard: String,
    pub project_words: Vec<String>,
    pub project_words_rx: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    pub project_words_scanning: bool,
    pub project_words_root: Option<PathBuf>,
    pub config: Config,
    pub workspace_settings: WorkspaceSettings,
    // Sash drag state
    pub sash_tree: Option<f32>,
    pub sash_agent: Option<f32>,
    pub sash_dock: Option<f32>,
    // Mouse drag state
    pub dragging_editor: bool,
    pub dragging_markdown: bool,
    pub dragging_sash: Option<SashKind>,
    pub drag_start_px: Option<(f32, f32)>,
    pub drag_start_pos: Option<(usize, usize)>,
    // Markdown state
    pub markdown_anchor: Option<(usize, usize)>,
    pub markdown_selection: Option<((usize, usize), (usize, usize))>,
    pub markdown_rendered: Vec<String>,
    pub last_tree_click: Option<(Instant, usize)>,
    // Tree rename state
    pub tree_rename: Option<(usize, String)>,
    // Tabs
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    /// Terminal text selection in screen coordinates (absolute): anchor..head.
    pub term_selection: Option<((u16, u16), (u16, u16))>,
    /// True while a left-drag is extending the terminal selection.
    pub dragging_term: bool,
    /// Running rust-analyzer session (LSP), for .rs files only.
    pub lsp: Option<LspClient>,
    /// Where the in-flight LSP completion request was triggered:
    /// (line, start_col of the word prefix).
    pub lsp_trigger: Option<(usize, usize)>,
    /// Timestamp of the last printable keypress; rapid successions are
    /// treated as a paste burst (ConPTY delivers pasted text as key events).
    pub last_char_at: Option<std::time::Instant>,
    /// Sends resize/shutdown commands to the elevation host thread.
    pub elevate_cmd: Option<std::sync::mpsc::Sender<crate::elevate::ElevateCmd>>,
    /// Status updates from the elevation host thread (one-shot receiver).
    pub elevate_event: Option<std::sync::mpsc::Receiver<crate::elevate::ElevateEvent>>,
    /// True once the elevate host has been kicked off (idempotent).
    pub elevate_started: bool,
    /// Dedicated embedded terminal hosting the OpenCode TUI in the agent
    /// panel (when agent_backend == "opencode").
    pub agent_terminal: Option<EmbeddedTerminal>,
    /// Last size forwarded to the OpenCode TUI (dedup).
    pub agent_term_size: (u16, u16),
    /// Security gate + virtual filesystem for the AI factory pipeline.
    pub sandbox: std::sync::Arc<std::sync::Mutex<crate::sandbox::SecurityGate>>,
    pub vfs: std::sync::Arc<std::sync::Mutex<crate::sandbox::Vfs>>,
    /// Tool call parked behind an approval (executed on [Y]).
    pub gated_call: Option<crate::agent::PendingToolCall>,
    /// Full-screen diff viewer toggle for the approval card.
    pub approval_diff_view: bool,
    /// AI factory run state (task board + event receiver).
    pub factory_board: Option<crate::orchestrator::FactoryBoard>,
    pub factory_rx: Option<std::sync::mpsc::Receiver<crate::orchestrator::FactoryEvent>>,
    pub factory_cmd: Option<std::sync::mpsc::Sender<crate::orchestrator::FactoryCmd>>,
    /// Ghost text (幽灵文本): inline LLM suggestion at the cursor.
    pub ghost: Option<crate::app::GhostText>,
    pub ghost_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub ghost_pending: bool,
    /// Position the pending ghost request was fired for (dedup).
    pub ghost_request_pos: Option<(usize, usize)>,
    /// Last buffer edit timestamp — ghost fires after an idle window.
    pub last_edit_at: Option<std::time::Instant>,
    /// Cached syntax highlighting per line (key = line index, value = (generation, tokens)).
    /// Invalidated when the editor's `generation` counter changes.
    pub syntax_cache: std::collections::HashMap<usize, (u64, Vec<crate::syntax::Token>)>,
    /// Set to true when a poll produced new data that requires a redraw.
    pub needs_redraw: std::cell::Cell<bool>,
    /// LLM identifier suggestions merging into the completion popup.
    pub llm_completion_rx: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    pub show_board: bool,
    /// Toggle: true = show OpenCode TUI terminal in agent panel.
    /// false = show our chat UI (text input + messages) with OpenCode backend.
    pub show_tui: bool,
    /// TUI file/folder picker (replaces PowerShell dialog).
    pub picker: Option<crate::app::FilePicker>,
    /// Path selected by the TUI file picker.
    pub picker_result_path: Option<PathBuf>,
    /// Terminal browser page state.
    pub browser: Option<crate::browser::BrowserPage>,
    pub browser_rx: Option<std::sync::mpsc::Receiver<crate::browser::BrowserPage>>,
    /// Sash size when the current drag began, so the delta is applied to a
    /// fixed base instead of the already-moved value.
    pub drag_start_sash: Option<f32>,
}

impl App {
    pub fn new(config: Config) -> Self {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let theme = Theme::from_config(&config.theme, &config.ui_colors());
        let active_profile = config.active_profile();
        let _agent = Agent::new(active_profile.clone());
        
        // Initialize sash values from config defaults
        let sash_tree = Some(config.file_tree_width as f32);
        let sash_agent = Some(config.agent_width as f32);
        let sash_dock = Some(config.debug_panel_height as f32);
        
        let active_profile = config.active_profile();
        let agent = Agent::new(active_profile.clone());
        
        Self {
            agent,
            editor: Editor::empty(),
            file_tree: FileTree::new(root),
            focus: Focus::Editor,
            previous_focus: Focus::Editor,
            palette_open: false,
            palette_selected: 0,
            palette_query: String::new(),
            palette_items: Vec::new(),
            dialog: None,
            settings_draft: None,
            status: None,
            status_is_error: false,
            quit_after_save: false,
            should_quit: false,
            viewport_height: 20,
            theme,
            layout: LayoutRects::default(),
            hover: HoverTarget::None,
            menu_open: None,
            context_menu: None,
            completion: None,
            debug: DebugSession::new(),
            dock_visible: false,
            dock_tab: DockTab::Debug,
            terminal: None,
            agent_visible: true,
            tree_visible: true,
            breakpoints: BTreeMap::new(),
            clipboard: String::new(),
            project_words: Vec::new(),
            project_words_rx: None,
            project_words_scanning: false,
            project_words_root: None,
            config,
            workspace_settings: WorkspaceSettings::default(),
            sash_tree,
            sash_agent,
            sash_dock,
            dragging_editor: false,
            dragging_markdown: false,
            dragging_sash: None,
            drag_start_px: None,
            drag_start_pos: None,
            markdown_anchor: None,
            markdown_selection: None,
            markdown_rendered: Vec::new(),
            last_tree_click: None,
            tree_rename: None,
            tabs: vec![Tab::snapshot(&Editor::empty())],
            active_tab: 0,
            term_selection: None,
            dragging_term: false,
            lsp: None,
            lsp_trigger: None,
            last_char_at: None,
            elevate_cmd: None,
            elevate_event: None,
            elevate_started: false,
            agent_terminal: None,
            agent_term_size: (0, 0),
            sandbox: std::sync::Arc::new(std::sync::Mutex::new(Default::default())),
            vfs: std::sync::Arc::new(std::sync::Mutex::new(Default::default())),
            gated_call: None,
            approval_diff_view: false,
            factory_board: None,
            factory_rx: None,
            factory_cmd: None,
            ghost: None,
            ghost_rx: None,
            ghost_pending: false,
            ghost_request_pos: None,
            last_edit_at: None,
            syntax_cache: Default::default(),
            needs_redraw: std::cell::Cell::new(false),
            llm_completion_rx: None,
            show_board: false,
            show_tui: false,
            picker: None,
            picker_result_path: None,
            browser: None,
            browser_rx: None,
            drag_start_sash: None,
        }
    }

    /// Copy the live editor's display state into the active tab slot.
    fn sync_tab_snapshot(&mut self) {
        let tab = Tab::snapshot(&self.editor);
        self.tabs[self.active_tab] = tab;
    }

    pub fn mode_label(&self) -> &'static str {
        match self.focus {
            Focus::Editor => match self.editor.mode {
                Mode::Insert => "INSERT",
                Mode::Normal => "NORMAL",
            },
            Focus::FileTree => "TREE",
            Focus::Terminal => "TERMINAL",
            Focus::Agent => "AGENT",
            Focus::CommandPalette => "PALETTE",
            Focus::Dialog => "DIALOG",
        }
    }

    pub fn language(&self) -> Language {
        self.editor
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(Language::from_extension)
            .unwrap_or(Language::PlainText)
    }

    pub fn view_mode(&self) -> ViewMode {
        self.editor
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|ext| view_mode_for(std::path::Path::new(ext)))
            .unwrap_or(ViewMode::Text)
    }

    pub fn path_label(&self) -> String {
        self.editor
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "[No File]".to_string())
    }

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    pub fn active_tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    pub fn ensure_terminal(&mut self) {
        if self.terminal.is_none() {
            let dir = self.editor
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| self.file_tree.root.clone());
            match EmbeddedTerminal::spawn(&self.config.shell_command, &crate::config::split_args(&self.config.shell_args), Some(&dir)) {
                Ok(term) => self.terminal = Some(term),
                Err(err) => self.set_error(format!("Terminal spawn failed: {err}")),
            }
        }
    }

    pub fn toggle_tree(&mut self) {
        self.tree_visible = !self.tree_visible;
    }

    /// Toggle between chat UI (our interface) and OpenCode TUI terminal.
    /// The backend is always OpenCode — only the view changes.
    pub fn toggle_agent_backend(&mut self) {
        self.show_tui = !self.show_tui;
        if self.show_tui {
            self.ensure_agent_terminal();
            self.focus = Focus::Agent;
        } else {
            self.focus = Focus::Agent;
        }
        self.set_info(if self.show_tui {
            "智能体界面：OpenCode TUI 终端"
        } else {
            "智能体界面：聊天模式"
        });
    }

    pub fn toggle_focus(&mut self) {
        use crate::types::Focus;
        self.focus = match self.focus {
            Focus::Editor => Focus::FileTree,
            Focus::FileTree => Focus::Agent,
            Focus::Agent => Focus::Terminal,
            Focus::Terminal => Focus::Editor,
            _ => Focus::Editor,
        };
    }

    pub fn toggle_debug_panel(&mut self) {
        self.dock_visible = !self.dock_visible;
        if self.dock_visible {
            self.dock_tab = DockTab::Debug;
            self.ensure_terminal();
        }
    }

    pub fn toggle_terminal_panel(&mut self) {
        self.dock_visible = !self.dock_visible;
        if self.dock_visible {
            self.dock_tab = DockTab::Terminal;
            self.ensure_terminal();
        }
    }

    pub fn toggle_agent_panel(&mut self) {
        self.agent_visible = !self.agent_visible;
        if self.agent_visible && self.opencode_mode() {
            // The panel hosts the OpenCode TUI; spawn it on first open and
            // hand the panel keyboard focus right away.
            self.ensure_agent_terminal();
            self.focus = Focus::Agent;
        }
    }

    pub fn cycle_view_mode(&mut self) {
        self.editor.view_mode = match self.editor.view_mode {
            ViewMode::Text => ViewMode::Markdown,
            ViewMode::Markdown => ViewMode::Image,
            ViewMode::Image => ViewMode::Text,
        };
    }

    pub fn reset_view_mode(&mut self) {
        self.editor.view_mode = self.view_mode();
    }

    pub fn toggle_preview(&mut self) {
        if matches!(self.view_mode(), ViewMode::Markdown) {
            self.editor.view_mode = match self.editor.view_mode {
                ViewMode::Markdown => ViewMode::Text,
                _ => ViewMode::Markdown,
            };
        }
    }

    pub fn zoom_in(&mut self) {
        self.editor.zoom_in();
    }

    pub fn zoom_out(&mut self) {
        self.editor.zoom_out();
    }

    pub fn reset_zoom(&mut self) {
        self.editor.reset_zoom();
    }

    pub fn new_file(&mut self) {
        self.editor = Editor::empty();
        // Single-buffer design (README): the tab bar tracks the live buffer.
        self.tabs[self.active_tab] = Tab::snapshot(&self.editor);
        self.set_info("New file");
    }

    pub fn open_file_picker(&mut self) {
        self.open_tui_file_picker();
    }

    pub fn open_folder_picker(&mut self) {
        self.open_tui_folder_picker();
    }

    pub fn open_workspace_picker(&mut self) {
        self.open_folder_picker();
    }

    pub fn pick_file(&self) -> Option<PathBuf> {
        pick_file()
    }

    pub fn pick_image(&self) -> Option<PathBuf> {
        pick_image()
    }

    /// Open `path` in the current window. If it's a directory, switch the
    /// workspace root and restore the layout from its `.settings` file.
    pub fn open_path(&mut self, path: &Path) {
        if path.is_dir() {
            self.file_tree = FileTree::new(path.to_path_buf());
            let settings = WorkspaceSettings::load_for(path);
            settings.apply(self);
            self.workspace_settings = settings;
            self.set_info(format!("Root: {}", path.display()));
            return;
        }
        if !path.exists() {
            self.open_with_default_program(path);
            return;
        }
        if self.editor.path.as_deref() == Some(path) {
            return;
        }
        let mode = view_mode_for(path);
        match mode {
            ViewMode::Image => match crate::image_view::ImageView::open(path) {
                Ok(view) => {
                    self.editor = Editor::empty();
                    self.editor.path = Some(path.to_path_buf());
                    let mut tab = Tab::snapshot(&self.editor);
                    tab.image_view = Some(view);
                    // Single-buffer design (README): replace the current tab
                    // instead of stacking duplicates with the same name.
                    self.tabs[self.active_tab] = tab;
                    self.set_info(format!("Viewing image: {}", path.display()));
                }
                Err(_err) => {
                    self.open_with_default_program(path);
                }
            },
            _ => match Editor::from_path(path) {
                Ok(editor) => {
                    self.editor = editor;
                    // Single-buffer design (README): replace the current tab
                    // instead of stacking duplicates with the same name.
                    self.tabs[self.active_tab] = Tab::snapshot(&self.editor);
                    // LSP: launch the language server for supported sources
                    // (rust-analyzer for .rs, pylsp for .py); close the
                    // document when an unsupported file takes over.
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if ext == "rs" || ext == "py" {
                        self.ensure_lsp(path);
                    } else {
                        self.lsp_close_file();
                    }
                    self.set_info(format!("Opened {}", path.display()));
                }
                Err(err) => {
                    if err.kind() == std::io::ErrorKind::InvalidData {
                        self.open_with_default_program(path);
                        return;
                    }
                    self.set_error(format!("Open failed: {err}"));
                }
            },
        }
    }

    /// Open `path` in a brand-new window (a fresh process) whose workspace
    /// root is `path` (or its parent for a file) and whose embedded terminal
    /// starts there. This is the workspace entry point.
    pub fn open_in_new_window(&mut self, path: &Path) {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| self.file_tree.root.clone())
        };
        match spawn_new_window(path) {
            Ok(()) => self.set_info(format!("Opened new window: {}", dir.display())),
            Err(err) => self.set_error(format!("New window: {err}")),
        }
    }

    /// Open the selected directory as a new workspace in its own window.
    pub fn open_selected_folder(&mut self) {
        let dir = match self.file_tree.entries.get(self.file_tree.selected) {
            Some(entry) if entry.is_dir => entry.path.clone(),
            Some(entry) => entry
                .path
                .parent()
                .map(|parent| parent.to_path_buf())
                .unwrap_or_else(|| self.file_tree.root.clone()),
            None => {
                self.set_error("Select a folder in the explorer");
                return;
            }
        };
        self.open_in_new_window(&dir);
    }

    pub fn open_with_default_program(&self, path: &Path) {
        let _ = open_with_default_program(path);
    }

    pub fn save_workspace(&mut self) {
        let root = self.file_tree.root.clone();
        let mut settings = WorkspaceSettings::default();
        settings.capture(self);
        self.workspace_settings = settings.clone();
        match settings.save_for(&root) {
            Ok(()) => self.set_info(format!(
                "Window layout saved to {}",
                WorkspaceSettings::path_for(&root).display()
            )),
            Err(err) => self.set_error(format!("Save layout: {err}")),
        }
    }

    pub fn load_workspace(&mut self) {
        let root = self.file_tree.root.clone();
        let settings = WorkspaceSettings::load_for(&root);
        if settings == WorkspaceSettings::default() {
            self.set_info("No saved layout found");
        } else {
            settings.apply(self);
            self.workspace_settings = settings;
            self.set_info("Window layout restored");
        }
    }

    pub fn begin_tree_rename(&mut self) {
        if let Some(entry) = self.file_tree.entries.get(self.file_tree.selected) {
            self.tree_rename = Some((self.file_tree.selected, entry.name.clone()));
        }
    }

    // ------------------------------------------------------------------
    // Tabs
    // ------------------------------------------------------------------

    pub fn push_tab(&mut self, tab: Tab) {
        self.sync_tab_snapshot();
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.focus = Focus::Editor;
        self.completion = None;
    }

    pub fn switch_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.sync_tab_snapshot();
            self.active_tab = index;
            self.focus = Focus::Editor;
            self.completion = None;
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            return;
        }
        if index < self.tabs.len() {
            self.tabs.remove(index);
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
    }

    // ------------------------------------------------------------------
    // Status / Info / Error
    // ------------------------------------------------------------------

    pub fn set_info(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
        self.status_is_error = false;
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
        self.status_is_error = true;
    }

    pub fn clear_status(&mut self) {
        self.status = None;
        self.status_is_error = false;
    }

    // ------------------------------------------------------------------
    // TUI File Picker
    // ------------------------------------------------------------------
    pub fn open_tui_file_picker(&mut self) {
        self.picker = Some(FilePicker {
            mode: crate::app::PickMode::File,
            dir: self.file_tree.root.clone(),
            entries: Vec::new(),
            selected: 0,
            filter: String::new(),
            result: None,
            showing_drives: false,
        });
        self.refresh_picker_entries();
        self.focus = Focus::Dialog;
    }
    pub fn open_tui_folder_picker(&mut self) {
        self.picker = Some(FilePicker {
            mode: crate::app::PickMode::Folder,
            dir: self.file_tree.root.clone(),
            entries: Vec::new(),
            selected: 0,
            filter: String::new(),
            result: None,
            showing_drives: false,
        });
        self.refresh_picker_entries();
        self.focus = Focus::Dialog;
    }
    fn refresh_picker_entries(&mut self) {
        let Some(picker) = self.picker.as_mut() else { return };
        picker.entries.clear();
        if picker.showing_drives {
            // List all available drives A-Z.
            for ch in 'A'..='Z' {
                let drive = format!("{ch}:\\");
                let path = std::path::Path::new(&drive);
                if path.exists() {
                    picker.entries.push((drive.clone(), true));
                }
            }
            picker.selected = 0;
            return;
        }
        let Ok(rd) = std::fs::read_dir(&picker.dir) else {
            picker.entries.push((".. 无法读取目录".to_string(), false));
            return;
        };
        let mut items: Vec<(String, bool)> = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            items.push((name, is_dir));
        }
        items.sort_by(|a, b| {
            match (a.1, b.1) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => a.0.to_lowercase().cmp(&b.0.to_lowercase()),
            }
        });
        picker.entries = items;
        picker.selected = 0;
    }
    pub fn picker_up(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.selected = p.selected.saturating_sub(1);
        }
    }
    pub fn picker_down(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            if p.selected + 1 < p.entries.len() { p.selected += 1; }
        }
    }
    pub fn picker_enter(&mut self) {
        let Some(picker) = self.picker.take() else { return };
        let Some((name, is_dir)) = picker.entries.get(picker.selected) else {
            self.picker = Some(picker); return;
        };
        if picker.showing_drives {
            // Switch to selected drive.
            let path = PathBuf::from(name);
            self.picker = Some(FilePicker { dir: path, showing_drives: false, ..picker });
            self.refresh_picker_entries();
        } else {
            let path = picker.dir.join(name);
            if *is_dir {
                self.picker = Some(FilePicker { dir: path, ..picker });
                self.refresh_picker_entries();
            } else if picker.mode == crate::app::PickMode::File {
                self.picker_result(path);
            }
        }
    }
    pub fn picker_back(&mut self) {
        let Some(picker) = self.picker.as_mut() else { return };
        if picker.showing_drives {
            return; // already at drive list
        }
        if let Some(parent) = picker.dir.parent() {
            picker.dir = parent.to_path_buf();
            self.refresh_picker_entries();
        } else {
            // At drive root (e.g. C:\) → show all drives.
            picker.showing_drives = true;
            self.refresh_picker_entries();
        }
    }
    pub fn picker_confirm(&mut self) {
        let Some(picker) = self.picker.take() else { return };
        self.picker_result(picker.dir);
    }
    pub fn picker_cancel(&mut self) {
        self.picker = None;
        self.focus = self.previous_focus;
        self.set_info("选择已取消");
    }
    fn picker_result(&mut self, path: PathBuf) {
        self.set_info(format!("已选择: {}", path.display()));
        self.focus = self.previous_focus;
        self.picker_result_path = Some(path);
    }
     // ------------------------------------------------------------------
    // Dialogs
    // ------------------------------------------------------------------

    pub fn begin_dialog(&mut self, kind: DialogKind) {
        let input = match kind {
            DialogKind::SaveAs => self.editor
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "untitled.txt".to_string()),
            DialogKind::Settings => {
                self.settings_draft = Some(SettingsDraft::from_config(&self.config));
                String::new()
            }
            _ => String::new(),
        };
        if self.focus != Focus::Dialog {
            self.previous_focus = self.focus;
        }
        self.focus = Focus::Dialog;
        self.completion = None;
        self.palette_open = false;
        self.menu_open = None;
        self.dialog = Some(Dialog {
            kind,
            input,
            selected: 0,
            button: 0,
        });
        self.clear_status();
    }

    pub fn cancel_dialog(&mut self) {
        self.dialog = None;
        self.settings_draft = None;
        self.quit_after_save = false;
        self.focus = self.previous_focus;
        self.set_info("Cancelled");
    }

    pub fn dialog_move(&mut self, delta: isize) {
        if let Some(dialog) = &mut self.dialog {
            if dialog.kind == DialogKind::Settings {
                // Settings dialog uses Up/Down for field navigation
                return;
            }
            let count = dialog.kind.buttons().len() as isize;
            let mut index = dialog.selected as isize + delta;
            if index < 0 {
                index = count - 1;
            } else if index >= count {
                index = 0;
            }
            dialog.selected = index as usize;
        }
    }

    pub fn dialog_input_char(&mut self, c: char) {
        if let Some(dialog) = &mut self.dialog {
            if dialog.kind.is_text() {
                dialog.input.push(c);
            }
        }
    }

    pub fn dialog_backspace(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            if dialog.kind.is_text() {
                dialog.input.pop();
            }
        }
    }

    pub fn dialog_confirm(&mut self) {
        let dialog = match self.dialog.take() {
            Some(dialog) => dialog,
            None => return,
        };
        let selected = dialog.selected;
        let input = dialog.input.clone();
        match dialog.kind {
            DialogKind::Quit => {
                self.dialog = Some(dialog);
                self.activate_dialog_button(selected);
            }
            DialogKind::SaveAs => {
                self.focus = self.previous_focus;
                if selected == 0 {
                    self.save_as(&input);
                } else {
                    self.set_info("Cancelled");
                }
            }
            DialogKind::GotoLine => {
                self.focus = self.previous_focus;
                if selected == 0 {
                    if let Ok(line) = input.trim().parse::<usize>() {
                        self.editor.goto_line(line.max(1));
                        self.set_info(format!("Line {line}"));
                    } else {
                        self.set_error("Invalid line number");
                    }
                } else {
                    self.set_info("Cancelled");
                }
            }
            DialogKind::Settings => {
                self.focus = self.previous_focus;
                let button = dialog.button;
                if button == 0 {
                    self.apply_settings_draft();
                } else if button == 1 {
                    self.set_info("Settings reverted");
                } else {
                    self.set_info("Cancelled");
                }
                self.settings_draft = None;
            }
            DialogKind::ConfirmDelete => {
                self.focus = self.previous_focus;
                if selected == 0 {
                    self.set_info("Delete confirmed");
                } else {
                    self.set_info("Delete cancelled");
                }
            }
        }
    }

    pub fn activate_dialog_button(&mut self, index: usize) {
        let kind = match &self.dialog {
            Some(dialog) => dialog.kind,
            None => return,
        };
        if kind == DialogKind::Quit {
            match index {
                0 => {
                    self.dialog = None;
                    self.quit_after_save = true;
                    self.focus = self.previous_focus;
                    self.save();
                    if !self.editor.modified {
                        self.should_quit = true;
                    }
                }
                1 => {
                    self.dialog = None;
                    self.should_quit = true;
                }
                _ => {
                    self.dialog = None;
                    self.quit_after_save = false;
                    self.focus = self.previous_focus;
                    self.set_info("Quit cancelled");
                }
            }
            return;
        }
        if let Some(dialog) = &mut self.dialog {
            if kind == DialogKind::Settings {
                dialog.button = index;
            } else {
                dialog.selected = index;
            }
        }
        self.dialog_confirm();
    }

    // ------------------------------------------------------------------
    // Settings dialog field editing
    // ------------------------------------------------------------------

    pub fn edit_settings_field(&mut self, index: usize, value: &str) {
        let Some(draft) = self.settings_draft.as_mut() else {
            return;
        };
        match index {
            // Profile fields (0-3)
            0 => draft.profile_endpoint = value.to_string(),
            1 => draft.profile_model = value.to_string(),
            2 => draft.profile_api_key = value.to_string(),
            3 => draft.profile_allow_shell = !value.is_empty() && value != "false",
            // Global config fields (4+)
            4 => draft.shell_command = value.to_string(),
            5 => draft.shell_args = value.to_string(),
            6 => draft.python_command = value.to_string(),
            7 => draft.tab_width = value.to_string(),
            8 => draft.file_tree_width = value.to_string(),
            9 => draft.agent_width = value.to_string(),
            10 => draft.debug_panel_height = value.to_string(),
            11 => draft.theme = value.to_string(),
            12 => draft.ui_bg = value.to_string(),
            13 => draft.ui_fg = value.to_string(),
            14 => draft.ui_accent = value.to_string(),
            15 => draft.ui_accent_alt = value.to_string(),
            16 => draft.ui_selection = value.to_string(),
            17 => draft.ui_panel_bg = value.to_string(),
            18 => draft.ui_border = value.to_string(),
            19 => draft.ui_border_focus = value.to_string(),
            20 => draft.ui_error = value.to_string(),
            21 => draft.ui_warning = value.to_string(),
            22 => draft.ui_success = value.to_string(),
            23 => draft.ui_comment = value.to_string(),
            24 => draft.ui_keyword = value.to_string(),
            25 => draft.ui_string = value.to_string(),
            26 => draft.ui_number = value.to_string(),
            27 => draft.show_hints = !value.is_empty() && value != "false",
            _ => {}
        }
    }

    pub fn set_settings_bool(&mut self, index: usize, on: bool) {
        self.edit_settings_field(index, if on { "true" } else { "false" });
    }

    pub fn toggle_settings_bool(&mut self, index: usize) {
        let Some(draft) = self.settings_draft.as_ref() else {
            return;
        };
        let current = match index {
            3 => draft.profile_allow_shell,
            27 => draft.show_hints,
            _ => return,
        };
        self.set_settings_bool(index, !current);
    }

    /// Write the settings draft back into the live config and rebuild the
    /// theme so colour changes take effect immediately.
    fn apply_settings_draft(&mut self) {
        let Some(draft) = self.settings_draft.clone() else {
            return;
        };
        let mut errors: Vec<String> = Vec::new();

        // Write both the flat keys (README format) and the active profile so
        // either config style stays authoritative after an edit.
        self.config.agent_endpoint = draft.profile_endpoint.trim().to_string();
        self.config.agent_model = draft.profile_model.trim().to_string();
        self.config.agent_api_key = draft.profile_api_key.trim().to_string();
        {
            let profile = self.config.active_profile_mut();
            profile.endpoint = draft.profile_endpoint.trim().to_string();
            profile.default_model = draft.profile_model.trim().to_string();
            profile.api_key = draft.profile_api_key.trim().to_string();
            profile.permissions.allow_shell = draft.profile_allow_shell;
        }

        self.config.shell_command = draft.shell_command.trim().to_string();
        self.config.shell_args = draft.shell_args.trim().to_string();
        self.config.python_command = draft.python_command.trim().to_string();
        self.config.show_hints = draft.show_hints;

        if let Ok(v) = draft.tab_width.trim().parse::<usize>() {
            self.config.tab_width = v.max(1);
        } else {
            errors.push("tab width".to_string());
        }
        if let Ok(v) = draft.file_tree_width.trim().parse::<u16>() {
            self.config.file_tree_width = v.max(10);
        } else {
            errors.push("tree width".to_string());
        }
        if let Ok(v) = draft.agent_width.trim().parse::<u16>() {
            self.config.agent_width = v.max(10);
        } else {
            errors.push("agent width".to_string());
        }
        if let Ok(v) = draft.debug_panel_height.trim().parse::<u16>() {
            self.config.debug_panel_height = v.max(2);
        } else {
            errors.push("dock height".to_string());
        }

        self.config.ui_bg = draft.ui_bg.trim().to_string();
        self.config.ui_fg = draft.ui_fg.trim().to_string();
        self.config.ui_accent = draft.ui_accent.trim().to_string();
        self.config.ui_accent_alt = draft.ui_accent_alt.trim().to_string();
        self.config.ui_selection = draft.ui_selection.trim().to_string();
        self.config.ui_panel_bg = draft.ui_panel_bg.trim().to_string();
        self.config.ui_border = draft.ui_border.trim().to_string();
        self.config.ui_border_focus = draft.ui_border_focus.trim().to_string();
        self.config.ui_error = draft.ui_error.trim().to_string();
        self.config.ui_warning = draft.ui_warning.trim().to_string();
        self.config.ui_success = draft.ui_success.trim().to_string();
        self.config.ui_comment = draft.ui_comment.trim().to_string();
        self.config.ui_keyword = draft.ui_keyword.trim().to_string();
        self.config.ui_string = draft.ui_string.trim().to_string();
        self.config.ui_number = draft.ui_number.trim().to_string();
        self.config.theme = draft.theme.trim().to_string();

        self.theme = Theme::from_config(&self.config.theme, &self.config.ui_colors());
        self.agent.update_profile(&self.config.active_profile());

        if errors.is_empty() {
            self.set_info("Settings saved");
        } else {
            self.set_error(format!(
                "Settings saved (invalid fields kept their old value: {})",
                errors.join(", ")
            ));
        }
    }

    // ------------------------------------------------------------------
    // Profile management helpers
    // ------------------------------------------------------------------

    pub fn cycle_agent_profile(&mut self, delta: isize) {
        if self.config.api_profiles.len() < 2 {
            return;
        }
        let count = self.config.api_profiles.len() as isize;
        let next = (self.config.active_profile as isize + delta).rem_euclid(count) as usize;
        self.config.active_profile = next;
        self.agent.update_profile(&self.config.active_profile());
    }

    fn new_agent_profile_named(&mut self, name: &str) {
        let mut new_profile = crate::config::ApiProfile::default();
        new_profile.name = name.to_string();
        self.config.api_profiles.push(new_profile);
        self.config.active_profile = self.config.api_profiles.len() - 1;
        self.agent.update_profile(&self.config.active_profile());
    }

    fn delete_agent_profile_index(&mut self, idx: usize) -> bool {
        if self.config.api_profiles.len() <= 1 {
            return false;
        }
        if idx >= self.config.api_profiles.len() {
            return false;
        }
        self.config.api_profiles.remove(idx);
        if self.config.active_profile >= self.config.api_profiles.len() {
            self.config.active_profile = self.config.api_profiles.len() - 1;
        }
        self.agent.update_profile(&self.config.active_profile());
        true
    }

    pub fn new_agent_profile(&mut self) {
        let name = format!("Profile {}", self.config.api_profiles.len() + 1);
        self.new_agent_profile_named(&name);
        self.set_info(format!("Created profile {name}"));
    }

    pub fn delete_agent_profile(&mut self) {
        let idx = self.config.active_profile;
        if self.delete_agent_profile_index(idx) {
            self.set_info("Profile deleted");
        } else {
            self.set_error("Cannot delete last profile");
        }
    }

    pub fn new_folder(&mut self) {
        self.file_tree.new_folder();
    }

    pub fn delete_selected_file(&mut self) {
        self.file_tree.delete_selected_file();
    }

    // ------------------------------------------------------------------
    // Agent slash commands
    // ------------------------------------------------------------------

    fn agent_slash_command(&mut self, text: &str) -> Option<Result<String, String>> {
        if !text.starts_with('/') {
            return None;
        }
        let mut parts = text.split_whitespace();
        let command = parts.next()?.to_ascii_lowercase();
        let rest = text[command.len()..].trim();
        Some(match command.as_str() {
            "/help" => Ok(
                "Agent commands:\n  /new [name] · /sessions · /switch <n> · /rename <name> · /clear\n  /set endpoint <url> · /set model <name> · /set key <token> · /set shell on|off\n  /fetch · /profiles · /profile next|prev|new [name]|delete <index>\n  /help"
                    .to_string(),
            ),
            "/new" => {
                let name = if rest.is_empty() {
                    None
                } else {
                    Some(rest.to_string())
                };
                let index = self.agent.new_session(name);
                Ok(format!("Conversation {} started", index + 1))
            }
            "/sessions" => {
                let names = self.agent.session_names();
                let mut out = String::from("Conversations:");
                for (index, name) in names.iter().enumerate() {
                    let marker = if index == self.agent.active_session {
                        " ▸"
                    } else {
                        ""
                    };
                    out.push_str(&format!(" {index}:{name}{marker}"));
                }
                Ok(out)
            }
            "/switch" => match rest.parse::<usize>() {
                Ok(index) => {
                    if index >= self.agent.session_count() {
                        Err(format!("no conversation {index}"))
                    } else {
                        self.agent.switch_session(index);
                        Ok(format!("Switched to conversation {index}"))
                    }
                }
                Err(_) => Err("usage: /switch <index>".to_string()),
            },
            "/rename" => {
                if rest.is_empty() {
                    Err("usage: /rename <name>".to_string())
                } else {
                    self.agent.rename_session(rest);
                    Ok(format!("Renamed to {rest}"))
                }
            }
            "/set" => {
                let mut parts = rest.splitn(2, char::is_whitespace);
                let what = parts.next().unwrap_or("").to_ascii_lowercase();
                let value = parts.next().unwrap_or("").trim().to_string();
                match what.as_str() {
                    "endpoint" => {
                        if value.is_empty() {
                            Err("usage: /set endpoint <url>".to_string())
                        } else {
                            self.agent.profile.endpoint = value.clone();
                            Ok(format!("Profile endpoint set: {value}"))
                        }
                    }
                    "model" => {
                        if value.is_empty() {
                            Err("usage: /set model <name>".to_string())
                        } else {
                            self.agent.profile.default_model = value.clone();
                            Ok(format!("Profile model set: {value}"))
                        }
                    }
                    "key" => {
                        self.agent.profile.api_key = value;
                        Ok("Profile API key updated".to_string())
                    }
                    "shell" => {
                        let on = matches!(value.as_str(), "true" | "1" | "on" | "yes");
                        self.agent.profile.permissions.allow_shell = on;
                        Ok(format!("Profile shell access: {}", if on { "on" } else { "off" }))
                    }
                    other => Err(format!("unknown setting {other} (endpoint, model, key, shell)")),
                }
            }
            "/profiles" => {
                let mut out = String::new();
                for (i, p) in self.config.api_profiles.iter().enumerate() {
                    let active = if i == self.config.active_profile { " *" } else { "" };
                    out.push_str(&format!("\n  {}{} ({})", i + 1, active, p.name));
                }
                Ok(format!("Saved profiles:{out}"))
            }
            "/profile" => {
                let mut parts = rest.split_whitespace();
                let sub = parts.next().unwrap_or("").to_ascii_lowercase();
                match sub.as_str() {
                    "next" => {
                        self.cycle_agent_profile(1);
                        Ok(format!("Switched to profile: {}", self.agent.profile.name))
                    }
                    "prev" => {
                        self.cycle_agent_profile(-1);
                        Ok(format!("Switched to profile: {}", self.agent.profile.name))
                    }
                    "new" => {
                        let default_name = format!("Profile {}", self.config.api_profiles.len() + 1);
                        let name = parts.next().unwrap_or(&default_name);
                        self.new_agent_profile_named(name);
                        Ok(format!("Created profile {name}"))
                    }
                    "delete" => {
                        let idx = parts.next().and_then(|s| s.parse::<usize>().ok());
                        if let Some(idx) = idx {
                            if self.delete_agent_profile_index(idx - 1) {
                                Ok("Profile deleted".to_string())
                            } else {
                                Err("cannot delete last profile".to_string())
                            }
                        } else {
                            Err("usage: /profile delete <index>".to_string())
                        }
                    }
                    other => Err(format!("unknown profile command {other} (next, prev, new, delete)")),
                }
            }
            "/fetch" => {
                if let Err(e) = self.agent.fetch_models() {
                    Err(e)
                } else {
                    Ok("Fetching models...".to_string())
                }
            }
            "/factory" => {
                if rest.is_empty() {
                    Err("usage: /factory <目标描述>".to_string())
                } else {
                    self.factory_start(rest);
                    Ok("工厂批次已排队".to_string())
                }
            }
            "/clear" => {
                self.agent.clear();
                Ok("Conversation cleared".to_string())
            }
            other => Err(format!(
                "unknown command {other}; try /help (or just type a question)"
            )),
        })
    }

    pub fn send_agent_message(&mut self) {
        let text = self.agent.input.trim().to_string();
        if let Some(handled) = self.agent_slash_command(&text) {
            self.agent.input.clear();
            match handled {
                Ok(info) => self.set_info(info),
                Err(err) => self.set_error(format!("Agent: {err}")),
            }
            return;
        }
        // Backend: OpenCode is always the AI engine. The UI mode (chat vs
        // terminal) is controlled separately by F4.
        let exe = self.config.opencode_path.clone();
        match self.agent.send_via_opencode("", &exe) {
            Ok(()) => {
                self.agent_visible = true;
                self.focus = Focus::Agent;
                self.set_info(format!("OpenCode is thinking…"));
            }
            Err(_err) => {
                // Fallback to built-in agent if OpenCode is unavailable.
                let context = self.agent_context();
                match self.agent.send(&context) {
                    Ok(()) => {
                        self.agent_visible = true;
                        self.focus = Focus::Agent;
                        self.set_info("Agent is thinking… (builtin fallback)");
                    }
                    Err(e) => self.set_error(format!("Agent: {e}")),
                }
            }
        }
    }

    fn agent_context(&self) -> String {
        let full = self.editor.rope.to_string();
        let chars: Vec<char> = full.chars().collect();
        let clipped = if chars.len() > 6000 {
            let head: String = chars[..3000].iter().collect();
            let tail: String = chars[chars.len() - 3000..].iter().collect();
            format!("{head}\n... (truncated) ...\n{tail}")
        } else {
            full
        };
        format!(
            "Path: {}\nLanguage: {}\nCursor: line {}, column {}\n\n```\n{}\n```",
            self.path_label(),
            self.language().name(),
            self.editor.cursor_line + 1,
            self.editor.cursor_col + 1,
            clipped
        )
    }

    pub fn insert_agent_reply(&mut self) {
        if let Some(reply) = self.agent.last_reply().cloned() {
            self.focus = Focus::Editor;
            self.editor.insert_str(&reply);
            self.set_info("Inserted agent reply at cursor");
        } else {
            self.set_error("Agent has no reply to insert");
        }
    }

    // ------------------------------------------------------------------
    // LSP (rust-analyzer)
    // ------------------------------------------------------------------

    /// Start the language server on first use and keep it in sync with the
    /// file the user opened. Only Rust files get a server (per config
    /// rust_analyzer_path); opening a non-Rust file closes the document.
    fn ensure_lsp(&mut self, path: &Path) {
        // Pick the server by file extension. Each LspClient wraps exactly one
        // child process, so switching languages shuts the old server down.
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let (language, program, args, label, hint): (String, String, Vec<String>, String, &str) =
            match ext.as_str() {
                "rs" => (
                    "rust".to_string(),
                    self.config.rust_analyzer_path.clone(),
                    Vec::new(),
                    self.config.rust_analyzer_path.clone(),
                    "rustup component add rust-analyzer",
                ),
                "py" => {
                    let cmd = self.config.python_lsp_path.clone();
                    let (program, args) = crate::lsp::split_server_command(&cmd);
                    (
                        "python".to_string(),
                        program.clone(),
                        args,
                        cmd.clone(),
                        "pip install python-lsp-server",
                    )
                }
                _ => return,
            };

        let needs_restart = self
            .lsp
            .as_ref()
            .map(|c| c.language != language)
            .unwrap_or(true);
        if needs_restart {
            // Dropping the old client sends shutdown/exit and kills it.
            self.lsp = None;
            self.lsp_trigger = None;
            match LspClient::start(&self.file_tree.root, &language, &program, &args, &label) {
                Ok(client) => {
                    self.lsp = Some(client);
                    self.set_info(format!("LSP started ({label})"));
                }
                Err(e) => {
                    self.set_error(format!("LSP: {e} ({hint})"));
                    return;
                }
            }
        }
        let uri = crate::lsp::path_to_uri(path);
        let text = self.editor.rope.to_string();
        if let Some(lsp) = self.lsp.as_mut() {
            if lsp.open_uri.as_deref() != Some(uri.as_str()) {
                if let Some(old) = lsp.open_uri.clone() {
                    lsp.did_close(&old);
                }
                lsp.did_open(path, &text);
            }
        }
    }

    /// Elevated embedded shell: host a localhost socket, then type the
    /// launcher command into the PTY (write_line auto-presses Enter). The
    /// launcher pops UAC; the elevated relay connects back. The app itself
    /// stays non-elevated so the UI keeps the pretty terminal styling.
    pub fn kick_off_terminal_elevation(&mut self) {
        if self.elevate_started || self.terminal.is_none() {
            return;
        }
        self.elevate_started = true;
        let token = crate::elevate::generate_token();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let Some(port) = crate::elevate::start_host(token.clone(), cmd_rx, event_tx) else {
            self.set_error("无法打开本地回环端口，跳过提权".to_string());
            return;
        };
        self.elevate_cmd = Some(cmd_tx);
        self.elevate_event = Some(event_rx);
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "terminal-code.exe".to_string());
        let line = crate::elevate::launcher_command(
            Path::new(&exe),
            port,
            &token,
        );
        if let Some(term) = self.terminal.as_mut() {
            term.write_line(&line);
        }
        self.set_info("终端：正在弹出 UAC 请求管理员权限…");
    }
 
    /// Drain one-shot status updates from the elevation host thread.
    pub fn poll_elevate(&mut self) {
        let event = self.elevate_event.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(event) = event {
            match event {
                crate::elevate::ElevateEvent::Connected => {
                    self.set_info("终端：管理员权限 ✓（shell 已提权）");
                }
                crate::elevate::ElevateEvent::Failed(msg) => {
                    self.set_info(format!("终端：普通权限（{msg}）"));
                }
            }
        }
    }
 
    /// True when the agent panel hosts the OpenCode TUI terminal.
    /// Independent from the backend — the user can always toggle between
    /// chat UI (with OpenCode backend) and the raw TUI terminal with F4.
    pub fn opencode_mode(&self) -> bool {
        self.show_tui
    }
 
    /// Spawn the OpenCode TUI terminal for the agent panel, scoped to the
    /// current workspace root. `cmd /c` resolves the npm shim robustly.
    pub fn ensure_agent_terminal(&mut self) {
        if !self.opencode_mode() || self.agent_terminal.is_some() {
            return;
        }
        let root = self.file_tree.root.clone();
        let path = self.config.opencode_path.clone();
        match EmbeddedTerminal::spawn(
            "cmd",
            &["/c".to_string(), path.clone()],
            Some(&root),
        ) {
            Ok(term) => {
                self.agent_terminal = Some(term);
                self.set_info(format!("OpenCode TUI · {}", root.display()));
            }
            Err(e) => self.set_error(format!("OpenCode 启动失败: {e}（npm install -g opencode-ai）")),
        }
    }
 
    /// Forward raw bytes (key sequences) into the OpenCode TUI.
    pub fn agent_terminal_write(&mut self, bytes: &[u8]) {
        if let Some(term) = self.agent_terminal.as_mut() {
            term.write(bytes);
        }
    }
 
    /// Pump the OpenCode TUI terminal (parses PTY output into its screen).
    pub fn poll_agent_terminal(&mut self) {
        if let Some(term) = self.agent_terminal.as_mut() {
            let _ = term.poll();
        }
    }
     /// Ensure the NexOS AI local server (port 8000) is running. Spawns
    /// the Python server and (best-effort) ollama serve if needed.
    pub fn ensure_nexos_server(&mut self) {
        const ENDPOINT: &str = "127.0.0.1:8000";
        if std::net::TcpStream::connect(ENDPOINT).is_ok() {
            return;
        }
        // Start ollama serve (best-effort; ignore if already running).
        if std::process::Command::new("ollama").arg("serve")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        // Spawn the NexOS AI server.
        let server_dir = self.config.nexos_server_dir.clone();
        let script = std::path::Path::new(&server_dir).join("server.py");
        if !script.exists() {
            self.set_error(format!("NexOS AI 服务目录不存在: {server_dir}"));
            return;
        }
        if std::process::Command::new("python")
            .args(["server.py"])
            .current_dir(&server_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            std::thread::sleep(std::time::Duration::from_secs(3));
        } else {
            self.set_error("无法启动 NexOS AI 服务 (python server.py)".to_string());
        }
    }
     /// Resolve the head approval card. On Allow: run the parked tool call
    /// for real and feed the result back to the agent loop.
    pub fn decide_pending(&mut self, decision: crate::sandbox::Decision) {
        let Some(placement) = self.sandbox.lock().unwrap().decide(decision) else {
            return;
        };
        self.approval_diff_view = false;
        // Factory-origin card (no parked agent tool call): resolve the node
        // on the pipeline and mark the board.
        if self.gated_call.is_none() {
            let approved = matches!(
                decision,
                crate::sandbox::Decision::Allow | crate::sandbox::Decision::AllowAll
            );
            if approved {
                if let crate::sandbox::GateOp::WriteFile { path, .. } = &placement.op {
                    let content = self
                        .vfs
                        .lock()
                        .unwrap()
                        .read(path)
                        .unwrap_or_default();
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(path, &content);
                }
            }
            if let Some(board) = self.factory_board.as_mut() {
                let id = placement.origin.clone();
                if approved {
                    board.apply(&crate::orchestrator::FactoryEvent::NodeDone { id: id.clone() });
                } else {
                    board.apply(&crate::orchestrator::FactoryEvent::NodeFailed {
                        id,
                        err: "审批被拒绝".to_string(),
                    });
                }
            }
            if let Some(tx) = self.factory_cmd.as_ref() {
                let _ = tx.send(crate::orchestrator::FactoryCmd::NodeResolved {
                    id: placement.origin.clone(),
                    approved,
                });
            }
            self.set_info(format!(
                "已{} #{}",
                if approved { "批准" } else { "拒绝" },
                placement.id
            ));
            return;
        }
        let Some(call) = self.gated_call.take() else {
            return;
        };
        self.approval_diff_view = false;
        match decision {
            crate::sandbox::Decision::Allow | crate::sandbox::Decision::AllowAll => {
                // Execute for real (gate bypassed for this one pass).
                let result = self.run_gated_tool(&placement, &call);
                let _ = self.agent.continue_with_tool_results(
                    &self.agent_context(),
                    vec![(call.id.clone(), call.name.clone(), result)],
                );
                self.set_info(format!("已批准 #{}", placement.id));
            }
            crate::sandbox::Decision::Deny => {
                let _ = self.agent.continue_with_tool_results(
                    &self.agent_context(),
                    vec![
                        (call.id.clone(), call.name.clone(), "USER DENIED".to_string()),
                    ],
                );
                self.set_info(format!("已拒绝 #{}", placement.id));
            }
        }
    }
 
    /// Execute an approved tool call, bypassing the gate exactly once.
    fn run_gated_tool(
        &mut self,
        placement: &crate::sandbox::Placement,
        _call: &crate::agent::PendingToolCall,
    ) -> String {
        match &placement.op {
            crate::sandbox::GateOp::WriteFile { path, .. } => {
                let content = self
                    .vfs
                    .lock()
                    .unwrap()
                    .read(path)
                    .unwrap_or_default();
                match std::fs::write(path, &content) {
                    Ok(()) => format!("wrote {} ({} bytes)", path.display(), content.len()),
                    Err(e) => format!("Error: {e}"),
                }
            }
            crate::sandbox::GateOp::ShellExec { program, args, cwd } => {
                match std::process::Command::new(program)
                    .args(args)
                    .current_dir(cwd)
                    .output()
                {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        let stderr = String::from_utf8_lossy(&out.stderr);
                        format!(
                            "exit: {}\\n{}{}",
                            out.status.code().unwrap_or(-1),
                            stdout,
                            stderr
                        )
                    }
                    Err(e) => format!("Error: {e}"),
                }
            }
        }
    }
     // ------------------------------------------------------------------
    // Ghost text (幽灵文本)
    // ------------------------------------------------------------------
 
    /// After 700 ms of typing idle at an end-of-line cursor, ask the local
    /// model for the rest of the line and paint it as dim ghost text.
    pub fn poll_ghost(&mut self) {
        if self.focus != Focus::Editor
            || self.completion.is_some()
            || self.dialog.is_some()
            || self.palette_open
        {
            self.ghost = None;
            self.ghost_pending = false;
            return;
        }
        // Drain an in-flight request.
        if self.ghost_pending {
            let arrived = self
                .ghost_rx
                .as_ref()
                .and_then(|rx| rx.try_recv().ok());
            if let Some(result) = arrived {
                self.ghost_pending = false;
                if let Ok(text) = result {
                    let pos = (self.editor.cursor_line, self.editor.cursor_col);
                    let still_there = self.ghost_request_pos == Some(pos);
                    if still_there && !text.trim().is_empty() {
                        self.ghost = Some(crate::app::GhostText {
                            line: pos.0,
                            col: pos.1,
                            text,
                        });
                    }
                }
            }
            return;
        }
        // Trigger: idle at end-of-line, one request per position.
        let Some(last_edit) = self.last_edit_at else {
            return;
        };
        if last_edit.elapsed() < std::time::Duration::from_millis(700) {
            return;
        }
        if self.ghost.is_some() {
            return;
        }
        if self.editor.mode != crate::editor::Mode::Insert {
            return;
        }
        if self.editor.cursor_col != self.editor.line_len(self.editor.cursor_line) {
            return; // ghost only appends at end-of-line
        }
        let pos = (self.editor.cursor_line, self.editor.cursor_col);
        if self.ghost_request_pos == Some(pos) {
            return; // already requested here
        }
        if self.editor.line_len(self.editor.cursor_line) == 0 {
            return; // nothing to continue
        }
        self.ensure_nexos_server();
        self.ghost_pending = true;
        self.ghost_request_pos = Some(pos);
        let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
        self.ghost_rx = Some(rx);
        let endpoint = self.config.nexos_endpoint.clone();
        let model = "modelscope.cn/Qwen/Qwen2.5-0.5B-Instruct-GGUF".to_string();
        let workspace = self.file_tree.root.clone();
        let lang = self.language().name().to_string();
        let line_no = self.editor.cursor_line;
        let line_text = self.editor.line_text(line_no).to_string();
        let prev_text = if line_no > 0 {
            self.editor.line_text(line_no - 1).to_string()
        } else {
            String::new()
        };
        std::thread::spawn(move || {
            let system = "你是行内代码补全引擎。只输出紧接在光标后的代码片段：\n- 不要解释，不要 markdown，不要重复已有文本\n- 最多 3 行，不要包含光标前的内容";
            let prompt = format!(
                "语言: {lang}\n上一行: {prev_text}\n当前行(光标在行尾): {line_text}\n输出当前行的后续部分:"
            );
            let result = crate::agent::Agent::nexos_chat_once_timeout(
                &endpoint, &model, &workspace.to_string_lossy(), system, &prompt, "ghost-inline", 15,
            );
            let _ = tx.send(result);
        });
    }
 
    /// [Tab] on a ghost suggestion: insert it at the cursor.
    pub fn accept_ghost(&mut self) {
        if let Some(g) = self.ghost.take() {
            if g.line == self.editor.cursor_line && g.col == self.editor.cursor_col {
                self.editor.insert_str(&g.text);
                self.set_info("已采纳补全");
            }
        }
    }
     // ------------------------------------------------------------------
    // Terminal Browser (终端浏览器)
    // ------------------------------------------------------------------

    pub fn browser_open(&mut self, url: &str) {
        self.set_info(format!("正在加载 {}…", url));
        let url_owned = url.to_string();
        let (tx, rx) = std::sync::mpsc::channel::<crate::browser::BrowserPage>();
        std::thread::spawn(move || {
            match crate::browser::fetch_text(&url_owned) {
                Ok(text) => {
                    let page = crate::browser::BrowserPage {
                        url: url_owned.clone(),
                        text_lines: text.lines().map(str::to_string).collect(),
                        screenshot: None,
                        status: crate::browser::BrowserStatus::Loaded,
                    };
                    let _ = tx.send(page);
                }
                Err(e) => {
                    let page = crate::browser::BrowserPage {
                        url: url_owned.clone(),
                        text_lines: vec![format!("错误: {e}")],
                        screenshot: None,
                        status: crate::browser::BrowserStatus::Error(e),
                    };
                    let _ = tx.send(page);
                }
            }
        });
        self.browser = Some(crate::browser::BrowserPage {
            url: url.to_string(),
            text_lines: vec!["加载中…".to_string()],
            screenshot: None,
            status: crate::browser::BrowserStatus::Loading,
        });
        self.browser_rx = Some(rx);
    }

    pub fn poll_browser(&mut self) {
        if self.browser_rx.is_none() { return };
        let mut page = None;
        if let Some(rx) = self.browser_rx.as_ref() {
            if let Ok(p) = rx.try_recv() { page = Some(p); }
        }
        if let Some(p) = page {
            self.browser = Some(p);
            self.browser_rx = None;
            self.set_info("页面加载完成");
        }
    }

    // ------------------------------------------------------------------
    // AI factory (Orchestrator-Worker pipeline)
    // ------------------------------------------------------------------
 
    /// Kick off a factory run: ask the orchestrator LLM for a task DAG,
    /// then execute it level-by-level on a background tokio runtime,
    /// streaming board events back through an mpsc channel.
    pub fn factory_start(&mut self, goal: &str) {
        if self.factory_board.is_some() {
            self.set_error("工厂已在运行 — 等待当前批次完成".to_string());
            return;
        }
        self.ensure_nexos_server();
        let endpoint = self.config.nexos_endpoint.clone();
        let model = self.config.nexos_model.clone();
        let workspace = self.file_tree.root.clone();
        let goal = goal.to_string();
        let team = crate::template_engine::default_team();
        let _roles: std::collections::BTreeMap<String, crate::orchestrator::AgentRole> = team
            .agents
            .into_iter()
            .map(|r| (r.name.clone(), r))
            .collect();
        let (tx, rx) = std::sync::mpsc::channel::<crate::orchestrator::FactoryEvent>();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<crate::orchestrator::FactoryCmd>();
        let gate = self.sandbox.clone();
        let vfs = self.vfs.clone();
        let chat_id = format!("factory-{}", std::process::id());
 
        // Phase 1 (planning) runs on a blocking thread; phase 2 (levels +
        // repair loop) runs on a dedicated tokio runtime in the same thread.
        std::thread::spawn(move || {
            let planner_system = crate::orchestrator::ORCHESTRATOR_SYSTEM_PROMPT;
            let plan_prompt = format!(
                "用户目标: {goal}\n工作区: {}\n可用角色: lead, coder, reviewer",
                workspace.to_string_lossy()
            );
            let plan = match crate::agent::Agent::nexos_chat_once(
                &endpoint, &model, &workspace.to_string_lossy(), planner_system, &plan_prompt, &chat_id,
            ) {
                Ok(text) => text,
                Err(e) => {
                    let _ = tx.send(crate::orchestrator::FactoryEvent::Failed(e));
                    return;
                }
            };
            let Some(json) = crate::orchestrator::find_json_array(&plan) else {
                let _ = tx.send(crate::orchestrator::FactoryEvent::Failed(
                    "编排器未返回 JSON 任务树".to_string(),
                ));
                return;
            };
            let mut graph = match crate::orchestrator::task_graph_from_json(&json) {
                Ok(g) => g,
                Err(e) => {
                    let _ = tx.send(crate::orchestrator::FactoryEvent::Failed(e));
                    return;
                }
            };
            let _ = tx.send(crate::orchestrator::FactoryEvent::Started { tasks: graph.len() });
            crate::app::run_factory_pipeline(
                &mut graph, &endpoint, &model, &workspace, &chat_id, &gate, &vfs, &tx, &cmd_rx,
            );
            let _ = tx.send(crate::orchestrator::FactoryEvent::Finished);
        });        self.factory_rx = Some(rx);
        self.factory_cmd = Some(cmd_tx);
        self.show_board = true;
        self.set_info("AI 工厂已启动 — F7 查看任务看板");
    }
 
    /// 双源补全 (P3): fire an async LLM identifier suggestion alongside the
    /// LSP request. Results merge into the open popup via poll (no block).
    fn request_llm_completion_merge(&mut self) {
        self.ensure_nexos_server();
        let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
        self.llm_completion_rx = Some(rx);
        let endpoint = self.config.nexos_endpoint.clone();
        let model = self.config.nexos_model.clone();
        let workspace = self.file_tree.root.clone();
        let lang = self.language().name().to_string();
        let line = self.editor.line_text(self.editor.cursor_line).to_string();
        let prev = if self.editor.cursor_line > 0 {
            self.editor.line_text(self.editor.cursor_line - 1).to_string()
        } else {
            String::new()
        };
        std::thread::spawn(move || {
            let system = "你是补全引擎。根据上下文列出最多 5 个最可能的后续标识符或代码片段，每行一个，不要解释，不要编号，不要 markdown。";
            let prompt = format!("语言: {lang}\n上一行: {prev}\n当前行: {line}");
            let Ok(text) = crate::agent::Agent::nexos_chat_once(
                &endpoint, &model, &workspace.to_string_lossy(), system, &prompt, "completion-merge",
            ) else {
                return;
            };
            let items: Vec<String> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("#"))
                .map(|l| l.trim_start_matches("- ").to_string())
                .take(5)
                .collect();
            let _ = tx.send(items);
        });
    }
 
    /// Merge arrived LLM suggestions into the open completion popup.
    pub fn poll_llm_completion_merge(&mut self) {
        let Some(rx) = self.llm_completion_rx.as_ref() else {
            return;
        };
        let mut items = Vec::new();
        let mut arrived = false;
        while let Ok(list) = rx.try_recv() {
            items = list;
            arrived = true;
        }
        if !arrived {
            return;
        }
        self.llm_completion_rx = None;
        if items.is_empty() {
            return;
        }
        if let Some(comp) = self.completion.as_mut() {
            for item in items {
                if !comp.items.contains(&item) {
                    comp.items.push(item);
                }
            }
        }
    }
     /// Handle the result from the TUI file picker.
    pub fn poll_picker(&mut self) {
        let Some(path) = self.picker_result_path.take() else { return };
        match self.picker.as_ref().map(|p| p.mode) {
            Some(crate::app::PickMode::File) => self.open_path(&path),
            Some(crate::app::PickMode::Folder) => self.open_in_new_window(&path),
            _ => {}
        }
    }
     /// Drain factory events into the board state.
    pub fn poll_factory(&mut self) {
        let Some(rx) = self.factory_rx.as_ref() else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        if events.is_empty() {
            return;
        }
        let mut finished = false;
        if let Some(board) = self.factory_board.as_mut() {
            for event in &events {
                board.apply(event);
                if matches!(
                    event,
                    crate::orchestrator::FactoryEvent::Finished
                        | crate::orchestrator::FactoryEvent::Failed(_)
                ) {
                    finished = true;
                }
            }
        }
        if finished {
            self.factory_rx = None;
            self.factory_cmd = None;
            self.set_info("AI 工厂批次完成 — 审批卡片处理完毕后落盘");
        }
    }
     /// Forward the embedded-terminal size to the elevated relay.
    pub fn elevate_resize(&mut self, cols: u16, rows: u16) {
        if let Some(tx) = self.elevate_cmd.as_ref() {
            let _ = tx.send(crate::elevate::ElevateCmd::Resize(cols, rows));
        }
    }
     /// Tell the server the open document went away (non-Rust file opened).
    fn lsp_close_file(&mut self) {
        if let Some(lsp) = self.lsp.as_mut() {
            if let Some(old) = lsp.open_uri.take() {
                lsp.did_close(&old);
            }
        }
    }

    /// Push the current buffer to the server (full-text sync) and fire a
    /// completion request at the cursor. Called from Ctrl+Space when an LSP
    /// session is live; the response lands via poll_lsp().
    fn lsp_request_completion(&mut self) {
        let Some(path) = self.editor.path.clone() else {
            return;
        };
        let text = self.editor.rope.to_string();
        let line = self.editor.cursor_line as u32;
        let line_text = self.editor.line_text(self.editor.cursor_line).to_string();
        let character =
            crate::lsp::char_col_to_utf16(&line_text, self.editor.cursor_col);
        let (start_col, _prefix) = self.editor.current_prefix();
        if let Some(lsp) = self.lsp.as_mut() {
            lsp.did_change(&text);
            lsp.request_completion(&path, line, character);
            self.lsp_trigger = Some((self.editor.cursor_line, start_col));
        }
    }

    /// Drain finished LSP responses. When a completion reply arrives it fills
    /// the same popup the word-scan completion uses.
    pub fn poll_lsp(&mut self) {
        if self.lsp.is_none() {
            return;
        }
        if !self.lsp.as_mut().unwrap().is_alive() {
            self.lsp = None;
            self.lsp_trigger = None;
            self.set_error("rust-analyzer exited; falling back to word completion".to_string());
            return;
        }
        let Some(items) = self.lsp.as_mut().unwrap().poll_completion() else {
            return;
        };
        let Some((line, start_col)) = self.lsp_trigger.take() else {
            return;
        };
        match items {
            Ok(items) => {
                if items.is_empty() {
                    self.set_info("LSP: no completions".to_string());
                    return;
                }
                let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
                self.completion = Some(Completion {
                    items: labels,
                    selected: 0,
                    start_col,
                    line,
                    anchor_x: 0,
                    anchor_y: 0,
                    scroll: 0,
                });
            }
            Err(e) => self.set_error(format!("LSP error: {e}")),
        }
    }

    // ------------------------------------------------------------------
    // Save / Save As
    // ------------------------------------------------------------------

    pub fn save(&mut self) -> bool {
        if let Some(path) = self.editor.path.clone() {
            match self.editor.save() {
                Ok(()) => {
                    self.sync_tab_snapshot();
                    self.set_info(format!("Saved {}", path.display()));
                    true
                }
                Err(err) => {
                    self.set_error(format!("Save failed: {err}"));
                    false
                }
            }
        } else {
            // Untitled buffer: open the Save As dialog instead of a native picker.
            self.begin_dialog(DialogKind::SaveAs);
            false
        }
    }

    /// Save to an explicit path. An empty `path` opens the Save As dialog.
    pub fn save_as(&mut self, path: &str) -> bool {
        if path.is_empty() {
            self.begin_dialog(DialogKind::SaveAs);
            return false;
        }
        let path = PathBuf::from(path);
        match self.editor.save_as(&path) {
            Ok(()) => {
                self.sync_tab_snapshot();
                self.set_info(format!("Saved as {}", path.display()));
                true
            }
            Err(err) => {
                self.set_error(format!("Save failed: {err}"));
                false
            }
        }
    }

    // ------------------------------------------------------------------
    // Theme
    // ------------------------------------------------------------------

    pub fn toggle_theme(&mut self) {
        let new_theme = match self.config.theme.as_str() {
            "dark" => "light",
            "light" => "dark",
            _ => "dark",
        };
        self.config.theme = new_theme.to_string();
        self.theme = Theme::from_config(&self.config.theme, &self.config.ui_colors());
        self.set_info(format!("Theme: {new_theme}"));
    }

    // ------------------------------------------------------------------
    // Agent tool execution with permission checks
    // ------------------------------------------------------------------

    fn execute_tool(&mut self, call: crate::agent::PendingToolCall) -> Result<String, String> {
        use crate::config::check_path_permission;

        let args: serde_json::Value = serde_json::from_str(&call.args.to_string())
            .map_err(|e| format!("invalid tool arguments: {e}"))?;

        // ── SecurityGate (三道闸门) ─────────────────────────────────────
        // Side-effectful tools are intercepted: the op becomes an approval
        // card, the tool call is parked, and the agent loop pauses until a
        // human presses [Y]/[N].
        if self.config.security_gate
            && matches!(call.name.as_str(), "write_file" | "shell")
        {
            let gate_op = match call.name.as_str() {
                "write_file" => {
                    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
                    let old = std::fs::read_to_string(path).ok();
                    let diff = crate::sandbox::unified_diff(old.as_deref(), content, 14);
                    let gate_op = crate::sandbox::GateOp::WriteFile {
                        path: PathBuf::from(path),
                        old,
                        new: content.to_string(),
                    };
                    (gate_op, Some(diff))
                }
                _ => (
                    crate::sandbox::GateOp::ShellExec {
                        program: args
                            .get("command")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        args: args
                            .get("args")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        cwd: self.file_tree.root.clone(),
                    },
                    None,
                )
            };
            let (gate_op, diff) = gate_op;
            self.sandbox
                .lock()
                .unwrap()
                .request(gate_op, "builtin-agent", diff);
            self.gated_call = Some(call);
            return Ok("⏸ 已提交审批 — 在弹出的卡片上按 [Y] 允许 / [N] 拒绝后继续".to_string());
        }

        match call.name.as_str() {
            "read_file" => {
                let path = args.get("path").and_then(|v| v.as_str()).ok_or("missing path")?;
                let workspace_root = &self.file_tree.root;
                check_path_permission(Path::new(path), workspace_root, false, &self.agent.profile.permissions)?;
                std::fs::read_to_string(path).map_err(|e| e.to_string())
            }
            "write_file" => {
                let path = args.get("path").and_then(|v| v.as_str()).ok_or("missing path")?;
                let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let workspace_root = &self.file_tree.root;
                check_path_permission(Path::new(path), workspace_root, true, &self.agent.profile.permissions)?;
                std::fs::write(path, content).map_err(|e| e.to_string())?;
                Ok(format!("Wrote {}", path))
            }
            "list_dir" => {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
                let workspace_root = &self.file_tree.root;
                check_path_permission(Path::new(path), workspace_root, false, &self.agent.profile.permissions)?;
                let entries = std::fs::read_dir(path).map_err(|e| e.to_string())?;
                let mut out = String::new();
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    out.push_str(&format!("{}{}\n", name, if is_dir { "/" } else { "" }));
                }
                Ok(out)
            }
            "shell" => {
                if !self.agent.profile.permissions.allow_shell {
                    return Err("Shell access denied by profile".to_string());
                }
                let cmd = args.get("command").and_then(|v| v.as_str()).ok_or("missing command")?;
                let args_vec: Vec<&str> = args
                    .get("args")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                    .unwrap_or_default();
                let output = std::process::Command::new(cmd)
                    .args(&args_vec)
                    .output()
                    .map_err(|e| e.to_string())?;
                let mut out = String::new();
                out.push_str(&String::from_utf8_lossy(&output.stdout));
                out.push_str(&String::from_utf8_lossy(&output.stderr));
                Ok(out)
            }
            "screenshot" => {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("screenshot.png");
                let full = self.file_tree.root.join(path);
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &format!(
                        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object System.Drawing.Bitmap($b.Width,$b.Height); $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $bmp.Save('{}'); $g.Dispose(); $bmp.Dispose()", full.display())
                    ]).output().map_err(|e| e.to_string())?;
                Ok(format!("Screenshot saved to {}", full.display()))
            }
            "mouse_click" => {
                let x = args.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let y = args.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let button = args.get("button").and_then(|v| v.as_str()).unwrap_or("left");
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &format!(
                        "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Cursor]::Position=New-Object System.Drawing.Point({},{}); Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern void mouse_event(uint a,uint b,uint c,uint d,UIntPtr e);' -Name ME -PassThru | Out-Null; [ME]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [ME]::mouse_event(4,0,0,0,[UIntPtr]::Zero)", x, y)
                    ]).output().map_err(|e| e.to_string())?;
                Ok(format!("Clicked {} at ({},{})", button, x, y))
            }
            "keyboard_type" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &format!(
                        "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{}')", text.replace("'", "''")
                    )]).output().map_err(|e| e.to_string())?;
                Ok(format!("Typed: {}", text))
            }
            "keyboard_key" => {
                let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &format!(
                        "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{}')", key.replace("+", "{+}").replace("^", "{^}").replace("%", "{%}")
                    )]).output().map_err(|e| e.to_string())?;
                Ok(format!("Pressed key: {}", key))
            }
            "start_process" => {
                let cmd = args.get("command").and_then(|v| v.as_str()).ok_or("missing command")?;
                let cmd_args: Vec<String> = args.get("args").and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                let wd = args.get("working_dir").and_then(|v| v.as_str())
                    .map(|s| self.file_tree.root.join(s))
                    .unwrap_or_else(|| self.file_tree.root.clone());
                let child = std::process::Command::new(cmd).args(&cmd_args).current_dir(&wd)
                    .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
                    .spawn().map_err(|e| e.to_string())?;
                Ok(format!("Started {} (PID {})", cmd, child.id()))
            }
            "list_processes" => {
                let filter = args.get("filter").and_then(|v| v.as_str()).unwrap_or("");
                let out = std::process::Command::new("tasklist")
                    .args(["/FO", "CSV", "/NH"]).output().map_err(|e| e.to_string())?;
                let text = String::from_utf8_lossy(&out.stdout);
                let lines: Vec<&str> = text.lines()
                    .filter(|l| l.to_lowercase().contains(&filter.to_lowercase()))
                    .collect();
                Ok(lines.iter().take(30).map(|l| l.to_string()).collect::<Vec<_>>().join("\n"))
            }
            "kill_process" => {
                let pid = args.get("pid").and_then(|v| v.as_i64()).ok_or("missing pid")? as u32;
                std::process::Command::new("taskkill").args(["/F", "/PID", &pid.to_string()])
                    .output().map_err(|e| e.to_string())?;
                Ok(format!("Killed process {}", pid))
            }
            "get_clipboard" => {
                let out = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", "Get-Clipboard"])
                    .output().map_err(|e| e.to_string())?;
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            }
            "set_clipboard" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &format!("Set-Clipboard -Value '{}'", text.replace("'", "''"))])
                    .output().map_err(|e| e.to_string())?;
                Ok("Clipboard set".to_string())
            }
            "grep" => {
                let pattern = args.get("pattern").and_then(|v| v.as_str()).ok_or("missing pattern")?;
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
                let workspace_root = &self.file_tree.root;
                check_path_permission(Path::new(path), workspace_root, false, &self.agent.profile.permissions)?;
                let output = std::process::Command::new("rg")
                    .args(["--no-heading", "--line-number", pattern, path])
                    .output()
                    .map_err(|e| e.to_string())?;
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            }
            _ => Err(format!("unknown tool: {}", call.name)),
        }
    }

    /// Poll the agent's response channel and handle tool calls with permission checks.
    pub fn poll_agent(&mut self) {
        // Poll for model fetch results
        if let Some(model_result) = self.agent.poll_models() {
            match model_result {
                Ok(models) => {
                    self.set_info(format!("Fetched {} models", models.len()));
                }
                Err(err) => self.set_error(format!("Model fetch failed: {err}")),
            }
        }

        // Drive the agent's own state machine (`poll_raw`): it decodes
        // replies — plain text from the OpenCode backend, message objects
        // with tool_calls from the builtin backend — stores assistant
        // messages, and flips the state back to Idle. Draining the raw
        // channel here instead left the agent stuck in Thinking: OpenCode
        // string replies were misread as tool-call payloads, the state was
        // never reset, and every follow-up failed with "agent is busy".
        while let Some(result) = self.agent.poll_raw() {
            match result {
                Ok(Some(tool_calls_value)) => {
                    // Tool calls requested
                    let tool_calls: Vec<crate::agent::PendingToolCall> =
                        crate::agent::extract_tool_calls(&tool_calls_value);
                    let mut results = Vec::new();
                    for call in tool_calls {
                        let call_id = call.id.clone();
                        let call_name = call.name.clone();
                        let result = self.execute_tool(call);
                        results.push((call_id, call_name, result.unwrap_or_else(|e| format!("Error: {e}"))));
                    }
                    if results.is_empty() {
                        // Decoded reply carried no executable calls.
                        self.set_info("Agent replied".to_string());
                        continue;
                    }
                    if let Err(e) = self.agent.continue_with_tool_results(&self.agent_context(), results) {
                        self.set_error(format!("Agent continue failed: {e}"));
                    }
                }
                Ok(None) => {
                    // Plain text reply
                    // The reply is already stored in the session by the agent
                    self.set_info("Agent replied".to_string());
                }
                Err(err) => {
                    self.set_error(format!("Agent error: {err}"));
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Mouse handling
    // ------------------------------------------------------------------

    pub fn handle_mouse(&mut self, event: crossterm::event::MouseEvent) {
        use crossterm::event::{MouseButton, MouseEventKind};

        let (x, y) = (event.column as f32, event.row as f32);

        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.on_left_click(x, y);
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.dragging_editor = false;
                self.dragging_markdown = false;
                self.dragging_term = false;
                self.dragging_sash = None;
                self.drag_start_px = None;
                self.drag_start_pos = None;
                self.drag_start_sash = None;
                self.markdown_anchor = None;
                // Terminal selection survives the release so Copy can grab it.
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(sash) = self.dragging_sash {
                    self.drag_sash(sash, x);
                } else if self.dragging_editor {
                    self.drag_editor_cursor(x, y);
                } else if self.dragging_markdown {
                    self.drag_markdown_selection(x, y);
                } else if self.dragging_term {
                    // Extend the terminal selection to the drag head.
                    if let Some((anchor, _)) = self.term_selection {
                        self.term_selection = Some((anchor, (x as u16, y as u16)));
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.on_right_click(x, y);
            }
            MouseEventKind::ScrollUp => {
                self.on_wheel(x, y, -1);
            }
            MouseEventKind::ScrollDown => {
                self.on_wheel(x, y, 1);
            }
            MouseEventKind::Moved => {
                self.hover = self.hit_test(x, y);
            }
            _ => {}
        }
    }

    fn on_left_click(&mut self, x: f32, y: f32) {
        // Handle dropdown menu open state: if menu is open and click is outside dropdown, close it
        if let Some(_menu) = self.menu_open {
            if let Some(dropdown_rect) = self.layout.dropdown {
                if !dropdown_rect.contains(Position::new(x as u16, y as u16)) {
                    // Click outside dropdown - close menu and don't process click further
                    self.menu_open = None;
                    // Don't process the click further - let it fall through to normal handling
                    // But we need to re-check hit_test after closing menu
                    self.hover = self.hit_test(x, y);
                } else {
                    // Click inside dropdown - let the normal on_left_click handle it via HoverTarget::DropdownItem
                    // Don't return here, let normal processing continue
                }
            } else {
                // Menu was open but no dropdown rect - close it
                self.menu_open = None;
                self.hover = self.hit_test(x, y);
            }
        }

        let hover = self.hit_test(x, y);
        self.hover = hover;

        // Sash dragging
        if let HoverTarget::SashTree = hover {
            self.dragging_sash = Some(SashKind::Tree);
            self.drag_start_px = Some((x, y));
            self.drag_start_sash = self.sash_tree;
            return;
        }
        if let HoverTarget::SashAgent = hover {
            self.dragging_sash = Some(SashKind::Agent);
            self.drag_start_px = Some((x, y));
            self.drag_start_sash = self.sash_agent;
            return;
        }
        if let HoverTarget::SashDock = hover {
            self.dragging_sash = Some(SashKind::Dock);
            self.drag_start_px = Some((x, y));
            self.drag_start_sash = self.sash_dock;
            return;
        }

        // Tab bar
        if let HoverTarget::TabBar(idx) = hover {
            if idx < self.tabs.len() {
                self.switch_tab(idx);
            }
            return;
        }
        if let HoverTarget::CloseTab(idx) = hover {
            if idx < self.tabs.len() {
                self.close_tab(idx);
            }
            return;
        }

        // Settings dialog field rows
        if self.focus == Focus::Dialog {
            if let Some(dialog) = &mut self.dialog {
                if dialog.kind == DialogKind::Settings {
                    for (rect, field_idx) in &self.layout.dialog_settings_fields {
                        if rect.contains(Position::new(x as u16, y as u16)) {
                            dialog.selected = *field_idx;
                            return;
                        }
                    }
                }
            }
        }

        // Focus switching
        match hover {
            HoverTarget::Tree => {
                self.focus = Focus::FileTree;
                self.dragging_editor = false;
                // Click a row: select it, toggle a directory, open a file.
                if let Some(rows_rect) = self.layout.tree_rows {
                    if y >= rows_rect.y as f32 {
                        let visible = (y - rows_rect.y as f32) as usize;
                        if let Some(index) = self.file_tree.row_at(visible) {
                            if let Some(path) = self.file_tree.activate_index(index) {
                                self.open_path(&path);
                            }
                        }
                    }
                }
            }
            HoverTarget::Editor => {
                self.focus = Focus::Editor;
                if let Some((line, col)) = self.editor_click_pos(x, y) {
                    self.editor.set_cursor_click(line, col);
                    self.editor.selection_anchor = Some((line, col));
                    self.drag_start_pos = Some((line, col));
                }
                self.drag_start_px = Some((x, y));
                self.dragging_editor = true;
            }
            HoverTarget::Agent => {
                self.focus = Focus::Agent;
                self.dragging_editor = false;
            }
            HoverTarget::Terminal => {
                // Focus the PTY and start a text selection at the click point.
                self.focus = Focus::Terminal;
                self.dragging_editor = false;
                self.term_selection = Some(((x as u16, y as u16), (x as u16, y as u16)));
                self.drag_start_px = Some((x, y));
                self.dragging_term = true;
            }
            HoverTarget::None => {}
            _ => {}
        }

        // Button clicks
        match hover {
            HoverTarget::AgentButton(idx) => {
                match idx {
                    0 => self.send_agent_message(),      // Send
                    1 => { self.agent.clear(); self.set_info("Agent cleared".to_string()); },  // Clear
                    2 => self.insert_agent_reply(),      // Insert
                    _ => {}
                }
                return;
            }
            HoverTarget::DebugButton(btn) => {
                self.debug_button(btn);
                return;
            }
            HoverTarget::DialogButton(idx) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.button = idx;
                }
                self.activate_dialog_button(idx);
                return;
            }
            HoverTarget::DockTab(tab) => {
                // 0 = Debug, 1 = Terminal (render order in render_dock).
                self.dock_tab = if tab == 0 { DockTab::Debug } else { DockTab::Terminal };
                self.focus = match self.dock_tab {
                    DockTab::Terminal => Focus::Terminal,
                    DockTab::Debug => self.focus,
                };
                self.ensure_terminal();
                return;
            }
            HoverTarget::PreviewButton => {
                self.toggle_preview();
                return;
            }
            HoverTarget::Toolbar(idx) => {
                if idx < self.layout.toolbar_buttons.len() {
                    let (_, cmd) = &self.layout.toolbar_buttons[idx];
                    crate::commands::execute(self, *cmd);
                }
                return;
            }
            HoverTarget::Menu(idx) => {
                if idx < self.layout.menu_items.len() {
                    let (_, menu) = &self.layout.menu_items[idx];
                    // Toggle: clicking the same menu again closes the dropdown.
                    if self.menu_open == Some(*menu) {
                        self.menu_open = None;
                    } else {
                        self.menu_open = Some(*menu);
                    }
                }
                return;
            }
            HoverTarget::DropdownItem(idx) => {
                if let Some(menu) = self.menu_open {
                    let items = crate::commands::menu_items(menu);
                    if idx < items.len() {
                        crate::commands::execute(self, items[idx].command);
                    }
                }
                self.menu_open = None;
                return;
            }
            _ => {}
        }
        // Rename lives on F2 / the tree context menu (see README); a
        // double-click would race with the single-click open/toggle above.
    }

    fn on_right_click(&mut self, x: f32, y: f32) {
        let hover = self.hit_test(x, y);
        let mut items = Vec::new();

        match hover {
            HoverTarget::Tree => {
                items.push(("New File".to_string(), Command::NewFile));
                items.push(("New Folder".to_string(), Command::NewFolder));
                items.push(("Rename".to_string(), Command::Rename));
                items.push(("Delete".to_string(), Command::Delete));
                items.push(("Open in New Window".to_string(), Command::OpenInNewWindow));
            }
            HoverTarget::Editor => {
                items.push(("Copy".to_string(), Command::Copy));
                items.push(("Cut".to_string(), Command::Cut));
                items.push(("Paste".to_string(), Command::Paste));
            }
            HoverTarget::Agent => {
                items.push(("Copy".to_string(), Command::Copy));
                items.push(("Paste".to_string(), Command::Paste));
            }
            HoverTarget::Terminal => {
                items.push(("Copy Selection".to_string(), Command::Copy));
                items.push(("Paste".to_string(), Command::Paste));
                // Right-click focuses the PTY too, like a real terminal.
                self.focus = Focus::Terminal;
            }
            _ => return,
        }

        if !items.is_empty() {
            self.context_menu = Some(ContextMenu {
                items,
                position: (x, y),
            });
        }
    }

    fn on_wheel(&mut self, x: f32, y: f32, delta: i32) {
        // Scroll events carry a position; hit-test it directly instead of
        // relying on the last hover (which may be stale or None).
        match self.hit_test(x, y) {
            HoverTarget::Tree => {
                // README: the wheel moves the selection; ensure_visible keeps
                // the viewport following it, so a plain viewport scroll would
                // just snap back.
                if delta < 0 {
                    self.file_tree.move_down();
                    self.file_tree.move_down();
                    self.file_tree.move_down();
                } else {
                    self.file_tree.move_up();
                    self.file_tree.move_up();
                    self.file_tree.move_up();
                }
            }
            HoverTarget::Editor => {
                if delta < 0 {
                    self.editor.scroll_up(3);
                } else {
                    self.editor.scroll_down(3);
                }
            }
            HoverTarget::Agent => {
                if self.opencode_mode() {
                    // Wheel over the OpenCode TUI: scroll its history via
                    // Shift+PageUp / Shift+PageDown sequences.
                    let seq: &[u8] = if delta < 0 { b"\x1b[5;2~" } else { b"\x1b[6;2~" };
                    self.agent_terminal_write(seq);
                } else if delta < 0 {
                    self.agent.scroll_down(3);
                } else {
                    self.agent.scroll_up(3);
                }
            }
            HoverTarget::Terminal => {
                // README: the terminal has no independent scrollback UI; the
                // wheel is forwarded to the PTY as PageUp / PageDown.
                let seq: &[u8] = if delta < 0 { b"\x1b[5~" } else { b"\x1b[6~" };
                self.terminal_write(seq);
            }
            _ => {}
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> HoverTarget {
        // Overlays are drawn last and sit on top of everything (including the
        // toolbar row, which a dropdown overlaps), so test them first.
        let pos = Position::new(x as u16, y as u16);
        if self.menu_open.is_some() {
            for (idx, (rect, _)) in self.layout.dropdown_items.iter().enumerate() {
                if rect.contains(pos) {
                    return HoverTarget::DropdownItem(idx);
                }
            }
        }
        for (idx, (rect, _)) in self.layout.context_items.iter().enumerate() {
            if rect.contains(pos) {
                return HoverTarget::ContextItem(idx);
            }
        }
        if self.completion.is_some() {
            for (idx, rect) in self.layout.completion_items.iter().enumerate() {
                if rect.contains(pos) {
                    return HoverTarget::CompletionRow(idx);
                }
            }
        }
        if self.palette_open {
            for (idx, (rect, _)) in self.layout.palette_items.iter().enumerate() {
                if rect.contains(pos) {
                    return HoverTarget::PaletteRow(idx);
                }
            }
        }
        if self.dialog.is_some() {
            for (idx, (rect, _)) in self.layout.dialog_buttons.iter().enumerate() {
                if rect.contains(pos) {
                    return HoverTarget::DialogButton(idx);
                }
            }
            for (rect, _field_idx) in &self.layout.dialog_settings_fields {
                if rect.contains(pos) {
                    // Settings field rows are handled directly in
                    // on_left_click; surface None so the panel checks below
                    // don't swallow the click.
                    return HoverTarget::None;
                }
            }
        }

        // Check sashes
        if let Some(rect) = self.layout.sash_tree {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashTree;
            }
        }
        if let Some(rect) = self.layout.sash_agent {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashAgent;
            }
        }
        if let Some(rect) = self.layout.sash_dock {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashDock;
            }
        }

        // Check tab bar
        if let Some(rect) = self.layout.tab_bar {
            if rect.contains(Position::new(x as u16, y as u16)) {
                let tab_width = rect.width as f32 / self.tabs.len().max(1) as f32;
                let idx = ((x - rect.x as f32) / tab_width) as usize;
                let tab_rect_x = rect.x as f32 + idx as f32 * tab_width;
                let close_rect = Rect::new(
                    (tab_rect_x + tab_width - 16.0) as u16,
                    rect.y,
                    16,
                    rect.height,
                );
                if close_rect.contains(Position::new(x as u16, y as u16)) {
                    return HoverTarget::CloseTab(idx);
                }
                return HoverTarget::TabBar(idx);
            }
        }

        // Check toolbar buttons (before panels)
        for (idx, (rect, _)) in self.layout.toolbar_buttons.iter().enumerate() {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::Toolbar(idx);
            }
        }

        // Check agent buttons
        for (idx, (rect, _)) in self.layout.agent_buttons.iter().enumerate() {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::AgentButton(idx);
            }
        }

        // Check debug buttons
        for (rect, button) in &self.layout.debug_buttons {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::DebugButton(*button);
            }
        }

        // Check menu items
        for (idx, (rect, _)) in self.layout.menu_items.iter().enumerate() {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::Menu(idx);
            }
        }

        // Check preview button
        if let Some(rect) = self.layout.preview_button {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::PreviewButton;
            }
        }

        // Check tab close buttons
        for (rect, idx) in &self.layout.tab_close {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::CloseTab(*idx);
            }
        }

        // Check bottom-dock tab labels (Terminal | Debug).
        for (rect, tab) in &self.layout.dock_tabs {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::DockTab(*tab);
            }
        }

        // Check panels (AFTER buttons)
        if self.tree_visible {
            if let Some(rect) = self.layout.tree {
                if rect.contains(Position::new(x as u16, y as u16)) {
                    return HoverTarget::Tree;
                }
            }
        }
        if let Some(rect) = self.layout.editor {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::Editor;
            }
        }
        if self.agent_visible {
            if let Some(rect) = self.layout.agent {
                if rect.contains(Position::new(x as u16, y as u16)) {
                    return HoverTarget::Agent;
                }
            }
        }
        if self.dock_visible {
            if let Some(rect) = self.layout.term {
                if rect.contains(Position::new(x as u16, y as u16)) {
                    return HoverTarget::Terminal;
                }
            }
            if let Some(rect) = self.layout.debug_panel {
                if rect.contains(Position::new(x as u16, y as u16)) {
                    // Dock buttons are matched earlier; the body is inert.
                    return HoverTarget::None;
                }
            }
        }

        // Check tab bar
        if let Some(rect) = self.layout.tab_bar {
            if rect.contains(Position::new(x as u16, y as u16)) {
                let tab_width = rect.width as f32 / self.tabs.len().max(1) as f32;
                let idx = ((x - rect.x as f32) / tab_width) as usize;
                let tab_rect_x = rect.x as f32 + idx as f32 * tab_width;
                let close_rect = Rect::new(
                    (tab_rect_x + tab_width - 16.0) as u16,
                    rect.y,
                    16,
                    rect.height,
                );
                if close_rect.contains(Position::new(x as u16, y as u16)) {
                    return HoverTarget::CloseTab(idx);
                }
                return HoverTarget::TabBar(idx);
            }
        }

        // Check sashes (after panels, they're between panels)
        if let Some(rect) = self.layout.sash_tree {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashTree;
            }
        }
        if let Some(rect) = self.layout.sash_agent {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashAgent;
            }
        }
        if let Some(rect) = self.layout.sash_dock {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::SashDock;
            }
        }

        // Check preview button
        if let Some(rect) = self.layout.preview_button {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::PreviewButton;
            }
        }

        // Check context menu rect
        if let Some(rect) = self.layout.context_menu {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::ContextItem(0);
            }
        }

        // Check tab close buttons
        for (rect, idx) in &self.layout.tab_close {
            if rect.contains(Position::new(x as u16, y as u16)) {
                return HoverTarget::CloseTab(*idx);
            }
        }

        HoverTarget::None
    }

    fn drag_editor_cursor(&mut self, x: f32, y: f32) {
        let Some(start) = self.drag_start_pos else {
            return;
        };
        // Check drag threshold (2 pixels Manhattan)
        let dx = (x - self.drag_start_px.unwrap_or((x, y)).0).abs() as usize;
        let dy = (y - self.drag_start_px.unwrap_or((x, y)).1).abs() as usize;
        if dx + dy >= 2 {
            // Move the cursor while keeping the click anchor so a real drag
            // extends the selection across lines.
            if let Some((line, col)) = self.editor_click_pos(x, y) {
                self.editor.cursor_line = line.min(self.editor.line_count().saturating_sub(1));
                self.editor.cursor_col = col.min(self.editor.line_len(self.editor.cursor_line));
                self.editor.free_scroll = false;
                self.markdown_anchor = Some(start);
                self.markdown_selection = Some((start, (self.editor.cursor_line, self.editor.cursor_col)));
            }
        }
    }

    fn drag_markdown_selection(&mut self, x: f32, y: f32) {
        if let Some(anchor) = self.markdown_anchor {
            let pos = self.markdown_position(x, y);
            self.markdown_selection = Some((anchor, pos));
        }
    }

    fn editor_click_pos(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let rect = self.layout.editor_text?;
        // The viewport is scrolled: the top visible row is scroll_y and the
        // left visible column is scroll_x. Mouse coords are viewport-relative
        // and must be offset before mapping into the document.
        let line = self.editor.scroll_y + (y - rect.y as f32).max(0.0) as usize;
        // Clamp to the last buffer line: clicking below the text must not
        // index past the end of the Rope (ropey panics on out-of-range lines).
        let line = line.min(self.editor.line_count().saturating_sub(1));
        let display_col =
            self.editor.scroll_x + (x - rect.x as f32).max(0.0) as usize;
        let tab_width = self.config.tab_width.max(1);
        let char_col = self.editor.char_col_from_display(line, display_col, tab_width);
        // char_col_from_display walks past the trailing newline (zero width),
        // so clamp to the real line length before returning.
        Some((line, char_col.min(self.editor.line_len(line))))
    }

    fn markdown_position(&self, x: f32, y: f32) -> (usize, usize) {
        self.editor_click_pos(x, y).unwrap_or((0, 0))
    }

    fn drag_sash(&mut self, sash: SashKind, x: f32) {
        let start_x = self.drag_start_px.unwrap_or((x, 0.0)).0;
        let delta = x - start_x;
        // Apply the delta to the size captured at drag start — never to the
        // already-moved value, or the strip keeps drifting in one direction.
        let start_val = self.drag_start_sash.unwrap_or(0.0);
        match sash {
            // Tree sash sits to the right of the tree: dragging right widens
            // the tree, so the strip follows the mouse.
            SashKind::Tree => {
                let new = (start_val + delta).clamp(10.0, 80.0);
                self.sash_tree = Some(new);
            }
            // Agent sash sits to the LEFT of the agent panel: widening the
            // panel moves the strip leftwards. Invert the delta so the strip
            // tracks the mouse like the tree sash does.
            SashKind::Agent => {
                let new = (start_val - delta).clamp(10.0, 80.0);
                self.sash_agent = Some(new);
            }
            SashKind::Dock => {
                let new = (start_val + delta).clamp(2.0, 60.0);
                self.sash_dock = Some(new);
            }
        }
    }

    fn menu_bar_index(&self, x: f32) -> Option<usize> {
        if let Some(rect) = self.layout.menu_bar {
            if rect.contains(Position::new(x as u16, rect.y)) {
                let item_width = 10.0; // approximate
                return Some(((x - rect.x as f32) / item_width) as usize);
            }
        }
        None
    }

    // ------------------------------------------------------------------
    // Clipboard
    // ------------------------------------------------------------------

    pub fn handle_paste(&mut self) {
        if let Ok(text) = crate::app::get_system_clipboard() {
            match self.focus {
                Focus::Editor => {
                    // Bulk paste: smart indent, one shot, no completion popup.
                    self.editor.paste_block(&text);
                    self.completion = None;
                }
                Focus::Agent => {
                    self.agent.input.push_str(&text);
                }
                Focus::Terminal => {
                    // Paste into the PTY: CR line endings so shells execute lines.
                    let payload = text.replace("\r\n", "\n").replace('\n', "\r");
                    self.terminal_write(payload.as_bytes());
                }
                _ => {}
            }
        }
    }

    pub fn copy(&mut self) {
        match self.focus {
            Focus::Editor => {
                if let Some(selected) = self.editor.selected_text() {
                    self.clipboard = selected;
                    let _ = crate::app::set_system_clipboard(&self.clipboard);
                }
            }
            Focus::Agent => {
                self.clipboard = self.agent.selected_text().unwrap_or_default();
                let _ = crate::app::set_system_clipboard(&self.clipboard);
            }
            Focus::Terminal => {
                // Copy the terminal selection (screen coords) to the clipboard.
                if let Some((a, b)) = self.term_selection {
                    if let Some(term) = &self.terminal {
                        // Convert absolute screen coords to terminal-local
                        // (relative to the recorded term rect origin).
                        if let Some(rect) = self.layout.term {
                            let la = (a.0.saturating_sub(rect.x), a.1.saturating_sub(rect.y));
                            let lb = (b.0.saturating_sub(rect.x), b.1.saturating_sub(rect.y));
                            let text = crate::terminal::selection_text(term, la, lb);
                            if !text.trim().is_empty() {
                                self.clipboard = text;
                                let _ = crate::app::set_system_clipboard(&self.clipboard);
                                self.set_info("Terminal selection copied".to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn cut(&mut self) {
        self.copy();
        if let Focus::Editor = self.focus {
            self.editor.delete_selection();
        }
    }

    pub fn paste(&mut self) {
        if !self.clipboard.is_empty() {
            let clipboard_content = self.clipboard.clone();
            match self.focus {
                Focus::Editor => {
                    // Smart paste (indent re-base) and never leave a stale
                    // completion popup open over pasted text.
                    self.editor.paste_block(&clipboard_content);
                    self.completion = None;
                }
                Focus::Agent => {
                    self.agent.input.push_str(&clipboard_content);
                }
                Focus::Terminal => {
                    // Paste into the PTY: CRLF so shells treat each line.
                    let payload = clipboard_content.replace("\r\n", "\n");
                    let payload = payload.replace('\n', "\r");
                    self.terminal_write(payload.as_bytes());
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------
    // Completion
    // ------------------------------------------------------------------

    pub fn trigger_completion(&mut self) {
        // LSP path: a live rust-analyzer session takes priority; its reply
        // fills the same popup when poll_lsp() drains it. An LLM identifier
        // request fires in parallel and MERGES into the popup later (双源).
        if self.lsp.is_some() && self.lsp.as_ref().unwrap().open_uri.is_some() {
            self.lsp_request_completion();
            self.request_llm_completion_merge();
            return;
        }
        if self.completion.is_none() {
            let words = scan_project_words(&self.file_tree.root);
            self.project_words = words;
            self.project_words_root = Some(self.file_tree.root.clone());
        }
        let line = self.editor.cursor_line;
        let col = self.editor.cursor_col;
        let prefix = self.editor.line_prefix(line, col);
        let mut items: Vec<String> = self.project_words
            .iter()
            .filter(|w| w.starts_with(&prefix))
            .cloned()
            .collect();
        // Merge snippet completions (代码片段补全).
        let lang = self.language().name().to_lowercase();
        let snippets = crate::snippets::matching_snippets(&lang, &prefix);
        for s in snippets {
            if !items.contains(&s) {
                items.push(s);
            }
        }
        if !items.is_empty() {
            self.completion = Some(Completion {
                items,
                selected: 0,
                start_col: col - prefix.len(),
                line,
                anchor_x: 0,
                anchor_y: 0,
                scroll: 0,
            });
        }
    }

    pub fn ensure_project_words(&mut self) {
        if self.project_words_root.as_ref() != Some(&self.file_tree.root) {
            // Fire a background scan instead of blocking the editor.
            let root = self.file_tree.root.clone();
            self.project_words_rx = Some(scan_project_words_async(&root));
            self.project_words_root = Some(root);
            self.project_words_scanning = true;
        }
    }

    /// Drain completed project-word scans from background threads.
    pub fn poll_project_words(&mut self) {
        if !self.project_words_scanning { return };
        let arrived = self
            .project_words_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(words) = arrived {
            self.project_words = words;
            self.project_words_scanning = false;
            self.project_words_rx = None;
        }
    }

    pub fn apply_completion(&mut self) {
        if let Some(comp) = self.completion.take() {
            if let Some(item) = comp.items.get(comp.selected) {
                // The popup may be stale: the user kept typing (or moved to a
                // shorter line) while the server was thinking. Clamp both
                // ends against the CURRENT line so the deletion stays inside
                // the rope — and never underflows in a release build.
                let line_len = self
                    .editor
                    .line_len(self.editor.cursor_line.min(
                        self.editor.line_count().saturating_sub(1),
                    ));
                let cursor = self.editor.cursor_col.min(line_len);
                let start_col = comp.start_col.min(cursor);
                let prefix_len = cursor - start_col;
                self.editor.delete_chars(prefix_len);
                self.editor.insert_str(item);
            }
        }
    }

    pub fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_items = self.build_palette_items();
    }

    pub fn build_palette_items(&self) -> Vec<Command> {
        vec![
            Command::NewFile,
            Command::OpenFile,
            Command::OpenFolder,
            Command::Save,
            Command::SaveAs,
            Command::RunFile,
            Command::DebugFile,
            Command::StopDebug,
            Command::ToggleFileTree,
            Command::ToggleDebugPanel,
            Command::ToggleTerminalPanel,
            Command::ToggleAgent,
            Command::OpenSystemTerminal,
            Command::ToggleTheme,
            Command::ShowHelp,
        ]
    }

    pub fn refresh_completion_index(&mut self) {
        let root = self.file_tree.root.clone();
        self.project_words_rx = Some(scan_project_words_async(&root));
        self.project_words_root = Some(root);
        self.project_words_scanning = true;
    }

    pub fn toggle_editor_mode(&mut self) {
        self.toggle_theme();
    }

    pub fn commit_tree_rename(&mut self, confirm: bool) {
        if let Some((idx, _old_name)) = self.tree_rename.take() {
            if confirm {
                if let Some(entry) = self.file_tree.entries.get(idx) {
                    let new_name = self.tree_rename.as_ref().map(|(_, n)| n.clone()).unwrap_or_default();
                    let new_path = entry.path.parent().unwrap().join(&new_name);
                    let _ = std::fs::rename(&entry.path, &new_path);
                    self.file_tree.rebuild();
                    self.set_info(format!("Renamed to {}", new_name));
                }
            }
        }
    }

    pub fn tree_rename_backspace(&mut self) {
        if let Some((_, name)) = self.tree_rename.as_mut() {
            name.pop();
        }
    }

    pub fn tree_rename_input(&mut self, c: char) {
        if let Some((_, name)) = self.tree_rename.as_mut() {
            name.push(c);
        }
    }

    pub fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_items.clear();
    }

    pub fn palette_move(&mut self, delta: isize) {
        if self.palette_items.is_empty() {
            return;
        }
        let count = self.palette_items.len() as isize;
        let mut idx = self.palette_selected as isize + delta;
        if idx < 0 {
            idx = count - 1;
        } else if idx >= count {
            idx = 0;
        }
        self.palette_selected = idx as usize;
    }

    pub fn execute_command(&mut self, command: Command) {
        crate::commands::execute(self, command);
    }

    pub fn palette_run_selected(&mut self) {
        if let Some(cmd) = self.palette_items.get(self.palette_selected) {
            self.execute_command(*cmd);
        }
        self.close_palette();
    }

    pub fn completion_move(&mut self, delta: isize) {
        if let Some(comp) = self.completion.as_mut() {
            if comp.items.is_empty() {
                return;
            }
            let count = comp.items.len() as isize;
            let mut idx = comp.selected as isize + delta;
            if idx < 0 {
                idx = count - 1;
            } else if idx >= count {
                idx = 0;
            }
            comp.selected = idx as usize;
        }
    }

    pub fn has_breakpoint(&self, line: usize) -> bool {
        if let Some(path) = self.editor.path.as_ref() {
            self.breakpoints.get(path).map(|lines| lines.contains(&line)).unwrap_or(false)
        } else {
            false
        }
    }

    pub fn tokens_for_line(&mut self, line: usize) -> Vec<crate::syntax::Token> {
        if line >= self.editor.line_count() {
            return vec![];
        }
        let gen = self.editor.generation;
        // Check cache first.
        if let Some((cached_gen, tokens)) = self.syntax_cache.get(&line) {
            if *cached_gen == gen {
                return tokens.clone();
            }
        }
        // Cache miss: highlight and store.
        let tokens = crate::syntax::highlight_line(
            &self.editor.line_text(line),
            self.editor.language(),
            &mut crate::syntax::LineState::default(),
        );
        self.syntax_cache.insert(line, (gen, tokens.clone()));
        tokens
    }

    pub fn markdown_lines(&self) -> Vec<String> {
        self.editor.rope.lines().map(|l| l.to_string()).collect()
    }

    pub fn image_view(&self) -> Option<&crate::image_view::ImageView> {
        self.active_tab().image_view.as_ref()
    }

    pub fn image_view_mut(&mut self) -> Option<&mut crate::image_view::ImageView> {
        self.active_tab_mut().image_view.as_mut()
    }

    // ------------------------------------------------------------------
    // Breakpoints
    // ------------------------------------------------------------------

    pub fn toggle_breakpoint(&mut self) {
        if let Some(path) = self.editor.path.clone() {
            let line = self.editor.cursor_line + 1;
            self.breakpoints
                .entry(path)
                .or_default()
                .push(line);
        }
    }

    // ------------------------------------------------------------------
    // Debug / Run
    // ------------------------------------------------------------------

    pub fn run_file(&mut self) {
        if let Some(path) = self.editor.path.clone() {
            let spec = RunSpec::from_path(&path);
            self.spawn_debug(spec, false);
        }
    }

    pub fn debug_file(&mut self) {
        if let Some(path) = self.editor.path.clone() {
            let spec = RunSpec::from_path(&path);
            self.spawn_debug(spec, true);
        }
    }

    pub fn debug_button(&mut self, button: DebugButton) {
        match button {
            DebugButton::Run | DebugButton::Debug | DebugButton::Continue => self.debug.send(DebugMsg::Continue),
            DebugButton::Stop | DebugButton::Clear => self.debug.send(DebugMsg::Stop),
            DebugButton::Pause => self.debug.send(DebugMsg::Pause),
            DebugButton::StepOver => self.debug.send(DebugMsg::StepOver),
            DebugButton::StepIn | DebugButton::StepInto => self.debug.send(DebugMsg::StepIn),
            DebugButton::StepOut => self.debug.send(DebugMsg::StepOut),
        }
    }

    pub fn poll_debug(&mut self) {
        let Some(rx) = self.debug.rx.as_mut() else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                DebugMsg::Output(text) => self.debug.output.push(crate::debug::OutputLine {
                    kind: crate::debug::OutputKind::Stdout,
                    text,
                }),
                DebugMsg::Breakpoint { path, line } => {
                    self.set_info(format!("Breakpoint: {}:{}", path.display(), line));
                }
                DebugMsg::Status(status) => self.debug.status = status,
                DebugMsg::Stopped => {
                    self.dock_visible = true;
                    self.dock_tab = DockTab::Debug;
                }
                _ => {}
            }
        }
    }

    fn spawn_debug(&mut self, spec: RunSpec, debug: bool) {
        self.ensure_terminal();
        if let Some(term) = &mut self.terminal {
            if debug {
                self.debug.start(spec, term);
                self.dock_visible = true;
                self.dock_tab = DockTab::Debug;
            } else {
                // Auto-execute: append Enter so the user doesn't have to
                // press it in the terminal.
                term.write_line(&spec.command_line());
            }
        }
    }

    // ------------------------------------------------------------------
    // Quit / Shutdown
    // ------------------------------------------------------------------

    pub fn request_quit(&mut self) {
        if self.editor.modified {
            self.begin_dialog(DialogKind::Quit);
        } else {
            self.should_quit = true;
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(mut term) = self.terminal.take() {
            let _ = term.kill();
        }
        if let Some(mut term) = self.agent_terminal.take() {
            let _ = term.kill();
        }
        if let Some(mut child) = self.debug.child.take() {
            let _ = child.kill();
        }
    }

    // ------------------------------------------------------------------
    // Terminal I/O
    // ------------------------------------------------------------------

    pub fn terminal_write(&mut self, data: &[u8]) {
        if let Some(term) = &mut self.terminal {
            term.write(data);
        }
    }

    pub fn poll_terminal(&mut self) {
        if let Some(term) = &mut self.terminal {
            if term.poll().is_some() {
                self.terminal = None;
                self.set_info("Terminal exited".to_string());
            }
        }
    }

    // ------------------------------------------------------------------
    // System terminal
    // ------------------------------------------------------------------

    pub fn open_system_terminal(&mut self) {
        let dir = self.editor
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| self.file_tree.root.clone());
        let _ = spawn_terminal_at(&dir);
    }

    pub fn open_terminal_here(&mut self) {
        let dir = self.file_tree.root.clone();
        let _ = spawn_terminal_at(&dir);
    }

    pub fn spawn_system_terminal(&self, dir: &Path) -> std::io::Result<()> {
        spawn_terminal_at(dir)
    }
}

// ------------------------------------------------------------------
// Free functions
// ------------------------------------------------------------------

// Free functions
// ------------------------------------------------------------------

/// Scan project words on a background thread (non-blocking).
fn scan_project_words_async(root: &Path) -> std::sync::mpsc::Receiver<Vec<String>> {
    let root = root.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let words = scan_project_words(&root);
        let _ = tx.send(words);
    });
    rx
}

fn scan_project_words(root: &Path) -> Vec<String> {
    use std::collections::HashSet;
    let mut words = HashSet::new();
    fn visit(dir: &Path, words: &mut HashSet<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !matches!(name, "target" | ".git" | "node_modules" | "dist" | "build") {
                        visit(&path, words);
                    }
                } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if matches!(ext, "rs" | "js" | "ts" | "py" | "toml" | "json" | "md" | "txt") {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            for word in content.split(|c: char| !c.is_alphanumeric() && c != '_') {
                                if word.len() >= 3 {
                                    words.insert(word.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    visit(root, &mut words);
    let mut words: Vec<String> = words.into_iter().collect();
    words.sort();
    words
}

fn set_system_clipboard(text: &str) -> Result<(), String> {
    let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    board.set_text(text.to_string()).map_err(|e| e.to_string())
}

fn get_system_clipboard() -> Result<String, String> {
    let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    board.get_text().map_err(|e| e.to_string())
}

#[derive(Debug)]
pub struct RunSpec {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

impl RunSpec {
    fn from_path(path: &Path) -> Self {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let cwd = path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        match ext {
            "rs" => {
                let cargo_toml = cwd.join("Cargo.toml");
                if cargo_toml.exists() {
                    Self {
                        command: "cargo".to_string(),
                        args: vec!["run".to_string(), "--quiet".to_string()],
                        env: Vec::new(),
                        cwd,
                    }
                } else {
                    Self {
                        command: "rustc".to_string(),
                        args: vec![path.to_string_lossy().to_string(), "-o".to_string(), "out".to_string()],
                        env: Vec::new(),
                        cwd,
                    }
                }
            }
            "py" => Self {
                command: "python".to_string(),
                args: vec![path.to_string_lossy().to_string()],
                env: Vec::new(),
                cwd,
            },
            "js" | "ts" => Self {
                command: "node".to_string(),
                args: vec![path.to_string_lossy().to_string()],
                env: Vec::new(),
                cwd,
            },
            _ => Self {
                command: "echo".to_string(),
                args: vec!["Unknown file type".to_string()],
                env: Vec::new(),
                cwd,
            },
        }
    }

    pub fn command_line(&self) -> String {
        let mut line = self.command.clone();
        for arg in &self.args {
            line.push(' ');
            line.push_str(arg);
        }
        line
    }
}

/// The AI factory pipeline: run dependency-free nodes level by level,
/// execute auto-allowed Verify commands, and on verify failure inject a
/// repair worker (bounded retries) + a re-verify node — the closed loop of
/// "写 → 测 → 修" without human intervention on the test path.
///
/// Write proposals are gated: the loop pauses (waiting on `cmd_rx`) until
/// every staged card is resolved by a human decision.
#[allow(clippy::too_many_arguments)]
pub fn run_factory_pipeline(
    graph: &mut crate::orchestrator::TaskGraph,
    endpoint: &str,
    model: &str,
    workspace: &Path,
    chat_id: &str,
    gate: &std::sync::Mutex<crate::sandbox::SecurityGate>,
    vfs: &std::sync::Mutex<crate::sandbox::Vfs>,
    tx: &std::sync::mpsc::Sender<crate::orchestrator::FactoryEvent>,
    cmd_rx: &std::sync::mpsc::Receiver<crate::orchestrator::FactoryCmd>,
) {
    use crate::orchestrator::{
        FactoryEvent, WorkerOutcome,
    };

    let backend: std::sync::Arc<dyn crate::orchestrator::CodegenBackend> =
        std::sync::Arc::new(crate::orchestrator::NexOsBackend {
            endpoint: endpoint.to_string(),
            model: model.to_string(),
            workspace: workspace.to_path_buf(),
            chat_id: format!("{chat_id}-w"),
        });
    let roles = crate::template_engine::default_team()
        .agents
        .into_iter()
        .map(|r| (r.name.clone(), r))
        .collect();
    let orch = crate::orchestrator::Orchestrator {
        graph: crate::orchestrator::TaskGraph::default(),
        roles,
        workspace: workspace.to_path_buf(),
    };

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = tx.send(FactoryEvent::Failed(format!("tokio: {e}")));
            return;
        }
    };

    let mut done: std::collections::BTreeSet<String> = Default::default();
    let mut staged: std::collections::BTreeSet<String> = Default::default();
    let mut repairs: std::collections::BTreeMap<String, u32> = Default::default();
    let mut level_index = 0usize;
    const MAX_REPAIRS: u32 = 2;

    loop {
        // Replan levels each iteration: repair nodes change the graph.
        let ready = {
            let mut ready = graph.ready_nodes(&done);
            ready.retain(|id| !staged.contains(id));
            ready
        };
        if ready.is_empty() {
            // Everything settled (or blocked behind denials).
            break;
        }
        let _ = tx.send(FactoryEvent::LevelStarted { index: level_index });
        level_index += 1;

        let report = rt.block_on(orch.run_level(&ready, backend.clone(), vfs, gate));

        for outcome in &report.done {
            let WorkerOutcome::Done(proposal) = outcome else {
                continue;
            };
            match &proposal.op {
                crate::sandbox::GateOp::WriteFile { .. } => {
                    // Queued for human approval inside run_level.
                    staged.insert(proposal.task_id.clone());
                    let _ = tx.send(FactoryEvent::NodeGated {
                        id: proposal.task_id.clone(),
                        label: proposal.op.label(),
                    });
                }
                crate::sandbox::GateOp::ShellExec { program, args, cwd } => {
                    // Verify path: auto-allowed by policy, executed here so
                    // failures can feed the repair loop immediately.
                    let output = std::process::Command::new(program)
                        .args(args)
                        .current_dir(cwd)
                        .output();
                    match output {
                        Ok(o) if o.status.success() => {
                            done.insert(proposal.task_id.clone());
                            let _ = tx.send(FactoryEvent::NodeDone {
                                id: proposal.task_id.clone(),
                            });
                        }
                        Ok(o) => {
                            let mut tail = String::from_utf8_lossy(&o.stderr).to_string();
                            if tail.trim().is_empty() {
                                tail = String::from_utf8_lossy(&o.stdout).to_string();
                            }
                            let tail: String = tail
                                .lines()
                                .rev()
                                .take(20)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect::<Vec<_>>()
                                .join("\n");
                            let count = repairs.entry(proposal.task_id.clone()).or_insert(0);
                            *count += 1;
                            if *count <= MAX_REPAIRS {
                                if let Some((fix_id, _rev_id)) =
                                    crate::orchestrator::inject_repair(
                                        graph,
                                        &proposal.task_id,
                                        *count,
                                        &tail,
                                    )
                                {
                                    let _ = tx.send(FactoryEvent::NodeAdded {
                                        id: fix_id,
                                        role: "coder".to_string(),
                                    });
                                    let _ = tx.send(FactoryEvent::NodeFailed {
                                        id: proposal.task_id.clone(),
                                        err: format!("verify failed → 已派出修复 worker (第 {count} 次)"),
                                    });
                                } else {
                                    let _ = tx.send(FactoryEvent::NodeFailed {
                                        id: proposal.task_id.clone(),
                                        err: "verify failed (无可修复的写文件依赖)".to_string(),
                                    });
                                    done.insert(proposal.task_id.clone());
                                }
                            } else {
                                let _ = tx.send(FactoryEvent::NodeFailed {
                                    id: proposal.task_id.clone(),
                                    err: format!("verify failed after {MAX_REPAIRS} repairs:\n{tail}"),
                                });
                                done.insert(proposal.task_id.clone());
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(FactoryEvent::NodeFailed {
                                id: proposal.task_id.clone(),
                                err: e.to_string(),
                            });
                            done.insert(proposal.task_id.clone());
                        }
                    }
                }
            }
        }
        for (path, detail) in &report.conflicts {
            let _ = tx.send(FactoryEvent::Conflict {
                path: path.to_string_lossy().to_string(),
                detail: detail.clone(),
            });
        }

        // Pause here while write proposals await human decisions. The main
        // thread sends NodeResolved through cmd_rx for each card.
        while !staged.is_empty() {
            match cmd_rx.recv_timeout(std::time::Duration::from_millis(250)) {
                Ok(crate::orchestrator::FactoryCmd::NodeResolved { id, approved }) => {
                    staged.remove(&id);
                    if approved {
                        done.insert(id.clone());
                        let _ = tx.send(FactoryEvent::NodeDone { id });
                    } else {
                        let _ = tx.send(FactoryEvent::NodeFailed {
                            id,
                            err: "审批被拒绝".to_string(),
                        });
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
    let _ = level_index;
}
pub fn cargo_root(path: &Path) -> Option<PathBuf> {
    let mut current: PathBuf = path.parent()?.to_path_buf();
    loop {
        if current.join("Cargo.toml").exists() {
            return Some(current.clone());
        }
        if !current.pop() {
            break;
        }
    }
    None
}

pub fn spawn_terminal_at(dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "start", "", "/d", &dir.to_string_lossy(), "cmd"])
            .spawn()?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("x-terminal-emulator")
            .arg("--working-directory")
            .arg(dir)
            .spawn()?;
    }
    Ok(())
}

/// Restart the app with administrator rights via the Windows UAC prompt.
/// `Ok(true)`  — the elevation was accepted and a new elevated instance is
///               starting; the caller should exit.
/// `Ok(false)` — the user declined the UAC prompt.
/// `Err(msg)`  — the elevation could not be attempted.
#[cfg(windows)]
pub fn relaunch_as_admin() -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;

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

    const SW_SHOWNORMAL: i32 = 1;
    const SE_ERR_NO_ASSOC: isize = 31;

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_w = wide(&exe.to_string_lossy());
    // Re-apply the `--nested` marker so the elevated instance runs in place
    // (and, on double-click launch, inside Windows Terminal again).
    let params = wide("--nested");
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cwd_w = wide(&cwd.to_string_lossy());
    let verb = wide("runas");

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe_w.as_ptr(),
            params.as_ptr(),
            cwd_w.as_ptr(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns > 32 on success; 0 means out of memory, and small
    // values are error codes (the UAC decline surfaces as 1223).
    if result > 32 {
        Ok(true)
    } else if result == 1223 {
        Ok(false) // ERROR_CANCELLED: user clicked "No" on the UAC dialog
    } else {
        Err(format!("ShellExecute runas failed (code {result})"))
    }
}

/// Non-Windows: no UAC; nothing to do.
#[cfg(not(windows))]
pub fn relaunch_as_admin() -> Result<bool, String> {
    Err("UAC is Windows-only".to_string())
}
fn system_terminal_invocation() -> &'static [&'static str] {
    #[cfg(windows)]
    return &["cmd", "/c", "start", "", "/d"];
    #[cfg(not(windows))]
    return &["x-terminal-emulator", "--working-directory"];
}

fn fallback_terminal(dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("wt.exe")
            .args(["-w", "new", "-d", &dir.to_string_lossy(), "--", "cmd"])
            .spawn()?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("gnome-terminal")
            .args(["--working-directory", &dir.to_string_lossy()])
            .spawn()?;
    }
    Ok(())
}

fn open_with_default_program(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "start", "", &path.to_string_lossy()])
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickKind {
    File,
    Folder,
    Image,
}

fn pick_file() -> Option<PathBuf> {
    pick_path(PickKind::File)
}

fn pick_folder() -> Option<PathBuf> {
    pick_path(PickKind::Folder)
}

fn pick_image() -> Option<PathBuf> {
    pick_path(PickKind::Image)
}

fn pick_path(kind: PickKind) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::process::Command;
        let filter = match kind {
            PickKind::File => "All Files (*.*)|*.*",
            PickKind::Folder => "",
            PickKind::Image => "Images (*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp)|*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp",
        };
        let script = if kind == PickKind::Folder {
            r#"
            Add-Type -AssemblyName System.Windows.Forms
            $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
            $dialog.Description = "Select Folder"
            $dialog.ShowNewFolderButton = $true
            if ($dialog.ShowDialog() -eq 'OK') { $dialog.SelectedPath }
            "#.to_string()
        } else {
            format!(r#"
            Add-Type -AssemblyName System.Windows.Forms
            $dialog = New-Object System.Windows.Forms.OpenFileDialog
            $dialog.Filter = "{}"
            $dialog.Title = "Select File"
            if ($dialog.ShowDialog() -eq 'OK') {{ $dialog.FileName }}
            "#, filter)
        };
        let output = Command::new("powershell")
            .args(["-command", &script])
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path.is_empty() { None } else { Some(PathBuf::from(path)) }
    }
    #[cfg(not(windows))]
    {
        use std::process::Command;
        let cmd = match kind {
            PickKind::File => "zenity --file-selection",
            PickKind::Folder => "zenity --file-selection --directory",
            PickKind::Image => "zenity --file-selection --file-filter='Images | *.png *.jpg *.jpeg *.gif *.webp *.bmp'",
        };
        let output = Command::new("sh").args(["-c", cmd]).output().ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path.is_empty() { None } else { Some(PathBuf::from(path)) }
    }
}

fn spawn_new_window(path: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
    };
    #[cfg(windows)]
    {
        std::process::Command::new("wt.exe")
            .args(["-w", "new", "-d", &dir.to_string_lossy(), "--", &exe.to_string_lossy()])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(exe)
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn truncate_from_start(s: &mut String, max_len: usize) {
    if s.len() > max_len {
        let start = s.len() - max_len;
        s.drain(..start);
    }
}

// ------------------------------------------------------------------
// Tests
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    fn test_config() -> Config {
        Config::default()
    }

    #[test]
    fn app_new_creates_default_tab() {
        let config = test_config();
        let app = App::new(config);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 0);
    }

    #[test]
    fn push_tab_switches_to_new_tab() {
        let config = test_config();
        let mut app = App::new(config);
        let initial_len = app.tabs.len();
        app.push_tab(Tab::snapshot(&Editor::empty()));
        assert_eq!(app.tabs.len(), initial_len + 1);
        assert_eq!(app.active_tab, app.tabs.len() - 1);
    }

    #[test]
    fn close_tab_does_not_close_last() {
        let config = test_config();
        let mut app = App::new(config);
        app.close_tab(0);
        assert_eq!(app.tabs.len(), 1);
    }

    #[test]
    fn cycle_agent_profile_wraps() {
        let config = test_config();
        let mut app = App::new(config);
        // Add a second profile
        app.config.api_profiles.push(crate::config::ApiProfile::default());
        assert_eq!(app.config.active_profile, 0);
        app.cycle_agent_profile(1);
        assert_eq!(app.config.active_profile, 1);
        app.cycle_agent_profile(1);
        assert_eq!(app.config.active_profile, 0);
        app.cycle_agent_profile(-1);
        assert_eq!(app.config.active_profile, 1);
    }

    #[test]
    fn new_agent_profile_creates_and_switches() {
        let config = test_config();
        let mut app = App::new(config);
        let initial = app.config.api_profiles.len();
        app.new_agent_profile();
        assert_eq!(app.config.api_profiles.len(), initial + 1);
        assert_eq!(app.config.active_profile, app.config.api_profiles.len() - 1);
    }

    #[test]
    fn delete_agent_profile_keeps_at_least_one() {
        let config = test_config();
        let mut app = App::new(config);
        app.config.api_profiles.push(crate::config::ApiProfile::default());
        app.config.active_profile = 1;
        app.delete_agent_profile();
        assert_eq!(app.config.api_profiles.len(), 1);
        assert_eq!(app.config.active_profile, 0);
    }

    #[test]
    fn ghost_accept_inserts_text_at_cursor() {
        let mut app = App::new(test_config());
        app.editor.insert_str("fn hello");
        app.editor.cursor_line = 0;
        app.editor.cursor_col = 8;
        app.ghost = Some(crate::app::GhostText {
            line: 0,
            col: 8,
            text: "(): u32 { 42 }".to_string(),
        });
        app.accept_ghost();
        assert_eq!(app.editor.rope.to_string(), "fn hello(): u32 { 42 }");
        // ghost consumed
        assert!(app.ghost.is_none());
    }

    #[test]
    fn ghost_accept_ignores_stale_position() {
        let mut app = App::new(test_config());
        app.editor.insert_str("abc");
        app.ghost = Some(crate::app::GhostText {
            line: 0,
            col: 3,
            text: "def".to_string(),
        });
        // cursor moved away from the ghost position
        app.editor.cursor_line = 0;
        app.editor.cursor_col = 1;
        app.accept_ghost();
        assert_eq!(app.editor.rope.to_string(), "abc");
    }

    #[test]
    fn settings_draft_from_config_copies_values() {
        let mut config = test_config();
        config.ui_bg = "#123456".to_string();
        config.tab_width = 8;
        let draft = SettingsDraft::from_config(&config);
        assert_eq!(draft.ui_bg, "#123456");
        assert_eq!(draft.tab_width, "8");
    }
}

//! Shared UI types used by both `app.rs` and `ui.rs`.
//!
//! These were moved out of `app.rs` so the renderer can depend on them
//! without depending on application state.

use crate::commands::Command;

/// Where keyboard input currently goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    FileTree,
    Terminal,
    Agent,
    CommandPalette,
    Dialog,
}

/// Which bottom-dock tab is visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockTab {
    Terminal,
    Debug,
}

/// Menu bar entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    Go,
    Run,
    Debug,
    Terminal,
    Help,
}

impl Menu {
    pub fn all() -> &'static [Menu] {
        &[
            Menu::File,
            Menu::Edit,
            Menu::View,
            Menu::Go,
            Menu::Run,
            Menu::Debug,
            Menu::Terminal,
            Menu::Help,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Menu::File => "File",
            Menu::Edit => "Edit",
            Menu::View => "View",
            Menu::Go => "Go",
            Menu::Run => "Run",
            Menu::Debug => "Debug",
            Menu::Terminal => "Terminal",
            Menu::Help => "Help",
        }
    }
}

/// Menu bar items (File, Edit, View, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    File,
    Edit,
    View,
    Go,
    TerminalMenu,
    Help,
}

impl From<Menu> for MenuItem {
    fn from(menu: Menu) -> Self {
        match menu {
            Menu::File => MenuItem::File,
            Menu::Edit => MenuItem::Edit,
            Menu::View => MenuItem::View,
            Menu::Go => MenuItem::Go,
            Menu::Run => MenuItem::File,
            Menu::Debug => MenuItem::Edit,
            Menu::Terminal => MenuItem::TerminalMenu,
            Menu::Help => MenuItem::Help,
        }
    }
}

impl From<MenuItem> for Menu {
    fn from(item: MenuItem) -> Self {
        match item {
            MenuItem::File => Menu::File,
            MenuItem::Edit => Menu::Edit,
            MenuItem::View => Menu::View,
            MenuItem::Go => Menu::Go,
            MenuItem::TerminalMenu => Menu::Terminal,
            MenuItem::Help => Menu::Help,
        }
    }
}

/// Agent sidebar buttons, in render order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentButton {
    Send,
    Clear,
    Insert,
}

/// Splitter (sash) identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SashKind {
    Tree,
    Agent,
    Dock,
}

/// What the mouse cursor is currently over. Every clickable region the
/// renderer records has a matching variant here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverTarget {
    None,
    Tree,
    TreeRow(usize),
    Editor,
    Agent,
    Terminal,
    BreakpointGutter,
    Scrollbar,
    SashTree,
    SashAgent,
    SashDock,
    Toolbar(usize),
    Menu(usize),
    TabBar(usize),
    CloseTab(usize),
    Tab(usize),
    TabClose(usize),
    Sash(SashKind),
    DropdownItem(usize),
    ContextItem(usize),
    CompletionRow(usize),
    PaletteRow(usize),
    DialogButton(usize),
    AgentButton(usize),
    DebugButton(crate::debug::DebugButton),
    PreviewButton,
    DockTab(usize),
    StatusMode,
    StatusPos,
    StatusTheme,
}

/// Right-click context menu.
#[derive(Debug, Clone)]
pub struct ContextMenu {
    pub items: Vec<(String, Command)>,
    pub position: (f32, f32),
}

/// Completion popup state.
#[derive(Debug, Clone)]
pub struct Completion {
    pub items: Vec<String>,
    pub selected: usize,
    pub start_col: usize,
    pub line: usize,
    pub anchor_x: usize,
    pub anchor_y: usize,
    pub scroll: usize,
}

impl Completion {
    /// Keep `selected` inside the visible window of `visible` rows.
    pub fn ensure_visible(&mut self, visible: usize) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible.max(1) {
            self.scroll = self.selected + 1 - visible.max(1);
        }
    }

    /// The currently highlighted completion item.
    pub fn selected_item(&self) -> Option<&String> {
        self.items.get(self.selected)
    }
}

/// One rendered menu entry (label + shortcut + action).
#[derive(Debug, Clone)]
pub struct MenuItemInfo {
    pub label: String,
    pub shortcut: String,
    pub command: Command,
    pub enabled: bool,
}

/// Field descriptor for the Settings dialog: (label, current value, is bool).
pub type SettingField = (&'static str, String, bool);

/// Every rectangle the renderer recorded this frame, used by the mouse
/// handler for hit-testing. Reset at the top of every frame.
#[derive(Debug, Default, Clone)]
pub struct LayoutRects {
    pub screen: ratatui::layout::Rect,
    pub main_area: ratatui::layout::Rect,
    pub toolbar: Option<ratatui::layout::Rect>,
    pub toolbar_buttons: Vec<(ratatui::layout::Rect, Command)>,
    pub tab_bar: Option<ratatui::layout::Rect>,
    pub preview_button: Option<ratatui::layout::Rect>,
    pub tree: Option<ratatui::layout::Rect>,
    pub tree_rows: Option<ratatui::layout::Rect>,
    pub editor: Option<ratatui::layout::Rect>,
    pub editor_gutter: Option<ratatui::layout::Rect>,
    pub editor_text: Option<ratatui::layout::Rect>,
    pub editor_scrollbar: Option<ratatui::layout::Rect>,
    pub cursor_screen: Option<(u16, u16)>,
    pub markdown_text: Option<ratatui::layout::Rect>,
    pub agent: Option<ratatui::layout::Rect>,
    pub agent_input: Option<ratatui::layout::Rect>,
    pub agent_buttons: Vec<(ratatui::layout::Rect, AgentButton)>,
    pub agent_sessions: Vec<(ratatui::layout::Rect, usize)>,
    pub debug_panel: Option<ratatui::layout::Rect>,
    pub debug_buttons: Vec<(ratatui::layout::Rect, crate::debug::DebugButton)>,
    pub debug_output: Option<ratatui::layout::Rect>,
    pub dock: Option<ratatui::layout::Rect>,
    pub dock_tabs: Vec<(ratatui::layout::Rect, usize)>,
    pub term: Option<ratatui::layout::Rect>,
    pub term_cursor: Option<(u16, u16)>,
    pub status: Option<ratatui::layout::Rect>,
    pub status_mode: Option<ratatui::layout::Rect>,
    pub status_pos: Option<ratatui::layout::Rect>,
    pub status_theme: Option<ratatui::layout::Rect>,
    pub sash_tree: Option<ratatui::layout::Rect>,
    pub sash_agent: Option<ratatui::layout::Rect>,
    pub sash_dock: Option<ratatui::layout::Rect>,
    pub dropdown: Option<ratatui::layout::Rect>,
    pub dropdown_items: Vec<(ratatui::layout::Rect, usize)>,
    pub context_menu: Option<ratatui::layout::Rect>,
    pub context_items: Vec<(ratatui::layout::Rect, usize)>,
    pub completion: Option<ratatui::layout::Rect>,
    pub completion_items: Vec<ratatui::layout::Rect>,
    pub palette: Option<ratatui::layout::Rect>,
    pub palette_input: Option<ratatui::layout::Rect>,
    pub palette_items: Vec<(ratatui::layout::Rect, Command)>,
    pub dialog: Option<ratatui::layout::Rect>,
    pub dialog_buttons: Vec<(ratatui::layout::Rect, usize)>,
    pub dialog_input: Option<ratatui::layout::Rect>,
    pub dialog_settings_fields: Vec<(ratatui::layout::Rect, usize)>,
    pub tabs: Vec<(ratatui::layout::Rect, usize)>,
    pub tab_close: Vec<(ratatui::layout::Rect, usize)>,
    pub menu_bar: Option<ratatui::layout::Rect>,
    pub menu_items: Vec<(ratatui::layout::Rect, Menu)>,
    pub file_tree: Option<ratatui::layout::Rect>,
}
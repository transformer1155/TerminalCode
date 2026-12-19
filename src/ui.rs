//! Rendering: pure presentation plus layout hit-box bookkeeping used by the
//! mouse handler.
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::agent::AgentState;
use crate::app::App;
use crate::types::{
    AgentButton, DockTab, Focus, HoverTarget, Menu, SashKind,
};
use crate::syntax::ViewMode;
use crate::debug::DebugButton;
use crate::commands::{self, Command};
use crate::debug::{DebugStatus, OutputKind};
use crate::editor::expand_tabs;
use crate::syntax::TokenKind;
use crate::theme::Theme;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn render(frame: &mut Frame, app: &mut App) {
    app.layout = Default::default();
    let area = frame.area();
    app.layout.screen = area;

    let theme = app.theme;
    frame.render_widget(Block::default().style(theme.base()), area);

    let hints_height: u16 = if app.config.show_hints { 1 } else { 0 };
    let fixed_rows = 1 + 1 + 1 + 3 + 1 + hints_height; // menu, toolbar, tabs, main, status, hints
    let dock_sash_h: u16 = if app.dock_visible { 1 } else { 0 };
    let dock_content_max = area.height.saturating_sub(fixed_rows + dock_sash_h);
    let dock_content = if app.dock_visible {
        app.sash_dock.unwrap_or(0.0).min(dock_content_max as f32) as u16
    } else {
        0
    };
    let dock_total = if dock_content > 0 { dock_content + 1 } else { 0 };

    let rows = Layout::vertical([
        Constraint::Length(1), // menu bar
        Constraint::Length(1), // toolbar
        Constraint::Length(1), // tab bar
        Constraint::Min(3),    // main area
        Constraint::Length(dock_total), // dock (sash + content)
        Constraint::Length(1), // status bar
        Constraint::Length(hints_height),
    ])
    .split(area);

    render_menu_bar(frame, app, rows[0]);
    render_toolbar(frame, app, rows[1]);
    render_tab_bar(frame, app, rows[2]);

    let main = rows[3];
    app.layout.main_area = main;

    let tree_w = if app.tree_visible { app.sash_tree.unwrap_or(0.0) as u16 } else { 0 };
    let agent_w = if app.agent_visible { app.sash_agent.unwrap_or(0.0) as u16 } else { 0 };
    let tree_sash_w = if app.tree_visible { 1 } else { 0 };
    let agent_sash_w = if app.agent_visible { 1 } else { 0 };
    let main_cols = Layout::horizontal([
        Constraint::Length(tree_w),
        Constraint::Length(tree_sash_w),
        Constraint::Min(20),
        Constraint::Length(agent_sash_w),
        Constraint::Length(agent_w),
    ])
    .split(main);

    let mut ci = 0;
    let tree_area = main_cols[ci];
    ci += 1;
    let tree_sash = main_cols[ci];
    ci += 1;
    let editor_area = main_cols[ci];
    ci += 1;
    let agent_sash = main_cols[ci];
    ci += 1;
    let agent_area = main_cols[ci];

    app.layout.sash_tree = if app.tree_visible { Some(tree_sash) } else { None };
    app.layout.sash_agent = if app.agent_visible { Some(agent_sash) } else { None };

    if app.tree_visible {
        render_tree(frame, app, tree_area);
        render_sash(frame, app, tree_sash, SashKind::Tree);
    }
    render_editor(frame, app, editor_area);
    if app.agent_visible {
        render_sash(frame, app, agent_sash, SashKind::Agent);
        render_agent(frame, app, agent_area);
    }

    if dock_total > 0 {
        let dock_rows = Layout::vertical([Constraint::Length(1), Constraint::Length(dock_content)])
            .split(rows[4]);
        app.layout.sash_dock = Some(dock_rows[0]);
        render_sash(frame, app, dock_rows[0], SashKind::Dock);
        render_dock(frame, app, dock_rows[1]);
    }
    render_status(frame, app, rows[5]);
    if app.config.show_hints {
        render_hints(frame, app, rows[6]);
    }

    // Overlays.
    if app.menu_open.is_some() {
        render_dropdown(frame, app);
    }
    if app.context_menu.is_some() {
        render_context_menu(frame, app);
    }
    if app.completion.is_some() {
        render_completion(frame, app);
    }
    if app.palette_open {
        render_palette(frame, app);
    }
    if app.dialog.is_some() {
        render_dialog(frame, app);
    }

    position_cursor(frame, app);
}

// ---------------------------------------------------------------------------
// Menu bar / toolbar / tab bar
// ---------------------------------------------------------------------------

fn render_menu_bar(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.window_bg)),
        area,
    );

    let title = " terminal-code ";
    let title_width = title.chars().count() as u16;
    let title_rect = Rect::new(area.x, area.y, title_width.min(area.width), 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            title,
            Style::default()
                .bg(theme.accent)
                .fg(theme.bg)
                .add_modifier(Modifier::BOLD),
        )),
        title_rect,
    );

    let mut x = area.x.saturating_add(title_width + 1);
    for (menu_idx, menu) in Menu::all().iter().enumerate() {
        let label = format!(" {} ", menu.label());
        let width = label.chars().count() as u16;
        if x + width > area.x + area.width {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        let active = app.menu_open == Some(*menu);
        let hovered = app.hover == HoverTarget::Menu(menu_idx);
        let style = if active {
            Style::default().bg(theme.accent).fg(theme.bg)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.window_bg).fg(theme.fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
        app.layout.menu_items.push((rect, *menu));
        x += width;
    }
}

fn toolbar_buttons() -> Vec<(&'static str, Command)> {
    vec![
        ("New", Command::NewFile),
        ("Open", Command::OpenFile),
        ("Save", Command::Save),
        ("Save As", Command::SaveAs),
        ("Run", Command::RunFile),
        ("Debug", Command::DebugFile),
        ("Stop", Command::StopDebug),
        ("Explorer", Command::ToggleFileTree),
        ("Console", Command::ToggleDebugPanel),
        ("Term", Command::ToggleTerminalPanel),
        ("Agent", Command::ToggleAgent),
        ("SysTerm", Command::OpenSystemTerminal),
        ("Theme", Command::ToggleTheme),
        ("Commands", Command::ShowPalette),
    ]
}

fn render_toolbar(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.window_bg)),
        area,
    );
    let mut x = area.x + 1;
    for (index, (label, command)) in toolbar_buttons().into_iter().enumerate() {
        let text = format!(" {label} ");
        let width = text.chars().count() as u16;
        if x + width > area.x + area.width {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        let hovered = app.hover == HoverTarget::Toolbar(index);
        let accent = match command {
            Command::RunFile => theme.success,
            Command::DebugFile => theme.accent_alt,
            Command::StopDebug => theme.error,
            Command::ShowPalette => theme.accent,
            _ => theme.button_fg,
        };
        let style = if hovered {
            Style::default()
                .bg(theme.button_hover)
                .fg(theme.bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(theme.button_bg).fg(accent)
        };
        frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        app.layout.toolbar_buttons.push((rect, command));
        x += width + 1;
    }
    app.layout.toolbar = Some(area);
}

fn render_tab_bar(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.tab_bg)),
        area,
    );
    app.layout.tab_bar = Some(area);

    let mut x = area.x;
    for (index, tab) in app.tabs.iter().enumerate() {
        let active = index == app.active_tab;
        // The active tab's live state lives in `app.editor`; inactive tabs
        // only carry a display snapshot.
        let (name, modified) = if active {
            (
                app.editor
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Untitled".to_string()),
                app.editor.modified,
            )
        } else {
            (
                tab.path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Untitled".to_string()),
                tab.modified,
            )
        };
        let dot = if modified { "●" } else { "○" };
        let label = format!(" {dot} {name} ");
        let width = label.chars().count() as u16;
        let close_w = 3u16;
        let total = width + close_w;
        if x + total > area.x + area.width {
            break;
        }
        let rect = Rect::new(x, area.y, total, 1);
        let hovered = app.hover == HoverTarget::Tab(index);
        let style = if active {
            Style::default()
                .bg(theme.tab_active_bg)
                .fg(theme.fg)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.tab_bg).fg(theme.tab_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
        app.layout.tabs.push((Rect::new(x, area.y, width, 1), index));

        let close_rect = Rect::new(x + width, area.y, close_w, 1);
        let close_hovered = app.hover == HoverTarget::TabClose(index);
        let close_style = if active || close_hovered {
            Style::default()
                .bg(if active { theme.tab_active_bg } else { theme.button_hover })
                .fg(theme.fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(if active { theme.tab_active_bg } else { theme.tab_bg }).fg(theme.dim)
        };
        frame.render_widget(
            Paragraph::new(Span::styled(" × ", close_style)),
            close_rect,
        );
        app.layout.tab_close.push((close_rect, index));
        x += total;
    }

    // Edit / preview toggle button (right side).
    let has_path = app.editor.path.is_some();
    if has_path {
        let label = if matches!(app.view_mode(), ViewMode::Markdown) {
            " ✎ Edit "
        } else {
            " ⊡ Preview "
        };
        let width = label.chars().count() as u16;
        if x + width + 2 <= area.x + area.width {
            let rect = Rect::new(area.x + area.width - width - 1, area.y, width, 1);
            let hovered = app.hover == HoverTarget::PreviewButton;
            let style = if hovered {
                Style::default().bg(theme.accent).fg(theme.bg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().bg(theme.button_bg).fg(theme.accent)
            };
            frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
            app.layout.preview_button = Some(rect);
        }
    }
}

// ---------------------------------------------------------------------------
// File tree
// ---------------------------------------------------------------------------

fn render_tree(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let focused = app.focus == Focus::FileTree;
    let border_color = if focused {
        theme.border_focus
    } else {
        theme.border
    };
    let root_label = app
        .file_tree
        .root
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| app.file_tree.root.to_string_lossy().to_string());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(
            format!(" Explorer · {root_label} "),
            Style::default().fg(if focused { theme.accent } else { theme.dim }),
        ))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    let scrollbar = inner.width > 4;
    let rows_width = if scrollbar {
        inner.width - 1
    } else {
        inner.width
    };
    let height = inner.height as usize;
    app.file_tree.ensure_visible(height);
    let rows_rect = Rect::new(inner.x, inner.y, rows_width, inner.height);
    app.layout.tree = Some(area);
    app.layout.tree_rows = Some(rows_rect);

    let mut lines: Vec<Line> = Vec::new();
    let start = app.file_tree.scroll;
    let end = (start + height).min(app.file_tree.entries.len());
    for index in start..end {
        let entry = &app.file_tree.entries[index];
        let indent = "  ".repeat(entry.depth);
        let marker = if entry.is_dir {
            if app.file_tree.expanded.contains(&entry.path) {
                "▾ "
            } else {
                "▸ "
            }
        } else {
            "· "
        };
        let selected = index == app.file_tree.selected;
        let hovered = app.hover == HoverTarget::TreeRow(index - start);
        let style = if selected {
            Style::default()
                .bg(if focused {
                    theme.selection
                } else {
                    theme.hover
                })
                .fg(theme.fg)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::default().bg(theme.hover).fg(theme.fg)
        } else if entry.is_dir {
            Style::default().bg(theme.panel_bg).fg(theme.tree_dir)
        } else {
            Style::default().bg(theme.panel_bg).fg(theme.tree_file)
        };

        // In-place rename: show the draft instead of the stored name.
        if let Some((rename_index, draft)) = &app.tree_rename {
            if *rename_index == index {
                let text = format!("{indent}{marker}{draft}▏");
                lines.push(Line::from(Span::styled(
                    text,
                    Style::default()
                        .bg(theme.accent)
                        .fg(theme.bg)
                        .add_modifier(Modifier::BOLD),
                )));
                continue;
            }
        }
        let text = format!("{indent}{marker}{}", entry.name);
        lines.push(Line::from(Span::styled(text, style)));
    }
    frame.render_widget(Paragraph::new(lines), rows_rect);

    if scrollbar {
        let bar = Rect::new(inner.x + inner.width - 1, inner.y, 1, inner.height);
        render_scrollbar(
            frame,
            bar,
            app.file_tree.entries.len(),
            height,
            app.file_tree.scroll,
            theme,
        );
    }
}

// ---------------------------------------------------------------------------
// Editor
// ---------------------------------------------------------------------------

fn token_kind_at(tokens: &[crate::syntax::Token], index: usize) -> Option<TokenKind> {
    for token in tokens {
        if index >= token.start && index < token.end {
            return Some(token.kind);
        }
        if token.start > index {
            break;
        }
    }
    None
}

fn render_editor(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let focused = app.focus == Focus::Editor;

    match app.view_mode() {
        ViewMode::Markdown => {
            render_markdown_view(frame, app, area, focused);
            return;
        }
        ViewMode::Image => {
            render_image_view(frame, app, area, focused);
            return;
        }
        ViewMode::Text => {}
    }

    let language = app.language();
    let name = app
        .editor
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Untitled".to_string());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(
            format!(" {name} · {} ", language.name()),
            Style::default().fg(theme.dim),
        ))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.editor = Some(area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    let line_count = app.editor.line_count();
    let line_no_width = line_count.to_string().len().max(3) as u16;
    let gutter_width = line_no_width + 3;
    if inner.width <= gutter_width + 1 {
        return;
    }    let scrollbar = inner.width > gutter_width + 6;
    let scrollbar_width = if scrollbar { 1 } else { 0 };
    let text_width = inner.width - gutter_width - scrollbar_width;
    let height = inner.height as usize;

    let gutter_rect = Rect::new(inner.x, inner.y, gutter_width, inner.height);
    let text_rect = Rect::new(inner.x + gutter_width, inner.y, text_width, inner.height);
    app.layout.editor_gutter = Some(gutter_rect);
    app.layout.editor_text = Some(text_rect);
    app.layout.editor_scrollbar = if scrollbar {
        Some(Rect::new(
            inner.x + inner.width - 1,
            inner.y,
            1,
            inner.height,
        ))
    } else {
        None
    };
    app.viewport_height = height as u16;

    let tab_width = app.config.tab_width.max(1);
    app.editor
        .ensure_cursor_visible(height, text_width as usize, tab_width);

    let scroll_x = app.editor.scroll_x;
    let scroll_y = app.editor.scroll_y;
    let selection = app.editor.selection();
    let cursor_line = app.editor.cursor_line;
    let debug_line = if app.debug.status == DebugStatus::Paused {
        app.debug.current_line
    } else {
        None
    };
    let total_width = (gutter_width + text_width) as usize;

    // The breakpoint gutter is a real click target: clicking it toggles the
    // breakpoint for that line, so it must not be confused with editor text.
    let gutter_rect = Rect::new(inner.x, inner.y, line_no_width + 2, inner.height);
    app.layout.editor_gutter = Some(gutter_rect);
    app.layout.editor_text = Some(Rect::new(
        inner.x + gutter_width,
        inner.y,
        text_width,
        inner.height,
    ));

    let mut lines: Vec<Line> = Vec::new();
    for row in 0..height {
        let index = scroll_y + row;
        let mut spans: Vec<Span> = Vec::new();
        if index >= line_count {
            lines.push(Line::from(""));
            continue;
        }

        let line_bg = if debug_line == Some(index + 1) {
            theme.debug_line
        } else if focused && index == cursor_line {
            theme.current_line
        } else {
            theme.bg
        };

        // Breakpoint marker + line number gutter.
        let has_bp = app.has_breakpoint(index + 1);
        spans.push(Span::styled(
            if has_bp { "● " } else { "  " },
            Style::default()
                .fg(if has_bp {
                    theme.breakpoint
                } else {
                    theme.line_number
                })
                .bg(line_bg)
                .add_modifier(if has_bp {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ));
        let number = format!("{:>width$} ", index + 1, width = line_no_width as usize);
        spans.push(Span::styled(
            number,
            Style::default()
                .fg(if index == cursor_line {
                    theme.accent
                } else {
                    theme.line_number
                })
                .bg(line_bg),
        ));
        let text = app.editor.line_text(index).into_owned();
        let tokens = app.tokens_for_line(index);
        let expanded = expand_tabs(&text, tab_width);
        let expanded_chars: Vec<char> = expanded.chars().collect();
        let line_char_count = text.chars().count();
        // Map expanded column -> original character index (for tabs).
        let mut mapping: Vec<usize> = Vec::with_capacity(expanded_chars.len());
        {
            let mut col = 0usize;
            for (original, ch) in text.chars().enumerate() {
                if ch == '\t' {
                    let width = tab_width - (col % tab_width);
                    for _ in 0..width {
                        mapping.push(original);
                    }
                    col += width;
                } else {
                    mapping.push(original);
                    col += 1;
                }
            }
        }
        let selection_range = selection.and_then(|((sl, sc), (el, ec))| {
            if index < sl || index > el {
                None
            } else {
                let start = if index == sl { sc } else { 0 };
                let end = if index == el { ec } else { line_char_count };
                if start < end {
                    Some((start, end))
                } else {
                    None
                }
            }
        });

        let mut run_style: Option<Style> = None;
        let mut run_text = String::new();
        let mut visible_count = 0usize;
        for (expanded_index, ch) in expanded_chars.iter().enumerate() {
            if expanded_index < scroll_x {
                continue;
            }
            if expanded_index >= scroll_x + text_width as usize {
                break;
            }
            let original = *mapping.get(expanded_index).unwrap_or(&0);
            let mut style = Style::default().fg(theme.fg).bg(line_bg);
            if let Some(kind) = token_kind_at(&tokens, original) {
                style = style
                    .fg(theme.token_color(kind))
                    .add_modifier(theme.token_modifier(kind));
            }
            if let Some((start, end)) = selection_range {
                if original >= start && original < end {
                    style = style.bg(theme.selection);
                }
            }
            match &run_style {
                Some(current) if *current == style => run_text.push(*ch),
                Some(current) => {
                    spans.push(Span::styled(std::mem::take(&mut run_text), *current));
                    run_style = Some(style);
                    run_text.push(*ch);
                }
                None => {
                    run_style = Some(style);
                    run_text.push(*ch);
                }
            }
            // A wide (CJK) character occupies two columns but only one cell
            // is available here; render it in place and skip the next column.
            let char_width = UnicodeWidthChar::width(*ch).unwrap_or(0);
            if char_width > 1 {
                visible_count += char_width - 1;
            }
            visible_count += 1;
        }
        if let Some(style) = run_style {
            if !run_text.is_empty() {
                spans.push(Span::styled(run_text, style));
            }
        }

        // Fill the rest of the row so current-line / debug backgrounds span it.
        let used = gutter_width as usize + visible_count;
        if used < total_width {
            spans.push(Span::styled(
                " ".repeat(total_width - used),
                Style::default().bg(line_bg),
            ));
        }

        lines.push(Line::from(spans));
    }

    let text_area = Rect::new(inner.x, inner.y, gutter_width + text_width, inner.height);
    frame.render_widget(Paragraph::new(lines), text_area);

    if let Some(bar) = app.layout.editor_scrollbar {
        render_scrollbar(frame, bar, line_count, height, scroll_y, theme);
    }

    // Remember where the caret is so the completion popup can anchor there.
    let display_col = app.editor.cursor_display_col(tab_width);
    if display_col >= scroll_x && display_col < scroll_x + text_width as usize {
        let x = text_rect.x + (display_col - scroll_x) as u16;
        let y = text_rect.y + cursor_line.saturating_sub(scroll_y) as u16;
        if y < text_rect.y + text_rect.height {
            app.layout.cursor_screen = Some((x, y));
        }
    }

    // ── Ghost text (幽灵文本): dim inline suggestion at an end-of-line caret.
    if let Some(ghost) = &app.ghost {
        let at_cursor = ghost.line == app.editor.cursor_line
            && ghost.col == app.editor.cursor_col
            && app.editor.cursor_col == app.editor.line_len(ghost.line);
        if at_cursor {
            if let Some((cx, cy)) = app.layout.cursor_screen {
                if cy < area.y + area.height {
                    let max_chars =
                        (area.x + area.width).saturating_sub(cx) as usize;
                    let buffer = frame.buffer_mut();
                    for (k, ch) in ghost.text.chars().take(max_chars).enumerate() {
                        let cell = &mut buffer[(cx + k as u16, cy)];
                        cell.set_symbol(&ch.to_string());
                        cell.set_style(
                            Style::default().fg(theme.comment).bg(theme.bg),
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Markdown / image views
// ---------------------------------------------------------------------------

fn view_title(app: &App) -> String {
    let name = app
        .editor
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Untitled".to_string());
    let mode = app.view_mode().label();
    let forced = if app.active_tab().preview_forced.is_some() {
        " · forced"
    } else {
        ""
    };
    format!(" {name} · {mode}{forced} ")
}

fn render_markdown_view(frame: &mut Frame, app: &mut App, area: Rect, focused: bool) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(view_title(app), Style::default().fg(theme.dim)))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.editor = Some(area);
    if inner.height == 0 || inner.width == 0 {
        app.layout.markdown_text = None;
        app.markdown_rendered = Vec::new();
        return;
    }

    let width = inner.width.saturating_sub(1) as usize;
    let raw = app.markdown_lines().join("\n");
    let lines = crate::markdown::render(&raw, width, &theme);
    let total = lines.len();
    let height = inner.height as usize;
    app.viewport_height = height as u16;
    let scroll = app.editor.scroll_y.min(total.saturating_sub(1));

    // Remember the plain text of every rendered line so the mouse handler can
    // map clicks back to (line, col) and copy the selection.
    let plain: Vec<String> = lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect();
    app.markdown_rendered = plain.clone();

    let text_rect = Rect::new(inner.x, inner.y, width as u16, inner.height);
    app.layout.markdown_text = Some(text_rect);

    let shown: Vec<Line> = lines.into_iter().skip(scroll).take(height).collect();
    let selection = app.markdown_selection;

    // Render the visible lines, painting the selected range with the
    // selection background. Selection coordinates are (line, col) over the
    // full rendered document, so we translate them into the visible window.
    let mut out: Vec<Line> = Vec::new();
    for (row, line) in shown.into_iter().enumerate() {
        let doc_line = scroll + row;
        let sel_range = selection_line_range(selection, doc_line);
        out.push(highlight_line(line, sel_range, theme));
    }
    frame.render_widget(Paragraph::new(out), text_rect);

    if inner.width > 8 {
        app.layout.editor_scrollbar = Some(Rect::new(
            inner.x + inner.width - 1,
            inner.y,
            1,
            inner.height,
        ));
        render_scrollbar(frame, app.layout.editor_scrollbar.unwrap(), total, height, scroll, theme);
    }
}

/// Column range (start..end) of the selection on `doc_line`, if any.
fn selection_line_range(
    selection: Option<((usize, usize), (usize, usize))>,
    doc_line: usize,
) -> Option<(usize, usize)> {
    let ((sl, sc), (el, ec)) = selection?;
    if doc_line < sl || doc_line > el {
        return None;
    }
    let start = if doc_line == sl { sc } else { 0 };
    let end = if doc_line == el { ec } else { usize::MAX };
    Some((start, end))
}

/// Rebuild a `Line` with the selection background applied to the given column
/// range. `end == usize::MAX` means "to the end of the line".
fn highlight_line(line: Line, range: Option<(usize, usize)>, theme: Theme) -> Line {
    let Some((start, end)) = range else {
        return line;
    };
    let mut col = 0usize;
    let mut spans: Vec<Span<'static>> = Vec::new();
    for span in line.spans {
        let style = span.style;
        for ch in span.content.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            let in_sel = col >= start && col < end;
            let mut st = style;
            if in_sel {
                st = st.bg(theme.selection);
            }
            spans.push(Span::styled(ch.to_string(), st));
            col += w;
        }
    }
    Line::from(spans)
}

fn render_image_view(frame: &mut Frame, app: &mut App, area: Rect, focused: bool) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(view_title(app), Style::default().fg(theme.dim)))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.editor = Some(area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    if let Some(view) = app.image_view_mut() {
        view.render(frame, inner, theme.bg);
    } else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " Image could not be opened. Ctrl+Shift+V to switch view. ",
                Style::default().fg(theme.error).bg(theme.bg),
            )),
            inner,
        );
    }
}

fn render_sash(frame: &mut Frame, app: &mut App, rect: Rect, kind: SashKind) {
    let theme = app.theme;
    // hit_test returns the per-kind variants (SashTree/SashAgent/SashDock).
    let hovered = match kind {
        SashKind::Tree => app.hover == HoverTarget::SashTree,
        SashKind::Agent => app.hover == HoverTarget::SashAgent,
        SashKind::Dock => app.hover == HoverTarget::SashDock,
    };
    // Draw a clearly visible strip: accent when hovered/active, selection
    // colour otherwise, so the resize handles stand out from the background.
    let style = if hovered {
        Style::default().bg(theme.accent).fg(theme.bg)
    } else {
        Style::default().bg(theme.selection).fg(theme.accent)
    };
    let lines: Vec<Line> = if rect.width > rect.height {
        let symbol = "─".repeat(rect.width as usize);
        vec![Line::from(Span::styled(symbol, style))]
    } else {
        (0..rect.height)
            .map(|_| Line::from(Span::styled("│", style)))
            .collect()
    };
    frame.render_widget(Paragraph::new(lines), rect);
}

// ---------------------------------------------------------------------------
// Debug panel
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Bottom dock / embedded terminal / agent
// ---------------------------------------------------------------------------

fn render_dock(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.window_bg)),
        area,
    );
    let tabs = [
        (" Terminal ", DockTab::Terminal),
        (" Debug ", DockTab::Debug),
    ];
    let mut x = area.x;
    for (index, (label, tab)) in tabs.iter().enumerate() {
        let width = label.chars().count() as u16;
        if x + width > area.x + area.width {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        let active = app.dock_tab == *tab;
        let hovered = app.hover == HoverTarget::DockTab(index);
        let style = if active {
            Style::default()
                .bg(theme.tab_active_bg)
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.window_bg).fg(theme.tab_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(*label, style)), rect);
        app.layout.dock_tabs.push((rect, match *tab {
            DockTab::Debug => 0,
            DockTab::Terminal => 1,
        }));
        x += width;
    }

    let content = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    if content.height == 0 {
        return;
    }
    app.layout.dock = Some(area);
    match app.dock_tab {
        DockTab::Terminal => render_terminal_panel(frame, app, content),
        DockTab::Debug => render_debug_panel(frame, app, content),
    }
}

fn render_terminal_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let shell = app
        .terminal
        .as_ref()
        .map(|terminal| terminal.title.clone())
        .unwrap_or_else(|| app.config.shell_command.clone());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.focus == Focus::Terminal {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(
            format!(" Terminal · {shell} "),
            Style::default().fg(theme.accent),
        ))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.term = Some(inner);
    if inner.height < 1 || inner.width < 2 {
        return;
    }
    if app.terminal.is_none() {
        app.ensure_terminal();
    }
    if let Some(terminal) = &mut app.terminal {
        terminal.resize(inner.height, inner.width);
    }
    // Keep the elevated shell's own PTY sized like this pane.
    app.elevate_resize(inner.width, inner.height);
    if let Some(terminal) = &app.terminal {
        // Convert the absolute-screen selection into terminal-local coords.
        let selection = app.term_selection.and_then(|(a, b)| {
            let la = (a.0.saturating_sub(inner.x), a.1.saturating_sub(inner.y));
            let lb = (b.0.saturating_sub(inner.x), b.1.saturating_sub(inner.y));
            if la.0 < inner.width && la.1 < inner.height {
                Some((la, lb))
            } else {
                None
            }
        });
        if let Some((col, row)) =
            crate::terminal::render(frame, terminal, inner, theme.fg, theme.bg, selection)
        {
            app.layout.term_cursor = Some((inner.x + col, inner.y + row));
        } else {
            app.layout.term_cursor = None;
        }
    } else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                " Terminal failed to start. Press Ctrl+` to retry. ",
                Style::default().fg(theme.error).bg(theme.bg),
            )),
            inner,
        );
    }
}

fn wrap_line(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let end = (index + width).min(chars.len());
        out.push(chars[index..end].iter().collect());
        index = end;
    }
    out
}

fn render_agent(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;

    // Task board view (F7): replaces the agent panel contents while on.
    if app.show_board && app.factory_board.is_some() {
        render_task_board(frame, app, area);
        return;
    }

    // OpenCode mode: the agent panel hosts the full OpenCode TUI inside its
    // own embedded terminal, scoped to the current workspace and sized to
    // the pane (resolution control).
    if app.opencode_mode() {
        app.ensure_agent_terminal();
        if let Some(term) = app.agent_terminal.as_mut() {
            // Resolution control: the TUI's grid matches this pane exactly.
            term.resize(area.height.saturating_sub(2), area.width.saturating_sub(2));
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if app.focus == Focus::Agent {
                theme.border_focus
            } else {
                theme.border
            }))
            .title(Span::styled(
                format!(" OpenCode · {} ", app.config.opencode_path),
                Style::default().fg(theme.accent_alt),
            ))
            .style(Style::default().bg(theme.panel_bg));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        app.layout.agent = Some(inner);
        if let Some(term) = &app.agent_terminal {
            crate::terminal::render(frame, term, inner, theme.fg, theme.bg, None);
        }
        // No input-box caret in this mode; the TUI draws its own cursor.
        app.layout.agent_input = None;
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.focus == Focus::Agent {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(
            format!(" Agent · {} ", app.agent.profile.default_model),
            Style::default().fg(theme.accent_alt),
        ))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.agent = Some(inner);
    if inner.height < 3 || inner.width < 10 {
        return;
    }

    let input_height = 4;
    let button_height = 1;
    let messages_height = inner.height.saturating_sub(input_height + button_height);
    let messages_rect = Rect::new(inner.x, inner.y, inner.width, messages_height);
    let input_rect = Rect::new(inner.x, inner.y + messages_height, inner.width, input_height);
    let buttons_rect = Rect::new(inner.x, inner.y + messages_height + input_height, inner.width, 1);

    let width = inner.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line> = Vec::new();

    // Conversation tabs (multi-session).
    let names = app.agent.session_names();
    {
        let mut x = inner.x;
        let mut spans: Vec<Span> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let active = index == app.agent.active_session;
            let label = format!(
                " {}{} ",
                if name.chars().count() > 12 {
                    format!("{}…", name.chars().take(11).collect::<String>())
                } else {
                    name.clone()
                },
                if active { " ●" } else { "" }
            );
            let label_width = label.chars().count() as u16;
            if x + label_width > inner.x + inner.width {
                break;
            }
            let style = if active {
                Style::default()
                    .bg(theme.tab_active_bg)
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().bg(theme.panel_bg).fg(theme.dim)
            };
            spans.push(Span::styled(label, style));
            app.layout.agent_sessions.push((Rect::new(x, inner.y, label_width, 1), index));
            x += label_width;
        }
        lines.push(Line::from(spans));
        lines.push(Line::from(Span::styled(
            format!(" {} · {} ", app.agent.profile.endpoint, app.agent.profile.default_model),
            Style::default().fg(theme.dim).bg(theme.panel_bg),
        )));
    }

    if app.agent.messages().is_empty() {
        lines.push(Line::from(Span::styled(
            " Ask about the current file. /help for agent commands.",
            Style::default().fg(theme.dim).bg(theme.panel_bg),
        )));
    }
    for message in app.agent.messages() {
        let (label, label_style) = match message.role.as_str() {
            "user" => (
                "You: ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            "tool_call" => ("🔧 ", Style::default().fg(theme.warning)),
            "tool_result" => ("   ↳ ", Style::default().fg(theme.dim)),
            _ => (
                "AI:  ",
                Style::default()
                    .fg(theme.accent_alt)
                    .add_modifier(Modifier::BOLD),
            ),
        };
        let mut first = true;
        for raw in message.content.split('\n') {
            let prefix_width = if first { label.chars().count() } else { 0 };
            for chunk in wrap_line(raw, width.saturating_sub(prefix_width)) {
                let mut spans = Vec::new();
                if first {
                    spans.push(Span::styled(label, label_style));
                    first = false;
                } else {
                    spans.push(Span::styled("     ", Style::default()));
                }
                spans.push(Span::styled(
                    chunk,
                    Style::default().fg(theme.fg).bg(theme.panel_bg),
                ));
                lines.push(Line::from(spans));
            }
        }
    }
    if app.agent.is_thinking() {
        lines.push(Line::from(Span::styled(
            " thinking...",
            Style::default()
                .fg(theme.warning)
                .bg(theme.panel_bg)
                .add_modifier(Modifier::ITALIC),
        )));
    }
    if let AgentState::Error(err) = &app.agent.state {
        lines.push(Line::from(Span::styled(
            format!(" error: {err}"),
            Style::default().fg(theme.error).bg(theme.panel_bg),
        )));
    }

    let visible = messages_rect.height as usize;
    let total = lines.len();
    let start = if app.agent.auto_scroll {
        total.saturating_sub(visible)
    } else {
        app.agent.scroll.min(total.saturating_sub(1))
    };
    let shown: Vec<Line> = lines.into_iter().skip(start).take(visible).collect();
    frame.render_widget(Paragraph::new(shown), messages_rect);

    // Input area: multi-line mini text editor with border.
    let input_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.focus == Focus::Agent {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(
            " ✎ 输入 (Enter=换行 · Ctrl+Enter=发送) ",
            Style::default().fg(theme.comment),
        ))
        .style(Style::default().bg(theme.bg));
    let input_inner = input_block.inner(input_rect);
    frame.render_widget(input_block, input_rect);
    app.layout.agent_input = Some(input_inner);

    // Render the multi-line input text with cursor.
    let input_lines: Vec<Line> = app
        .agent
        .input
        .lines()
        .map(|l| {
            Line::from(Span::styled(
                l.to_string(),
                Style::default().fg(theme.fg).bg(theme.bg),
            ))
        })
        .collect();
    let input_paragraph = Paragraph::new(if input_lines.is_empty() {
        vec![Line::from(Span::styled(
            " 输入消息…".to_string(),
            Style::default().fg(theme.comment).bg(theme.bg),
        ))]
    } else {
        input_lines
    });
    frame.render_widget(input_paragraph, input_inner);

    // Buttons + status.
    let definitions = [
        (
            AgentButton::Send,
            " Send ",
            !app.agent.is_thinking() && !app.agent.input.trim().is_empty(),
        ),
        (AgentButton::Clear, " Clear ", true),
        (
            AgentButton::Insert,
            " Insert ",
            app.agent.last_reply().is_some(),
        ),
    ];
    let mut x = buttons_rect.x;
    for (index, (button, label, enabled)) in definitions.iter().enumerate() {
        let width = label.chars().count() as u16;
        if x + width > buttons_rect.x + buttons_rect.width {
            break;
        }
        let rect = Rect::new(x, buttons_rect.y, width, 1);
        let hovered = app.hover == HoverTarget::AgentButton(index);
        let style = if !enabled {
            Style::default().bg(theme.button_bg).fg(theme.dim)
        } else if hovered {
            Style::default()
                .bg(theme.button_hover)
                .fg(theme.bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(theme.button_bg).fg(theme.button_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(*label, style)), rect);
        app.layout.agent_buttons.push((rect, *button));
        x += width + 1;
    }
    let status_color = match app.agent.state {
        AgentState::Idle => theme.success,
        AgentState::Thinking => theme.warning,
        AgentState::FetchingModels => theme.warning,
        AgentState::Error(_) => theme.error,
    };
    let status = format!(" {} ", app.agent.status_label());
    let status_width = status.chars().count() as u16;
    if status_width + 1 < buttons_rect.width {
        let rect = Rect::new(
            buttons_rect.x + buttons_rect.width - status_width,
            buttons_rect.y,
            status_width,
            1,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                status,
                Style::default().bg(status_color).fg(theme.bg),
            )),
            rect,
        );
    }
}

fn render_debug_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(
            " Debug Console ",
            Style::default().fg(theme.accent),
        ))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.layout.debug_panel = Some(area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    let paused = app.debug.status == DebugStatus::Paused;
    let python = app.debug.kind == crate::debug::DebugKind::Python;
    let active = app.debug.is_active();

    let definitions: [(DebugButton, &str, bool); 8] = [
        (DebugButton::Run, "Run", true),
        (DebugButton::Debug, "Debug", true),
        (DebugButton::Stop, "Stop", active),
        (DebugButton::Continue, "Continue", python && paused),
        (DebugButton::StepOver, "Step Over", python && paused),
        (DebugButton::StepIn, "Step In", python && paused),
        (DebugButton::StepOut, "Step Out", python && paused),
        (DebugButton::Clear, "Clear", true),
    ];

    let mut x = inner.x;
    for (_index, (button, label, enabled)) in definitions.into_iter().enumerate() {
        let text = format!(" {label} ");
        let width = text.chars().count() as u16;
        if x + width > inner.x + inner.width {
            break;
        }
        let rect = Rect::new(x, inner.y, width, 1);
        let hovered = app.hover == HoverTarget::DebugButton(button);
        let style = if !enabled {
            Style::default().bg(theme.button_bg).fg(theme.dim)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.bg)
        } else {
            Style::default().bg(theme.button_bg).fg(theme.button_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        app.layout.debug_buttons.push((rect, button));
        x += width + 1;
    }

    let status_color = match app.debug.status {
        DebugStatus::Paused => theme.warning,
        DebugStatus::Running => theme.success,
        DebugStatus::Exited => theme.dim,
        DebugStatus::Idle => theme.dim,
    };
    let status = format!(" {} ", app.debug.status_label());
    let status_width = status.chars().count() as u16;
    if status_width + 2 < inner.width {
        let rect = Rect::new(
            inner.x + inner.width - status_width - 1,
            inner.y,
            status_width,
            1,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                status,
                Style::default().bg(status_color).fg(theme.bg),
            )),
            rect,
        );
    }

    if inner.height < 2 {
        return;
    }
    let output_rect = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    app.layout.debug_output = Some(output_rect);

    let visible = output_rect.height as usize;
    let total = app.debug.output.len();
    let start = if app.debug.auto_scroll {
        total.saturating_sub(visible)
    } else {
        app.debug.scroll.min(total.saturating_sub(1))
    };
    let mut lines: Vec<Line> = Vec::new();
    for line in app.debug.output.iter().skip(start).take(visible) {
        let color = match line.kind {
            OutputKind::Stdout => theme.fg,
            OutputKind::Stderr => theme.error,
            OutputKind::Info => theme.info,
            OutputKind::Error => theme.error,
        };
        let text = format!(" {}", line.text);
        let text: String = text.chars().take(output_rect.width as usize).collect();
        lines.push(Line::from(Span::styled(
            text,
            Style::default().fg(color).bg(theme.panel_bg),
        )));
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            " Run or Debug to see output here.",
            Style::default().fg(theme.dim).bg(theme.panel_bg),
        )));
    }
    frame.render_widget(Paragraph::new(lines), output_rect);
}

// ---------------------------------------------------------------------------
// Status bar / hints
// ---------------------------------------------------------------------------

fn render_status(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.status_bg)),
        area,
    );

    let mut x = area.x;
    let mode_style = match app.mode_label() {
        "INSERT" => Style::default().bg(theme.success).fg(theme.bg),
        "NORMAL" => Style::default().bg(theme.warning).fg(theme.bg),
        "TREE" => Style::default().bg(theme.tree_dir).fg(theme.bg),
        "TERMINAL" => Style::default().bg(theme.accent_alt).fg(theme.bg),
        "AGENT" => Style::default().bg(theme.macro_).fg(theme.bg),
        _ => Style::default().bg(theme.accent).fg(theme.bg),
    };
    let mode_text = format!(" {} ", app.mode_label());
    let mode_width = mode_text.chars().count() as u16;
    let mode_rect = Rect::new(x, area.y, mode_width, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            mode_text,
            mode_style.add_modifier(Modifier::BOLD),
        )),
        mode_rect,
    );
    app.layout.status_mode = Some(mode_rect);
    x += mode_width;
    app.layout.status = Some(area);

    // Left segments are measured in display width (wide chars / CJK safe).
    let path = app.path_label();
    let col = app.editor.cursor_display_col(app.config.tab_width.max(1)) + 1;
    let segments: Vec<(String, Style)> = vec![
        (
            format!(" {path} "),
            Style::default().bg(theme.status_bg).fg(theme.status_fg),
        ),
        (
            format!(" Ln {}, Col {} ", app.editor.cursor_line + 1, col),
            Style::default().bg(theme.status_bg).fg(theme.accent),
        ),
        (
            if app.editor.modified {
                " [Modified] ".to_string()
            } else {
                " [Saved] ".to_string()
            },
            Style::default()
                .bg(theme.status_bg)
                .fg(if app.editor.modified {
                    theme.warning
                } else {
                    theme.dim
                }),
        ),
        (
            format!(" {} ", app.language().name()),
            Style::default().bg(theme.status_bg).fg(theme.info),
        ),
        (
            format!(" {} ", app.theme.name.label()),
            Style::default().bg(theme.status_bg).fg(theme.accent_alt),
        ),
    ];

    let right = area.x + area.width;
    for (index, (text, style)) in segments.iter().enumerate() {
        let width = text.width() as u16;
        if x + width > right {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        frame.render_widget(Paragraph::new(Span::styled(text.clone(), *style)), rect);
        match index {
            1 => app.layout.status_pos = Some(rect),
            4 => app.layout.status_theme = Some(rect),
            _ => {}
        }
        x += width;
    }

    // Right-aligned status message: truncated from the start with "..."
    // while keeping the tail (the most useful part) visible.
    if let Some(message) = &app.status {
        let available = right.saturating_sub(x);
        if available > 4 {
            let color = if app.status_is_error {
                theme.error
            } else {
                theme.success
            };
            let mut truncated = message.clone();
            crate::app::truncate_from_start(&mut truncated, available as usize - 1);
            let width = truncated.width() as u16;
            if width > 0 {
                let rect = Rect::new(right - width, area.y, width, 1);
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        truncated.as_str(),
                        Style::default().bg(theme.status_bg).fg(color),
                    )),
                    rect,
                );
            }
        }
    }
}

fn render_hints(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.window_bg)),
        area,
    );

    let text = if app.dialog.is_some() {
        "Left/Right select  Enter confirm  Esc cancel"
    } else if app.palette_open {
        "type to filter  Up/Down select  Enter run  Esc close"
    } else if app.completion.is_some() {
        "Up/Down select  Tab/Enter complete  Esc dismiss"
    } else if app.focus == Focus::Terminal {
        "Type to use the shell  Ctrl+Tab editor  Ctrl+Q quit"
    } else if app.focus == Focus::Agent {
        "Enter send  Ctrl+I insert reply  Up/Down scroll  Esc editor"
    } else if app.focus == Focus::FileTree {
        "Enter open  j/k move  h/l collapse  Tab editor  Right-click menu"
    } else {
        "Ctrl+S save  Ctrl+P commands  F5 run  F6 debug  F9 breakpoint  Ctrl+Space complete  Ctrl+Q quit"
    };

    let mut spans: Vec<Span> = Vec::new();
    for chunk in text.split("  ") {
        let mut parts = chunk.splitn(2, ' ');
        let key = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        if !key.is_empty() {
            spans.push(Span::styled(
                format!(" {key} "),
                Style::default().bg(theme.button_bg).fg(theme.accent),
            ));
        }
        if !rest.is_empty() {
            spans.push(Span::styled(
                format!("{rest}  "),
                Style::default().bg(theme.window_bg).fg(theme.dim),
            ));
        }
    }
    let max = area.width as usize;
    let line = Line::from(spans);
    let _ = max;
    frame.render_widget(Paragraph::new(line), area);
}

// ---------------------------------------------------------------------------
// Overlays
// ---------------------------------------------------------------------------

fn render_dropdown(frame: &mut Frame, app: &mut App) {
    let theme = app.theme;
    let menu = match app.menu_open {
        Some(menu) => menu,
        None => return,
    };
    let items = commands::menu_items(menu);
    let width = items
        .iter()
        .map(|item| item.label.chars().count() + item.shortcut.chars().count() + 6)
        .max()
        .unwrap_or(20) as u16;
    let width = width.max(22);
    let height = items.len() as u16 + 2;

    let anchor = app
        .layout
        .menu_items
        .iter()
        .find(|(_, m)| *m == menu)
        .map(|(rect, _)| *rect)
        .unwrap_or(Rect::new(0, 1, 10, 1));
    let screen = app.layout.screen;
    let x = anchor.x.min(screen.x + screen.width.saturating_sub(width));
    let y = anchor.y + 1;
    let rect = Rect::new(x, y, width, height.min(screen.y + screen.height - y));
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focus))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.dropdown = Some(rect);
    app.layout.dropdown_items.clear();

    for (index, item) in items.iter().enumerate() {
        let row = Rect::new(inner.x, inner.y + index as u16, inner.width, 1);
        if row.y >= inner.y + inner.height {
            break;
        }
        let hovered = app.hover == HoverTarget::DropdownItem(index);
        let style = if hovered {
            Style::default().bg(theme.selection).fg(theme.fg)
        } else if item.enabled {
            Style::default().bg(theme.popup_bg).fg(theme.fg)
        } else {
            Style::default().bg(theme.popup_bg).fg(theme.dim)
        };
        let label = format!(" {}", item.label);
        let shortcut = format!("{} ", item.shortcut);
        let pad = inner
            .width
            .saturating_sub(label.chars().count() as u16 + shortcut.chars().count() as u16);
        let text = format!("{label}{}{shortcut}", " ".repeat(pad as usize));
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row);
        app.layout.dropdown_items.push((row, index));
    }
}

fn render_context_menu(frame: &mut Frame, app: &mut App) {
    let theme = app.theme;
    let menu = match &app.context_menu {
        Some(menu) => menu,
        None => return,
    };
    let width = menu
        .items
        .iter()
        .map(|item| item.0.chars().count() + 6)
        .max()
        .unwrap_or(18) as u16;
    let width = width.max(20);
    let height = menu.items.len() as u16 + 2;
    let screen = app.layout.screen;
    let x = (menu.position.0 as u16).min(screen.x + screen.width.saturating_sub(width));
    let y = menu.position.1 as u16;
    let max_height = screen.y + screen.height.saturating_sub(y);
    let rect = Rect::new(x, y, width, height.min(max_height));
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focus))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.context_menu = Some(rect);
    app.layout.context_items.clear();

    for (index, item) in menu.items.iter().enumerate() {
        let row = Rect::new(inner.x, inner.y + index as u16, inner.width, 1);
        if row.y >= inner.y + inner.height {
            break;
        }
        let hovered = app.hover == HoverTarget::ContextItem(index);
        let style = if false { // ContextMenu items don't have enabled field
            Style::default().bg(theme.popup_bg).fg(theme.dim)
        } else if hovered {
            Style::default().bg(theme.selection).fg(theme.fg)
        } else {
            Style::default().bg(theme.popup_bg).fg(theme.fg)
        };
        let label = format!(" {}", item.0);
        let shortcut = ""; // ContextMenu items don't have shortcut field
        let pad = inner
            .width
            .saturating_sub(label.chars().count() as u16);
        let text = format!("{label}{}{}", " ".repeat(pad as usize), shortcut);
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row);
        app.layout.context_items.push((row, index));
    }
}

fn render_completion(frame: &mut Frame, app: &mut App) {
    let theme = app.theme;
    let completion = match &mut app.completion {
        Some(completion) => completion,
        None => return,
    };
    let anchor = app
        .layout
        .cursor_screen
        .unwrap_or((completion.anchor_x as u16, completion.anchor_y as u16));
    let width = completion
        .items
        .iter()
        .map(|item| item.chars().count())
        .max()
        .unwrap_or(10) as u16
        + 4;
    let width = width.clamp(20, 60);
    let visible = completion.items.len().min(10);
    let height = visible as u16 + 2;
    let screen = app.layout.screen;

    let mut x = anchor.0;
    let mut y = anchor.1 + 1;
    if x + width > screen.x + screen.width {
        x = (screen.x + screen.width).saturating_sub(width);
    }
    if y + height > screen.y + screen.height {
        y = anchor.1.saturating_sub(height);
    }
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(
            format!(" Completion · {} ", completion.items.len()),
            Style::default().fg(theme.accent),
        ))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.completion = Some(rect);
    app.layout.completion_items.clear();

    completion.ensure_visible(visible.max(1));
    for row in 0..visible {
        let index = completion.scroll + row;
        if index >= completion.items.len() {
            break;
        }
        let item = &completion.items[index];
        let row_rect = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
        let style = if index == completion.selected {
            Style::default().bg(theme.accent).fg(theme.bg)
        } else if app.hover == HoverTarget::CompletionRow(row) {
            Style::default().bg(theme.hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.popup_bg).fg(theme.fg)
        };
        let text = format!(" {} ", item);
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row_rect);
        app.layout.completion_items.push(row_rect);
    }
}

fn render_palette(frame: &mut Frame, app: &mut App) {
    let theme = app.theme;
    let screen = app.layout.screen;
    let width = (screen.width as u32 * 6 / 10).clamp(44, 90) as u16;
    let height = (screen.height as u32 * 6 / 10).clamp(12, 28) as u16;
    let x = screen.x + (screen.width.saturating_sub(width)) / 2;
    let y = screen.y + (screen.height.saturating_sub(height)) / 2;
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(
            " Command Palette ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.palette = Some(rect);

    let input_rect = Rect::new(inner.x, inner.y, inner.width, 1);
    let prefix = "> ";
    let query = app.palette_query.clone();
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(prefix, Style::default().fg(theme.accent).bg(theme.popup_bg)),
            Span::styled(
                query.clone(),
                Style::default().fg(theme.fg).bg(theme.popup_bg),
            ),
        ])),
        input_rect,
    );
    app.layout.palette_input = Some(Rect::new(
        inner.x + prefix.chars().count() as u16,
        inner.y,
        inner.width.saturating_sub(prefix.chars().count() as u16),
        1,
    ));

    if inner.height > 2 {
        let line = Rect::new(inner.x, inner.y + 1, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(
                "─".repeat(inner.width as usize),
                Style::default().fg(theme.border).bg(theme.popup_bg),
            )),
            line,
        );
    }

    let items = commands::palette_items(&app.palette_query);
    if app.palette_selected >= items.len() {
        app.palette_selected = items.len().saturating_sub(1);
    }
    let list_top = inner.y + 2;
    let visible = inner.height.saturating_sub(2) as usize;
    let start = if app.palette_selected >= visible {
        app.palette_selected + 1 - visible
    } else {
        0
    };
    app.layout.palette_items.clear();
    for (offset, (label, command)) in items.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let row = Rect::new(inner.x, list_top + offset as u16, inner.width, 1);
        let selected = index == app.palette_selected;
        let hovered = app.hover == HoverTarget::PaletteRow(offset);
        let style = if selected {
            Style::default().bg(theme.accent).fg(theme.bg)
        } else if hovered {
            Style::default().bg(theme.hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.popup_bg).fg(theme.fg)
        };
        let shortcut = commands::PALETTE
            .iter()
            .find(|entry| entry.command == *command)
            .map(|entry| entry.shortcut)
            .unwrap_or("");
        let text_label = format!(" {label}");
        let shortcut_text = format!("{shortcut} ");
        let pad = inner.width.saturating_sub(
            text_label.chars().count() as u16 + shortcut_text.chars().count() as u16,
        );
        let text = format!("{text_label}{}{shortcut_text}", " ".repeat(pad as usize));
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row);
        app.layout.palette_items.push((row, *command));
    }
}

fn render_dialog(frame: &mut Frame, app: &mut App) {
    let theme = app.theme;
    let dialog = match &app.dialog {
        Some(dialog) => dialog,
        None => return,
    };
    if dialog.kind == crate::app::DialogKind::Settings {
        render_settings_dialog(frame, app, theme);
        return;
    }
    let screen = app.layout.screen;
    let width = (screen.width as u32 * 6 / 10).clamp(44, 76) as u16;
    let height: u16 = if dialog.kind == crate::app::DialogKind::Quit {
        9
    } else {
        7
    };
    let x = screen.x + (screen.width.saturating_sub(width)) / 2;
    let y = screen.y + (screen.height.saturating_sub(height)) / 2;
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(
            dialog.kind.title(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.dialog = Some(rect);
    app.layout.dialog_buttons.clear();

    let label = dialog.kind.label();
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!(" {label}"),
            Style::default().fg(theme.dim).bg(theme.popup_bg),
        )),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    if dialog.kind.is_text() {
        let input_rect = Rect::new(inner.x, inner.y + 2, inner.width, 1);
        let label_width = label.chars().count() as u16 + 2;
        let field = Rect::new(
            inner.x + label_width,
            inner.y + 2,
            inner.width.saturating_sub(label_width),
            1,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                dialog.input.clone(),
                Style::default().fg(theme.fg).bg(theme.popup_bg),
            )),
            field,
        );
        app.layout.dialog_input = Some(field);
        let _ = input_rect;
    } else {
        let message = "Your buffer has unsaved changes.";
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" {message}"),
                Style::default().fg(theme.warning).bg(theme.popup_bg),
            )),
            Rect::new(inner.x, inner.y + 2, inner.width, 1),
        );
        let file = app.path_label();
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" {file}"),
                Style::default().fg(theme.dim).bg(theme.popup_bg),
            )),
            Rect::new(inner.x, inner.y + 3, inner.width, 1),
        );
    }

    let buttons = dialog.kind.buttons();
    let mut total: u16 = 0;
    for (index, button) in buttons.iter().enumerate() {
        total += button.chars().count() as u16 + 4;
        if index + 1 < buttons.len() {
            total += 1;
        }
    }
    let mut bx = inner.x + (inner.width.saturating_sub(total)) / 2;
    let by = inner.y + inner.height.saturating_sub(1);
    let selected = dialog.selected;
    for (index, button) in buttons.iter().enumerate() {
        let text = format!("  {button}  ");
        let width = text.chars().count() as u16;
        let row = Rect::new(bx, by, width, 1);
        let hovered = app.hover == HoverTarget::DialogButton(index);
        let style = if index == selected {
            Style::default()
                .bg(theme.accent)
                .fg(theme.bg)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.button_bg).fg(theme.button_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row);
        app.layout.dialog_buttons.push((row, index));
        bx += width + 1;
    }
}

// ---------------------------------------------------------------------------
// Settings dialog
// ---------------------------------------------------------------------------

/// A settings field: (label, current value, is_bool).
pub type SettingField = (&'static str, String, bool);

pub fn settings_fields(app: &App) -> Vec<SettingField> {
    let Some(draft) = &app.settings_draft else {
        return Vec::new();
    };
    vec![
        ("Agent endpoint", draft.profile_endpoint.clone(), false),
        ("Agent model", draft.profile_model.clone(), false),
        ("Agent API key", mask_secret(&draft.profile_api_key), false),
        ("Agent shell tools", draft.profile_allow_shell.to_string(), true),
        ("Shell command", draft.shell_command.clone(), false),
        ("Shell args", draft.shell_args.clone(), false),
        ("Python command", draft.python_command.clone(), false),
        ("Tab width", draft.tab_width.clone(), false),
        ("Tree width", draft.file_tree_width.clone(), false),
        ("Agent width", draft.agent_width.clone(), false),
        ("Dock height", draft.debug_panel_height.clone(), false),
        ("Theme", draft.theme.clone(), false),
        ("UI background", draft.ui_bg.clone(), false),
        ("UI foreground", draft.ui_fg.clone(), false),
        ("UI accent", draft.ui_accent.clone(), false),
        ("UI accent alt", draft.ui_accent_alt.clone(), false),
        ("UI selection", draft.ui_selection.clone(), false),
        ("UI panel bg", draft.ui_panel_bg.clone(), false),
        ("UI border", draft.ui_border.clone(), false),
        ("UI border focus", draft.ui_border_focus.clone(), false),
        ("UI error", draft.ui_error.clone(), false),
        ("UI warning", draft.ui_warning.clone(), false),
        ("UI success", draft.ui_success.clone(), false),
        ("UI comment", draft.ui_comment.clone(), false),
        ("UI keyword", draft.ui_keyword.clone(), false),
        ("UI string", draft.ui_string.clone(), false),
        ("UI number", draft.ui_number.clone(), false),
        ("Show hints", draft.show_hints.to_string(), true),
    ]
}

fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        "*".repeat(value.len().min(12))
    }
}

fn render_settings_dialog(frame: &mut Frame, app: &mut App, theme: crate::theme::Theme) {
    let screen = app.layout.screen;
    let width = (screen.width as u32 * 7 / 10).clamp(60, 110) as u16;
    // 27 fields + 2 header rows + 2 footer rows.
    let height = (27 + 4).min(screen.height.saturating_sub(2));
    let x = screen.x + (screen.width.saturating_sub(width)) / 2;
    let y = screen.y + (screen.height.saturating_sub(height)) / 2;
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(
            " Settings ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.popup_bg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    app.layout.dialog = Some(rect);
    app.layout.dialog_buttons.clear();
    app.layout.dialog_settings_fields.clear();
    app.layout.dialog_input = None;

    let fields = settings_fields(app);
    let selected = app.dialog.as_ref().map(|d| d.selected).unwrap_or(0);

    // Header hint.
    frame.render_widget(
        Paragraph::new(Span::styled(
            " \u{2191}\u{2193} select  |  Enter/Space toggle  |  type to edit  |  Esc cancel ",
            Style::default().fg(theme.dim).bg(theme.popup_bg),
        )),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );

    // Column layout: label | value.
    let label_w = 16;
    let value_x = inner.x + label_w + 1;
    let value_w = inner.width.saturating_sub(label_w + 2);

    let list_top = inner.y + 1;
    let list_h = inner.height.saturating_sub(3);
    let start = selected.saturating_sub(list_h as usize / 2).min(fields.len().saturating_sub(list_h as usize));
    let visible = (list_h as usize).min(fields.len() - start);

    for i in 0..visible {
        let idx = start + i;
        let row_y = list_top + i as u16;
        let (label, ref value, is_bool) = fields[idx];
        let is_selected = idx == selected;

        let row_rect = Rect::new(inner.x, row_y, inner.width, 1);
        app.layout.dialog_settings_fields.push((row_rect, idx));

        let label_style = if is_selected {
            Style::default().fg(theme.accent).bg(theme.popup_bg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.dim).bg(theme.popup_bg)
        };
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" {label:<label_w$}", label_w = label_w as usize - 1),
                label_style,
            )),
            Rect::new(inner.x, row_y, label_w + 1, 1),
        );

        if is_bool {
            let toggle = if value == "true" { "[x]" } else { "[ ]" };
            let style = if is_selected {
                Style::default().fg(theme.accent).bg(theme.current_line).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg).bg(theme.popup_bg)
            };
            frame.render_widget(
                Paragraph::new(Span::styled(format!(" {toggle} "), style)),
                Rect::new(value_x, row_y, value_w, 1),
            );
        } else {
            let style = if is_selected {
                Style::default().fg(theme.fg).bg(theme.current_line)
            } else {
                Style::default().fg(theme.fg).bg(theme.popup_bg)
            };
            let display = if value.is_empty() {
                Span::styled(" <unset>", Style::default().fg(theme.dim).bg(theme.popup_bg))
            } else {
                Span::styled(value.clone(), style)
            };
            frame.render_widget(Paragraph::new(display), Rect::new(value_x, row_y, value_w, 1));
        }
    }

    // Scrollbar for the field list.
    render_scrollbar(
        frame,
        Rect::new(inner.x + inner.width - 1, list_top, 1, list_h),
        fields.len(),
        list_h as usize,
        start,
        theme,
    );

    // Buttons.
    let buttons = dialog_kind_buttons(app);
    let mut total: u16 = 0;
    for (index, button) in buttons.iter().enumerate() {
        total += button.chars().count() as u16 + 4;
        if index + 1 < buttons.len() {
            total += 1;
        }
    }
    let mut bx = inner.x + (inner.width.saturating_sub(total)) / 2;
    let by = inner.y + inner.height.saturating_sub(1);
    let selected_button = app.dialog.as_ref().map(|d| d.button).unwrap_or(0);
    for (index, button) in buttons.iter().enumerate() {
        let text = format!("  {button}  ");
        let width_b = text.chars().count() as u16;
        let row = Rect::new(bx, by, width_b, 1);
        let hovered = app.hover == crate::types::HoverTarget::DialogButton(index);
        let style = if index == selected_button {
            Style::default()
                .bg(theme.accent)
                .fg(theme.bg)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::default().bg(theme.button_hover).fg(theme.fg)
        } else {
            Style::default().bg(theme.button_bg).fg(theme.button_fg)
        };
        frame.render_widget(Paragraph::new(Span::styled(text, style)), row);
        app.layout.dialog_buttons.push((row, index));
        bx += width_b + 1;
    }
}

/// The Settings dialog reuses the same button row as the generic dialog but
/// its `selected` index is a field index, so buttons are addressed by their
/// own index space (0..buttons.len()).
fn dialog_kind_buttons(app: &App) -> &'static [&'static str] {
    app.dialog
        .as_ref()
        .map(|d| d.kind.buttons())
        .unwrap_or(&["OK", "Cancel"])
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn render_scrollbar(
    frame: &mut Frame,
    rect: Rect,
    total: usize,
    viewport: usize,
    offset: usize,
    theme: Theme,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let height = rect.height as usize;
    let track = Style::default().fg(theme.border).bg(theme.bg);
    let thumb = Style::default().fg(theme.accent).bg(theme.bg);
    let mut lines: Vec<Line> = Vec::new();
    if total <= viewport || total == 0 {
        for _ in 0..height {
            lines.push(Line::from(Span::styled("│", track)));
        }
    } else {
        let thumb_height =
            (((viewport as f32 / total as f32) * height as f32).round() as usize).clamp(1, height);
        let max_offset = total - viewport;
        let thumb_top =
            ((offset as f32 / max_offset as f32) * (height - thumb_height) as f32).round() as usize;
        for row in 0..height {
            if row >= thumb_top && row < thumb_top + thumb_height {
                lines.push(Line::from(Span::styled("█", thumb)));
            } else {
                lines.push(Line::from(Span::styled("│", track)));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), rect);
}

fn position_cursor(frame: &mut Frame, app: &App) {
    let screen = app.layout.screen;
    let mut position: Option<(u16, u16)> = None;

    if let Some(dialog) = &app.dialog {
        if dialog.kind.is_text() {
            if let Some(field) = app.layout.dialog_input {
                let offset = dialog
                    .input
                    .chars()
                    .count()
                    .min(field.width.saturating_sub(1) as usize)
                    as u16;
                position = Some((field.x + offset, field.y));
            }
        }
    } else if app.palette_open {
        if let Some(field) = app.layout.palette_input {
            let offset = app
                .palette_query
                .chars()
                .count()
                .min(field.width.saturating_sub(1) as usize) as u16;
            position = Some((field.x + offset, field.y));
        }
    } else if app.focus == Focus::Terminal {
        position = app.layout.term_cursor;
    } else if app.focus == Focus::Agent {
        if let Some(field) = app.layout.agent_input {
            let offset = app
                .agent
                .input
                .chars()
                .count()
                .min(field.width.saturating_sub(1) as usize) as u16;
            position = Some((field.x + offset, field.y));
        }
    } else if app.focus == Focus::Editor {
        position = app.layout.cursor_screen;
    }

    if let Some((x, y)) = position {
        if x < screen.x + screen.width && y < screen.y + screen.height {
            frame.set_cursor_position(Position::new(x, y));
        }
    }

    // ── Terminal browser
    if app.browser.is_some() {
        render_browser(frame, app, screen);
        return;
    }
    // ── TUI file/folder picker overlay
    if app.picker.is_some() {
        render_file_picker(frame, app, screen);
        return;
    }
    // ── SecurityGate approval card (三道闸门) ──────────────────────────
    if !app.sandbox.lock().unwrap().is_empty() {
        render_approval_card(frame, app, screen);
    }
}

/// TUI file/folder picker overlay (replaces the PowerShell dialog).
fn render_file_picker(frame: &mut Frame, app: &App, screen: Rect) {
    let theme = app.theme;
    let Some(picker) = &app.picker else { return };
    let width = (screen.width / 3 * 2).min(80).max(40);
    let height = (screen.height - 4).min(24);
    let x = screen.x + (screen.width - width) / 2;
    let y = screen.y + (screen.height - height) / 2;
    let area = Rect::new(x, y, width, height);
    frame.render_widget(Clear, area);
    let title = match picker.mode {
        crate::app::PickMode::File => " 选择文件 ",
        crate::app::PickMode::Folder => " 选择文件夹 ",
    };
    // Path display in the title bar.
    let path_display = if picker.showing_drives {
        "💻 可用磁盘".to_string()
    } else {
        format!("📂 {}", picker.dir.display())
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(title, Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // Full path display below the title.
    let path_style = Style::default().fg(theme.accent_alt).bg(theme.panel_bg);
    frame.render_widget(
        Paragraph::new(Span::styled(path_display, path_style)),
        Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), 1),
    );
    let list_area = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), inner.height.saturating_sub(2));
    let mut lines: Vec<Line> = Vec::new();
    for (index, (name, is_dir)) in picker.entries.iter().enumerate() {
        let selected = index == picker.selected;
        let icon = if picker.showing_drives {
            "💻"
        } else if *is_dir {
            "📁"
        } else {
            "📄"
        };
        let label = format!(" {} {}", icon, name);
        let style = if selected {
            Style::default().fg(theme.accent).bg(theme.tab_active_bg).add_modifier(Modifier::BOLD)
        } else if picker.showing_drives || *is_dir {
            Style::default().fg(theme.accent_alt).bg(theme.panel_bg)
        } else {
            Style::default().fg(theme.fg).bg(theme.panel_bg)
        };
        lines.push(Line::from(Span::styled(label, style)));
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(" (空目录)", Style::default().fg(theme.comment))));
    }
    frame.render_widget(Paragraph::new(lines), list_area);
    let hint = if picker.showing_drives {
        " Enter 切换磁盘 · Esc 取消"
    } else if picker.mode == crate::app::PickMode::Folder {
        " ↑/↓ 导航 · Enter 进入 · Backspace 上级 · Ctrl+Enter 选此目录 · Esc 取消"
    } else {
        " ↑/↓ 导航 · Enter 打开 · Backspace 上级/盘符 · Esc 取消"
    };
    let hint_area = Rect::new(inner.x + 1, area.y + area.height - 2, inner.width.saturating_sub(2), 1);
    frame.render_widget(Paragraph::new(Span::styled(hint, Style::default().fg(theme.comment))), hint_area);
}
/// Terminal browser: render a web page as text in the terminal.
fn render_browser(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let Some(page) = &app.browser else { return };
    let title = match &page.status {
        crate::browser::BrowserStatus::Loading => format!(" 🌐 {} · 加载中… ", page.url),
        crate::browser::BrowserStatus::Loaded => format!(" 🌐 {} ", page.url),
        crate::browser::BrowserStatus::Error(e) => format!(" 🌐 {} · 错误: {} ", page.url, e),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(title, Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines: Vec<Line> = page.text_lines.iter().map(|l| {
        Line::from(Span::styled(l.clone(), Style::default().fg(theme.fg).bg(theme.bg)))
    }).collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
/// Task board: the AI factory's DAG progress, rendered in the agent panel
/// slot when toggled with F7 (or automatically while a batch runs).
fn render_task_board(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let Some(board) = &app.factory_board else {
        return;
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.show_board {
            theme.border_focus
        } else {
            theme.border
        }))
        .title(Span::styled(
            format!(
                " 任务看板 · {} · L{} {} ",
                board.goal,
                board.level + 1,
                if board.finished { "✓ 完成" } else { "运行中" }
            ),
            Style::default().fg(theme.accent),
        ))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    for node in &board.nodes {
        let (icon, style) = match node.status {
            crate::orchestrator::NodeStatus::Pending => ("◌", Style::default().fg(theme.comment)),
            crate::orchestrator::NodeStatus::Running => ("▶", Style::default().fg(theme.accent)),
            crate::orchestrator::NodeStatus::Gated => ("⏸", Style::default().fg(theme.warning)),
            crate::orchestrator::NodeStatus::Done => ("✓", Style::default().fg(theme.success)),
            crate::orchestrator::NodeStatus::Failed => ("✗", Style::default().fg(theme.error)),
        };
        let kind = match node.kind {
            crate::orchestrator::TaskKind::WriteFile => "W",
            crate::orchestrator::TaskKind::Verify => "V",
            crate::orchestrator::TaskKind::Review => "R",
        };
        let mut line = format!("{icon} [{kind}] {} ({})", node.id, node.role);
        if !node.note.is_empty() {
            line.push_str(&format!(" — {}", node.note));
        }
        lines.push(Line::from(Span::styled(line, style)));
    }
    lines.push(Line::from(Span::styled(
        "审批卡片见终端底部 — [Y] 允许 [N] 拒绝 [d] diff",
        Style::default().fg(theme.comment),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
}
/// Bottom-centred approval card: op summary + diff preview + [Y/N/a/d] keys.
fn render_approval_card(frame: &mut Frame, app: &App, screen: Rect) {
    let theme = app.theme;
    let Some(placement) = app.sandbox.lock().unwrap().pending.first().cloned() else {
        return;
    };
    let width = screen.width.saturating_sub(8).min(96).max(48);
    let lines_needed = if app.approval_diff_view {
        placement
            .diff
            .as_ref()
            .map(|d| d.lines().count().min(14))
            .unwrap_or(0)
    } else {
        3
    };
    let height = (lines_needed as u16 + 5).min(screen.height.saturating_sub(2));
    let x = screen.x + (screen.width.saturating_sub(width)) / 2;
    let y = screen.y + screen.height.saturating_sub(height + 1);
    let area = Rect::new(x, y, width, height);

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.warning))
        .title(Span::styled(
            format!(
                " 审批 #{} · {} ",
                placement.id,
                placement.origin
            ),
            Style::default().fg(theme.warning).add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.panel_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        placement.op.label(),
        Style::default().fg(theme.fg).add_modifier(Modifier::BOLD),
    )));
    if app.approval_diff_view {
        if let Some(diff) = &placement.diff {
            for dl in diff.lines().take(lines_needed) {
                let style = if dl.starts_with('+') {
                    Style::default().fg(theme.success)
                } else if dl.starts_with('-') {
                    Style::default().fg(theme.error)
                } else {
                    Style::default().fg(theme.fg)
                };
                lines.push(Line::from(Span::styled(dl.to_string(), style)));
            }
        } else {
            lines.push(Line::from(Span::styled(
                "(shell 命令，无 diff 预览)".to_string(),
                Style::default().fg(theme.comment),
            )));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "按 [d] 查看差异".to_string(),
            Style::default().fg(theme.comment),
        )));
    }
    lines.push(Line::from(Span::styled(
        "[Y] 允许   [N] 拒绝   [a] 本次会话全部允许   [d] diff   [Esc] 拒绝",
        Style::default().fg(theme.accent),
    )));
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(paragraph, inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::DialogKind;
    use crate::config::Config;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    fn click(app: &mut App, x: f32, y: f32, kind: MouseEventKind) {
        let mouse = MouseEvent {
            kind,
            column: x as u16,
            row: y as u16,
            modifiers: KeyModifiers::NONE,
        };
        app.handle_mouse(mouse);
    }

    fn drag(app: &mut App, x1: f32, y1: f32, x2: f32, y2: f32) {
        click(app, x1, y1, MouseEventKind::Down(MouseButton::Left));
        click(app, x2, y2, MouseEventKind::Drag(MouseButton::Left));
        click(app, x2, y2, MouseEventKind::Up(MouseButton::Left));
    }

    #[test]
    fn renders_full_chrome() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        terminal
            .draw(|frame| render(frame, &mut app))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("terminal-code"));
        assert!(text.contains("File"));
        assert!(text.contains("New"));
        assert!(text.contains("Explorer"));
        assert!(text.contains("INSERT") || text.contains("NORMAL"));
    }

    #[test]
    fn renders_palette_and_theme_toggle() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.open_palette();
        terminal
            .draw(|frame| render(frame, &mut app))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Command Palette"));
    }

    #[test]
    fn renders_settings_dialog() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.begin_dialog(DialogKind::Settings);
        terminal
            .draw(|frame| render(frame, &mut app))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Agent endpoint"));
        assert!(text.contains("Agent model"));
        assert!(text.contains("UI accent"));
        assert!(text.contains("Save & Close"));
        assert!(text.contains("Revert"));
    }

    #[test]
    fn mouse_click_places_caret_in_editor() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.editor.insert_str("abc\ndef");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let rect = app.layout.editor_text.unwrap_or_default();
        assert!(rect.width > 4);
        click(
            &mut app,
            rect.x as f32 + 1.0,
            rect.y as f32 + 1.0,
            MouseEventKind::Down(MouseButton::Left),
        );
        assert_eq!(app.editor.cursor_line, 1);
        assert_eq!(app.editor.cursor_col, 1);
    }

    #[test]
    fn mouse_click_toolbar_save_opens_dialog() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let save_rect = app
            .layout
            .toolbar_buttons
            .iter()
            .find(|(_, command)| *command == Command::Save)
            .map(|(rect, _)| *rect)
            .expect("save button");
        click(
            &mut app,
            save_rect.x as f32 + 1.0,
            save_rect.y as f32,
            MouseEventKind::Down(MouseButton::Left),
        );
        assert!(matches!(
            app.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::SaveAs)
        ));
    }

    #[test]
    fn mouse_wheel_scrolls_editor() {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        for i in 0..80 {
            app.editor.insert_str(&format!("line {i}\n"));
        }
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let before = app.editor.scroll_y;
        assert!(before > 0);
        let rect = app.layout.editor_text.unwrap_or_default();
        click(&mut app, rect.x as f32 + 2.0, rect.y as f32 + 2.0, MouseEventKind::ScrollUp);
        assert!(app.editor.scroll_y < before);
    }

    #[test]
    fn mouse_drag_selects_multiple_lines() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.editor.insert_str("line one\nline two\nline three");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let rect = app.layout.editor_text.unwrap_or_default();
        assert!(rect.width > 10 && rect.height > 2);
        drag(&mut app, rect.x as f32 + 1.0, rect.y as f32, rect.x as f32 + 8.0, rect.y as f32 + 1.0);
        let selected = app.editor.selected_text().expect("selection");
        assert!(
            selected.contains('\n'),
            "selection should span lines: {selected:?}"
        );
    }

    #[test]
    fn sloppy_click_then_delete_and_enter_do_not_eat_lines() {
        // Regression: a click with 1px of downward mouse wobble used to arm a
        // selection spanning into the next line, so Delete erased the next
        // line and Enter pulled its text up.
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.editor.insert_str("first\nsecond");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let rect = app.layout.editor_text.unwrap_or_default();

        // Click at the end of "first" (row 0), mouse wobbles down one row
        // between Down and Up.
        click(&mut app, rect.x as f32 + 6.0, rect.y as f32, MouseEventKind::Down(MouseButton::Left));
        click(&mut app, rect.x as f32 + 6.0, rect.y as f32 + 1.0, MouseEventKind::Drag(MouseButton::Left));
        click(&mut app, rect.x as f32 + 6.0, rect.y as f32 + 1.0, MouseEventKind::Up(MouseButton::Left));

        // The 1px wobble is below the drag threshold: no selection.
        assert_eq!(app.editor.selected_text(), None);
        assert_eq!(app.editor.cursor_line, 0);

        // Delete at end of the line must not swallow "second".
        app.editor.delete();
        assert_eq!(app.editor.rope.to_string(), "firstsecond");
        app.editor.undo();
        assert_eq!(app.editor.rope.to_string(), "first\nsecond");

        // Enter at end of the line must not pull "second" up.
        app.editor.cursor_line = 0;
        app.editor.cursor_col = 5;
        app.editor.newline();
        assert_eq!(app.editor.rope.to_string(), "first\n\nsecond");
    }

    #[test]
    fn real_drag_still_selects_after_threshold() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.editor.insert_str("alpha\nbeta");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let rect = app.layout.editor_text.unwrap_or_default();
        drag(&mut app, rect.x as f32 + 1.0, rect.y as f32, rect.x as f32 + 4.0, rect.y as f32 + 1.0);
        let selected = app.editor.selected_text().expect("selection");
        assert!(selected.contains("lph"), "got {selected:?}");
    }

    #[test]
    fn completion_popup_renders_with_candidates() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        app.editor.path = Some(std::path::PathBuf::from("sample.rs"));
        app.editor.insert_str("printer\n");
        app.editor.insert_str("pri");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        app.trigger_completion();
        assert!(app.completion.is_some(), "completion should open");
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Completion"), "popup missing: {text}");
        assert!(text.contains("printer") || text.contains("print"));
    }

    #[test]
    fn mouse_click_tree_changes_focus() {
        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default());
        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let rect = app.layout.tree_rows.unwrap_or_default();
        if rect.height > 0 && rect.width > 0 {
            click(
                &mut app,
                rect.x as f32 + 1.0,
                rect.y as f32,
                MouseEventKind::Down(MouseButton::Left),
            );
            assert_eq!(app.focus, Focus::FileTree);
        }
    }
}


//! Text buffer and editing logic, built on top of `ropey`.
//!
//! The cursor is a `(line, column)` pair where `column` is a *character* index
//! inside the line. The editor also owns a selection anchor (for mouse / shift
//! selection), a simple undo stack and a "free scroll" flag so the mouse wheel
//! can move the viewport independently of the cursor.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ropey::Rope;

use crate::completion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
}

#[derive(Clone)]
#[derive(Debug)]
struct Snapshot {
    rope: Rope,
    cursor_line: usize,
    cursor_col: usize,
    anchor: Option<(usize, usize)>,
}

#[derive(Clone, Debug)]
pub struct Editor {
    pub rope: Rope,
    pub path: Option<PathBuf>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll_y: usize,
    pub scroll_x: usize,
    /// When true the viewport was moved by the wheel and should not snap back
    /// to the cursor until the next edit / explicit navigation.
    pub free_scroll: bool,
    pub modified: bool,
    pub mode: Mode,
    /// Other end of the current selection.
    pub selection_anchor: Option<(usize, usize)>,
    /// Bumped on every buffer mutation; used to invalidate syntax caches.
    pub generation: u64,
    /// View mode for preview (Text, Markdown, Image).
    pub view_mode: crate::syntax::ViewMode,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl Editor {
    pub fn empty() -> Self {
        Self {
            rope: Rope::new(),
            path: None,
            cursor_line: 0,
            cursor_col: 0,
            scroll_y: 0,
            scroll_x: 0,
            free_scroll: false,
            modified: false,
            mode: Mode::Insert,
            selection_anchor: None,
            generation: 0,
            view_mode: crate::syntax::ViewMode::Text,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn from_path(path: &Path) -> io::Result<Self> {
        let raw = fs::read_to_string(path)?;
        let text = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut editor = Self::empty();
        editor.rope = Rope::from_str(&text);
        editor.path = Some(path.to_path_buf());
        editor.view_mode = crate::syntax::view_mode_for(path);
        Ok(editor)
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn language(&self) -> crate::syntax::Language {
        self.path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(crate::syntax::Language::from_extension)
            .unwrap_or(crate::syntax::Language::PlainText)
    }

    /// Line text without the trailing newline, as a `Cow<str>`.
    pub fn line_text(&self, idx: usize) -> std::borrow::Cow<'_, str> {
        if idx >= self.rope.len_lines() {
            return std::borrow::Cow::Borrowed("");
        }
        let mut s = self.rope.line(idx).to_string();
        while s.ends_with('\n') || s.ends_with('\r') {
            s.pop();
        }
        std::borrow::Cow::Owned(s)
    }

    pub fn line_len(&self, idx: usize) -> usize {
        self.line_text(idx).chars().count()
    }

    fn pos_char(&self) -> usize {
        // Defensive: every rope mutation goes through here, so clamp the
        // cursor to the buffer before converting it into a char position.
        let line = self.cursor_line.min(self.line_count().saturating_sub(1));
        let col = self.cursor_col.min(self.line_len(line));
        self.rope.line_to_char(line) + col
    }

    // ------------------------------------------------------------------
    // Undo / redo
    // ------------------------------------------------------------------

    fn snapshot(&mut self) {
        self.undo.push(Snapshot {
            rope: self.rope.clone(),
            cursor_line: self.cursor_line,
            cursor_col: self.cursor_col,
            anchor: self.selection_anchor,
        });
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(Snapshot {
                rope: self.rope.clone(),
                cursor_line: self.cursor_line,
                cursor_col: self.cursor_col,
                anchor: self.selection_anchor,
            });
            self.rope = snapshot.rope;
            self.cursor_line = snapshot
                .cursor_line
                .min(self.line_count().saturating_sub(1));
            self.cursor_col = snapshot
                .cursor_col
                .min(self.line_len(self.cursor_line));
            self.selection_anchor = snapshot.anchor;
            self.free_scroll = false;
            self.modified = true;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    pub fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(Snapshot {
                rope: self.rope.clone(),
                cursor_line: self.cursor_line,
                cursor_col: self.cursor_col,
                anchor: self.selection_anchor,
            });
            self.rope = snapshot.rope;
            self.cursor_line = snapshot
                .cursor_line
                .min(self.line_count().saturating_sub(1));
            self.cursor_col = snapshot
                .cursor_col
                .min(self.line_len(self.cursor_line));
            self.selection_anchor = snapshot.anchor;
            self.free_scroll = false;
            self.modified = true;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    // ------------------------------------------------------------------
    // Selection
    // ------------------------------------------------------------------

    /// Ordered selection as ((start_line, start_col), (end_line, end_col)).
    pub fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let anchor = self.selection_anchor?;
        let cursor = (self.cursor_line, self.cursor_col);
        if anchor == cursor {
            return None;
        }
        let start = if anchor < cursor { anchor } else { cursor };
        let end = if anchor < cursor { cursor } else { anchor };
        Some((start, end))
    }

    pub fn selection_char_range(&self) -> Option<(usize, usize)> {
        let ((sl, sc), (el, ec)) = self.selection()?;
        // Clamp both endpoints to their line lengths: an anchor captured
        // before a shrink must never index past the rope.
        let sl = sl.min(self.line_count().saturating_sub(1));
        let el = el.min(self.line_count().saturating_sub(1));
        let sc = sc.min(self.line_len(sl));
        let ec = ec.min(self.line_len(el));
        let start = self.rope.line_to_char(sl) + sc;
        let end = self.rope.line_to_char(el) + ec;
        Some((start.min(end), start.max(end)))
    }

    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_char_range()?;
        if start == end {
            return None;
        }
        Some(self.rope.slice(start..end).to_string())
    }

    pub fn delete_selection_inner(&mut self) -> bool {
        if let Some((start, end)) = self.selection_char_range() {
            if start != end {
                self.rope.remove(start..end);
                self.set_cursor_char(start);
                self.modified = true;
            }
            self.selection_anchor = None;
            self.free_scroll = false;
            return true;
        }
        false
    }

    pub fn select_all(&mut self) {
        self.selection_anchor = Some((0, 0));
        self.cursor_line = self.line_count() - 1;
        self.cursor_col = self.line_len(self.cursor_line);
    }

    fn set_cursor_char(&mut self, pos: usize) {
        let pos = pos.min(self.rope.len_chars());
        let line = self.rope.char_to_line(pos);
        let line_start = self.rope.line_to_char(line);
        self.cursor_line = line;
        self.cursor_col = pos - line_start;
    }

    // ------------------------------------------------------------------
    // Mutations
    // ------------------------------------------------------------------

    fn raw_insert_char(&mut self, c: char) {
        if c == '\n' {
            self.raw_newline();
            return;
        }
        let pos = self.pos_char();
        self.rope.insert_char(pos, c);
        self.cursor_col += 1;
        self.modified = true;
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    fn raw_newline(&mut self) {
        let pos = self.pos_char();
        self.rope.insert_char(pos, '\n');
        self.cursor_line += 1;
        self.cursor_col = 0;
        self.modified = true;
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    pub fn insert_char(&mut self, c: char) {
        self.snapshot();
        self.delete_selection_inner();
        self.raw_insert_char(c);
        self.selection_anchor = None;
    }

    pub fn insert_str(&mut self, text: &str) {
        self.snapshot();
        self.delete_selection_inner();
        for c in text.chars() {
            self.raw_insert_char(c);
        }
        self.selection_anchor = None;
    }

    /// Paste text with indentation handling:
    /// - normalizes CRLF/CR line endings (Windows clipboard text)
    /// - single-line pastes are inserted as-is
    /// - a multi-line block pasted where the cursor is preceded only by
    ///   whitespace (the auto-indent position) is re-based: the block's base
    ///   indent is stripped and the current line's indent applied, so the
    ///   block aligns with the cursor instead of stacking its original
    ///   column on top of the current indentation.
    /// - a multi-line block pasted mid-line keeps its own indentation.
    pub fn paste_block(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.len() > 1 && lines.last() == Some(&"") {
            lines.pop(); // trailing newline from a whole-block copy
        }
        if lines.len() == 1 || self.selection_anchor.is_some() {
            self.insert_str(&lines.join("\n"));
            return;
        }

        let line_start = self.rope.line_to_char(self.cursor_line);
        let cursor_pos = line_start + self.cursor_col.min(self.line_len(self.cursor_line));
        let prefix = self.rope.slice(line_start..cursor_pos).to_string();
        if !prefix.chars().all(|c| c == ' ' || c == '\t') {
            // Cursor mid-line: paste raw, no indent adjustment.
            self.insert_str(&lines.join("\n"));
            return;
        }

        // Base indent: the smallest leading whitespace of the pasted lines.
        let is_indent = |c: char| c == ' ' || c == '\t';
        let base = lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .map(|line| line.chars().take_while(|c| is_indent(*c)).count())
            .min()
            .unwrap_or(0);

        // First line: the cursor already sits after the current indent, so
        // only the base-stripped content is inserted. Following lines get the
        // current indent prepended; empty lines stay empty.
        let mut out = String::new();
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                out.push('\n');
            }
            if line.trim().is_empty() {
                continue;
            }
            let ws = line.chars().take_while(|c| is_indent(*c)).count();
            let strip = base.min(ws);
            if index > 0 {
                out.push_str(&prefix);
            }
            for ch in line.chars().skip(strip) {
                out.push(ch);
            }
        }
        self.insert_str(&out);
    }

    pub fn newline(&mut self) {
        self.snapshot();
        self.delete_selection_inner();
        self.raw_newline();
    }

    fn raw_backspace(&mut self) {
        if self.cursor_col > 0 {
            let pos = self.pos_char();
            self.rope.remove(pos - 1..pos);
            self.cursor_col -= 1;
            self.modified = true;
        } else if self.cursor_line > 0 {
            let line_start = self.rope.line_to_char(self.cursor_line);
            let prev_len = self.line_len(self.cursor_line - 1);
            let mut start = line_start - 1;
            if start > 0 && self.rope.char(start - 1) == '\r' {
                start -= 1;
            }
            self.rope.remove(start..line_start);
            self.cursor_line -= 1;
            self.cursor_col = prev_len;
            self.modified = true;
        }
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    fn raw_delete(&mut self) {
        let len = self.line_len(self.cursor_line);
        if self.cursor_col < len {
            let pos = self.pos_char();
            self.rope.remove(pos..pos + 1);
            self.modified = true;
        } else if self.cursor_line + 1 < self.line_count() {
            let pos = self.pos_char();
            if self.rope.char(pos) == '\r' {
                self.rope.remove(pos..pos + 1);
            }
            if pos < self.rope.len_chars() && self.rope.char(pos) == '\n' {
                self.rope.remove(pos..pos + 1);
            }
            self.modified = true;
        }
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    pub fn backspace(&mut self) {
        self.snapshot();
        if self.delete_selection_inner() {
            return;
        }
        self.raw_backspace();
    }

    pub fn delete(&mut self) {
        self.snapshot();
        if self.delete_selection_inner() {
            return;
        }
        self.raw_delete();
    }

    // ------------------------------------------------------------------
    // Motions
    // ------------------------------------------------------------------

    fn before_motion(&mut self, extend: bool) {
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some((self.cursor_line, self.cursor_col));
            }
        } else {
            self.selection_anchor = None;
        }
        self.free_scroll = false;
    }

    pub fn move_left(&mut self, extend: bool) {
        self.before_motion(extend);
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.line_len(self.cursor_line);
        }
    }

    pub fn move_right(&mut self, extend: bool) {
        self.before_motion(extend);
        let len = self.line_len(self.cursor_line);
        if self.cursor_col < len {
            self.cursor_col += 1;
        } else if self.cursor_line + 1 < self.line_count() {
            self.cursor_line += 1;
            self.cursor_col = 0;
        }
    }

    pub fn move_up(&mut self, extend: bool) {
        self.before_motion(extend);
        if self.cursor_line > 0 {
            self.cursor_line -= 1;
            let len = self.line_len(self.cursor_line);
            if self.cursor_col > len {
                self.cursor_col = len;
            }
        }
    }

    pub fn move_down(&mut self, extend: bool) {
        self.before_motion(extend);
        if self.cursor_line + 1 < self.line_count() {
            self.cursor_line += 1;
            let len = self.line_len(self.cursor_line);
            if self.cursor_col > len {
                self.cursor_col = len;
            }
        }
    }

    pub fn home(&mut self, extend: bool) {
        self.before_motion(extend);
        self.cursor_col = 0;
    }

    pub fn end(&mut self, extend: bool) {
        self.before_motion(extend);
        self.cursor_col = self.line_len(self.cursor_line);
    }

    pub fn page_up(&mut self, lines: usize, extend: bool) {
        for _ in 0..lines.max(1) {
            self.move_up(extend);
        }
    }

    pub fn page_down(&mut self, lines: usize, extend: bool) {
        for _ in 0..lines.max(1) {
            self.move_down(extend);
        }
    }

    pub fn goto_line(&mut self, one_based: usize) {
        self.cursor_line = one_based.saturating_sub(1).min(self.line_count() - 1);
        let len = self.line_len(self.cursor_line);
        if self.cursor_col > len {
            self.cursor_col = len;
        }
        self.selection_anchor = None;
        self.free_scroll = false;
    }

    // ------------------------------------------------------------------
    // Mouse helpers
    // ------------------------------------------------------------------

    /// Convert a display column (tabs expanded, wide chars counted) into a
    /// character column.
    pub fn char_col_from_display(
        &self,
        line: usize,
        display_col: usize,
        tab_width: usize,
    ) -> usize {
        let tab_width = tab_width.max(1);
        let mut col = 0;
        let mut idx = 0;
        for ch in self.rope.line(line).chars() {
            let width = display_width_char(ch, tab_width, col);
            if display_col < col + width {
                return idx;
            }
            col += width;
            idx += 1;
        }
        idx
    }

    pub fn set_cursor_click(&mut self, line: usize, char_col: usize) {
        self.cursor_line = line.min(self.line_count() - 1);
        self.cursor_col = char_col.min(self.line_len(self.cursor_line));
        self.selection_anchor = None;
        self.free_scroll = false;
    }

    pub fn scroll_vertical(&mut self, delta: isize, viewport: usize) {
        let max = self.line_count().saturating_sub(viewport.max(1));
        let target = self.scroll_y as isize + delta;
        self.scroll_y = target.clamp(0, max as isize) as usize;
        self.free_scroll = true;
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll_y = self.scroll_y.saturating_sub(lines);
        self.free_scroll = true;
    }

    pub fn scroll_down(&mut self, lines: usize) {
        let max = self.line_count().saturating_sub(1);
        self.scroll_y = (self.scroll_y + lines).min(max);
        self.free_scroll = true;
    }

    pub fn zoom_in(&mut self) {
        // Zoom is handled at the App level via view_mode
    }

    pub fn zoom_out(&mut self) {
    }

    pub fn reset_zoom(&mut self) {
    }

    /// Replace [start, end) on `line` with `text` (used by completion).
    pub fn replace_chars(&mut self, line: usize, start: usize, end: usize, text: &str) {
        self.snapshot();
        let line_start = self.rope.line_to_char(line.min(self.line_count() - 1));
        let from = line_start + start.min(self.line_len(line));
        let to = line_start + end.min(self.line_len(line));
        if from < to {
            self.rope.remove(from..to);
        }
        let mut offset = from;
        for c in text.chars() {
            self.rope.insert_char(offset, c);
            offset += 1;
        }
        self.cursor_line = line;
        self.cursor_col = start + text.chars().count();
        self.selection_anchor = None;
        self.modified = true;
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    /// Get the text prefix on a line up to a column (used by completion).
    pub fn line_prefix(&self, line: usize, col: usize) -> String {
        let line = line.min(self.line_count().saturating_sub(1));
        let col = col.min(self.line_len(line));
        let line_start = self.rope.line_to_char(line);
        let end = line_start + col;
        self.rope.slice(line_start..end).to_string()
    }

    /// Delete `count` characters before the cursor (used by completion).
    pub fn delete_chars(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.snapshot();
        let pos = self.pos_char().min(self.rope.len_chars());
        let start = pos.saturating_sub(count);
        self.rope.remove(start..pos);
        self.set_cursor_char(start);
        self.selection_anchor = None;
        self.modified = true;
        self.generation = self.generation.wrapping_add(1);
        self.free_scroll = false;
    }

    /// Public wrapper to delete the current selection.
    pub fn delete_selection(&mut self) {
        self.snapshot();
        self.delete_selection_inner();
    }

    /// Text before the cursor on the current line, for completion.
    pub fn current_prefix(&self) -> (usize, String) {
        completion::prefix_at(&self.line_text(self.cursor_line), self.cursor_col)
    }

    // ------------------------------------------------------------------
    // Persistence
    // ------------------------------------------------------------------

    pub fn save(&mut self) -> io::Result<()> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "buffer has no path"))?;
        self.save_as(&path)
    }

    pub fn save_as(&mut self, path: &Path) -> io::Result<()> {
        let text = self.rope.to_string();
        fs::write(path, text)?;
        self.path = Some(path.to_path_buf());
        self.modified = false;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Viewport helpers
    // ------------------------------------------------------------------

    pub fn cursor_display_col(&self, tab_width: usize) -> usize {
        let tab_width = tab_width.max(1);
        let mut col = 0;
        let mut index = 0;
        for ch in self.rope.line(self.cursor_line).chars() {
            if index >= self.cursor_col {
                break;
            }
            col += display_width_char(ch, tab_width, col);
            index += 1;
        }
        col
    }

    pub fn ensure_cursor_visible(&mut self, height: usize, width: usize, tab_width: usize) {
        if height == 0 || width == 0 || self.free_scroll {
            return;
        }
        let max_scroll = self.line_count().saturating_sub(height);
        if self.cursor_line < self.scroll_y {
            self.scroll_y = self.cursor_line;
        } else if self.cursor_line >= self.scroll_y + height {
            self.scroll_y = self.cursor_line + 1 - height;
        }
        self.scroll_y = self.scroll_y.min(max_scroll);

        let disp_col = self.cursor_display_col(tab_width);
        if disp_col < self.scroll_x {
            self.scroll_x = disp_col;
        } else if disp_col >= self.scroll_x + width {
            self.scroll_x = disp_col + 1 - width;
        }
    }
}

#[allow(dead_code)]
pub fn display_width(s: &str, tab_width: usize) -> usize {
    let tab_width = tab_width.max(1);
    let mut col = 0usize;
    for c in s.chars() {
        col += display_width_char(c, tab_width, col);
    }
    col
}

/// Width of one character at the given cursor column: tabs jump to the next
/// stop; CJK / emoji take two columns.
fn display_width_char(c: char, tab_width: usize, col: usize) -> usize {
    if c == '\t' {
        return tab_width - (col % tab_width);
    }
    let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
    if w > 2 {
        2
    } else {
        w
    }
}

pub fn expand_tabs(s: &str, tab_width: usize) -> String {
    let tab_width = tab_width.max(1);
    let mut out = String::with_capacity(s.len());
    let mut col = 0usize;
    for c in s.chars() {
        if c == '\t' {
            let next = tab_width - (col % tab_width);
            for _ in 0..next {
                out.push(' ');
            }
            col += next;
        } else {
            out.push(c);
            col += display_width_char(c, tab_width, col);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_from(text: &str) -> Editor {
        let mut ed = Editor::empty();
        ed.insert_str(text);
        ed.selection_anchor = None;
        ed
    }

    /// Regression: a completion popup left open while the buffer shrank
    /// (typing/backspacing during a slow LSP round-trip) used to make
    /// apply_completion compute an out-of-bounds rope range and panic in
    /// ropey's `remove`. The clamped path must keep everything in bounds.
    #[test]
    fn stale_completion_on_shrunk_line_never_panics() {
        let mut ed = editor_from("import os\nos.path.join(a, b, c, d, e)"); // line 1: 27 chars
        ed.cursor_line = 1;
        ed.cursor_col = 27; // end of line 1
        // A stale popup anchored at col 20 from an earlier state.
        let start_col = 20_usize;

        // The user backspaces 6 times (line shrinks to 21 chars) while the
        // popup is still open, then accepts it.
        for _ in 0..6 {
            ed.backspace();
        }
        assert_eq!(ed.line_len(1), 21);
        assert_eq!(ed.cursor_col, 21);

        let cursor = ed.cursor_col.min(ed.line_len(ed.cursor_line));
        let start_col = start_col.min(cursor);
        let prefix_len = cursor - start_col; // 1, never underflows
        ed.delete_chars(prefix_len); // must not panic
        ed.insert_str("path");
        assert!(ed.line_text(1).ends_with("path"));
    }

    /// A selection anchor captured before the buffer shrank must clamp
    /// instead of indexing past the rope.
    #[test]
    fn stale_selection_anchor_clamps_on_delete() {
        let mut ed = editor_from("alpha\nbeta");
        ed.selection_anchor = Some((0, 5)); // end of "alpha"
        ed.cursor_line = 1;
        ed.cursor_col = 4;
        // Replace the buffer with shorter content but keep the anchor.
        ed.rope = Rope::from_str("ab");
        ed.cursor_line = 0;
        ed.cursor_col = 2;
        ed.delete_chars(2); // must not panic
        assert_eq!(ed.rope.to_string(), "");
    }
    use super::*;

    #[test]
    fn typing_and_newline() {
        let mut e = Editor::empty();
        e.insert_char('h');
        e.insert_char('i');
        e.newline();
        e.insert_char('x');
        assert_eq!(e.rope.to_string(), "hi\nx");
        assert_eq!(e.cursor_line, 1);
        assert_eq!(e.cursor_col, 1);
        assert!(e.modified);
    }

    #[test]
    fn backspace_merges_lines() {
        let mut e = Editor::empty();
        e.insert_char('a');
        e.newline();
        e.insert_char('b');
        e.backspace();
        assert_eq!(e.rope.to_string(), "a\n");
        e.backspace();
        assert_eq!(e.rope.to_string(), "a");
        assert_eq!(e.cursor_line, 0);
        assert_eq!(e.cursor_col, 1);
    }

    #[test]
    fn delete_joins_next_line() {
        let mut e = Editor::empty();
        e.insert_char('a');
        e.newline();
        e.insert_char('b');
        e.home(false);
        e.move_up(false);
        e.end(false);
        assert_eq!(e.cursor_col, 1);
        e.delete();
        assert_eq!(e.rope.to_string(), "ab");
        assert_eq!(e.cursor_line, 0);
        assert_eq!(e.cursor_col, 1);
    }

    #[test]
    fn motions_clamp_to_line_bounds() {
        let mut e = Editor::empty();
        for c in "hello".chars() {
            e.insert_char(c);
        }
        e.newline();
        e.insert_char('y');
        e.end(false);
        e.move_up(false);
        e.move_up(false);
        assert_eq!(e.cursor_line, 0);
        assert_eq!(e.cursor_col, 1);
        e.move_down(false);
        e.move_down(false);
        assert_eq!(e.cursor_line, 1);
        assert_eq!(e.cursor_col, 1);
    }

    #[test]
    fn selection_and_delete() {
        let mut e = Editor::empty();
        for c in "abcdef".chars() {
            e.insert_char(c);
        }
        e.selection_anchor = Some((0, 1));
        e.cursor_line = 0;
        e.cursor_col = 4;
        assert_eq!(e.selected_text().as_deref(), Some("bcd"));
        e.delete_selection_inner();
        assert_eq!(e.rope.to_string(), "aef");
        assert_eq!(e.cursor_col, 1);
    }

    #[test]
    fn undo_redo_roundtrip() {
        let mut e = Editor::empty();
        e.insert_str("hello");
        assert_eq!(e.rope.to_string(), "hello");
        e.undo();
        assert_eq!(e.rope.to_string(), "");
        e.redo();
        assert_eq!(e.rope.to_string(), "hello");
    }

    #[test]
    fn click_column_mapping_with_tabs() {
        let mut e = Editor::empty();
        e.insert_str("a\tb");
        assert_eq!(e.char_col_from_display(0, 0, 4), 0);
        assert_eq!(e.char_col_from_display(0, 1, 4), 1);
        assert_eq!(e.char_col_from_display(0, 4, 4), 2);
        assert_eq!(e.char_col_from_display(0, 5, 4), 3);
    }

    #[test]
    fn replace_chars_replaces_prefix() {
        let mut e = Editor::empty();
        e.insert_str("pri");
        let (start, prefix) = e.current_prefix();
        assert_eq!(prefix, "pri");
        e.replace_chars(0, start, 3, "println");
        assert_eq!(e.rope.to_string(), "println");
        assert_eq!(e.cursor_col, 7);
    }

    #[test]
    fn tab_display_width() {
        assert_eq!(display_width("\ta", 4), 5);
        assert_eq!(display_width("ab\t", 4), 4);
        assert_eq!(expand_tabs("a\tb", 4), "a   b");
        // Wide (CJK) characters count as two columns.
        assert_eq!(display_width("中文", 4), 4);
        assert_eq!(expand_tabs("中\tx", 4), "中  x");
    }

    #[test]
    fn paste_single_line_is_verbatim() {
        let mut e = Editor::empty();
        e.insert_str("    foo(");
        e.cursor_col = 8;
        e.paste_block("bar)\r\n");
        assert_eq!(e.rope.to_string(), "    foo(bar)");
    }

    #[test]
    fn paste_block_rebases_indent_at_auto_indent_position() {
        // Cursor sits after auto-indent on an empty indented line.
        let mut e = Editor::empty();
        e.insert_str("    fn foo() {\n        ");
        // Clipboard block copied from a shallower context.
        e.paste_block("    if x {\n        y();\n    }\r\n");
        // The auto-indent prefix on the last line becomes the pasted block's
        // first-line indent; deeper lines keep their relative indentation.
        assert_eq!(
            e.rope.to_string(),
            "    fn foo() {\n        if x {\n            y();\n        }"
        );
        assert_eq!(e.cursor_line, 3);
        assert_eq!(e.cursor_col, 9);
    }

    #[test]
    fn paste_block_mid_line_keeps_own_indent() {
        let mut e = Editor::empty();
        e.insert_str("call(");
        e.paste_block("a,\n  b");
        assert_eq!(e.rope.to_string(), "call(a,\n  b");
    }

    #[test]
    fn paste_block_keeps_relative_indent_of_deeper_lines() {
        let mut e = Editor::empty();
        e.insert_str("        ");
        e.paste_block("    if ok {\n        done();\n    }");
        assert_eq!(
            e.rope.to_string(),
            "        if ok {\n            done();\n        }"
        );
    }
}

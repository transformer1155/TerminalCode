//! File-tree sidebar.
//!
//! The tree is flattened into a list of visible rows (`entries`) whenever the
//! directory structure or the expanded set changes. Only expand/collapse state
//! is kept in memory; nothing is persisted.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
}

#[derive(Debug)]
pub struct FileTree {
    pub root: PathBuf,
    /// Flattened, currently visible rows.
    pub entries: Vec<TreeEntry>,
    pub selected: usize,
    /// Directories that are currently expanded.
    pub expanded: HashSet<PathBuf>,
    pub scroll: usize,
}

impl FileTree {
    pub fn new(root: PathBuf) -> Self {
        let mut tree = Self {
            root,
            entries: Vec::new(),
            selected: 0,
            expanded: HashSet::new(),
            scroll: 0,
        };
        tree.rebuild();
        tree
    }

    /// Rebuild the flattened entry list from disk, honouring `expanded`.
    pub fn rebuild(&mut self) {
        let root = self.root.clone();
        self.entries.clear();
        self.walk(&root, 0);
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
    }

    fn walk(&mut self, dir: &Path, depth: usize) {
        let read = match fs::read_dir(dir) {
            Ok(read) => read,
            // Unreadable directories are skipped instead of aborting the tree.
            Err(_) => return,
        };

        let mut items: Vec<(PathBuf, String, bool)> = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            // Hidden entries (.git, .env, ...) are omitted to keep the sidebar
            // readable; see README "known limitations".
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            items.push((path, name, is_dir));
        }

        // Directories first, then case-insensitive alphabetical order.
        items.sort_by(|a, b| match (a.2, b.2) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.1.to_lowercase().cmp(&b.1.to_lowercase()),
        });

        for (path, name, is_dir) in items {
            self.entries.push(TreeEntry {
                path: path.clone(),
                name,
                depth,
                is_dir,
            });
            if is_dir && self.expanded.contains(&path) {
                self.walk(&path, depth + 1);
            }
        }
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.entries.len() {
            self.selected += 1;
        }
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }

    pub fn scroll_down(&mut self, lines: usize) {
        let max = self.entries.len().saturating_sub(1);
        self.scroll = (self.scroll + lines).min(max);
    }

    pub fn select_first(&mut self) {
        if !self.entries.is_empty() {
            self.selected = 0;
        }
    }

    pub fn select_last(&mut self) {
        if !self.entries.is_empty() {
            self.selected = self.entries.len() - 1;
        }
    }

    /// Click on the row at `visible_index` (0-based inside the viewport).
    pub fn row_at(&self, visible_index: usize) -> Option<usize> {
        let index = self.scroll + visible_index;
        if index < self.entries.len() {
            Some(index)
        } else {
            None
        }
    }

    /// Select and activate a specific row index.
    pub fn activate_index(&mut self, index: usize) -> Option<PathBuf> {
        if index >= self.entries.len() {
            return None;
        }
        self.selected = index;
        self.activate_selected()
    }

    /// Keep the selected row inside a viewport of `height` rows.
    pub fn ensure_visible(&mut self, height: usize) {
        if height == 0 {
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + height {
            self.scroll = self.selected + 1 - height;
        }
    }

    /// Enter on the selected row: toggles a directory or opens a file.
    pub fn activate_selected(&mut self) -> Option<PathBuf> {
        let (path, is_dir) = match self.entries.get(self.selected) {
            Some(entry) => (entry.path.clone(), entry.is_dir),
            None => return None,
        };

        if is_dir {
            if !self.expanded.remove(&path) {
                self.expanded.insert(path.clone());
            }
            self.rebuild();
            self.select_path(&path);
            None
        } else {
            Some(path)
        }
    }

    /// Right arrow / `l`: expand a collapsed directory.
    pub fn expand_selected(&mut self) {
        let (path, is_dir) = match self.entries.get(self.selected) {
            Some(entry) => (entry.path.clone(), entry.is_dir),
            None => return,
        };
        if is_dir && !self.expanded.contains(&path) {
            self.expanded.insert(path.clone());
            self.rebuild();
            self.select_path(&path);
        }
    }

    /// Left arrow / `h`: collapse an expanded directory, otherwise jump to the
    /// parent row.
    pub fn collapse_selected(&mut self) {
        let (path, is_dir) = match self.entries.get(self.selected) {
            Some(entry) => (entry.path.clone(), entry.is_dir),
            None => return,
        };
        if is_dir && self.expanded.contains(&path) {
            self.expanded.remove(&path);
            self.rebuild();
            self.select_path(&path);
        } else if let Some(parent) = path.parent() {
            let parent = parent.to_path_buf();
            self.select_path(&parent);
        }
    }

    pub fn select_path(&mut self, path: &Path) {
        if let Some(index) = self.entries.iter().position(|e| e.path == path) {
            self.selected = index;
        }
    }

    pub fn new_folder(&mut self) {
        if let Some(selected) = self.entries.get(self.selected) {
            if selected.is_dir {
                let new_path = selected.path.join("New Folder");
                let _ = std::fs::create_dir(&new_path);
                self.rebuild();
            }
        }
    }

    pub fn delete_selected_file(&mut self) {
        if let Some(selected) = self.entries.get(self.selected) {
            let path = &selected.path;
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
            self.rebuild();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_stays_in_bounds() {
        let mut tree = FileTree {
            root: PathBuf::from("."),
            entries: vec![TreeEntry {
                path: PathBuf::from("a"),
                name: "a".into(),
                depth: 0,
                is_dir: false,
            }],
            selected: 0,
            expanded: HashSet::new(),
            scroll: 0,
        };
        tree.move_up();
        assert_eq!(tree.selected, 0);
        tree.move_down();
        assert_eq!(tree.selected, 0);
    }
}

//! Code completion.
//!
//! Candidates come from four pools: language keywords/types/constants, a large
//! built-in symbol list (standard library / common methods), identifiers in the
//! current buffer, and identifiers scanned from the project. Matching is
//! fuzzy-ranked: prefix > substring > subsequence.

use std::collections::BTreeMap;

use ropey::Rope;

use crate::syntax::Language;

pub struct Completion {
    pub items: Vec<String>,
    pub selected: usize,
    pub scroll: usize,
    /// Character index where the current word starts.
    pub prefix_start: usize,
    pub anchor_x: u16,
    pub anchor_y: u16,
}

impl Completion {
    pub fn selected_item(&self) -> Option<&String> {
        self.items.get(self.selected)
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        } else if !self.items.is_empty() {
            self.selected = self.items.len() - 1;
        }
        self.ensure_visible(10);
    }

    pub fn move_down(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
        self.ensure_visible(10);
    }

    pub fn ensure_visible(&mut self, visible: usize) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
    }
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Split the text before the cursor into (word_start_char_index, word).
pub fn prefix_at(line: &str, cursor_col: usize) -> (usize, String) {
    let chars: Vec<char> = line.chars().take(cursor_col).collect();
    let mut start = chars.len();
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    (start, chars[start..].iter().collect())
}

/// Collect unique identifiers from the whole buffer (bounded for large files).
pub fn words_in_rope(rope: &Rope) -> Vec<String> {
    let mut set: BTreeMap<String, ()> = BTreeMap::new();
    let mut word = String::new();
    let mut budget = 500_000usize;
    for ch in rope.chars() {
        budget = budget.saturating_sub(1);
        if is_word_char(ch) {
            word.push(ch);
        } else {
            if word.len() >= 2 {
                set.insert(word.clone(), ());
            }
            word.clear();
        }
        if budget == 0 {
            break;
        }
    }
    if word.len() >= 2 {
        set.insert(word, ());
    }
    set.into_keys().collect()
}

/// Collect unique identifiers from a text blob (used for project scanning).
pub fn words_in_text(text: &str) -> Vec<String> {
    let mut set: BTreeMap<String, ()> = BTreeMap::new();
    let mut word = String::new();
    for ch in text.chars() {
        if is_word_char(ch) {
            word.push(ch);
        } else {
            if word.len() >= 3 && !word.chars().all(|c| c.is_ascii_digit()) {
                set.insert(word.clone(), ());
            }
            word.clear();
        }
    }
    if word.len() >= 3 && !word.chars().all(|c| c.is_ascii_digit()) {
        set.insert(word, ());
    }
    set.into_keys().collect()
}

/// A large set of common standard-library / method names per language.
pub fn language_symbols(language: Language) -> &'static [&'static str] {
    match language {
        Language::Rust => &[
            "println",
            "print",
            "eprintln",
            "eprint",
            "format",
            "vec",
            "write",
            "writeln",
            "panic",
            "assert",
            "assert_eq",
            "assert_ne",
            "debug_assert",
            "dbg",
            "todo",
            "unimplemented",
            "unreachable",
            "matches",
            "include_str",
            "include_bytes",
            "env",
            "option_env",
            "cfg",
            "concat",
            "stringify",
            "line",
            "column",
            "file",
            "module_path",
            "Some",
            "None",
            "Ok",
            "Err",
            "Option",
            "Result",
            "Vec",
            "Box",
            "Rc",
            "Arc",
            "Cell",
            "RefCell",
            "Mutex",
            "RwLock",
            "HashMap",
            "HashSet",
            "BTreeMap",
            "BTreeSet",
            "Cow",
            "String",
            "str",
            "usize",
            "isize",
            "u8",
            "u16",
            "u32",
            "u64",
            "u128",
            "i8",
            "i16",
            "i32",
            "i64",
            "i128",
            "f32",
            "f64",
            "bool",
            "char",
            "Self",
            "self",
            "super",
            "crate",
            "len",
            "is_empty",
            "push",
            "pop",
            "insert",
            "remove",
            "clear",
            "iter",
            "iter_mut",
            "into_iter",
            "map",
            "filter",
            "filter_map",
            "flat_map",
            "fold",
            "for_each",
            "collect",
            "extend",
            "contains",
            "starts_with",
            "ends_with",
            "find",
            "position",
            "split",
            "split_whitespace",
            "lines",
            "trim",
            "trim_start",
            "trim_end",
            "to_string",
            "to_owned",
            "as_str",
            "as_bytes",
            "chars",
            "bytes",
            "parse",
            "unwrap",
            "unwrap_or",
            "unwrap_or_else",
            "unwrap_or_default",
            "expect",
            "ok_or",
            "ok_or_else",
            "map_err",
            "clone",
            "copied",
            "cloned",
            "take",
            "skip",
            "zip",
            "enumerate",
            "rev",
            "sort",
            "sort_by",
            "sort_by_key",
            "dedup",
            "retain",
            "drain",
            "get",
            "get_mut",
            "entry",
            "or_insert",
            "or_insert_with",
            "and_then",
            "or_else",
            "is_some",
            "is_none",
            "is_ok",
            "is_err",
            "as_ref",
            "as_mut",
            "into",
            "from",
            "default",
            "new",
            "with_capacity",
            "capacity",
            "reserve",
            "resize",
            "truncate",
            "join",
            "replace",
            "repeat",
            "to_lowercase",
            "to_uppercase",
            "fmt",
            "write_all",
            "read_to_string",
            "flush",
            "main",
            "test",
            "derive",
            "allow",
            "warn",
            "deny",
            "inline",
            "cfg_attr",
        ],
        Language::Python => &[
            "print",
            "len",
            "range",
            "enumerate",
            "zip",
            "map",
            "filter",
            "sorted",
            "reversed",
            "sum",
            "min",
            "max",
            "abs",
            "round",
            "all",
            "any",
            "isinstance",
            "issubclass",
            "getattr",
            "setattr",
            "hasattr",
            "delattr",
            "open",
            "input",
            "int",
            "float",
            "str",
            "bool",
            "list",
            "dict",
            "set",
            "tuple",
            "frozenset",
            "bytes",
            "bytearray",
            "type",
            "id",
            "hash",
            "repr",
            "format",
            "super",
            "object",
            "property",
            "staticmethod",
            "classmethod",
            "Exception",
            "ValueError",
            "TypeError",
            "KeyError",
            "IndexError",
            "RuntimeError",
            "StopIteration",
            "AttributeError",
            "ImportError",
            "OSError",
            "append",
            "extend",
            "insert",
            "remove",
            "pop",
            "clear",
            "index",
            "count",
            "sort",
            "reverse",
            "copy",
            "update",
            "keys",
            "values",
            "items",
            "get",
            "setdefault",
            "popitem",
            "split",
            "rsplit",
            "splitlines",
            "join",
            "strip",
            "lstrip",
            "rstrip",
            "replace",
            "startswith",
            "endswith",
            "find",
            "rfind",
            "upper",
            "lower",
            "title",
            "capitalize",
            "encode",
            "decode",
            "read",
            "readline",
            "readlines",
            "write",
            "writelines",
            "close",
            "seek",
            "tell",
            "flush",
            "main",
            "self",
            "__init__",
            "__name__",
            "__main__",
            "async",
            "await",
            "yield",
            "lambda",
            "with",
            "as",
        ],
        Language::JavaScript | Language::TypeScript => &[
            "console",
            "log",
            "error",
            "warn",
            "info",
            "debug",
            "document",
            "window",
            "globalThis",
            "querySelector",
            "querySelectorAll",
            "getElementById",
            "addEventListener",
            "removeEventListener",
            "setTimeout",
            "setInterval",
            "clearTimeout",
            "clearInterval",
            "JSON",
            "stringify",
            "parse",
            "Object",
            "keys",
            "values",
            "entries",
            "assign",
            "freeze",
            "Array",
            "isArray",
            "from",
            "of",
            "push",
            "pop",
            "shift",
            "unshift",
            "slice",
            "splice",
            "map",
            "filter",
            "reduce",
            "forEach",
            "find",
            "findIndex",
            "includes",
            "indexOf",
            "join",
            "split",
            "replace",
            "toUpperCase",
            "toLowerCase",
            "trim",
            "startsWith",
            "endsWith",
            "Promise",
            "all",
            "race",
            "resolve",
            "reject",
            "async",
            "await",
            "require",
            "module",
            "exports",
            "process",
            "argv",
            "env",
            "then",
            "catch",
            "finally",
            "length",
            "constructor",
            "prototype",
            "this",
            "new",
            "undefined",
            "null",
            "true",
            "false",
            "function",
            "return",
        ],
        Language::Json => &["true", "false", "null"],
        Language::Toml => &["true", "false"],
        Language::Markdown => &[],
        Language::Shell => &[
            "echo", "printf", "read", "cd", "pwd", "export", "unset", "local", "if", "then",
            "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function",
            "return", "exit", "test", "source", "grep", "sed", "awk", "find", "xargs", "cat", "ls",
            "mkdir", "rm", "cp", "mv", "chmod", "curl", "wget",
        ],
        Language::CLike => &[
            "printf",
            "fprintf",
            "sprintf",
            "snprintf",
            "malloc",
            "calloc",
            "realloc",
            "free",
            "memcpy",
            "memset",
            "strlen",
            "strcmp",
            "strcpy",
            "strcat",
            "sizeof",
            "std",
            "cout",
            "cin",
            "endl",
            "vector",
            "string",
            "map",
            "set",
            "push_back",
            "size",
            "begin",
            "end",
            "nullptr",
            "NULL",
            "true",
            "false",
            "main",
            "int",
            "void",
            "char",
            "float",
            "double",
        ],
        Language::Generic => &["TODO", "FIXME", "NOTE"],
        Language::PlainText => &[],
    }
}

fn score(candidate: &str, lower_prefix: &str) -> Option<i32> {
    let lower = candidate.to_lowercase();
    let len = candidate.chars().count() as i32;
    if lower_prefix.is_empty() {
        return Some(0);
    }
    if lower == lower_prefix {
        return None;
    }
    if lower.starts_with(lower_prefix) {
        return Some(10_000 - len);
    }
    if let Some(position) = lower.find(lower_prefix) {
        return Some(5_000 - position as i32 * 10 - len);
    }
    // Subsequence match: all prefix chars appear in order.
    let mut rest = lower.chars();
    let mut gaps = 0i32;
    for wanted in lower_prefix.chars() {
        let mut found = false;
        for ch in rest.by_ref() {
            if ch == wanted {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return None;
        }
    }
    Some(1_000 - gaps - len)
}

/// Build the filtered, fuzzy-ranked completion list.
pub fn build_candidates(
    rope: &Rope,
    language: Language,
    prefix: &str,
    project_words: &[String],
    limit: usize,
) -> Vec<String> {
    let lower = prefix.to_lowercase();
    let mut ranked: BTreeMap<String, i32> = BTreeMap::new();

    let mut push = |candidate: &str| {
        if candidate.is_empty() || candidate == prefix {
            return;
        }
        if let Some(value) = score(candidate, &lower) {
            ranked
                .entry(candidate.to_string())
                .and_modify(|current| *current = (*current).max(value))
                .or_insert(value);
        }
    };

    for keyword in language.keywords() {
        push(keyword);
    }
    for ty in language.types() {
        push(ty);
    }
    for constant in language.constants() {
        push(constant);
    }
    for symbol in language_symbols(language) {
        push(symbol);
    }
    for word in words_in_rope(rope) {
        push(&word);
    }
    for word in project_words {
        push(word);
    }

    let mut items: Vec<(String, i32)> = ranked.into_iter().collect();
    items.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.len().cmp(&b.0.len()))
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    items
        .into_iter()
        .take(limit)
        .map(|(word, _)| word)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_detection() {
        let (start, prefix) = prefix_at("let value = pri", 15);
        assert_eq!(prefix, "pri");
        assert_eq!(start, 12);
        let (start, prefix) = prefix_at("abc", 0);
        assert_eq!(prefix, "");
        assert_eq!(start, 0);
    }

    #[test]
    fn candidates_include_buffer_words_and_symbols() {
        let rope = Rope::from_str("fn main() { let printer = 1; }");
        let items = build_candidates(&rope, Language::Rust, "pri", &[], 400);
        assert!(items.contains(&"printer".to_string()));
        assert!(items.contains(&"println".to_string()));
    }

    #[test]
    fn exact_prefix_is_not_suggested() {
        let rope = Rope::from_str("fn main() {}");
        let items = build_candidates(&rope, Language::Rust, "fn", &[], 400);
        assert!(!items.contains(&"fn".to_string()));
    }

    #[test]
    fn fuzzy_and_project_words_match() {
        let rope = Rope::from_str("");
        let project = vec!["handle_request".to_string(), "render_widget".to_string()];
        let items = build_candidates(&rope, Language::Rust, "hw", &project, 400);
        assert!(items.contains(&"handle_request".to_string()) == false);
        let items = build_candidates(&rope, Language::Rust, "hreq", &project, 400);
        assert!(items.contains(&"handle_request".to_string()));
        let items = build_candidates(&rope, Language::Rust, "renwid", &project, 400);
        assert!(items.contains(&"render_widget".to_string()));
    }

    #[test]
    fn empty_prefix_lists_symbols() {
        let rope = Rope::from_str("");
        let items = build_candidates(&rope, Language::Python, "", &[], 400);
        assert!(items.contains(&"print".to_string()));
        assert!(items.contains(&"enumerate".to_string()));
        assert!(items.len() >= 50, "expected a large candidate pool");
    }

    #[test]
    fn project_scan_extracts_words() {
        let words = words_in_text("fn handle_request() { let response = 1; }");
        assert!(words.contains(&"handle_request".to_string()));
        assert!(words.contains(&"response".to_string()));
    }
}

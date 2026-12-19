//! Lightweight, dependency-free syntax highlighting.
//!
//! It is a line-oriented lexer: each visible line is tokenised with a small
//! state machine that carries block-comment / triple-string state from the
//! previous line. Good enough for an IDE preview, deliberately not a parser.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    Function,
    String,
    Comment,
    Number,
    Macro,
    Attribute,
    Property,
    Constant,
}

#[derive(Debug, Clone, Copy)]
pub struct Token {
    /// Character index (inclusive).
    pub start: usize,
    /// Character index (exclusive).
    pub end: usize,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineState {
    pub in_block_comment: bool,
    /// Open multi-line string delimiter (Python triple quotes).
    pub triple: Option<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Toml,
    Markdown,
    Shell,
    CLike,
    Generic,
    PlainText,
}

impl Language {
    pub fn from_path(path: Option<&Path>) -> Self {
        let ext = path
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "rs" => Language::Rust,
            "py" | "pyw" => Language::Python,
            "js" | "jsx" | "mjs" | "cjs" => Language::JavaScript,
            "ts" | "tsx" => Language::TypeScript,
            "json" | "jsonc" => Language::Json,
            "toml" => Language::Toml,
            "md" | "markdown" => Language::Markdown,
            "sh" | "bash" | "zsh" | "ps1" => Language::Shell,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "java" | "cs" | "go" | "kt" => {
                Language::CLike
            }
            _ => Language::Generic,
        }
    }

    pub fn from_extension(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "rs" => Language::Rust,
            "py" | "pyw" => Language::Python,
            "js" | "jsx" | "mjs" | "cjs" => Language::JavaScript,
            "ts" | "tsx" => Language::TypeScript,
            "json" | "jsonc" => Language::Json,
            "toml" => Language::Toml,
            "md" | "markdown" => Language::Markdown,
            "sh" | "bash" | "zsh" | "ps1" => Language::Shell,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "java" | "cs" | "go" | "kt" => {
                Language::CLike
            }
            _ => Language::Generic,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Python => "Python",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Json => "JSON",
            Language::Toml => "TOML",
            Language::Markdown => "Markdown",
            Language::Shell => "Shell",
            Language::CLike => "C/C++",
            Language::Generic => "Plain",
            Language::PlainText => "Plain",
        }
    }
}

/// View mode for the editor preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Text,
    Markdown,
    Image,
}

impl ViewMode {
    pub fn label(&self) -> &'static str {
        match self {
            ViewMode::Text => "Text",
            ViewMode::Markdown => "Markdown",
            ViewMode::Image => "Image",
        }
    }
}

/// Determine the default view mode for a file path based on extension.
pub fn view_mode_for(path: &std::path::Path) -> ViewMode {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => ViewMode::Markdown,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => ViewMode::Image,
        _ => ViewMode::Text,
    }
}

impl Language {
    pub fn keywords(&self) -> &'static [&'static str] {
        match self {
            Language::Rust => &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while", "yield",
            ],
            Language::Python => &[
                "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
                "del", "elif", "else", "except", "False", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise",
                "return", "True", "try", "while", "with", "yield", "match", "case",
            ],
            Language::JavaScript | Language::TypeScript => &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "from",
                "function",
                "if",
                "import",
                "in",
                "instanceof",
                "let",
                "new",
                "null",
                "of",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "with",
                "yield",
                "interface",
                "type",
                "enum",
                "implements",
                "private",
                "public",
                "protected",
                "readonly",
                "namespace",
            ],
            Language::Json => &["true", "false", "null"],
            Language::Toml => &["true", "false"],
            Language::Markdown => &[],
            Language::Shell => &[
                "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac",
                "function", "in", "return", "local", "export", "echo", "cd", "exit",
            ],
            Language::CLike => &[
                "auto",
                "break",
                "case",
                "char",
                "const",
                "continue",
                "default",
                "do",
                "double",
                "else",
                "enum",
                "extern",
                "float",
                "for",
                "goto",
                "if",
                "inline",
                "int",
                "long",
                "namespace",
                "new",
                "private",
                "protected",
                "public",
                "register",
                "return",
                "short",
                "signed",
                "sizeof",
                "static",
                "struct",
                "switch",
                "template",
                "this",
                "throw",
                "try",
                "catch",
                "typedef",
                "typename",
                "union",
                "unsigned",
                "using",
                "virtual",
                "void",
                "volatile",
                "while",
                "class",
                "public",
                "package",
                "import",
                "func",
                "var",
                "interface",
                "package",
                "defer",
                "go",
                "chan",
                "map",
                "range",
            ],
            Language::Generic => &[],
            Language::PlainText => &[],
        }
    }

    pub fn types(&self) -> &'static [&'static str] {
        match self {
            Language::Rust => &[
                "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "str",
                "String", "u8", "u16", "u32", "u64", "u128", "usize", "Vec", "Option", "Result",
                "Box", "Rc", "Arc", "HashMap", "HashSet", "BTreeMap", "BTreeSet", "Cow", "PathBuf",
                "Path", "Cell", "RefCell", "Mutex", "RwLock",
            ],
            Language::Python => &[
                "int",
                "float",
                "str",
                "bool",
                "bytes",
                "list",
                "dict",
                "set",
                "tuple",
                "object",
                "type",
                "Exception",
                "ValueError",
                "KeyError",
                "TypeError",
                "Any",
                "Optional",
                "List",
                "Dict",
                "Set",
                "Tuple",
            ],
            Language::JavaScript | Language::TypeScript => &[
                "string", "number", "boolean", "any", "unknown", "never", "void", "object",
                "bigint", "symbol", "Array", "Promise", "Map", "Set", "Date", "RegExp",
            ],
            Language::Json => &[],
            Language::Toml => &[],
            Language::Markdown => &[],
            Language::Shell => &[],
            Language::CLike => &[
                "bool", "char", "double", "float", "int", "long", "short", "signed", "unsigned",
                "void", "size_t", "string", "String", "vector", "std", "auto",
            ],
            Language::Generic => &[],
            Language::PlainText => &[],
        }
    }

    pub fn constants(&self) -> &'static [&'static str] {
        match self {
            Language::Rust => &["true", "false", "None", "Some", "Ok", "Err"],
            Language::Python => &["True", "False", "None", "self"],
            Language::JavaScript | Language::TypeScript => &["true", "false", "null", "undefined"],
            _ => &[],
        }
    }

    pub fn line_comment(&self) -> Option<&'static str> {
        match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::CLike
            | Language::Toml => Some("//"),
            Language::Python | Language::Shell => Some("#"),
            Language::Json => None,
            Language::Markdown => None,
            Language::Generic => Some("//"),
            Language::PlainText => Some("//"),
        }
    }

    pub fn block_comment(&self) -> Option<(&'static str, &'static str)> {
        match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::CLike
            | Language::Json => Some(("/*", "*/")),
            _ => None,
        }
    }

    pub fn triple_quotes(&self) -> bool {
        matches!(self, Language::Python)
    }
}

fn starts_with(chars: &[char], at: usize, needle: &str) -> bool {
    let mut idx = at;
    for ch in needle.chars() {
        if idx >= chars.len() || chars[idx] != ch {
            return false;
        }
        idx += 1;
    }
    true
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn contains(list: &'static [&'static str], word: &str) -> bool {
    list.iter().any(|item| *item == word)
}

/// Tokenise a single line. `state` is carried across lines.
pub fn highlight_line(line: &str, lang: Language, state: &mut LineState) -> Vec<Token> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    if len == 0 {
        return Vec::new();
    }
    if lang == Language::Markdown {
        return highlight_markdown(&chars);
    }

    let mut tokens = Vec::new();
    let mut i = 0;

    // Continue an open Python triple-quoted string.
    if let Some(quote) = state.triple {
        let close: Vec<char> = vec![quote, quote, quote];
        let mut j = i;
        while j + 2 < len
            && !(chars[j] == close[0] && chars[j + 1] == close[1] && chars[j + 2] == close[2])
        {
            j += 1;
        }
        if j + 2 < len {
            tokens.push(Token {
                start: 0,
                end: j + 3,
                kind: TokenKind::String,
            });
            state.triple = None;
            i = j + 3;
        } else {
            tokens.push(Token {
                start: 0,
                end: len,
                kind: TokenKind::String,
            });
            return tokens;
        }
    }

    while i < len {
        let c = chars[i];

        // Inside a C-style block comment.
        if state.in_block_comment {
            if let Some((_, close)) = lang.block_comment() {
                let mut j = i;
                while j < len && !starts_with(&chars, j, close) {
                    j += 1;
                }
                let end = if j < len {
                    j + close.chars().count()
                } else {
                    len
                };
                tokens.push(Token {
                    start: i,
                    end,
                    kind: TokenKind::Comment,
                });
                if end < len || (j < len && end <= len && starts_with(&chars, j, close)) {
                    state.in_block_comment = end >= len;
                } else {
                    state.in_block_comment = true;
                }
                if j >= len {
                    state.in_block_comment = true;
                }
                i = end;
                continue;
            }
            state.in_block_comment = false;
        }

        // Line comments.
        if let Some(lc) = lang.line_comment() {
            if starts_with(&chars, i, lc) {
                tokens.push(Token {
                    start: i,
                    end: len,
                    kind: TokenKind::Comment,
                });
                return tokens;
            }
        }

        // Block comment start.
        if let Some((open, close)) = lang.block_comment() {
            if starts_with(&chars, i, open) {
                let mut j = i + open.chars().count();
                while j < len && !starts_with(&chars, j, close) {
                    j += 1;
                }
                if j < len {
                    let end = j + close.chars().count();
                    tokens.push(Token {
                        start: i,
                        end,
                        kind: TokenKind::Comment,
                    });
                    i = end;
                } else {
                    tokens.push(Token {
                        start: i,
                        end: len,
                        kind: TokenKind::Comment,
                    });
                    state.in_block_comment = true;
                    i = len;
                }
                continue;
            }
        }

        // Rust attributes: #[...] and #![...].
        if c == '#'
            && lang == Language::Rust
            && i + 1 < len
            && (chars[i + 1] == '[' || (chars[i + 1] == '!' && i + 2 < len && chars[i + 2] == '['))
        {
            let mut j = i + 1;
            while j < len && chars[j] != ']' {
                j += 1;
            }
            let end = (j + 1).min(len);
            tokens.push(Token {
                start: i,
                end,
                kind: TokenKind::Attribute,
            });
            i = end;
            continue;
        }

        // Strings.
        if c == '"'
            || c == '\''
            || (c == '`' && matches!(lang, Language::JavaScript | Language::TypeScript))
        {
            // Python triple-quoted string opening on this line.
            if lang.triple_quotes()
                && (c == '"' || c == '\'')
                && i + 2 < len
                && chars[i + 1] == c
                && chars[i + 2] == c
            {
                let mut j = i + 3;
                while j + 2 < len && !(chars[j] == c && chars[j + 1] == c && chars[j + 2] == c) {
                    j += 1;
                }
                if j + 2 < len {
                    tokens.push(Token {
                        start: i,
                        end: j + 3,
                        kind: TokenKind::String,
                    });
                    i = j + 3;
                } else {
                    tokens.push(Token {
                        start: i,
                        end: len,
                        kind: TokenKind::String,
                    });
                    state.triple = Some(c);
                    i = len;
                }
                continue;
            }

            let mut j = i + 1;
            while j < len {
                if chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j] == c {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let end = j.min(len);
            let mut kind = TokenKind::String;
            if matches!(lang, Language::Json | Language::Toml) {
                let mut k = end;
                while k < len && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < len && chars[k] == ':' {
                    kind = TokenKind::Property;
                }
            }
            tokens.push(Token {
                start: i,
                end,
                kind,
            });
            i = end;
            continue;
        }

        // Numbers.
        if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < len
                && (chars[j].is_ascii_alphanumeric() || chars[j] == '.' || chars[j] == '_')
            {
                j += 1;
            }
            tokens.push(Token {
                start: i,
                end: j,
                kind: TokenKind::Number,
            });
            i = j;
            continue;
        }

        // Identifiers / keywords.
        if is_ident_start(c) {
            let mut j = i + 1;
            while j < len && is_ident_continue(chars[j]) {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            let mut kind: Option<TokenKind> = None;

            if contains(lang.keywords(), &word) {
                kind = Some(TokenKind::Keyword);
            } else if contains(lang.types(), &word) {
                kind = Some(TokenKind::Type);
            } else if contains(lang.constants(), &word) {
                kind = Some(TokenKind::Constant);
            } else if lang == Language::Toml {
                // TOML keys before '=' are properties.
                if let Some(eq) = chars.iter().position(|&ch| ch == '=') {
                    if j <= eq {
                        kind = Some(TokenKind::Property);
                    }
                }
            } else if lang == Language::Json {
                // bare JSON keys are not valid, skip
            } else if lang == Language::Rust && j < len && chars[j] == '!' {
                kind = Some(TokenKind::Macro);
            } else {
                // Function call if followed by '('.
                let mut k = j;
                while k < len && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < len && chars[k] == '(' {
                    kind = Some(TokenKind::Function);
                }
            }

            if let Some(kind) = kind {
                tokens.push(Token {
                    start: i,
                    end: j,
                    kind,
                });
            }
            i = j;
            continue;
        }

        i += 1;
    }

    tokens
}

fn highlight_markdown(chars: &[char]) -> Vec<Token> {
    let len = chars.len();
    if len == 0 {
        return Vec::new();
    }
    let mut tokens = Vec::new();
    let line: String = chars.iter().collect();
    let trimmed = line.trim_start();

    if trimmed.starts_with('#') {
        tokens.push(Token {
            start: 0,
            end: len,
            kind: TokenKind::Keyword,
        });
        return tokens;
    }
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        tokens.push(Token {
            start: 0,
            end: len,
            kind: TokenKind::Comment,
        });
        return tokens;
    }
    if trimmed.starts_with('>') {
        tokens.push(Token {
            start: 0,
            end: len,
            kind: TokenKind::Comment,
        });
        return tokens;
    }
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        let start = line.len() - trimmed.len();
        tokens.push(Token {
            start,
            end: start + 1,
            kind: TokenKind::Keyword,
        });
    }

    let mut i = 0;
    while i < len {
        let c = chars[i];
        if c == '`' {
            let mut j = i + 1;
            while j < len && chars[j] != '`' {
                j += 1;
            }
            let end = (j + 1).min(len);
            tokens.push(Token {
                start: i,
                end,
                kind: TokenKind::String,
            });
            i = end;
            continue;
        }
        if c == '*' && i + 1 < len && chars[i + 1] == '*' {
            let mut j = i + 2;
            while j + 1 < len && !(chars[j] == '*' && chars[j + 1] == '*') {
                j += 1;
            }
            let end = (j + 2).min(len);
            tokens.push(Token {
                start: i,
                end,
                kind: TokenKind::Attribute,
            });
            i = end;
            continue;
        }
        if c == '[' {
            if let Some(close) = chars[i..].iter().position(|&ch| ch == ']') {
                let end = i + close + 1;
                tokens.push(Token {
                    start: i,
                    end,
                    kind: TokenKind::Function,
                });
                i = end;
                continue;
            }
        }
        i += 1;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str, lang: Language) -> Vec<TokenKind> {
        let mut state = LineState::default();
        highlight_line(line, lang, &mut state)
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn rust_keywords_strings_comments() {
        let mut state = LineState::default();
        let tokens = highlight_line(
            "fn main() { let s = \"hi\"; // note",
            Language::Rust,
            &mut state,
        );
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::String));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Comment));
    }

    #[test]
    fn block_comment_carries_across_lines() {
        let mut state = LineState::default();
        let first = highlight_line("let x = 1; /* start", Language::Rust, &mut state);
        assert!(state.in_block_comment);
        assert!(first.iter().any(|t| t.kind == TokenKind::Comment));
        let second = highlight_line("still comment */ let y = 2;", Language::Rust, &mut state);
        assert!(!state.in_block_comment);
        assert!(second.iter().any(|t| t.kind == TokenKind::Comment));
    }

    #[test]
    fn python_triple_string() {
        let mut state = LineState::default();
        highlight_line("s = \"\"\"start", Language::Python, &mut state);
        assert_eq!(state.triple, Some('"'));
        let tokens = highlight_line("end\"\"\" + 'x'", Language::Python, &mut state);
        assert_eq!(state.triple, None);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::String));
    }

    #[test]
    fn markdown_heading_and_code() {
        let ks = kinds("## Title", Language::Markdown);
        assert_eq!(ks, vec![TokenKind::Keyword]);
        let ks = kinds("`inline`", Language::Markdown);
        assert_eq!(ks, vec![TokenKind::String]);
    }

    #[test]
    fn json_property_and_number() {
        let ks = kinds("\"key\": 42", Language::Json);
        assert!(ks.contains(&TokenKind::Property));
        assert!(ks.contains(&TokenKind::Number));
    }
}

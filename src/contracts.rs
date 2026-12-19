//! Strong contracts: extract the immutable "skeleton" of a source file
//! (function signatures, struct/trait/class declarations) so the LLM may
//! only fill in bodies — never change shapes.
//!
//! Implementation note: this skeleton ships a dependency-free scanner that
//! understands Rust and Python signature lines with byte-accurate spans.
//! The blueprint's tree-sitter upgrade slots in behind `extract_with` —
//! see ARCHITECTURE.md §5 (activation requires a C toolchain).

use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigKind {
    Function,
    Struct,
    Trait,
    Impl,
    Class,
}

impl SigKind {
    pub fn kind_name(&self) -> &'static str {
        match self {
            SigKind::Function => "fn",
            SigKind::Struct => "struct",
            SigKind::Trait => "trait",
            SigKind::Impl => "impl",
            SigKind::Class => "class",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub kind: SigKind,
    pub name: String,
    /// Exact signature text (no body) — hashed into the contract.
    pub signature: String,
    /// Byte span of the SIGNATURE HEADER in the original file.
    pub span: (usize, usize),
    /// Byte span of the whole item (header + body) in the original file.
    pub full_span: (usize, usize),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contract {
    pub path: PathBuf,
    pub lang: &'static str,
    pub signatures: Vec<Signature>,
}

impl Signature {
    pub fn kind_name(&self) -> &'static str {
        self.kind.kind_name()
    }
}

impl Contract {
    /// Stable fingerprint over the ordered signatures.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for sig in &self.signatures {
            for b in format!("{}|{}|{}", sig.kind_name(), sig.name, sig.signature).as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x1000_0000_01b3);
            }
        }
        h
    }

    /// Enforce the contract against NEW source: every original signature
    /// must still exist (name + exact signature header). Returns a violation
    /// description on the first mismatch.
    pub fn enforce(&self, new_source: &str) -> Result<(), String> {
        let new_contract = extract(self.lang, new_source, &self.path);
        for old in &self.signatures {
            let still_there = new_contract.signatures.iter().any(|s| {
                s.kind == old.kind && s.name == old.name && s.signature == old.signature
            });
            if !still_there {
                return Err(format!(
                    "{} `{}` 被修改或删除：{}",
                    old.kind.kind_name(),
                    old.name,
                    old.signature
                ));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Extraction
// ---------------------------------------------------------------------------

/// Dispatch by extension (.rs / .py).
pub fn extract_for_path(path: &Path, source: &str) -> Contract {
    let lang = match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("py") => "python",
        _ => "text",
    };
    extract(lang, source, path)
}

/// Extract signatures for one language. `lang` is "rust" | "python" | "text".
///
/// Primary path: tree-sitter (real AST — sees through strings, comments,
/// nesting). Fallback: the built-in scanner when the parser cannot init
/// (e.g. grammar load failure), so `enforce` never silently no-ops.
pub fn extract(lang: &str, source: &str, path: &Path) -> Contract {
    let mut signatures = match lang {
        "rust" => ts_extract_rust(source).unwrap_or_else(|| extract_rust(source)),
        "python" => ts_extract_python(source).unwrap_or_else(|| extract_python(source)),
        _ => Vec::new(),
    };
    signatures.sort_by_key(|s| s.span.0);
    Contract {
        path: path.to_path_buf(),
        lang: match lang {
            "rust" => "rust",
            "python" => "python",
            _ => "text",
        },
        signatures,
    }
}

// ---------------------------------------------------------------------------
// Tree-sitter extractors (real AST)
// ---------------------------------------------------------------------------

/// Walk every named descendant, collecting nodes of the given kinds.
fn walk_nodes<'tree>(
    node: tree_sitter::Node<'tree>,
    kinds: &[&str],
    out: &mut Vec<tree_sitter::Node<'tree>>,
) {
    if kinds.contains(&node.kind()) {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_nodes(child, kinds, out);
    }
}

/// Header end inside a single item: first top-level `{` (or `;`), gated by
/// parentheses only (the `->` arrow must not corrupt depth counting).
fn header_end_in(node_text: &str) -> usize {
    let bytes = node_text.as_bytes();
    let mut paren = 0i32;
    for (off, b) in bytes.iter().enumerate() {
        match b {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'{' | b';' if paren == 0 => {
                let mut end = off;
                if *b == b';' {
                    end += 1;
                }
                while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                    end -= 1;
                }
                return end;
            }
            _ => {}
        }
    }
    node_text.len()
}

fn field_text<'a>(
    node: tree_sitter::Node<'a>,
    field: &str,
    src: &'a [u8],
) -> Option<String> {
    node.child_by_field_name(field)
        .and_then(|n| n.utf8_text(src).ok())
        .map(str::to_string)
}

/// tree-sitter Rust: function/struct/trait/impl items with byte-exact spans.
fn ts_extract_rust(src: &str) -> Option<Vec<Signature>> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(src, None)?;
    let root = tree.root_node();
    let mut out = Vec::new();
    let mut nodes = Vec::new();
    walk_nodes(
        root,
        &["function_item", "struct_item", "trait_item", "impl_item"],
        &mut nodes,
    );
    for node in nodes {
        let kind = match node.kind() {
            "function_item" => SigKind::Function,
            "struct_item" => SigKind::Struct,
            "trait_item" => SigKind::Trait,
            _ => SigKind::Impl,
        };
        let name = match kind {
            SigKind::Impl => {
                // `impl Trait for Type` → use the trait name (matches the
                // scanner's behaviour); bare `impl Type` → the type name.
                field_text(node, "trait", src.as_bytes())
                    .or_else(|| field_text(node, "type", src.as_bytes()))
                    .unwrap_or_default()
            }
            _ => field_text(node, "name", src.as_bytes()).unwrap_or_default(),
        };
        if name.is_empty() {
            continue;
        }
        let node_text = node.utf8_text(src.as_bytes()).ok()?;
        let header_len = header_end_in(node_text);
        let signature = node_text[..header_len].trim().to_string();
        let span_start = node.start_byte();
        out.push(Signature {
            kind,
            name,
            signature: signature.clone(),
            span: (span_start, span_start + header_len),
            full_span: (node.start_byte(), node.end_byte()),
        });
    }
    Some(out)
}

/// tree-sitter Python: function/class definitions, recursive (methods inside
/// classes are separate contracts).
fn ts_extract_python(src: &str) -> Option<Vec<Signature>> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(src, None)?;
    let root = tree.root_node();
    let mut out = Vec::new();
    let mut nodes = Vec::new();
    walk_nodes(
        root,
        &["function_definition", "class_definition"],
        &mut nodes,
    );
    for node in nodes {
        let kind = match node.kind() {
            "class_definition" => SigKind::Class,
            _ => SigKind::Function,
        };
        let name = field_text(node, "name", src.as_bytes()).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let node_text = node.utf8_text(src.as_bytes()).ok()?;
        // Header ends at the first top-level `:` (inclusive).
        let bytes = node_text.as_bytes();
        let mut paren = 0i32;
        let mut header_len = node_text.len();
        for (off, b) in bytes.iter().enumerate() {
            match b {
                b'(' => paren += 1,
                b')' => paren -= 1,
                b':' if paren == 0 => {
                    header_len = off + 1;
                    break;
                }
                _ => {}
            }
        }
        let signature = node_text[..header_len].trim().to_string();
        let span_start = node.start_byte();
        out.push(Signature {
            kind,
            name,
            signature: signature.clone(),
            span: (span_start, span_start + header_len),
            full_span: (node.start_byte(), node.end_byte()),
        });
    }
    Some(out)
}

/// Rust: scan for item headers at any nesting depth. Handles `pub`, `async`,
/// `unsafe`, `const`/`extern "abi" fn`, generics, where-clauses; bodies are
/// matched by brace depth so spans stay byte-accurate.
fn extract_rust(src: &str) -> Vec<Signature> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut in_str: Option<u8> = None;
    let mut in_line_comment = false;
    let mut in_block_comment = false;

    while i < bytes.len() {
        let b = bytes[i];
        // comment/string state machine
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_str.is_none() && b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                in_line_comment = true;
                i += 2;
                continue;
            }
            if bytes[i + 1] == b'*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
        }
        match in_str {
            Some(q) => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == q {
                    in_str = None;
                }
                i += 1;
                continue;
            }
            None => {
                if b == b'"' {
                    in_str = Some(b);
                    i += 1;
                    continue;
                }
                // `'x'` = char literal (3 bytes); `'a` = lifetime (skip the
                // quote only, or the rest of the signature gets eaten).
                if b == b'\'' {
                    if i + 2 < bytes.len() && bytes[i + 2] == b'\'' {
                        in_str = Some(b'\'');
                        i += 1;
                        continue;
                    }
                    // lifetime: skip past the quote + first ident char
                    i += 2;
                    continue;
                }
            }
        }

        // Item header detection at line-ish granularity.
        if starts_item(src, i) {
            if let Some((kind, name, header_end)) = match_rust_header(src, i) {
                let full_end = matching_brace_end(bytes, header_end);
                // body starts at the first '{' after header_end
                out.push(Signature {
                    kind,
                    name,
                    signature: src[i..header_end].trim().to_string(),
                    span: (i, header_end),
                    full_span: (i, full_end),
                });
                // Skip into the body: continue scanning at header_end; the
                // brace counter will handle nesting from there.
                i = header_end;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn starts_item(src: &str, i: usize) -> bool {
    const HEADS: [&str; 6] = ["fn ", "struct ", "trait ", "impl ", "enum ", "mod "];
    // `pub ` / `pub(crate)` / `async ` / `unsafe ` prefixed forms roll into
    // match_rust_header which backtracks to the real start.
    if i == 0 || src.as_bytes()[i - 1] == b'\n' || src.as_bytes()[i - 1] == b' ' || src.as_bytes()[i - 1] == b';' || src.as_bytes()[i - 1] == b'}'
    {
        let rest = &src[i..];
        HEADS.iter().any(|h| rest.starts_with(h))
    } else {
        false
    }
}

/// From an item start (a `fn/struct/...` keyword position, possibly after
/// modifiers), find the header end (the `{` or `;` that ends the header),
/// the item kind, and its name. Backtracks over modifiers like
/// `pub async unsafe extern "C" `.
fn match_rust_header(src: &str, item_kw_start: usize) -> Option<(SigKind, String, usize)> {
    // Backtrack to the true item start (line start or after ;/{/}).
    let bytes = src.as_bytes();
    let mut start = item_kw_start;
    while start > 0 {
        let prev = bytes[start - 1];
        if prev == b'\n' || prev == b';' || prev == b'}' || prev == b'{' {
            break;
        }
        start -= 1;
    }

    // First cut the HEADER (up to the paren-gated `{`/`;`), THEN detect the
    // kind from the header alone — the rest of the file must never leak in,
    // or a later `trait` steals the kind of an earlier `struct`.
    let mut paren = 0i32;
    let mut header_end_abs = None;
    for (off, b) in src[start..].bytes().enumerate() {
        match b {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'{' if paren == 0 => {
                header_end_abs = Some(start + off);
                break;
            }
            b';' if paren == 0 => {
                header_end_abs = Some(start + off + 1);
                break;
            }
            _ => {}
        }
    }
    let header_end_abs = header_end_abs?;
    let mut end = header_end_abs;
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let header = &src[start..end];

    // Kind = the EARLIEST item keyword inside the header.
    let candidates = [
        (find_word(header, "impl "), SigKind::Impl),
        (find_word(header, "trait "), SigKind::Trait),
        (find_word(header, "struct "), SigKind::Struct),
        (find_word(header, "fn "), SigKind::Function),
    ];
    let (kw_pos, kind) = candidates
        .iter()
        .filter_map(|(pos, kind)| pos.map(|p| (p, *kind)))
        .min_by_key(|(pos, _)| *pos)?;

    let kw = match kind {
        SigKind::Function => "fn ",
        SigKind::Struct => "struct ",
        SigKind::Trait => "trait ",
        SigKind::Impl => "impl ",
        SigKind::Class => unreachable!(),
    };
    let after_kw = &header[kw_pos + kw.len()..];
    let name: String = after_kw
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '<')
        .collect();
    let name = name.trim_end_matches('<').to_string();
    if name.is_empty() {
        return None;
    }
    Some((kind, name, end))
}

fn find_keyword(region: &str, kind: SigKind) -> Option<usize> {
    match kind {
        SigKind::Function => find_word(region, "fn "),
        SigKind::Struct => find_word(region, "struct "),
        SigKind::Trait => find_word(region, "trait "),
        SigKind::Impl => find_word(region, "impl "),
        SigKind::Class => None,
    }
}

fn find_word(region: &str, word: &str) -> Option<usize> {
    let bytes = region.as_bytes();
    let mut from = 0usize;
    while let Some(pos) = region[from..].find(word) {
        let abs = from + pos;
        let before_ok = abs == 0
            || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        if before_ok {
            return Some(abs);
        }
        from = abs + 1;
    }
    None
}

fn contains_word_before(region: &str, word: &str) -> bool {
    // `impl` must appear before any `fn/struct/trait` for impl detection.
    let impl_pos = find_word(region, word);
    let fn_pos = find_word(region, "fn ");
    let struct_pos = find_word(region, "struct ");
    let trait_pos = find_word(region, "trait ");
    match (impl_pos, fn_pos, struct_pos, trait_pos) {
        (Some(i), f, s, t) => {
            i < f.unwrap_or(usize::MAX)
                && i < s.unwrap_or(usize::MAX)
                && i < t.unwrap_or(usize::MAX)
        }
        _ => false,
    }
}

/// From just after a header, find the matching `}` (or the `;`).
fn matching_brace_end(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0i32;
    let mut i = from;
    let mut in_str: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match in_str {
            Some(q) => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == q {
                    in_str = None;
                }
            }
            None => match b {
                b'"' | b'\'' => in_str = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                b';' if depth == 0 => return i + 1,
                _ => {}
            },
        }
        i += 1;
    }
    bytes.len()
}

/// Python: `def name(...)` / `class name(...)` with indentation-based body
/// spans (a definition extends while following lines are more indented).
fn extract_python(src: &str) -> Vec<Signature> {
    let mut out = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut byte_off = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let is_def = trimmed.starts_with("def ") || trimmed.starts_with("async def ");
        let is_class = trimmed.starts_with("class ");
        if is_def || is_class {
            let kind = if is_class { SigKind::Class } else { SigKind::Function };
            // name
            let after = if is_class {
                trimmed.trim_start_matches("class ").trim_start()
            } else {
                trimmed
                    .trim_start_matches("async def ")
                    .trim_start_matches("def ")
                    .trim_start()
            };
            let name: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            // header ends at ':' at paren-depth 0.
            let mut paren = 0i32;
            let mut header_end_rel = 0usize;
            for (off, ch) in trimmed.char_indices() {
                match ch {
                    '(' => paren += 1,
                    ')' => paren -= 1,
                    ':' if paren == 0 => {
                        header_end_rel = off + 1;
                        break;
                    }
                    _ => {}
                }
            }
            let span_start = byte_off + indent;
            let span_end = byte_off + indent + header_end_rel.max(trimmed.len());
            // Body extends while next lines are deeper-indented or blank —
            // but stop at nested def/class so members get their own entries.
            let mut j = i + 1;
            while j < lines.len() {
                let l = lines[j];
                let t = l.trim_start();
                if t.is_empty() {
                    j += 1;
                    continue;
                }
                if t.starts_with("def ") || t.starts_with("async def ") || t.starts_with("class ")
                {
                    break;
                }
                let ind = l.len() - t.len();
                if ind > indent {
                    j += 1;
                } else {
                    break;
                }
            }
            // Full span ends at the last non-empty body line.
            let mut full_end_line = j;
            while full_end_line > i + 1 && lines[full_end_line - 1].trim().is_empty() {
                full_end_line -= 1;
            }
            let full_span_end = lines[..full_end_line]
                .iter()
                .map(|l| l.len() + 1)
                .sum::<usize>()
                .min(src.len());
            if !name.is_empty() && header_end_rel > 0 {
                out.push(Signature {
                    kind,
                    name,
                    signature: trimmed[..header_end_rel.min(trimmed.len())]
                        .trim()
                        .to_string(),
                    span: (span_start, span_end),
                    full_span: (span_start, full_span_end),
                });
            }
            i = j;
            byte_off = lines[..i].iter().map(|l| l.len() + 1).sum::<usize>();
            continue;
        }
        i += 1;
        byte_off += line.len() + 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_fn_signature_extraction() {
        let src = "fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n";
        let contract = extract("rust", src, Path::new("a.rs"));
        assert_eq!(contract.signatures.len(), 1);
        let sig = &contract.signatures[0];
        assert_eq!(sig.kind, SigKind::Function);
        assert_eq!(sig.name, "add");
        assert_eq!(sig.signature, "fn add(a: u32, b: u32) -> u32");
        // byte-accurate span
        assert_eq!(&src[sig.span.0..sig.span.1], sig.signature);
    }

    #[test]
    fn rust_struct_trait_impl_extraction() {
        let src = "pub struct Config { pub x: u32 }\n\ntrait Run { fn go(&self); }\n\nimpl Run for Config {\n    fn go(&self) {}\n}\n";
        let contract = extract("rust", src, Path::new("c.rs"));
        let kinds: Vec<SigKind> = contract.signatures.iter().map(|s| s.kind).collect();
        assert!(kinds.contains(&SigKind::Struct));
        assert!(kinds.contains(&SigKind::Trait));
        assert!(kinds.contains(&SigKind::Impl));
        // the impl's inner fn is captured too
        assert!(contract.signatures.iter().any(|s| s.name == "go"));
    }

    #[test]
    fn contract_enforce_detects_renamed_function() {
        let old = "fn compute(x: u32) -> u32 { x }";
        let contract = extract("rust", old, Path::new("m.rs"));
        // same signature: OK
        assert!(contract.enforce("fn compute(x: u32) -> u32 { x * 2 }").is_ok());
        // renamed: violation
        let err = contract
            .enforce("fn calculate(x: u32) -> u32 { x * 2 }")
            .unwrap_err();
        assert!(err.contains("compute"));
    }

    #[test]
    fn contract_enforce_detects_changed_signature() {
        let old = "fn load(path: &str) -> String { String::new() }";
        let contract = extract("rust", old, Path::new("m.rs"));
        let err = contract
            .enforce("fn load(path: &Path) -> String { String::new() }")
            .unwrap_err();
        assert!(err.contains("load"));
    }

    #[test]
    fn python_def_and_class_extraction() {
        let src = "class Engine:\n    def start(self, key: str) -> bool:\n        return True\n\n    def stop(self):\n        pass\n";
        let contract = extract("python", src, Path::new("e.py"));
        let names: Vec<&str> = contract
            .signatures
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert!(names.contains(&"Engine"));
        assert!(names.contains(&"start"));
        assert!(names.contains(&"stop"));
        let start = contract
            .signatures
            .iter()
            .find(|s| s.name == "start")
            .unwrap();
        assert_eq!(start.signature, "def start(self, key: str) -> bool:");
    }

    #[test]
    fn python_contract_enforce_blocks_signature_drift() {
        let src = "def handler(req: str) -> str:\n    return req\n";
        let contract = extract("python", src, Path::new("h.py"));
        // body change: allowed
        assert!(contract
            .enforce("def handler(req: str) -> str:\n    return req.upper()\n")
            .is_ok());
        // signature change: blocked
        assert!(contract
            .enforce("def handler(req: int) -> str:\n    return req.to_string()\n")
            .is_err());
    }

    #[test]
    fn hash_is_stable_and_sensitive() {
        let src = "fn a() {}\nfn b() {}\n";
        let c1 = extract("rust", src, Path::new("x.rs"));
        let c2 = extract("rust", src, Path::new("x.rs"));
        assert_eq!(c1.hash(), c2.hash());
        let c3 = extract("rust", "fn a() {}\nfn bb() {}\n", Path::new("x.rs"));
        assert_ne!(c1.hash(), c3.hash());
    }

    #[test]
    fn strings_and_comments_do_not_create_signatures() {
        let src = "fn real() {}\n// fn fake() {}\nlet s = \"fn inside() {}\";\n";
        let contract = extract("rust", src, Path::new("x.rs"));
        assert_eq!(contract.signatures.len(), 1);
        assert_eq!(contract.signatures[0].name, "real");
    }
}
//! Snippet-based code completion: context-aware templates for common patterns
//! per language, merged into the completion popup alongside LSP + word scan.


/// One snippet: a trigger + the expanded body with `$0` as the cursor stop.
#[derive(Debug, Clone)]
pub struct Snippet {
    /// The label shown in the popup (e.g. `fn` for a function snippet).
    pub trigger: &'static str,
    /// Short description.
    pub detail: &'static str,
    /// Body with `$0` cursor placeholder.
    pub body: &'static str,
    /// Language(s) this snippet applies to.
    pub langs: &'static [&'static str],
}

pub fn snippets_for(lang: &str) -> &'static [Snippet] {
    match lang {
        "rust" => RUST_SNIPPETS,
        "python" => PYTHON_SNIPPETS,
        "javascript" | "typescript" => JS_SNIPPETS,
        "go" => GO_SNIPPETS,
        _ => &[],
    }
}

pub static RUST_SNIPPETS: &[Snippet] = &[
    Snippet { trigger: "fn", detail: "function", body: "fn ${1:name}(${2:args}) -> ${3:ret} {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "fnm", detail: "pub fn main", body: "fn main() {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "pfn", detail: "pub fn", body: "pub fn ${1:name}(${2:args}) -> ${3:ret} {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "st", detail: "struct", body: "pub struct ${1:Name} {\n    pub ${2:field}: ${3:Type},\n}", langs: &["rust"] },
    Snippet { trigger: "tr", detail: "trait", body: "pub trait ${1:Name} {\n    fn ${2:method}(&self);\n}", langs: &["rust"] },
    Snippet { trigger: "imp", detail: "impl block", body: "impl ${1:Type} {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "mt", detail: "match", body: "match ${1:expr} {\n    ${2:pat} => ${3:val},\n    _ => unreachable!(),\n}", langs: &["rust"] },
    Snippet { trigger: "ifl", detail: "if let", body: "if let Some(${1:val}) = ${2:expr} {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "let", detail: "let binding", body: "let ${1:name} = ${2:value};", langs: &["rust"] },
    Snippet { trigger: "for", detail: "for loop", body: "for ${1:item} in ${2:iter} {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "test", detail: "#[test] fn", body: "#[test]\nfn test_${1:name}() {\n    $0\n}", langs: &["rust"] },
    Snippet { trigger: "doc", detail: "/// doc comment", body: "/// ${1:description}\n", langs: &["rust"] },
    Snippet { trigger: "pr", detail: "println!", body: "println!(\"${1:msg}\");", langs: &["rust"] },
    Snippet { trigger: "pd", detail: "println! debug", body: "println!(\"{:?}\", ${1:expr});", langs: &["rust"] },
    Snippet { trigger: "res", detail: "Result return", body: "-> Result<${1:T}, ${2:E}>", langs: &["rust"] },
];

pub static PYTHON_SNIPPETS: &[Snippet] = &[
    Snippet { trigger: "def", detail: "function", body: "def ${1:name}(${2:args}):\n    $0", langs: &["python"] },
    Snippet { trigger: "class", detail: "class", body: "class ${1:Name}:\n    def __init__(self):\n        $0", langs: &["python"] },
    Snippet { trigger: "main", detail: "if __name__", body: "if __name__ == '__main__':\n    $0", langs: &["python"] },
    Snippet { trigger: "for", detail: "for loop", body: "for ${1:item} in ${2:iter}:\n    $0", langs: &["python"] },
    Snippet { trigger: "while", detail: "while loop", body: "while ${1:cond}:\n    $0", langs: &["python"] },
    Snippet { trigger: "with", detail: "with statement", body: "with open(${1:file}) as f:\n    $0", langs: &["python"] },
    Snippet { trigger: "try", detail: "try/except", body: "try:\n    $0\nexcept ${1:Exception} as e:\n    print(e)", langs: &["python"] },
    Snippet { trigger: "lam", detail: "lambda", body: "lambda ${1:args}: ${2:expr}", langs: &["python"] },
    Snippet { trigger: "pr", detail: "print", body: "print(${1:expr})", langs: &["python"] },
    Snippet { trigger: "imp", detail: "import", body: "import ${1:module}", langs: &["python"] },
];

pub static JS_SNIPPETS: &[Snippet] = &[
    Snippet { trigger: "fn", detail: "function", body: "function ${1:name}(${2:args}) {\n    $0\n}", langs: &["javascript", "typescript"] },
    Snippet { trigger: "af", detail: "arrow function", body: "const ${1:name} = (${2:args}) => {\n    $0\n};", langs: &["javascript", "typescript"] },
    Snippet { trigger: "cl", detail: "console.log", body: "console.log(${1:msg});", langs: &["javascript", "typescript"] },
    Snippet { trigger: "for", detail: "for of", body: "for (const ${1:item} of ${2:iter}) {\n    $0\n}", langs: &["javascript", "typescript"] },
    Snippet { trigger: "try", detail: "try/catch", body: "try {\n    $0\n} catch (e) {\n    console.error(e);", langs: &["javascript", "typescript"] },
    Snippet { trigger: "class", detail: "class", body: "class ${1:Name} {\n    constructor(${2:args}) {\n        $0\n    }\n}", langs: &["javascript", "typescript"] },
    Snippet { trigger: "imp", detail: "import", body: "import { ${1:name} } from '${2:module}';", langs: &["javascript", "typescript"] },
];

pub static GO_SNIPPETS: &[Snippet] = &[
    Snippet { trigger: "fn", detail: "function", body: "func ${1:name}(${2:args}) ${3:ret} {\n    $0\n}", langs: &["go"] },
    Snippet { trigger: "pf", detail: "package main + func main", body: "package main\n\nimport \"fmt\"\n\nfunc main() {\n    fmt.Println($0)\n}", langs: &["go"] },
    Snippet { trigger: "st", detail: "struct", body: "type ${1:Name} struct {\n    ${2:Field} ${3:Type}\n}", langs: &["go"] },
    Snippet { trigger: "if", detail: "if err", body: "if err != nil {\n    return err\n}", langs: &["go"] },
    Snippet { trigger: "for", detail: "for range", body: "for ${1:i}, ${2:v} := range ${3:slice} {\n    $0\n}", langs: &["go"] },
    Snippet { trigger: "pr", detail: "fmt.Println", body: "fmt.Println(${1:msg})", langs: &["go"] },
];

/// Merge snippet completions into the existing items list.
/// Only returns snippets whose trigger starts with `prefix`.
pub fn matching_snippets(lang: &str, prefix: &str) -> Vec<String> {
    let lang_lower = lang.to_lowercase();
    snippets_for(&lang_lower)
        .iter()
        .filter(|s| s.trigger.starts_with(prefix) && !prefix.is_empty())
        .map(|s| format!("{} ✂ {}", s.trigger, s.detail))
        .collect()
}
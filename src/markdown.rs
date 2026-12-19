//! Small Markdown renderer for the read-only preview panel.
//!
//! Supports headings, emphasis, inline code, fenced code blocks, lists,
//! blockquotes, horizontal rules and links. Not a full CommonMark parser, but
//! enough to read project documentation comfortably in the terminal.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::syntax::{self, Language, LineState};
use crate::theme::Theme;

pub fn render(text: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(4);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut in_code = false;
    let mut code_language = Language::Generic;
    let mut code_state = LineState::default();

    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if in_code {
                in_code = false;
                lines.push(Line::from(Span::styled(
                    "─".repeat(width),
                    Style::default().fg(theme.border).bg(theme.bg),
                )));
            } else {
                in_code = true;
                let language = trimmed.trim_matches('`').trim_matches('~').trim();
                code_language = language_from_name(language);
                code_state = LineState::default();
                lines.push(Line::from(Span::styled(
                    format!(
                        "─ code · {} {}",
                        code_language.name(),
                        "─".repeat(width.saturating_sub(9))
                    ),
                    Style::default().fg(theme.border).bg(theme.bg),
                )));
            }
            continue;
        }

        if in_code {
            let tokens = syntax::highlight_line(raw, code_language, &mut code_state);
            let mut spans: Vec<Span<'static>> = Vec::new();
            let chars: Vec<char> = raw.chars().collect();
            let mut index = 0;
            while index < chars.len() {
                let kind = tokens
                    .iter()
                    .find(|token| index >= token.start && index < token.end)
                    .map(|token| token.kind);
                let start = index;
                while index < chars.len()
                    && tokens
                        .iter()
                        .find(|token| index >= token.start && index < token.end)
                        .map(|token| token.kind)
                        == kind
                {
                    index += 1;
                }
                let chunk: String = chars[start..index].iter().collect();
                let style = if let Some(kind) = kind {
                    Style::default()
                        .fg(theme.token_color(kind))
                        .bg(theme.panel_bg)
                        .add_modifier(theme.token_modifier(kind))
                } else {
                    Style::default().fg(theme.fg).bg(theme.panel_bg)
                };
                spans.push(Span::styled(chunk, style));
            }
            push_wrapped(&mut lines, spans, width, theme.bg);
            continue;
        }

        if trimmed.is_empty() {
            lines.push(Line::from(""));
            continue;
        }

        let indent = raw.len() - trimmed.len();
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if level > 0 && trimmed.chars().nth(level) == Some(' ') {
            let content = trimmed[level..].trim_start();
            let color = if level <= 2 {
                theme.accent
            } else {
                theme.accent_alt
            };
            let style = Style::default()
                .fg(color)
                .bg(theme.bg)
                .add_modifier(Modifier::BOLD);
            let mut spans = vec![Span::styled(" ".repeat(indent), Style::default())];
            spans.extend(inline(content, style, theme));
            push_wrapped(&mut lines, spans, width, theme.bg);
            continue;
        }

        if trimmed.starts_with('>') {
            let content = trimmed[1..].trim_start();
            let mut spans = vec![Span::styled(
                "│ ".to_string(),
                Style::default().fg(theme.accent).bg(theme.bg),
            )];
            spans.extend(inline(
                content,
                Style::default()
                    .fg(theme.dim)
                    .bg(theme.bg)
                    .add_modifier(Modifier::ITALIC),
                theme,
            ));
            push_wrapped(&mut lines, spans, width, theme.bg);
            continue;
        }

        if trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') && trimmed.len() >= 3 {
            lines.push(Line::from(Span::styled(
                "─".repeat(width),
                Style::default().fg(theme.border).bg(theme.bg),
            )));
            continue;
        }

        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            let mut spans = vec![Span::styled(
                format!("{}• ", " ".repeat(indent)),
                Style::default().fg(theme.accent).bg(theme.bg),
            )];
            spans.extend(inline(rest, Style::default().fg(theme.fg).bg(theme.bg), theme));
            push_wrapped(&mut lines, spans, width, theme.bg);
            continue;
        }

        // Ordered list.
        let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && trimmed[digits.len()..].starts_with(". ") {
            let rest = &trimmed[digits.len() + 2..];
            let mut spans = vec![Span::styled(
                format!("{}{}. ", " ".repeat(indent), digits),
                Style::default().fg(theme.accent).bg(theme.bg),
            )];
            spans.extend(inline(rest, Style::default().fg(theme.fg).bg(theme.bg), theme));
            push_wrapped(&mut lines, spans, width, theme.bg);
            continue;
        }

        let mut spans = vec![Span::styled(" ".repeat(indent), Style::default())];
        spans.extend(inline(raw.trim_start(), Style::default().fg(theme.fg).bg(theme.bg), theme));
        push_wrapped(&mut lines, spans, width, theme.bg);
    }

    lines
}

fn language_from_name(name: &str) -> Language {
    match name.to_ascii_lowercase().as_str() {
        "rust" | "rs" => Language::Rust,
        "python" | "py" => Language::Python,
        "javascript" | "js" | "jsx" => Language::JavaScript,
        "typescript" | "ts" | "tsx" => Language::TypeScript,
        "json" => Language::Json,
        "toml" => Language::Toml,
        "bash" | "sh" | "shell" => Language::Shell,
        "c" | "cpp" | "c++" | "h" => Language::CLike,
        _ => Language::Generic,
    }
}

fn inline(text: &str, base: Style, theme: &Theme) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut plain = String::new();
    let mut i = 0;

    let flush = |plain: &mut String, spans: &mut Vec<Span<'static>>| {
        if !plain.is_empty() {
            spans.push(Span::styled(std::mem::take(plain), base));
        }
    };

    while i < chars.len() {
        if chars[i] == '`' {
            if let Some(end) = find_char(&chars, i + 1, '`') {
                flush(&mut plain, &mut spans);
                let code: String = chars[i + 1..end].iter().collect();
                spans.push(Span::styled(
                    code,
                    Style::default()
                        .fg(theme.string)
                        .bg(theme.current_line)
                        .add_modifier(Modifier::BOLD),
                ));
                i = end + 1;
                continue;
            }
        }
        if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            if let Some(end) = find_pair(&chars, i + 2, '*', '*') {
                flush(&mut plain, &mut spans);
                let bold: String = chars[i + 2..end].iter().collect();
                spans.push(Span::styled(
                    bold,
                    base.add_modifier(Modifier::BOLD),
                ));
                i = end + 2;
                continue;
            }
        }
        if chars[i] == '[' {
            if let Some(close) = find_char(&chars, i + 1, ']') {
                if close + 1 < chars.len() && chars[close + 1] == '(' {
                    if let Some(url_end) = find_char(&chars, close + 2, ')') {
                        flush(&mut plain, &mut spans);
                        let label: String = chars[i + 1..close].iter().collect();
                        let url: String = chars[close + 2..url_end].iter().collect();
                        spans.push(Span::styled(
                            label,
                            Style::default()
                                .fg(theme.accent)
                                .bg(theme.bg)
                                .add_modifier(Modifier::UNDERLINED),
                        ));
                        spans.push(Span::styled(
                            format!(" ({url})"),
                            Style::default().fg(theme.dim).bg(theme.bg),
                        ));
                        i = url_end + 1;
                        continue;
                    }
                }
            }
        }
        plain.push(chars[i]);
        i += 1;
    }
    flush(&mut plain, &mut spans);
    spans
}

fn find_char(chars: &[char], from: usize, target: char) -> Option<usize> {
    (from..chars.len()).find(|index| chars[*index] == target)
}

fn find_pair(chars: &[char], from: usize, first: char, second: char) -> Option<usize> {
    let mut i = from;
    while i + 1 < chars.len() {
        if chars[i] == first && chars[i + 1] == second {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn push_wrapped(
    lines: &mut Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    width: usize,
    background: ratatui::style::Color,
) {
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut current_width = 0usize;
    for span in spans {
        let style = span.style;
        let text: String = span.content.into_owned();
        let mut chunk = String::new();
        for ch in text.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if current_width + w > width {
                if !chunk.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut chunk), style));
                }
                current.push(Span::styled(
                    " ".repeat(width.saturating_sub(current_width)),
                    Style::default().bg(background),
                ));
                lines.push(Line::from(std::mem::take(&mut current)));
                current_width = 0;
            }
            chunk.push(ch);
            current_width += w;
        }
        if !chunk.is_empty() {
            current.push(Span::styled(chunk, style));
        }
    }
    if !current.is_empty() {
        lines.push(Line::from(current));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn renders_headings_lists_and_code() {
        let theme = Theme::dark();
        let text = "# Title\n\n- item **bold**\n\n```rust\nlet x = 1;\n```\n";
        let lines = render(text, 60, &theme);
        let joined: String = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("Title"));
        assert!(joined.contains("• item"));
        assert!(joined.contains("let x = 1;"));
    }
}


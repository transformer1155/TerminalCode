//! Colour themes. Every visual element pulls its colour from here, so switching
//! between the dark and light preset restyles the whole application.
//!
//! A `terminal-code.toml` may override individual colours via the `ui_*`
//! keys (hex `#rrggbb` or `#aarrggbb`); an empty / unparseable value keeps
//! the preset default.

use ratatui::style::{Color, Modifier, Style};

use crate::syntax::TokenKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeName {
    Dark,
    Light,
}

impl ThemeName {
    pub fn next(self) -> Self {
        match self {
            ThemeName::Dark => ThemeName::Light,
            ThemeName::Light => ThemeName::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Dark => "One Dark",
            ThemeName::Light => "Paper",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: ThemeName,
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub window_bg: Color,
    pub panel_bg: Color,
    pub border: Color,
    pub border_focus: Color,
    pub button_bg: Color,
    pub button_fg: Color,
    pub button_hover: Color,
    pub hover: Color,
    pub tab_bg: Color,
    pub tab_fg: Color,
    pub tab_active_bg: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub selection: Color,
    pub current_line: Color,
    pub line_number: Color,
    pub breakpoint: Color,
    pub debug_line: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    pub info: Color,
    pub keyword: Color,
    pub type_: Color,
    pub string: Color,
    pub comment: Color,
    pub number: Color,
    pub function: Color,
    pub macro_: Color,
    pub attribute: Color,
    pub property: Color,
    pub constant: Color,
    pub popup_bg: Color,
    pub tree_dir: Color,
    pub tree_file: Color,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            name: ThemeName::Dark,
            bg: Color::Rgb(30, 33, 39),
            fg: Color::Rgb(214, 219, 228),
            dim: Color::Rgb(120, 128, 140),
            accent: Color::Rgb(97, 175, 239),
            accent_alt: Color::Rgb(198, 120, 221),
            window_bg: Color::Rgb(24, 26, 31),
            panel_bg: Color::Rgb(33, 37, 43),
            border: Color::Rgb(58, 63, 73),
            border_focus: Color::Rgb(97, 175, 239),
            button_bg: Color::Rgb(45, 50, 59),
            button_fg: Color::Rgb(220, 224, 232),
            button_hover: Color::Rgb(62, 69, 82),
            hover: Color::Rgb(45, 51, 61),
            tab_bg: Color::Rgb(26, 29, 35),
            tab_fg: Color::Rgb(140, 148, 160),
            tab_active_bg: Color::Rgb(33, 37, 43),
            status_bg: Color::Rgb(38, 43, 52),
            status_fg: Color::Rgb(214, 219, 228),
            selection: Color::Rgb(58, 79, 106),
            current_line: Color::Rgb(37, 41, 49),
            line_number: Color::Rgb(92, 100, 112),
            breakpoint: Color::Rgb(224, 108, 117),
            debug_line: Color::Rgb(58, 72, 58),
            error: Color::Rgb(224, 108, 117),
            warning: Color::Rgb(229, 192, 123),
            success: Color::Rgb(152, 195, 121),
            info: Color::Rgb(97, 175, 239),
            keyword: Color::Rgb(198, 120, 221),
            type_: Color::Rgb(229, 192, 123),
            string: Color::Rgb(152, 195, 121),
            comment: Color::Rgb(106, 115, 125),
            number: Color::Rgb(209, 154, 102),
            function: Color::Rgb(97, 175, 239),
            macro_: Color::Rgb(86, 182, 194),
            attribute: Color::Rgb(229, 192, 123),
            property: Color::Rgb(224, 144, 120),
            constant: Color::Rgb(209, 154, 102),
            popup_bg: Color::Rgb(36, 40, 48),
            tree_dir: Color::Rgb(229, 192, 123),
            tree_file: Color::Rgb(198, 206, 219),
        }
    }

    pub fn light() -> Self {
        Self {
            name: ThemeName::Light,
            bg: Color::Rgb(250, 250, 250),
            fg: Color::Rgb(44, 48, 56),
            dim: Color::Rgb(130, 136, 146),
            accent: Color::Rgb(48, 108, 187),
            accent_alt: Color::Rgb(148, 56, 166),
            window_bg: Color::Rgb(238, 240, 243),
            panel_bg: Color::Rgb(245, 246, 248),
            border: Color::Rgb(200, 205, 212),
            border_focus: Color::Rgb(48, 108, 187),
            button_bg: Color::Rgb(228, 232, 238),
            button_fg: Color::Rgb(44, 48, 56),
            button_hover: Color::Rgb(210, 217, 227),
            hover: Color::Rgb(232, 237, 244),
            tab_bg: Color::Rgb(230, 233, 238),
            tab_fg: Color::Rgb(90, 96, 106),
            tab_active_bg: Color::Rgb(250, 250, 250),
            status_bg: Color::Rgb(222, 227, 234),
            status_fg: Color::Rgb(44, 48, 56),
            selection: Color::Rgb(190, 210, 240),
            current_line: Color::Rgb(240, 243, 247),
            line_number: Color::Rgb(150, 156, 165),
            breakpoint: Color::Rgb(200, 40, 55),
            debug_line: Color::Rgb(220, 235, 210),
            error: Color::Rgb(190, 30, 45),
            warning: Color::Rgb(160, 110, 0),
            success: Color::Rgb(30, 130, 60),
            info: Color::Rgb(48, 108, 187),
            keyword: Color::Rgb(148, 56, 166),
            type_: Color::Rgb(160, 110, 0),
            string: Color::Rgb(40, 130, 60),
            comment: Color::Rgb(130, 136, 146),
            number: Color::Rgb(170, 90, 30),
            function: Color::Rgb(40, 90, 170),
            macro_: Color::Rgb(20, 120, 130),
            attribute: Color::Rgb(150, 105, 0),
            property: Color::Rgb(175, 80, 40),
            constant: Color::Rgb(170, 90, 30),
            popup_bg: Color::Rgb(255, 255, 255),
            tree_dir: Color::Rgb(160, 110, 0),
            tree_file: Color::Rgb(52, 58, 68),
        }
    }

    pub fn for_name(name: ThemeName) -> Self {
        match name {
            ThemeName::Dark => Self::dark(),
            ThemeName::Light => Self::light(),
        }
    }

    /// Build a theme from the config: the `theme` key picks the preset, then
    /// any non-empty `ui_*` hex value overrides that preset's colour.
    pub fn from_config(theme_name: &str, ui: &crate::config::UiColors) -> Self {
        let name = if theme_name.eq_ignore_ascii_case("light") {
            ThemeName::Light
        } else {
            ThemeName::Dark
        };
        let mut theme = Self::for_name(name);
        macro_rules! override_color {
            ($field:ident, $key:expr) => {
                if let Some(color) = parse_hex($key) {
                    theme.$field = color;
                }
            };
        }
        override_color!(bg, &ui.bg);
        override_color!(fg, &ui.fg);
        override_color!(accent, &ui.accent);
        override_color!(accent_alt, &ui.accent_alt);
        override_color!(selection, &ui.selection);
        override_color!(panel_bg, &ui.panel_bg);
        override_color!(border, &ui.border);
        override_color!(border_focus, &ui.border_focus);
        override_color!(error, &ui.error);
        override_color!(warning, &ui.warning);
        override_color!(success, &ui.success);
        override_color!(comment, &ui.comment);
        override_color!(keyword, &ui.keyword);
        override_color!(string, &ui.string);
        override_color!(number, &ui.number);
        theme
    }

    /// Base text style that also fills the background.
    pub fn base(&self) -> Style {
        Style::default().fg(self.fg).bg(self.bg)
    }

    pub fn token_color(&self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Keyword => self.keyword,
            TokenKind::Type => self.type_,
            TokenKind::Function => self.function,
            TokenKind::String => self.string,
            TokenKind::Comment => self.comment,
            TokenKind::Number => self.number,
            TokenKind::Macro => self.macro_,
            TokenKind::Attribute => self.attribute,
            TokenKind::Property => self.property,
            TokenKind::Constant => self.constant,
        }
    }

    pub fn token_modifier(&self, kind: TokenKind) -> Modifier {
        match kind {
            TokenKind::Keyword => Modifier::BOLD,
            TokenKind::Attribute => Modifier::ITALIC,
            TokenKind::Comment => Modifier::ITALIC,
            _ => Modifier::empty(),
        }
    }
}

/// Parse a `#rrggbb` or `#aarrggbb` hex string into a `Color::Rgb`.
/// Returns `None` for empty or malformed input.
pub fn parse_hex(input: &str) -> Option<Color> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    let digits = hex.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(&digits, 16).ok()?;
    match digits.len() {
        6 => Some(Color::Rgb(
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            (value & 0xFF) as u8,
        )),
        8 => Some(Color::Rgb(
            ((value >> 24) & 0xFF) as u8,
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
        )),
        3 => Some(Color::Rgb(
            (((value >> 8) & 0xF) * 17) as u8,
            (((value >> 4) & 0xF) * 17) as u8,
            ((value & 0xF) * 17) as u8,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colours() {
        assert!(parse_hex("").is_none());
        assert!(parse_hex("#1234567").is_none());
        assert!(parse_hex("not-a-color").is_none());
        match parse_hex("#1e2127") {
            Some(Color::Rgb(r, g, b)) => assert_eq!((r, g, b), (0x1e, 0x21, 0x27)),
            _ => panic!("expected rgb"),
        }
        match parse_hex("#ff0000ff") {
            Some(Color::Rgb(r, g, b)) => assert_eq!((r, g, b), (0xff, 0x00, 0x00)),
            _ => panic!("expected rgb"),
        }
        match parse_hex("#abc") {
            Some(Color::Rgb(r, g, b)) => assert_eq!((r, g, b), (0xaa, 0xbb, 0xcc)),
            _ => panic!("expected rgb"),
        }
    }
}

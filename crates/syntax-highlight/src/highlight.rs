use once_cell::sync::Lazy;
use std::str::FromStr;
use syntect::highlighting::{Color, Highlighter, Style, ThemeSet};
use syntect::parsing::{Scope, ScopeStack, SyntaxDefinition, SyntaxSet, SyntaxSetBuilder};

pub use syntect::highlighting::{Color as ThemeColor, Theme};

// [spec:drt:sem:cli.highlight]
static CUSTOM_SYNTAX_SET: Lazy<SyntaxSet> = Lazy::new(|| {
    let mut builder = SyntaxSetBuilder::new();
    let cg3_syntax = include_str!("../syntaxes/cg3.sublime-syntax");
    builder.add(
        SyntaxDefinition::load_from_str(cg3_syntax, true, Some("cg3"))
            .expect("Failed to load CG3 syntax"),
    );
    builder.build()
});

static DEFAULT_SYNTAX_SET: Lazy<SyntaxSet> = Lazy::new(SyntaxSet::load_defaults_newlines);

static THEME_SET: Lazy<ThemeSet> = Lazy::new(ThemeSet::load_defaults);

pub fn list_available_themes() -> Vec<&'static str> {
    THEME_SET.themes.keys().map(|s| s.as_str()).collect()
}

pub fn get_theme_by_name(theme_name: &str) -> Option<&'static Theme> {
    THEME_SET.themes.get(theme_name)
}

// [spec:drt:sem:cli.highlight]
pub fn get_default_theme_for_background(is_dark: bool) -> &'static str {
    if is_dark {
        "base16-mocha.dark"
    } else {
        "base16-ocean.light"
    }
}

// [spec:drt:sem:cli.highlight]
pub fn get_syntax_and_theme(
    syntax_name: &str,
    theme_name: Option<&str>,
) -> Option<(&'static syntect::parsing::SyntaxReference, &'static Theme)> {
    let syntax = if syntax_name == "cg3" {
        CUSTOM_SYNTAX_SET.find_syntax_by_name("VISL CG3")
    } else {
        DEFAULT_SYNTAX_SET
            .find_syntax_by_extension(syntax_name)
            .or_else(|| DEFAULT_SYNTAX_SET.find_syntax_by_name(syntax_name))
    };

    syntax.map(|s| {
        let theme = if let Some(name) = theme_name {
            THEME_SET.themes.get(name)
        } else {
            None
        }
        .or_else(|| THEME_SET.themes.get("base16-mocha.dark"))
        .or_else(|| THEME_SET.themes.get("base16-ocean.dark"))
        .or_else(|| THEME_SET.themes.values().next())
        .expect("No themes available");
        (s, theme)
    })
}

pub fn get_syntax_set(syntax_name: &str) -> &'static SyntaxSet {
    if syntax_name == "cg3" {
        &CUSTOM_SYNTAX_SET
    } else {
        &DEFAULT_SYNTAX_SET
    }
}

// [spec:drt:sem:cli.highlight]
pub fn style_to_ansi(style: Style) -> String {
    let mut codes = String::new();

    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::BOLD)
    {
        codes.push_str("\x1b[1m");
    }
    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::ITALIC)
    {
        codes.push_str("\x1b[3m");
    }
    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::UNDERLINE)
    {
        codes.push_str("\x1b[4m");
    }

    let fg = style.foreground;
    codes.push_str(&format!("\x1b[38;2;{};{};{}m", fg.r, fg.g, fg.b));

    let bg = style.background;
    codes.push_str(&format!("\x1b[48;2;{};{};{}m", bg.r, bg.g, bg.b));

    codes
}

pub fn style_to_ansi_fg_only(style: Style) -> String {
    let mut codes = String::new();

    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::BOLD)
    {
        codes.push_str("\x1b[1m");
    }
    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::ITALIC)
    {
        codes.push_str("\x1b[3m");
    }
    if style
        .font_style
        .contains(syntect::highlighting::FontStyle::UNDERLINE)
    {
        codes.push_str("\x1b[4m");
    }

    let fg = style.foreground;
    codes.push_str(&format!("\x1b[38;2;{};{};{}m", fg.r, fg.g, fg.b));

    codes
}

pub const ANSI_RESET: &str = "\x1b[0m";

pub fn ansi_foreground(color: Color) -> String {
    format!("\x1b[38;2;{};{};{}m", color.r, color.g, color.b)
}

pub fn ansi_background(color: Color) -> String {
    format!("\x1b[48;2;{};{};{}m", color.r, color.g, color.b)
}

/// `theme`'s background, or black if it names none.
pub fn theme_background(theme: &Theme) -> Color {
    theme.settings.background.unwrap_or(Color::BLACK)
}

/// `theme`'s colour for text, or white if it names none.
pub fn theme_foreground(theme: &Theme) -> Color {
    theme.settings.foreground.unwrap_or(Color::WHITE)
}

/// The colour `theme` gives text in `scope`, such as `storage.type`, or its
/// colour for text if `scope` names no scope.
pub fn scope_color(theme: &Theme, scope: &str) -> Color {
    let Ok(scope) = Scope::from_str(scope) else {
        return theme_foreground(theme);
    };
    let mut stack = ScopeStack::new();
    stack.push(scope);
    let highlighter = Highlighter::new(theme);
    highlighter.style_for_stack(stack.as_slice()).foreground
}

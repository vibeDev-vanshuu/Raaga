use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::Block;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    Midnight,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn hex(value: u32) -> Self {
        Self {
            r: ((value >> 16) & 0xff) as u8,
            g: ((value >> 8) & 0xff) as u8,
            b: (value & 0xff) as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface_alt: Rgb,
    pub border: Rgb,
    pub border_focus: Rgb,
    pub text_primary: Rgb,
    pub text_secondary: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub accent_secondary: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
    pub selection_bg: Rgb,
    pub selection_fg: Rgb,
    pub progress_track: Rgb,
    pub progress_fill: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub id: ThemeId,
    pub mode: ThemeMode,
    pub palette: Palette,
}

impl Theme {
    pub fn midnight() -> Self {
        Self {
            id: ThemeId::Midnight,
            mode: ThemeMode::Dark,
            palette: Palette {
                bg: Rgb::hex(0x0B0E13),
                surface: Rgb::hex(0x121824),
                surface_alt: Rgb::hex(0x182030),
                border: Rgb::hex(0x26313F),
                border_focus: Rgb::hex(0xF2B45C),
                text_primary: Rgb::hex(0xE8ECF2),
                text_secondary: Rgb::hex(0xA6B0BF),
                text_muted: Rgb::hex(0x7C8798),
                accent: Rgb::hex(0xF2B45C),
                accent_secondary: Rgb::hex(0x56C2B0),
                success: Rgb::hex(0x7ED491),
                warning: Rgb::hex(0xF0C66B),
                error: Rgb::hex(0xF07C86),
                selection_bg: Rgb::hex(0x223047),
                selection_fg: Rgb::hex(0xF5F7FA),
                progress_track: Rgb::hex(0x1B2432),
                progress_fill: Rgb::hex(0xF2B45C),
            },
        }
    }

    pub fn resolve(&self, mode: ColorMode) -> ResolvedPalette {
        ResolvedPalette {
            bg: resolve_color(self.palette.bg, mode),
            surface: resolve_color(self.palette.surface, mode),
            surface_alt: resolve_color(self.palette.surface_alt, mode),
            border: resolve_color(self.palette.border, mode),
            border_focus: resolve_color(self.palette.border_focus, mode),
            text_primary: resolve_color(self.palette.text_primary, mode),
            text_secondary: resolve_color(self.palette.text_secondary, mode),
            text_muted: resolve_color(self.palette.text_muted, mode),
            accent: resolve_color(self.palette.accent, mode),
            accent_secondary: resolve_color(self.palette.accent_secondary, mode),
            success: resolve_color(self.palette.success, mode),
            warning: resolve_color(self.palette.warning, mode),
            error: resolve_color(self.palette.error, mode),
            selection_bg: resolve_color(self.palette.selection_bg, mode),
            selection_fg: resolve_color(self.palette.selection_fg, mode),
            progress_track: resolve_color(self.palette.progress_track, mode),
            progress_fill: resolve_color(self.palette.progress_fill, mode),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Truecolor,
    Ansi256,
    Ansi16,
    NoColor,
}

/// Detect the terminal colour capability from environment variables.
///
/// Precedence:
/// 1. `NO_COLOR` presence (always wins, even when empty or non-Unicode) → `NoColor`.
/// 2. Valid `RAAGA_COLOR_MODE` override (`truecolor`, `ansi256`, `ansi16`, `none`).
/// 3. `COLORTERM` contains `truecolor` or `24bit` → `Truecolor`.
/// 4. `TERM` ends with `-256color` → `Ansi256`.
/// 5. Otherwise → `Ansi16`.
pub fn detect_color_mode() -> ColorMode {
    detect_color_mode_from_env(|key| std::env::var_os(key))
}

/// Pure environment detection driven by a lookup closure.
///
/// All precedence logic lives here so it can be tested without mutating
/// process-global environment variables. The lookup returns [`OsString`] values so
/// that presence checks (notably `NO_COLOR`) work even when the value is not
/// valid Unicode.
pub fn detect_color_mode_from_env<F>(lookup: F) -> ColorMode
where
    F: Fn(&str) -> Option<std::ffi::OsString>,
{
    // NO_COLOR presence always wins, even for an empty or non-Unicode value.
    if lookup("NO_COLOR").is_some() {
        return ColorMode::NoColor;
    }
    if let Some(mode) = lookup("RAAGA_COLOR_MODE")
        && let Some(mode_str) = mode.to_str()
        && let Some(parsed) = parse_color_mode(mode_str)
    {
        return parsed;
    }
    if let Some(term) = lookup("COLORTERM")
        && let Some(term_str) = term.to_str()
    {
        let lower = term_str.to_ascii_lowercase();
        if lower.contains("truecolor") || lower.contains("24bit") {
            return ColorMode::Truecolor;
        }
    }
    if let Some(term) = lookup("TERM")
        && let Some(term_str) = term.to_str()
        && term_str.ends_with("-256color")
    {
        return ColorMode::Ansi256;
    }
    ColorMode::Ansi16
}

fn parse_color_mode(value: &str) -> Option<ColorMode> {
    match value.to_ascii_lowercase().trim() {
        "truecolor" | "24bit" | "24-bit" => Some(ColorMode::Truecolor),
        "ansi256" | "256color" | "256" => Some(ColorMode::Ansi256),
        "ansi16" | "16color" | "16" => Some(ColorMode::Ansi16),
        "none" | "nocolor" | "no-color" => Some(ColorMode::NoColor),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedPalette {
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub border_focus: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub progress_track: Color,
    pub progress_fill: Color,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Background,
    Surface,
    SurfaceAlt,
    Border,
    BorderFocus,
    TextPrimary,
    TextSecondary,
    TextMuted,
    Accent,
    AccentSecondary,
    Success,
    Warning,
    Error,
    SelectionBg,
    SelectionFg,
    ProgressTrack,
    ProgressFill,
}

impl ResolvedPalette {
    pub fn color(&self, role: Role) -> Color {
        match role {
            Role::Background => self.bg,
            Role::Surface => self.surface,
            Role::SurfaceAlt => self.surface_alt,
            Role::Border => self.border,
            Role::BorderFocus => self.border_focus,
            Role::TextPrimary => self.text_primary,
            Role::TextSecondary => self.text_secondary,
            Role::TextMuted => self.text_muted,
            Role::Accent => self.accent,
            Role::AccentSecondary => self.accent_secondary,
            Role::Success => self.success,
            Role::Warning => self.warning,
            Role::Error => self.error,
            Role::SelectionBg => self.selection_bg,
            Role::SelectionFg => self.selection_fg,
            Role::ProgressTrack => self.progress_track,
            Role::ProgressFill => self.progress_fill,
        }
    }

    pub fn fg(&self, role: Role) -> Style {
        Style::default().fg(self.color(role))
    }

    pub fn bg(&self, role: Role) -> Style {
        Style::default().bg(self.color(role))
    }

    pub fn style(&self, fg: Role, bg: Option<Role>, modifiers: Modifier) -> Style {
        let mut style = self.fg(fg);
        if let Some(background) = bg {
            style = style.bg(self.color(background));
        }
        style.add_modifier(modifiers)
    }

    pub fn panel_block<'a>(&'a self, title: &'a str) -> Block<'a> {
        Block::bordered()
            .border_style(self.fg(Role::Border))
            .title(title)
            .title_style(self.fg(Role::TextSecondary))
            .style(self.bg(Role::Surface))
    }
}

const ANSI16_RGB: [Rgb; 16] = [
    Rgb::hex(0x000000),
    Rgb::hex(0x800000),
    Rgb::hex(0x008000),
    Rgb::hex(0x808000),
    Rgb::hex(0x000080),
    Rgb::hex(0x800080),
    Rgb::hex(0x008080),
    Rgb::hex(0xC0C0C0),
    Rgb::hex(0x808080),
    Rgb::hex(0xFF0000),
    Rgb::hex(0x00FF00),
    Rgb::hex(0xFFFF00),
    Rgb::hex(0x0000FF),
    Rgb::hex(0xFF00FF),
    Rgb::hex(0x00FFFF),
    Rgb::hex(0xFFFFFF),
];

const ANSI16: [Color; 16] = [
    Color::Black,
    Color::Red,
    Color::Green,
    Color::Yellow,
    Color::Blue,
    Color::Magenta,
    Color::Cyan,
    Color::Gray,
    Color::DarkGray,
    Color::LightRed,
    Color::LightGreen,
    Color::LightYellow,
    Color::LightBlue,
    Color::LightMagenta,
    Color::LightCyan,
    Color::White,
];

fn resolve_color(rgb: Rgb, mode: ColorMode) -> Color {
    match mode {
        ColorMode::Truecolor => Color::Rgb(rgb.r, rgb.g, rgb.b),
        ColorMode::Ansi256 => Color::Indexed(ansi256_index(rgb)),
        ColorMode::Ansi16 => ANSI16[ansi16_index(rgb)],
        ColorMode::NoColor => Color::Reset,
    }
}

fn ansi256_rgb(index: u8) -> Rgb {
    match index {
        0..=15 => ANSI16_RGB[index as usize],
        16..=231 => {
            let offset = index - 16;
            let level = |value: u8| {
                if value == 0 { 0 } else { 55 + value * 40 }
            };
            Rgb::new(
                level(offset / 36),
                level((offset % 36) / 6),
                level(offset % 6),
            )
        }
        _ => {
            let value = 8 + (index - 232) * 10;
            Rgb::new(value, value, value)
        }
    }
}

fn distance_squared(a: Rgb, b: Rgb) -> u32 {
    let dr = i32::from(a.r) - i32::from(b.r);
    let dg = i32::from(a.g) - i32::from(b.g);
    let db = i32::from(a.b) - i32::from(b.b);
    (dr * dr + dg * dg + db * db) as u32
}

fn ansi256_index(rgb: Rgb) -> u8 {
    let mut best = 0;
    let mut best_distance = u32::MAX;
    for index in 0..=255 {
        let candidate = ansi256_rgb(index);
        let distance = distance_squared(rgb, candidate);
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best
}

fn ansi16_index(rgb: Rgb) -> usize {
    let mut best = 0;
    let mut best_distance = u32::MAX;
    for (index, candidate) in ANSI16_RGB.iter().enumerate() {
        let distance = distance_squared(rgb, *candidate);
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStrExt;

    fn channel_luminance(value: u8) -> f64 {
        let channel = f64::from(value) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(rgb: Rgb) -> f64 {
        0.2126 * channel_luminance(rgb.r)
            + 0.7152 * channel_luminance(rgb.g)
            + 0.0722 * channel_luminance(rgb.b)
    }

    fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
        let lighter = luminance(a).max(luminance(b));
        let darker = luminance(a).min(luminance(b));
        (lighter + 0.05) / (darker + 0.05)
    }

    fn assert_contrast(fg: Rgb, bg: Rgb, minimum: f64) {
        let ratio = contrast_ratio(fg, bg);
        assert!(
            ratio >= minimum,
            "contrast {ratio:.2} is below {minimum} for {fg:?} on {bg:?}"
        );
    }

    #[test]
    fn midnight_palette_has_expected_values() {
        let palette = Theme::midnight().palette;
        assert_eq!(palette.bg, Rgb::hex(0x0B0E13));
        assert_eq!(palette.surface, Rgb::hex(0x121824));
        assert_eq!(palette.surface_alt, Rgb::hex(0x182030));
        assert_eq!(palette.border, Rgb::hex(0x26313F));
        assert_eq!(palette.border_focus, Rgb::hex(0xF2B45C));
        assert_eq!(palette.text_primary, Rgb::hex(0xE8ECF2));
        assert_eq!(palette.text_secondary, Rgb::hex(0xA6B0BF));
        assert_eq!(palette.text_muted, Rgb::hex(0x7C8798));
        assert_eq!(palette.accent, Rgb::hex(0xF2B45C));
        assert_eq!(palette.accent_secondary, Rgb::hex(0x56C2B0));
        assert_eq!(palette.success, Rgb::hex(0x7ED491));
        assert_eq!(palette.warning, Rgb::hex(0xF0C66B));
        assert_eq!(palette.error, Rgb::hex(0xF07C86));
        assert_eq!(palette.selection_bg, Rgb::hex(0x223047));
        assert_eq!(palette.selection_fg, Rgb::hex(0xF5F7FA));
        assert_eq!(palette.progress_track, Rgb::hex(0x1B2432));
        assert_eq!(palette.progress_fill, Rgb::hex(0xF2B45C));
    }

    #[test]
    fn midnight_text_roles_meet_wcag_aa_on_canvas_and_surface() {
        let palette = Theme::midnight().palette;
        for background in [palette.bg, palette.surface] {
            assert_contrast(palette.text_primary, background, 4.5);
            assert_contrast(palette.text_secondary, background, 4.5);
            assert_contrast(palette.text_muted, background, 4.5);
            assert_contrast(palette.accent, background, 4.5);
            assert_contrast(palette.accent_secondary, background, 4.5);
            assert_contrast(palette.success, background, 4.5);
            assert_contrast(palette.warning, background, 4.5);
            assert_contrast(palette.error, background, 4.5);
        }
        assert_contrast(palette.selection_fg, palette.selection_bg, 4.5);
    }

    #[test]
    fn midnight_ui_roles_meet_three_to_one() {
        let palette = Theme::midnight().palette;
        for background in [palette.bg, palette.surface] {
            assert_contrast(palette.accent, background, 3.0);
            assert_contrast(palette.accent_secondary, background, 3.0);
            assert_contrast(palette.border_focus, background, 3.0);
        }
    }

    /// Converts a resolved [`Color`] back to RGB so contrast can be computed
    /// after ANSI quantisation. Named ANSI16 colours map to their canonical
    /// RGB values.
    fn color_to_rgb(color: Color) -> Rgb {
        match color {
            Color::Rgb(r, g, b) => Rgb::new(r, g, b),
            Color::Indexed(index) => ansi256_rgb(index),
            Color::Black => Rgb::hex(0x000000),
            Color::Red => Rgb::hex(0x800000),
            Color::Green => Rgb::hex(0x008000),
            Color::Yellow => Rgb::hex(0x808000),
            Color::Blue => Rgb::hex(0x000080),
            Color::Magenta => Rgb::hex(0x800080),
            Color::Cyan => Rgb::hex(0x008080),
            Color::Gray => Rgb::hex(0xC0C0C0),
            Color::DarkGray => Rgb::hex(0x808080),
            Color::LightRed => Rgb::hex(0xFF0000),
            Color::LightGreen => Rgb::hex(0x00FF00),
            Color::LightYellow => Rgb::hex(0xFFFF00),
            Color::LightBlue => Rgb::hex(0x0000FF),
            Color::LightMagenta => Rgb::hex(0xFF00FF),
            Color::LightCyan => Rgb::hex(0x00FFFF),
            Color::White => Rgb::hex(0xFFFFFF),
            Color::Reset => Rgb::hex(0x000000),
        }
    }

    type RoleFn = fn(&ResolvedPalette) -> Color;

    #[test]
    fn resolved_contrast_per_colour_mode() {
        // Roles treated as normal text (4.5:1 target) vs canvas/surface.
        let text_roles: &[(&str, RoleFn)] = &[
            ("text_primary", |p| p.text_primary),
            ("text_secondary", |p| p.text_secondary),
            ("text_muted", |p| p.text_muted),
            ("accent", |p| p.accent),
            ("accent_secondary", |p| p.accent_secondary),
            ("success", |p| p.success),
            ("warning", |p| p.warning),
            ("error", |p| p.error),
            ("selection_fg", |p| p.selection_fg),
        ];
        // UI-component roles (3:1 target).
        let ui_roles: &[(&str, RoleFn)] = &[
            ("border_focus", |p| p.border_focus),
            ("progress_fill", |p| p.progress_fill),
        ];

        for mode in [ColorMode::Truecolor, ColorMode::Ansi256, ColorMode::Ansi16] {
            let resolved = Theme::midnight().resolve(mode);
            let bg = color_to_rgb(resolved.bg);
            let surface = color_to_rgb(resolved.surface);
            for (name, getter) in text_roles {
                let fg = color_to_rgb(getter(&resolved));
                let ratio_bg = contrast_ratio(fg, bg);
                let ratio_surface = contrast_ratio(fg, surface);
                assert!(
                    ratio_bg >= 4.5,
                    "role {name} in {mode:?}: contrast {ratio_bg:.2} vs bg below 4.5"
                );
                assert!(
                    ratio_surface >= 4.5,
                    "role {name} in {mode:?}: contrast {ratio_surface:.2} vs surface below 4.5"
                );
            }
            for (name, getter) in ui_roles {
                let fg = color_to_rgb(getter(&resolved));
                let ratio_bg = contrast_ratio(fg, bg);
                assert!(
                    ratio_bg >= 3.0,
                    "role {name} in {mode:?}: contrast {ratio_bg:.2} vs bg below 3.0"
                );
            }
            // Selection foreground on selection background.
            let selection_ratio = contrast_ratio(
                color_to_rgb(resolved.selection_fg),
                color_to_rgb(resolved.selection_bg),
            );
            assert!(
                selection_ratio >= 4.5,
                "selection_fg in {mode:?}: contrast {selection_ratio:.2} vs selection_bg below 4.5"
            );
            // Progress fill on progress track.
            let progress_ratio = contrast_ratio(
                color_to_rgb(resolved.progress_fill),
                color_to_rgb(resolved.progress_track),
            );
            assert!(
                progress_ratio >= 3.0,
                "progress_fill in {mode:?}: contrast {progress_ratio:.2} vs progress_track below 3.0"
            );
        }
    }

    #[test]
    fn midnight_palette_unchanged_after_conversion() {
        // Guards against silently editing the approved Midnight hex values.
        let palette = Theme::midnight().palette;
        assert_eq!(palette.bg, Rgb::hex(0x0B0E13));
        assert_eq!(palette.surface, Rgb::hex(0x121824));
        assert_eq!(palette.surface_alt, Rgb::hex(0x182030));
        assert_eq!(palette.border, Rgb::hex(0x26313F));
        assert_eq!(palette.border_focus, Rgb::hex(0xF2B45C));
        assert_eq!(palette.text_primary, Rgb::hex(0xE8ECF2));
        assert_eq!(palette.text_secondary, Rgb::hex(0xA6B0BF));
        assert_eq!(palette.text_muted, Rgb::hex(0x7C8798));
        assert_eq!(palette.accent, Rgb::hex(0xF2B45C));
        assert_eq!(palette.accent_secondary, Rgb::hex(0x56C2B0));
        assert_eq!(palette.success, Rgb::hex(0x7ED491));
        assert_eq!(palette.warning, Rgb::hex(0xF0C66B));
        assert_eq!(palette.error, Rgb::hex(0xF07C86));
        assert_eq!(palette.selection_bg, Rgb::hex(0x223047));
        assert_eq!(palette.selection_fg, Rgb::hex(0xF5F7FA));
        assert_eq!(palette.progress_track, Rgb::hex(0x1B2432));
        assert_eq!(palette.progress_fill, Rgb::hex(0xF2B45C));
    }

    #[test]
    fn detect_color_mode_respects_env_overrides() {
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "NO_COLOR" => Some(std::ffi::OsString::from("1")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::NoColor);

        // Empty NO_COLOR also disables colour.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "NO_COLOR" => Some(std::ffi::OsString::new()),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::NoColor);

        // NO_COLOR overrides RAAGA_COLOR_MODE=truecolor.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "NO_COLOR" => Some(std::ffi::OsString::from("1")),
                "RAAGA_COLOR_MODE" => Some(std::ffi::OsString::from("truecolor")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::NoColor);

        // Explicit none.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "RAAGA_COLOR_MODE" => Some(std::ffi::OsString::from("none")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::NoColor);

        // Valid override values.
        for (value, expected) in [
            ("truecolor", ColorMode::Truecolor),
            ("ansi256", ColorMode::Ansi256),
            ("ansi16", ColorMode::Ansi16),
            ("  TRUECOLOR  ", ColorMode::Truecolor),
        ] {
            let value = value.to_string();
            let env = |key: &str| -> Option<std::ffi::OsString> {
                if key == "RAAGA_COLOR_MODE" {
                    Some(std::ffi::OsString::from(&value))
                } else {
                    None
                }
            };
            assert_eq!(detect_color_mode_from_env(env), expected);
        }

        // Invalid override falls through.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "RAAGA_COLOR_MODE" => Some(std::ffi::OsString::from("bogus")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::Ansi16);

        // COLORTERM truecolor detection.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "COLORTERM" => Some(std::ffi::OsString::from("truecolor")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::Truecolor);

        // TERM 256-color detection.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            match key {
                "TERM" => Some(std::ffi::OsString::from("xterm-256color")),
                _ => None,
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::Ansi256);

        // ANSI16 fallback.
        let env = |_key: &str| -> Option<std::ffi::OsString> { None };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::Ansi16);
    }

    #[test]
    #[cfg(unix)]
    fn detect_color_mode_recognizes_non_unicode_no_color() {
        // NO_COLOR with an invalid-Unicode value is still recognised as present.
        let env = |key: &str| -> Option<std::ffi::OsString> {
            if key == "NO_COLOR" {
                Some(std::ffi::OsStr::from_bytes(b"\xffno-color").to_os_string())
            } else {
                None
            }
        };
        assert_eq!(detect_color_mode_from_env(env), ColorMode::NoColor);
    }

    #[test]
    fn nocolor_resolves_all_roles_to_reset() {
        // Color::Reset restores the terminal default foreground/background; it does
        // not select an explicit colour. Crossterm renders Color::Reset as SGR reset
        // sequences (e.g. \x1b[39m / \x1b[49m), which restore defaults rather than
        // choosing a colour. Ordinary cursor and terminal-control sequences may still
        // be emitted by the backend.
        let resolved = Theme::midnight().resolve(ColorMode::NoColor);
        assert_eq!(resolved.bg, Color::Reset);
        assert_eq!(resolved.fg(Role::TextPrimary).fg, Some(Color::Reset));
        assert_eq!(resolved.bg(Role::Surface).bg, Some(Color::Reset));
        assert_eq!(
            resolved
                .style(Role::Accent, Some(Role::Surface), Modifier::empty())
                .fg,
            Some(Color::Reset)
        );
        assert_eq!(
            resolved
                .style(Role::Accent, Some(Role::Surface), Modifier::empty())
                .bg,
            Some(Color::Reset)
        );
    }

    #[test]
    fn resolved_palette_preserves_truecolor_roles() {
        let resolved = Theme::midnight().resolve(ColorMode::Truecolor);
        assert_eq!(resolved.bg, Color::Rgb(0x0b, 0x0e, 0x13));
        assert_eq!(resolved.surface, Color::Rgb(0x12, 0x18, 0x24));
        assert_eq!(resolved.text_primary, Color::Rgb(0xe8, 0xec, 0xf2));
        assert_eq!(resolved.accent, Color::Rgb(0xf2, 0xb4, 0x5c));
        assert_eq!(resolved.progress_fill, Color::Rgb(0xf2, 0xb4, 0x5c));
    }

    fn is_ansi16(color: Color) -> bool {
        matches!(
            color,
            Color::Black
                | Color::Red
                | Color::Green
                | Color::Yellow
                | Color::Blue
                | Color::Magenta
                | Color::Cyan
                | Color::Gray
                | Color::DarkGray
                | Color::LightRed
                | Color::LightGreen
                | Color::LightYellow
                | Color::LightBlue
                | Color::LightMagenta
                | Color::LightCyan
                | Color::White
        )
    }

    #[test]
    fn resolved_palette_maps_to_ansi_colors() {
        let theme = Theme::midnight();

        let resolved = theme.resolve(ColorMode::Ansi256);
        assert!(matches!(resolved.bg, Color::Indexed(_)));
        assert!(matches!(resolved.accent, Color::Indexed(_)));
        assert!(matches!(resolved.error, Color::Indexed(_)));

        let resolved = theme.resolve(ColorMode::Ansi16);
        assert!(is_ansi16(resolved.bg));
        assert!(is_ansi16(resolved.accent));
        assert!(is_ansi16(resolved.error));
    }

    #[test]
    fn style_helpers_apply_role_colors_and_modifiers() {
        let resolved = Theme::midnight().resolve(ColorMode::Truecolor);
        assert_eq!(
            resolved.fg(Role::TextPrimary).fg,
            Some(Color::Rgb(0xe8, 0xec, 0xf2))
        );
        assert_eq!(
            resolved
                .style(Role::Accent, Some(Role::Surface), Modifier::BOLD)
                .fg,
            Some(Color::Rgb(0xf2, 0xb4, 0x5c))
        );
        assert_eq!(
            resolved
                .style(Role::Accent, Some(Role::Surface), Modifier::BOLD)
                .bg,
            Some(Color::Rgb(0x12, 0x18, 0x24))
        );
        assert_eq!(
            resolved
                .style(Role::Accent, Some(Role::Surface), Modifier::BOLD)
                .add_modifier,
            Modifier::BOLD
        );
    }

    #[test]
    fn ansi256_lookup_handles_cube_and_gray_ramp() {
        assert_eq!(ansi256_rgb(16), Rgb::new(0, 0, 0));
        assert_eq!(ansi256_rgb(21), Rgb::new(0, 0, 255));
        assert_eq!(ansi256_rgb(232), Rgb::new(8, 8, 8));
        assert_eq!(ansi256_rgb(255), Rgb::new(238, 238, 238));
    }
}

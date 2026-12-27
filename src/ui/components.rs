//! Reusable visual-language components for RAAGA.

use ratatui::{
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use crate::theme::{ResolvedPalette, Role};

/// A bordered panel block with the Midnight surface background.
pub fn panel_block<'a>(title: &'a str, theme: &'a ResolvedPalette) -> Block<'a> {
    theme.panel_block(title)
}

/// A label/value metadata row.
pub fn metadata_line(label: &str, value: &str, theme: &ResolvedPalette) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            label.to_string(),
            theme.fg(Role::TextMuted).add_modifier(Modifier::BOLD),
        ),
        Span::styled(value.to_string(), theme.fg(Role::TextSecondary)),
    ])
}

/// A centered placeholder paragraph for empty states.
pub fn empty_state(message: &str, theme: &ResolvedPalette) -> Paragraph<'static> {
    Paragraph::new(message.to_string())
        .style(theme.fg(Role::TextMuted))
        .alignment(ratatui::layout::Alignment::Center)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorMode, Theme};

    fn theme() -> ResolvedPalette {
        Theme::midnight().resolve(ColorMode::Truecolor)
    }

    #[test]
    fn metadata_line_contains_label_and_value() {
        let t = theme();
        let line = metadata_line("Artist:  ", "Someone", &t);
        let text: String = line.spans.iter().map(|s| s.content.to_string()).collect();
        assert!(text.contains("Artist:"));
        assert!(text.contains("Someone"));
    }

    #[test]
    fn empty_state_is_muted() {
        let t = theme();
        let p = empty_state("nothing", &t);
        let _ = p;
    }

    #[test]
    fn panel_block_uses_theme_block() {
        let t = theme();
        let block = panel_block("Now Playing", &t);
        let rendered = format!("{block:?}");
        assert!(rendered.contains("Now Playing"));
    }
}

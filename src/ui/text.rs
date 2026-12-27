//! Text width measurement and truncation for the RAAGA visual language.
//!
//! Widths are measured in terminal cells so multi-width glyphs (e.g. CJK
//! characters, some emoji) are counted correctly rather than by scalar
//! character count.

use ratatui::text::Line;

/// The ellipsis appended when truncating text to fit a cell width.
const ELLIPSIS: &str = "…";

/// Returns the terminal-cell width of a single character.
fn char_width(c: char) -> usize {
    Line::from(c.to_string()).width()
}

/// Returns the total terminal-cell width of `text`.
pub fn display_width(text: &str) -> usize {
    Line::from(text).width()
}

/// Truncates `text` to fit within `width` terminal cells, appending an
/// ellipsis when content is removed.
///
/// When `text` already fits, it is returned unchanged. When the ellipsis
/// itself would not fit, an empty string is returned to avoid overflow.
pub fn truncate(text: &str, width: usize) -> String {
    if width == 0 || text.is_empty() {
        return String::new();
    }
    let full_width = Line::from(text).width();
    if full_width <= width {
        return text.to_string();
    }

    let ellipsis_w = Line::from(ELLIPSIS).width();
    if width < ellipsis_w {
        return String::new();
    }

    let budget = width - ellipsis_w;
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = char_width(c);
        if used + w > budget {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push_str(ELLIPSIS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_width_counts_multibyte_and_wide_glyphs() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("日本語"), 6); // CJK glyphs are width 2
        assert_eq!(display_width("ab12"), 4);
        // Ellipsis is a single cell.
        assert_eq!(display_width("…"), 1);
    }

    #[test]
    fn truncate_returns_original_when_it_fits() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello", 5), "hello");
    }

    #[test]
    fn truncate_empty_or_zero_width_returns_empty() {
        assert_eq!(truncate("", 10), "");
        assert_eq!(truncate("hello", 0), "");
    }

    #[test]
    fn truncate_appends_ellipsis_and_fits_budget() {
        let result = truncate("hello world", 8);
        assert_eq!(result, "hello w…");
        assert!(display_width(&result) <= 8);
        assert!(result.ends_with('…'));
    }

    #[test]
    fn truncate_exact_boundary_does_not_ellipsize() {
        // Exactly width: no truncation.
        assert_eq!(truncate("12345", 5), "12345");
        // One more than width: truncates with ellipsis.
        let result = truncate("123456", 5);
        assert!(result.ends_with('…'));
        assert!(display_width(&result) <= 5);
    }

    #[test]
    fn truncate_respects_wide_glyphs() {
        // Two CJK glyphs are 4 cells; width 2 must truncate with ellipsis.
        let result = truncate("日本", 2);
        assert!(result.ends_with('…'));
        assert!(display_width(&result) <= 2);
    }

    #[test]
    fn truncate_width_too_small_for_ellipsis_returns_empty() {
        // Width 0 handled above; width 1 with a 1-cell ellipsis fits exactly
        // an empty string plus ellipsis.
        let result = truncate("abcdef", 1);
        assert_eq!(result, "…");
        assert!(display_width(&result) <= 1);
    }
}

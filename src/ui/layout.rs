//! Shared spacing, sizing, and layout constants for the RAAGA visual language.
//!
//! Panel heights, compact thresholds, and the now-playing row split live here.
//! Artwork bucket minima live in `crate::artwork` (they are artwork-specific
//! and must not be duplicated here).

use ratatui::layout::{Constraint, Direction, Layout};

/// Height below which the UI collapses to a compact single-line view.
pub const COMPACT_HEIGHT: u16 = 10;

/// Row height constraints for the four main now-playing sections.
pub fn now_playing_constraints() -> [Constraint; 4] {
    [
        Constraint::Min(0), // track information
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ]
}

/// Builds the standard vertical now-playing layout split.
pub fn now_playing_layout(area: ratatui::layout::Rect) -> Vec<ratatui::layout::Rect> {
    Layout::default()
        .direction(Direction::Vertical)
        .constraints(now_playing_constraints())
        .split(area)
        .to_vec()
}

/// Layout that may include a dedicated visualizer region when space permits.
pub fn now_playing_layout_with_visualizer(
    area: ratatui::layout::Rect,
) -> Vec<ratatui::layout::Rect> {
    if area.height >= 25 && area.width >= 20 {
        let constraints = [
            ratatui::layout::Constraint::Min(0),
            ratatui::layout::Constraint::Length(3),
            ratatui::layout::Constraint::Length(3),
            ratatui::layout::Constraint::Length(1),
            ratatui::layout::Constraint::Length(4),
        ];
        ratatui::layout::Layout::default()
            .direction(ratatui::layout::Direction::Vertical)
            .constraints(constraints)
            .split(area)
            .to_vec()
    } else {
        now_playing_layout(area)
    }
}

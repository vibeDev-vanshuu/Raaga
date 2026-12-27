use std::io;
use std::time::Duration;

use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    crossterm::{
        ExecutableCommand,
        event::{self, Event, KeyCode, KeyEventKind},
        terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
    },
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Gauge, Paragraph},
};
use ratatui_image::Image;

use crate::app::{App, AppAction};
use crate::artwork::ArtTarget;
use crate::audio::state::PlaybackState;
use crate::theme::{ResolvedPalette, Role};

use crate::ui::components::{empty_state, metadata_line, panel_block};
use crate::ui::layout::COMPACT_HEIGHT;
use crate::ui::text::{display_width, truncate};

/// Terminal handling: raw mode, alternate screen, rendering, and cleanup.
///
/// The terminal is initialized eagerly in [`Tui::new`]. If raw mode is enabled but
/// entering the alternate screen fails, raw mode is disabled before the error is
/// returned so the caller's terminal is left in a usable state. A successfully built
/// [`Tui`] restores the terminal on drop.
pub struct Tui<B: ratatui::backend::Backend> {
    terminal: Terminal<B>,
    theme: ResolvedPalette,
    raw_mode: bool,
    alternate_screen: bool,
}

impl Tui<CrosstermBackend<io::Stdout>> {
    /// Initializes the terminal with the provided resolved theme.
    pub fn with_theme(theme: ResolvedPalette) -> io::Result<Self> {
        enable_raw_mode()?;

        let mut stdout = io::stdout();
        match stdout.execute(EnterAlternateScreen) {
            Ok(_) => {
                let backend = CrosstermBackend::new(stdout);
                match Terminal::new(backend) {
                    Ok(terminal) => Ok(Self {
                        terminal,
                        theme,
                        raw_mode: true,
                        alternate_screen: true,
                    }),
                    Err(error) => {
                        // Alternate screen was entered but terminal construction
                        // failed. Restore before returning; do not construct Tui.
                        let _ = io::stdout().execute(LeaveAlternateScreen);
                        let _ = disable_raw_mode();
                        Err(error)
                    }
                }
            }
            Err(error) => {
                // Raw mode is active but the alternate screen was not entered.
                // Restore raw mode before surfacing the error; do not construct Tui.
                let _ = disable_raw_mode();
                Err(error)
            }
        }
    }
}

impl<B: ratatui::backend::Backend> Tui<B> {
    /// Updates the active resolved theme at runtime.
    ///
    /// The next [`Tui::draw`] frame uses the new palette. This is the simplest
    /// runtime palette swap: no theme manager, registry, or configuration
    /// framework. Theme changes are not persisted across process restarts.
    #[allow(dead_code)] // Intended for runtime palette swaps; wired by callers later.
    pub fn set_theme(&mut self, theme: ResolvedPalette) {
        self.theme = theme;
    }

    /// Renders one frame of the application.
    pub fn draw(&mut self, app: &App) -> io::Result<()> {
        self.terminal
            .draw(|frame| render(frame, app, &self.theme))
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(())
    }

    /// Returns the current terminal size.
    pub fn size(&self) -> ratatui::layout::Rect {
        self.terminal
            .backend()
            .size()
            .map(|size| ratatui::layout::Rect::new(0, 0, size.width, size.height))
            .unwrap_or_default()
    }

    /// Reads keyboard and audio events and updates application state.
    ///
    /// Uses a bounded poll so the loop remains responsive to audio events even
    /// when no keys are pressed. Only `KeyEventKind::Press` events are acted upon.
    pub fn handle_events(&mut self, app: &mut App) -> io::Result<AppAction> {
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => {
                    if app.current_screen() == crate::app::Screen::Library
                        && app.library_browser_has_context()
                    {
                        app.library_back();
                        return Ok(AppAction::None);
                    }
                    return Ok(AppAction::Quit);
                }
                KeyCode::Char(' ') => app.audio_toggle_play_pause(),
                KeyCode::Char('s') => app.audio_stop(),
                KeyCode::Char('n') => app.audio_skip(),
                KeyCode::Char('p') => app.audio_previous(),
                KeyCode::Char('+') | KeyCode::Char('=') => app.audio_volume_up(),
                KeyCode::Char('-') => app.audio_volume_down(),
                KeyCode::Char('l') => app.start_scan(),
                KeyCode::Char('c') => app.cancel_scan(),
                KeyCode::Right => {
                    if app.current_screen() == crate::app::Screen::Library {
                        // no-op horizontally
                    } else {
                        app.audio_seek_forward();
                    }
                }
                KeyCode::Left => {
                    if app.current_screen() != crate::app::Screen::Library {
                        app.audio_seek_backward();
                    }
                }
                KeyCode::Up => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_browser_select_previous();
                    } else {
                        // no-op
                    }
                }
                KeyCode::Down => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_browser_select_next();
                    }
                }
                KeyCode::Tab => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_next_section();
                    }
                }
                KeyCode::BackTab => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_prev_section();
                    }
                }
                KeyCode::Enter => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_enter_selected();
                    }
                }
                KeyCode::Backspace => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_back();
                    }
                }
                KeyCode::Char('/') => {
                    if app.current_screen() == crate::app::Screen::Library {
                        app.library_toggle_filter();
                    }
                }
                KeyCode::Char('o') if app.current_screen() == crate::app::Screen::Library => {
                    app.library_cycle_sort();
                }
                KeyCode::Char('v') => {
                    if app.current_screen() == crate::app::Screen::Queue {
                        app.navigate(crate::app::Screen::NowPlaying);
                    } else {
                        app.navigate(crate::app::Screen::Queue);
                    }
                }
                KeyCode::Char('f') => {
                    if app.current_screen() == crate::app::Screen::Visualizer {
                        app.navigate(crate::app::Screen::NowPlaying);
                    } else {
                        app.navigate(crate::app::Screen::Visualizer);
                    }
                }
                KeyCode::Char('[') => app.visualizer_prev(),
                KeyCode::Char(']') => app.visualizer_next(),
                KeyCode::Char('m') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.default_mode =
                        match app.visualizer_settings.default_mode {
                            crate::ui::visualizer::VisualizerMode::Spectrum => {
                                crate::ui::visualizer::VisualizerMode::Waveform
                            }
                            crate::ui::visualizer::VisualizerMode::Waveform => {
                                crate::ui::visualizer::VisualizerMode::Orbit
                            }
                            crate::ui::visualizer::VisualizerMode::Orbit => {
                                crate::ui::visualizer::VisualizerMode::Particles
                            }
                            crate::ui::visualizer::VisualizerMode::Particles => {
                                crate::ui::visualizer::VisualizerMode::Dual
                            }
                            crate::ui::visualizer::VisualizerMode::Dual => {
                                crate::ui::visualizer::VisualizerMode::Spectrum
                            }
                        };
                    app.visualizer_mode = app.visualizer_settings.default_mode;
                    app.save_config();
                }
                KeyCode::Char('i') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.speed =
                        (app.visualizer_settings.speed + 0.1).clamp(0.1, 5.0);
                    app.visualizer_settings = app.visualizer_settings.validated();
                    app.save_config();
                }
                KeyCode::Char('d') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.speed =
                        (app.visualizer_settings.speed - 0.1).clamp(0.1, 5.0);
                    app.visualizer_settings = app.visualizer_settings.validated();
                    app.save_config();
                }
                KeyCode::Char('I') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.intensity =
                        (app.visualizer_settings.intensity + 0.1).clamp(0.1, 5.0);
                    app.visualizer_settings = app.visualizer_settings.validated();
                    app.save_config();
                }
                KeyCode::Char('D') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.intensity =
                        (app.visualizer_settings.intensity - 0.1).clamp(0.1, 5.0);
                    app.visualizer_settings = app.visualizer_settings.validated();
                    app.save_config();
                }
                KeyCode::Char('b') if app.current_screen() == crate::app::Screen::Settings => {
                    app.visualizer_settings.beat_reactive = !app.visualizer_settings.beat_reactive;
                    app.save_config();
                }
                _ => {}
            }
        }
        Ok(AppAction::None)
    }
}

impl<B: ratatui::backend::Backend> Drop for Tui<B> {
    fn drop(&mut self) {
        // Restore in the reverse order of initialization.
        if self.alternate_screen {
            let _ = io::stdout().execute(LeaveAlternateScreen);
        }
        if self.raw_mode {
            let _ = disable_raw_mode();
        }
    }
}

/// Renders the RAAGA now-playing interface into the given frame.
///
/// The layout is split into four horizontal areas: track information, playback
/// progress, playback controls, and a status line. Terminals shorter than
/// [`COMPACT_HEIGHT`] rows fall back to a compact single-line view.
fn render(frame: &mut Frame, app: &App, theme: &ResolvedPalette) {
    let area = frame.area();
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.color(Role::Background)));

    if area.height < COMPACT_HEIGHT {
        render_compact(frame, app, area, theme);
        return;
    }

    if app.current_screen() == crate::app::Screen::Library {
        render_library(frame, app, area, theme);
        return;
    }
    if app.current_screen() == crate::app::Screen::Queue {
        render_queue(frame, app, area, theme);
        return;
    }
    if app.current_screen() == crate::app::Screen::Visualizer {
        let frame_data = app.latest_visualizer_frame();
        crate::ui::visualizer::render_visualizer(
            frame,
            area,
            app.visualizer_mode,
            frame_data.as_ref(),
        );
        return;
    }

    let chunks = crate::ui::layout::now_playing_layout_with_visualizer(area);

    render_track_info(frame, app, chunks[0], theme);
    render_progress(frame, app, chunks[1], theme);
    render_controls(frame, app, chunks[2], theme);
    let frame_data = app.latest_visualizer_frame();
    crate::ui::visualizer::render_visualizer(
        frame,
        chunks[3],
        app.visualizer_mode,
        frame_data.as_ref(),
    );
    render_status(frame, app, chunks[3], theme);
}

/// Renders the queue screen with the current and upcoming entries.
fn render_queue(frame: &mut Frame, app: &App, area: Rect, theme: &ResolvedPalette) {
    use ratatui::widgets::{List, ListItem};

    let block = panel_block("Queue", theme);
    let entries = app.queue_entries();
    let current = app.queue_current_index();
    let items: Vec<ListItem> = entries
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let title = entry
                .info
                .title
                .clone()
                .or_else(|| {
                    entry
                        .info
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| "No Title".to_string());
            let marker = if Some(i) == current { "▶ " } else { "  " };
            let text = format!("{}{}", marker, title);
            let style = if Some(i) == current {
                theme.fg(Role::TextPrimary).add_modifier(Modifier::BOLD)
            } else {
                theme.fg(Role::TextSecondary)
            };
            ListItem::new(Line::from(Span::styled(text, style)))
        })
        .collect();
    if items.is_empty() {
        let paragraph = empty_state("Queue is empty", theme).block(block);
        frame.render_widget(paragraph, area);
        return;
    }
    let list = List::new(items).block(block);
    frame.render_widget(list, area);
}

/// Renders the RAAGA library screen: counts and scan status.
fn render_library(frame: &mut Frame, app: &App, area: Rect, theme: &ResolvedPalette) {
    use ratatui::widgets::{List, ListItem};

    let sort_label = match app.library_browser_view() {
        crate::library::browse::LibrarySection::AllTracks => match app.library_browser_sort() {
            crate::library::browse::SortBy::Title => "title",
            crate::library::browse::SortBy::Artist => "artist",
            crate::library::browse::SortBy::Album => "album",
            crate::library::browse::SortBy::Duration => "duration",
            crate::library::browse::SortBy::DateAdded => "date added",
            crate::library::browse::SortBy::Path => "path",
            crate::library::browse::SortBy::Name => "name",
        },
        _ => "name",
    };
    let title = format!(
        "Library  [{:?}]  sort: {}  filter: {}",
        app.library_browser_view(),
        sort_label,
        if app.library_browser_filter().is_empty() {
            "-"
        } else {
            app.library_browser_filter()
        }
    );
    let block = panel_block(&title, theme);
    let items = app.library_browser_items();
    let selected = app.library_browser_selection_effective();
    let list_items: Vec<ListItem> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let text = app.library_item_text(item);
            let style = if i == selected {
                theme.fg(Role::TextPrimary).add_modifier(Modifier::BOLD)
            } else {
                theme.fg(Role::TextSecondary)
            };
            ListItem::new(Line::from(Span::styled(text, style)))
        })
        .collect();
    if items.is_empty() {
        let message = if app.library_browser_filter().is_empty() {
            "No items in this section."
        } else {
            "No matches for the current filter."
        };
        let paragraph = empty_state(message, theme).block(block);
        frame.render_widget(paragraph, area);
        return;
    }
    let list = List::new(list_items).block(block);
    frame.render_widget(list, area);
}
///
/// Both the encoded protocol and the placeholder use this rectangle so their
/// positions do not change when artwork finishes loading. If the column is
/// smaller than the target, the result is clamped to the column.
fn art_area(column: Rect, target: ArtTarget) -> Rect {
    let width = column.width.min(target.width);
    let height = column.height.min(target.height);
    if width == 0 || height == 0 {
        return Rect::new(column.x, column.y, 0, 0);
    }
    Rect::new(
        column.x,
        column.y + (column.height - height) / 2,
        width,
        height,
    )
}

/// Renders the track information panel: title, artist, album with fallbacks.
///
/// When the terminal is large enough, the panel reserves a fixed artwork column
/// and shows the encoded artwork (or a deterministic placeholder while it loads)
/// beside the metadata. The artwork column is reserved before encoding finishes,
/// so the text layout does not shift when the image arrives.
fn render_track_info(frame: &mut Frame, app: &App, area: Rect, theme: &ResolvedPalette) {
    let block = panel_block("Now Playing", theme);

    let Some(target) = app.artwork_target() else {
        let paragraph = Paragraph::new(track_lines(
            app,
            theme,
            area.width.saturating_sub(2) as usize,
        ))
        .block(block);
        frame.render_widget(paragraph, area);
        return;
    };

    let inner = block.inner(area);
    frame.render_widget(block, area);
    let columns =
        Layout::horizontal([Constraint::Length(target.width), Constraint::Min(0)]).split(inner);
    render_art(frame, app, art_area(columns[0], target), theme);
    frame.render_widget(
        Paragraph::new(track_lines(app, theme, columns[1].width as usize)),
        columns[1],
    );
}

/// Collects the metadata lines for the current track.
fn track_lines(app: &App, theme: &ResolvedPalette, max_width: usize) -> Vec<Line<'static>> {
    let track = app.current_track();
    let title = truncate(
        track
            .and_then(|t| t.title.as_deref())
            .or_else(|| track.and_then(|t| t.path.file_name().and_then(|s| s.to_str())))
            .unwrap_or("No Track"),
        max_width.saturating_sub(8).max(1),
    );
    let artist = truncate(
        track
            .and_then(|t| t.artist.as_deref())
            .unwrap_or("Unknown Artist"),
        max_width.saturating_sub(8).max(1),
    );
    let album = truncate(
        track
            .and_then(|t| t.album.as_deref())
            .unwrap_or("Unknown Album"),
        max_width.saturating_sub(8).max(1),
    );

    vec![
        Line::from(vec![
            Span::styled(
                "Title:  ",
                theme.fg(Role::TextMuted).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                title,
                theme.fg(Role::TextPrimary).add_modifier(Modifier::BOLD),
            ),
        ]),
        metadata_line("Artist: ", &artist, theme),
        metadata_line("Album:  ", &album, theme),
    ]
}

/// Renders the artwork column, falling back to a centered placeholder.
fn render_art(frame: &mut Frame, app: &App, area: Rect, theme: &ResolvedPalette) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    if let Some(protocol) = app.current_artwork() {
        frame.render_widget(Image::new(protocol), area);
        return;
    }

    let rows = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(2),
        Constraint::Min(0),
    ])
    .split(area);
    let placeholder = empty_state("♪\nNo artwork", theme);
    frame.render_widget(placeholder, rows[1]);
}

/// Renders the playback progress gauge with current / total time labels.
///
/// When the track duration is unknown, an elapsed-time paragraph is shown
/// instead of a gauge: a zero-ratio gauge would misleadingly imply the track
/// is finished, and no total duration is estimated.
fn render_progress(
    frame: &mut Frame,
    app: &App,
    area: ratatui::layout::Rect,
    theme: &ResolvedPalette,
) {
    let track = app.current_track();
    let position = app.position();
    let duration = track.and_then(|t| t.duration).filter(|d| !d.is_zero());
    let block = panel_block("Progress", theme);
    let track_style = theme.bg(Role::ProgressTrack);
    let fill_style = theme.style(
        Role::ProgressFill,
        Some(Role::ProgressTrack),
        Modifier::empty(),
    );
    let label_style = theme.style(
        Role::TextPrimary,
        Some(Role::ProgressTrack),
        Modifier::empty(),
    );

    match (position, duration) {
        (Some(pos), Some(dur)) => {
            let ratio = (pos.as_secs_f64() / dur.as_secs_f64()).clamp(0.0, 1.0);
            let label = format!("{} / {}", format_duration(pos), format_duration(dur));
            let gauge = Gauge::default()
                .block(block)
                .style(track_style)
                .gauge_style(fill_style)
                .ratio(ratio)
                .label(Span::styled(label, label_style));
            frame.render_widget(gauge, area);
        }
        (Some(pos), None) => {
            let text = format!(
                "{} / unknown (total duration unavailable)",
                format_duration(pos)
            );
            let paragraph = Paragraph::new(text)
                .block(block)
                .style(theme.fg(Role::TextPrimary));
            frame.render_widget(paragraph, area);
        }
        _ => {
            let gauge = Gauge::default()
                .block(block)
                .style(track_style)
                .gauge_style(fill_style)
                .ratio(0.0)
                .label(Span::styled("--:-- / --:--", label_style));
            frame.render_widget(gauge, area);
        }
    }
}

/// Renders the playback controls panel with a state-aware play/pause label.
fn render_controls(
    frame: &mut Frame,
    app: &App,
    area: ratatui::layout::Rect,
    theme: &ResolvedPalette,
) {
    let play_label = match app.playback_state() {
        PlaybackState::Playing => "Pause (space)",
        PlaybackState::Paused | PlaybackState::Stopped => "Play (space)",
    };

    let inner_width = area.width.saturating_sub(2);
    let shortcuts = controls_hint(play_label, inner_width);

    let paragraph = Paragraph::new(shortcuts)
        .block(panel_block("Controls", theme))
        .style(theme.fg(Role::TextSecondary));
    frame.render_widget(paragraph, area);
}

/// Builds a controls hint that fits the available content width.
///
/// Uses progressively shorter presets so the hint stays readable on narrow
/// terminals instead of being clipped by the panel border. The extra two
/// columns reserve room for ambiguous-width arrow glyphs.
fn controls_hint(play_label: &str, width: u16) -> String {
    let full = format!("{play_label}  s: stop  n: next  p: prev  ←/→: seek  +/-: volume  q: quit");
    if display_width(&full) <= width as usize {
        return full;
    }

    let medium = format!("{play_label}  n/p: next/prev  ←/→: seek  q: quit");
    if display_width(&medium) <= width as usize {
        return medium;
    }

    let small = format!("{play_label}  n/p: next/prev  q: quit");
    if display_width(&small) <= width as usize {
        return small;
    }

    let minimal = format!("{play_label}  q: quit");
    if display_width(&minimal) <= width as usize {
        return minimal;
    }

    "q: quit".to_string()
}

/// Renders the status line: state, volume, and any errors.
fn render_status(
    frame: &mut Frame,
    app: &App,
    area: ratatui::layout::Rect,
    theme: &ResolvedPalette,
) {
    let state_label = match app.playback_state() {
        PlaybackState::Playing => "playing",
        PlaybackState::Paused => "paused",
        PlaybackState::Stopped => "stopped",
    };

    let label_style = theme.fg(Role::TextMuted);
    let value_style = theme.fg(Role::TextPrimary);
    let mut spans = vec![
        Span::styled("State: ", label_style),
        Span::styled(state_label, value_style),
        Span::styled("   Vol: ", label_style),
        Span::styled(format!("{:.0}%", app.volume() * 100.0), value_style),
    ];

    let prefix_text = format!("State: {}   Vol: {:.0}%", state_label, app.volume() * 100.0);
    let prefix_width = display_width(&prefix_text);

    let has_last = app.last_error().is_some();
    let has_audio = app.audio_init_error().is_some();
    let error_count = has_last as usize + has_audio as usize;
    let remaining = (area.width as usize).saturating_sub(prefix_width);
    let per_error = if error_count > 1 {
        remaining.saturating_sub(3 * error_count) / error_count
    } else {
        remaining
    };

    if let Some(error) = app.last_error() {
        let msg = truncate(&format!("Last error: {}", error), per_error.max(1));
        spans.push(Span::styled(format!("   {}", msg), theme.fg(Role::Error)));
    }
    if let Some(error) = app.audio_init_error() {
        let msg = truncate(&format!("Audio error: {}", error), per_error.max(1));
        spans.push(Span::styled(format!("   {}", msg), theme.fg(Role::Error)));
    }

    let paragraph = Paragraph::new(Line::from(spans));
    frame.render_widget(paragraph, area);
}

/// Renders a compact single-line view for small terminals.
fn render_compact(
    frame: &mut Frame,
    app: &App,
    area: ratatui::layout::Rect,
    theme: &ResolvedPalette,
) {
    let track = app.current_track();
    let title = track
        .and_then(|t| t.title.as_deref())
        .or_else(|| track.and_then(|t| t.path.file_name().and_then(|s| s.to_str())))
        .unwrap_or("No Track");
    let icon = match app.playback_state() {
        PlaybackState::Playing => "▶",
        PlaybackState::Paused => "‖",
        PlaybackState::Stopped => "■",
    };

    let line = format!(
        "{} {}   Vol: {:.0}%   q: quit   space: play/pause   n/p: next/prev   ←/→: seek",
        icon,
        title,
        app.volume() * 100.0
    );

    let paragraph = Paragraph::new(line)
        .block(panel_block("RAAGA", theme))
        .style(theme.fg(Role::TextPrimary));
    frame.render_widget(paragraph, area);
}

/// Formats a duration as `m:ss`, or `h:mm:ss` once it reaches an hour.
fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::{LARGE_TARGET, SMALL_TARGET};
    use crate::audio::state::{CoverArt, TrackInfo, Volume};
    use crate::theme::{ColorMode, Theme};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::CellWidth;
    use ratatui_image::picker::Picker;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn app_with_track(title: &str, artist: &str, album: &str) -> App {
        let mut app = App::new();
        app.apply_audio_event(crate::audio::events::AudioEvent::TrackStarted {
            track: TrackInfo {
                path: PathBuf::from("/music/track.mp3"),
                title: Some(title.to_string()),
                artist: Some(artist.to_string()),
                album: Some(album.to_string()),
                duration: Some(Duration::from_secs(245)),
                artwork: None,
            },
        });
        app.apply_audio_event(crate::audio::events::AudioEvent::StateChanged {
            state: PlaybackState::Playing,
        });
        app.apply_audio_event(crate::audio::events::AudioEvent::PositionChanged {
            position: Duration::from_secs(30),
        });
        app
    }

    fn render_buffer(app: &App, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let theme = Theme::midnight().resolve(ColorMode::Truecolor);
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| render(frame, app, &theme)).unwrap();
        terminal.backend().buffer().clone()
    }

    /// Joins the visible cell symbols of a buffer into a single string, one line
    /// per row, skipping cells hidden behind multi-width symbols.
    fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
        let mut out = String::new();
        let width = buffer.area().width;
        let height = buffer.area().height;
        let mut y = 0;
        while y < height {
            let mut x = 0;
            while x < width {
                if let Some(cell) = buffer.cell((x, y)) {
                    let width_ = cell.cell_width().max(1);
                    out.push_str(cell.symbol());
                    x += width_;
                } else {
                    x += 1;
                }
            }
            out.push('\n');
            y += 1;
        }
        out
    }

    fn track_info(track: TrackInfo) -> App {
        let mut app = App::new();
        app.apply_audio_event(crate::audio::events::AudioEvent::TrackStarted { track });
        app
    }

    #[test]
    fn render_does_not_panic_at_various_sizes() {
        let app = app_with_track("Title", "Artist", "Album");
        for (w, h) in [(80, 24), (40, 10), (20, 5), (120, 40)] {
            let _ = render_buffer(&app, w, h);
        }
    }

    #[test]
    fn compact_mode_renders_for_small_terminals() {
        let app = app_with_track("Compact Song", "Compact Artist", "Compact Album");
        let buffer = render_buffer(&app, 40, 5);
        let text = buffer_text(&buffer);
        assert!(text.contains("Compact Song"));
        assert!(text.contains("▶"));
    }

    #[test]
    fn track_info_shows_title_artist_album() {
        let app = app_with_track("My Title", "My Artist", "My Album");
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("My Title"));
        assert!(text.contains("My Artist"));
        assert!(text.contains("My Album"));
    }

    #[test]
    fn track_info_uses_fallbacks_when_metadata_missing() {
        let app = track_info(TrackInfo {
            path: PathBuf::from("/music/song.mp3"),
            title: None,
            artist: None,
            album: None,
            duration: None,
            artwork: None,
        });
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        // Falls back to the file name for the title.
        assert!(text.contains("song.mp3"));
        assert!(text.contains("Unknown Artist"));
        assert!(text.contains("Unknown Album"));
    }

    #[test]
    fn progress_bar_shows_current_and_total() {
        let app = app_with_track("T", "A", "Al");
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("0:30 / 4:05"));
    }

    #[test]
    fn progress_bar_handles_unknown_duration() {
        let mut app = track_info(TrackInfo {
            path: PathBuf::from("/music/track.mp3"),
            title: Some("T".to_string()),
            artist: None,
            album: None,
            duration: None,
            artwork: None,
        });
        app.apply_audio_event(crate::audio::events::AudioEvent::PositionChanged {
            position: Duration::from_secs(10),
        });
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("0:10 / unknown"));
        assert!(text.contains("total duration unavailable"));
        assert!(!text.contains("--:--"));
    }

    #[test]
    fn progress_shows_hours_in_current_and_total() {
        let mut app = track_info(TrackInfo {
            path: PathBuf::from("/music/long.mp3"),
            title: Some("Long".to_string()),
            artist: None,
            album: None,
            duration: Some(Duration::from_secs(4500)),
            artwork: None,
        });
        app.apply_audio_event(crate::audio::events::AudioEvent::PositionChanged {
            position: Duration::from_secs(30),
        });
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("0:30 / 1:15:00"));
        assert!(!text.contains("75:00"));
    }

    #[test]
    fn format_duration_uses_hours_only_for_long_tracks() {
        assert_eq!(format_duration(Duration::from_secs(225)), "3:45");
        assert_eq!(format_duration(Duration::from_secs(59 * 60 + 59)), "59:59");
        assert_eq!(format_duration(Duration::from_secs(3600)), "1:00:00");
        assert_eq!(format_duration(Duration::from_secs(4500)), "1:15:00");
        assert_eq!(format_duration(Duration::from_secs(3661)), "1:01:01");
    }

    #[test]
    fn controls_fit_at_80_columns() {
        let app = app_with_track("T", "A", "Al");
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("Pause (space)"));
        assert!(text.contains("s: stop"));
        assert!(text.contains("n: next"));
        assert!(text.contains("p: prev"));
        assert!(text.contains("seek"));
        assert!(text.contains("volume"));
        assert!(text.contains("q: quit"));
    }

    #[test]
    fn controls_compact_at_medium_width() {
        let app = app_with_track("T", "A", "Al");
        let buffer = render_buffer(&app, 60, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("next/prev"));
        assert!(text.contains("seek"));
        assert!(text.contains("q: quit"));
        assert!(!text.contains("s: stop"));
    }

    #[test]
    fn controls_hint_respects_cell_width_and_border_columns() {
        let play_label = "Pause (space)";
        for width in [20u16, 30, 40, 60, 80] {
            let hint = controls_hint(play_label, width);
            let hint_width = display_width(&hint);
            assert!(
                hint_width <= width as usize,
                "hint {hint:?} (width {hint_width}) exceeds inner width {width}"
            );
        }
    }

    #[test]
    fn controls_hint_exact_boundary() {
        let label = "Pause (space)";
        // The full hint contains the ←/→ arrow glyphs; display_width measures them
        // in cell columns, not scalar characters.
        let full = format!("{label}  s: stop  n: next  p: prev  ←/→: seek  +/-: volume  q: quit");
        let full_w = display_width(&full) as u16;
        // The full hint fits exactly at its own cell width.
        assert_eq!(controls_hint(label, full_w), full);
        // One cell narrower must fall back to a shorter preset.
        assert_ne!(controls_hint(label, full_w.saturating_sub(1)), full);
    }

    #[test]
    fn long_title_artist_album_do_not_panic_or_cross_border() {
        let long = "A".repeat(80);
        let app = app_with_track(&long, &long, &long);
        for (w, h) in [(80, 24), (40, 24), (20, 24), (120, 40)] {
            let buffer = render_buffer(&app, w, h);
            let text = buffer_text(&buffer);
            // No panic; text is clipped at the panel boundary by ratatui.
            assert!(text.contains("Title:"));
        }
    }

    #[test]
    fn status_line_with_long_error_stays_in_bounds() {
        let mut app = app_with_track("T", "A", "Al");
        app.audio_load_paths(vec![PathBuf::from(
            "/a/very/long/path/that/exceeds/typical/terminal/width/track.mp3",
        )]);
        assert!(app.last_error().is_some());
        // A very long error message must not panic or cross the 1-row status area.
        let _ = render_buffer(&app, 40, 24);
        let _ = render_buffer(&app, 20, 24);
    }

    #[test]
    fn progress_bar_shows_dashes_when_no_track() {
        let app = App::new();
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("--:-- / --:--"));
    }

    #[test]
    fn controls_show_state_aware_play_pause_label() {
        let playing = app_with_track("T", "A", "Al");
        let buffer = render_buffer(&playing, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("Pause (space)"));

        let mut paused = app_with_track("T", "A", "Al");
        paused.apply_audio_event(crate::audio::events::AudioEvent::StateChanged {
            state: PlaybackState::Paused,
        });
        let buffer = render_buffer(&paused, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("Play (space)"));
    }

    #[test]
    fn long_title_is_truncated_with_ellipsis() {
        let long = "A".repeat(200);
        let app = app_with_track(&long, "Artist", "Album");
        let buffer = render_buffer(&app, 40, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("…"));
    }

    #[test]
    fn long_artist_album_stay_in_bounds() {
        let long = "B".repeat(200);
        let app = app_with_track("T", &long, &long);
        let _ = render_buffer(&app, 40, 24);
    }

    #[test]
    fn status_message_stays_within_width() {
        let mut app = app_with_track("T", "A", "Al");
        app.audio_load_paths(vec![PathBuf::from(
            "/very/long/path/that/exceeds/width/track.mp3",
        )]);
        let buffer = render_buffer(&app, 40, 24);
        for y in 0..buffer.area().height {
            let mut x = 0;
            let mut width = 0usize;
            while x < buffer.area().width {
                if let Some(cell) = buffer.cell((x, y)) {
                    width += cell.cell_width().max(1) as usize;
                    x += cell.cell_width().max(1);
                } else {
                    x += 1;
                }
            }
            assert!(width <= buffer.area().width as usize);
        }
    }

    #[test]
    fn multiple_errors_do_not_overflow() {
        let mut app = app_with_track("T", "A", "Al");
        app.audio_load_paths(vec![PathBuf::from("/long/path/track.mp3")]);
        // trigger second error by loading again with bad path already set; reuse same
        let _ = render_buffer(&app, 40, 24);
    }

    #[test]
    fn narrow_terminals_do_not_panic() {
        let app = app_with_track("Title", "Artist", "Album");
        for (w, h) in [(30, 6), (40, 12), (70, 24)] {
            let _ = render_buffer(&app, w, h);
        }
    }

    #[test]
    fn volume_is_shown_as_percentage() {
        let mut app = app_with_track("T", "A", "Al");
        app.audio_set_volume(Volume::MAX);
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("200%"));
    }

    #[test]
    fn artwork_is_shared_via_arc() {
        let art = CoverArt {
            data: Arc::from([1u8, 2, 3].as_slice()),
            mime_type: Some("image/png".to_string()),
        };
        let app = track_info(TrackInfo {
            path: PathBuf::from("/music/track.mp3"),
            title: Some("T".to_string()),
            artist: None,
            album: None,
            duration: None,
            artwork: Some(art.clone()),
        });

        let cloned_track = app.current_track().cloned().expect("track");
        let cloned_artwork = cloned_track.artwork.expect("artwork");

        // Cloning TrackInfo must share the artwork allocation, not copy it.
        assert_eq!(Arc::as_ptr(&art.data), Arc::as_ptr(&cloned_artwork.data));
        assert_eq!(Arc::strong_count(&art.data), 3);
        assert_eq!(cloned_artwork.data.as_ref(), &[1, 2, 3]);
    }

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let buffer = image::ImageBuffer::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let image = image::DynamicImage::ImageRgb8(buffer);
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }

    fn start_track(app: &mut App, title: &str, artwork: Option<Vec<u8>>) {
        let cover = artwork.map(|data| CoverArt {
            data: Arc::from(data.as_slice()),
            mime_type: Some("image/png".to_string()),
        });
        app.apply_audio_event(crate::audio::events::AudioEvent::TrackStarted {
            track: TrackInfo {
                path: PathBuf::from("/music/track.mp3"),
                title: Some(title.to_string()),
                artist: Some("My Artist".to_string()),
                album: Some("My Album".to_string()),
                duration: Some(Duration::from_secs(245)),
                artwork: cover,
            },
        });
    }

    fn wait_for_artwork(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.current_artwork().is_none() && Instant::now() < deadline {
            app.poll_artwork();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.current_artwork().is_some(), "artwork was not encoded");
    }

    fn app_with_artwork(title: &str, artwork: Option<Vec<u8>>) -> App {
        let mut app = App::new().with_artwork(Picker::halfblocks());
        app.ensure_artwork(80, 24);
        start_track(&mut app, title, artwork);
        wait_for_artwork(&mut app);
        app
    }

    fn app_with_pending_artwork(title: &str, artwork: Option<Vec<u8>>) -> App {
        let mut app = App::new().with_artwork(Picker::halfblocks());
        app.ensure_artwork(80, 24);
        start_track(&mut app, title, artwork);
        app
    }

    fn has_halfblock_art(buffer: &ratatui::buffer::Buffer, area: Rect) -> bool {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buffer.cell((x, y))
                    && matches!(cell.symbol(), "▀" | "▄" | "█")
                {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn artwork_renders_in_reserved_column_with_text_intact() {
        let app = app_with_artwork("My Title", Some(png_bytes(64, 64)));
        assert!(app.current_artwork().is_some());
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("My Title"));
        assert!(text.contains("My Artist"));
        assert!(text.contains("My Album"));
        assert!(!text.contains("No artwork"));
        assert!(has_halfblock_art(
            &buffer,
            Rect::new(1, 1, LARGE_TARGET.width, LARGE_TARGET.height)
        ));
    }

    #[test]
    fn artwork_column_is_adjacent_to_text() {
        let app = app_with_artwork("Adjacent", Some(png_bytes(32, 32)));
        let buffer = render_buffer(&app, 80, 24);
        // Block inner starts at x=1, art occupies 28 columns, text starts at x=29.
        assert_eq!(buffer.cell((29, 1)).map(|cell| cell.symbol()), Some("T"));
        assert!(has_halfblock_art(
            &buffer,
            Rect::new(1, 1, LARGE_TARGET.width, LARGE_TARGET.height)
        ));
    }

    #[test]
    fn invalid_artwork_shows_placeholder() {
        let mut app = app_with_pending_artwork("Broken", Some(b"not an image".to_vec()));
        for _ in 0..20 {
            app.poll_artwork();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.current_artwork().is_none());
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("Broken"));
        assert!(text.contains("No artwork"));
    }

    #[test]
    fn no_artwork_column_when_no_track() {
        let mut app = App::new().with_artwork(Picker::halfblocks());
        app.ensure_artwork(80, 24);
        assert_eq!(app.artwork_target(), None);
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("No Track"));
        assert!(!text.contains("No artwork"));
        assert_eq!(buffer.cell((1, 1)).map(|cell| cell.symbol()), Some("T"));
        assert!(!has_halfblock_art(
            &buffer,
            Rect::new(1, 1, LARGE_TARGET.width, LARGE_TARGET.height)
        ));
    }

    #[test]
    fn track_switch_without_artwork_clears_previous() {
        let mut app = app_with_artwork("First", Some(png_bytes(32, 32)));
        assert!(app.current_artwork().is_some());
        start_track(&mut app, "Second", None);
        assert!(app.current_artwork().is_none());
        assert_eq!(app.artwork_target(), None);
        let buffer = render_buffer(&app, 80, 24);
        let text = buffer_text(&buffer);
        assert!(text.contains("Second"));
        assert!(!text.contains("First"));
        assert!(!text.contains("No artwork"));
    }

    #[test]
    fn artwork_hidden_on_small_terminals() {
        let mut app = app_with_artwork("Tiny", Some(png_bytes(32, 32)));
        app.ensure_artwork(40, 12);
        assert_eq!(app.artwork_target(), None);
        let buffer = render_buffer(&app, 40, 12);
        let text = buffer_text(&buffer);
        assert!(text.contains("Tiny"));
        assert!(!has_halfblock_art(&buffer, Rect::new(0, 0, 40, 12)));
    }

    #[test]
    fn small_terminal_uses_small_art_bucket() {
        let mut app = app_with_artwork("Small", Some(png_bytes(40, 40)));
        app.ensure_artwork(60, 20);
        wait_for_artwork(&mut app);
        assert_eq!(app.artwork_target(), Some(SMALL_TARGET));
        let buffer = render_buffer(&app, 60, 20);
        let text = buffer_text(&buffer);
        assert!(text.contains("Small"));
        assert!(text.contains("Artist"));
        assert!(text.contains("Album"));
        assert!(has_halfblock_art(&buffer, Rect::new(1, 1, 20, 10)));
    }

    #[test]
    fn art_area_is_target_size_centered_in_column() {
        assert_eq!(
            art_area(Rect::new(0, 0, 28, 31), LARGE_TARGET),
            Rect::new(0, 8, 28, 14)
        );
        assert_eq!(
            art_area(Rect::new(0, 0, 20, 10), SMALL_TARGET),
            Rect::new(0, 0, 20, 10)
        );
        assert_eq!(
            art_area(Rect::new(5, 7, 28, 31), LARGE_TARGET),
            Rect::new(5, 15, 28, 14)
        );
        // A column smaller than the target is clamped, never extended.
        assert_eq!(
            art_area(Rect::new(0, 0, 20, 8), LARGE_TARGET),
            Rect::new(0, 0, 20, 8)
        );
    }

    #[test]
    fn set_theme_changes_rendered_output() {
        let app = app_with_track("T", "A", "Al");
        let theme_a = Theme::midnight().resolve(ColorMode::Truecolor);
        let theme_b = Theme::midnight().resolve(ColorMode::Ansi16);

        let backend = TestBackend::new(80, 24);
        let terminal = Terminal::new(backend).unwrap();
        let mut tui = Tui {
            terminal,
            theme: theme_a,
            raw_mode: false,
            alternate_screen: false,
        };

        tui.draw(&app).unwrap();
        let before = tui
            .terminal
            .backend()
            .buffer()
            .cell((1, 1))
            .map(|cell| cell.bg)
            .expect("cell");

        tui.set_theme(theme_b);
        tui.draw(&app).unwrap();
        let after = tui
            .terminal
            .backend()
            .buffer()
            .cell((1, 1))
            .map(|cell| cell.bg)
            .expect("cell");

        assert_ne!(before, after);
    }
}

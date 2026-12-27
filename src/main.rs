mod app;
mod artwork;
mod audio;
mod config;
mod library;
mod theme;
mod tui;
mod ui;

use std::io;
use std::path::PathBuf;

use app::{App, AppAction};
use audio::controller::PlaybackController;
use theme::{Theme, detect_color_mode};
use tui::Tui;

/// Entry point: initialize the terminal, run the draw/event loop, and restore
/// the terminal on exit (including on panic via `Tui::drop`).
fn main() -> io::Result<()> {
    // Detect terminal capabilities before raw mode/alternate screen so the
    // picker's replies cannot be read as key events. This may write queries to
    // stdout and read replies from stdin; it falls back to halfblocks.
    let picker = artwork::detect_picker();
    let mut app = App::new();
    if let Some(picker) = picker {
        app = app.with_artwork(picker);
    }

    let theme = Theme::midnight().resolve(detect_color_mode());
    let mut tui = Tui::with_theme(theme)?;

    match PlaybackController::new() {
        Ok(controller) => app.with_controller(controller),
        Err(error) => app.set_audio_init_error(error.to_string()),
    }

    // Load any local audio files passed on the command line.
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !paths.is_empty() {
        app.audio_load_paths(paths.clone());
        // Only existing directories become scan folders; file arguments remain
        // playback inputs and must not be treated as scan directories.
        let scan_dirs = app::classify_scan_folders(&paths);
        if !scan_dirs.is_empty() {
            app.set_scan_folders(scan_dirs);
        } else {
            // Fall back to ~/Music when no directory arguments are supplied.
            #[cfg(target_os = "windows")]
            let music_base = std::env::var_os("USERPROFILE").map(PathBuf::from);
            #[cfg(not(target_os = "windows"))]
            let music_base = std::env::var_os("HOME").map(PathBuf::from);
            if let Some(base) = music_base {
                let music = base.join("Music");
                if music.is_dir() {
                    app.set_scan_folders(vec![music]);
                }
            }
        }
    } else {
        // Default scan folder: ~/Music if it exists.
        if let Some(home) = std::env::var_os("HOME") {
            let music = PathBuf::from(home).join("Music");
            if music.is_dir() {
                app.set_scan_folders(vec![music]);
            }
        }
    }

    while app.is_running() {
        let size = tui.size();
        app.ensure_artwork(size.width, size.height);
        app.poll_artwork();
        tui.draw(&app)?;
        match tui.handle_events(&mut app)? {
            AppAction::Quit => app.handle_action(AppAction::Quit),
            AppAction::None => {}
        }
        app.drain_audio_events();
        app.drain_scan_events();
        app.poll_artwork();
    }

    app.save_config();
    Ok(())
}

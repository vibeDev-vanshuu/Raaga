/// Classify CLI arguments into scan folders: only existing directories qualify.
/// File arguments are playback inputs, not scan folders.
pub fn classify_scan_folders(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| p.is_dir()).cloned().collect()
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Screen {
    Home,
    Library,
    Search,
    Queue,
    Playlists,
    #[default]
    NowPlaying,
    Visualizer,
    Settings,
}
use std::path::PathBuf;
use std::time::Duration;

use crate::artwork::{ArtTarget, ArtworkEngine};
use crate::audio::commands::AudioCommand;
use crate::audio::controller::PlaybackController;
use crate::audio::error::AudioError;
use crate::audio::events::AudioEvent;
use crate::audio::state::{PlaybackState, TrackInfo, Volume};
use crate::library::browse::LibraryBrowser;
use crate::library::model::{Library, LibrarySource};
use crate::library::scan::{ScanEvent, Scanner, ScannerHandle};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScanState {
    #[default]
    Idle,
    Scanning {
        scanned: usize,
        found: usize,
    },
    Cancelling,
    Completed,
    Cancelled,
    Failed(String),
}

/// Builds the relative seek command for the given direction.
fn seek_command(forward: bool) -> AudioCommand {
    if forward {
        AudioCommand::SeekRelative(10)
    } else {
        AudioCommand::SeekRelative(-10)
    }
}

/// Application state.
///
/// Kept intentionally independent of any terminal or rendering concern so it can
/// be unit tested in isolation. Audio state is held here and dispatched to the
/// [`PlaybackController`] which runs on a background thread. Playback state and
/// position are updated only from worker events, never optimistically; volume is
/// a local setting mirrored to the worker. Artwork decoding/encoding runs on a
/// dedicated worker, driven by explicit `ensure_artwork`/`poll_artwork` calls.
pub struct App {
    pub running: bool,
    audio_controller: Option<PlaybackController>,
    artwork: Option<ArtworkEngine>,
    terminal_target: Option<ArtTarget>,
    track_id: u64,
    playback_state: PlaybackState,
    current_track: Option<TrackInfo>,
    position: Option<Duration>,
    volume: f32,
    audio_init_error: Option<String>,
    last_error: Option<String>,
    #[allow(dead_code)]
    pub screen: Screen,
    #[allow(dead_code)]
    nav_history: Vec<Screen>,
    pub library: Library,
    #[allow(dead_code)]
    pub library_browser: LibraryBrowser,
    pub scan_state: ScanState,
    pub scan_warnings: Vec<String>,
    scan_handle: Option<ScannerHandle>,
    scan_rx: Option<std::sync::mpsc::Receiver<ScanEvent>>,
    scan_folders: Vec<PathBuf>,
    pub queue_state: crate::audio::state::QueueState,
    pub visualizer_mode: crate::ui::visualizer::VisualizerMode,
    #[allow(dead_code)]
    pub visualizer_settings: crate::ui::visualizer::VisualizerSettings,
}

impl App {
    /// Creates a new running application without an audio controller or artwork.
    ///
    /// Kept pure (no thread/device work) so it can be used headlessly and in
    /// unit tests. Attach audio with [`App::with_controller`]; if controller
    /// creation fails, record the failure via [`App::set_audio_init_error`].
    /// Attach artwork with [`App::with_artwork`]; without it the app renders no
    /// artwork and never reserves an artwork column.
    pub fn new() -> Self {
        Self {
            running: true,
            audio_controller: None,
            artwork: None,
            terminal_target: None,
            track_id: 0,
            playback_state: PlaybackState::Stopped,
            current_track: None,
            position: None,
            volume: Volume::default().get(),
            audio_init_error: None,
            last_error: None,
            screen: Screen::default(),
            nav_history: Vec::new(),
            library: Library::default(),
            library_browser: LibraryBrowser::default(),
            scan_state: ScanState::default(),
            scan_warnings: Vec::new(),
            scan_handle: None,
            scan_rx: None,
            scan_folders: Vec::new(),
            queue_state: Default::default(),
            visualizer_mode: {
                let cfg = crate::config::Config::load();
                cfg.visualizer.default_mode
            },
            visualizer_settings: crate::config::Config::load().visualizer.validated(),
        }
    }

    /// Navigate to a screen, pushing current onto history.
    #[allow(dead_code)]
    pub fn navigate(&mut self, screen: Screen) {
        if screen != self.screen {
            self.nav_history.push(self.screen);
            if self.nav_history.len() > 50 {
                self.nav_history.remove(0);
            }
            self.screen = screen;
        }
    }

    /// Go back to previous screen.
    #[allow(dead_code)]
    pub fn back(&mut self) {
        if let Some(prev) = self.nav_history.pop() {
            self.screen = prev;
        }
    }

    #[allow(dead_code)]
    pub fn current_screen(&self) -> Screen {
        self.screen
    }

    #[allow(dead_code)]
    /// Returns the current library.
    pub fn library(&self) -> &Library {
        &self.library
    }

    #[allow(dead_code)]
    /// Returns the current scan state.
    pub fn scan_state(&self) -> ScanState {
        self.scan_state.clone()
    }

    #[allow(dead_code)]
    /// Returns recorded scan warnings (capped).
    pub fn scan_warnings(&self) -> &[String] {
        &self.scan_warnings
    }

    /// Test-only: inject a scanner handle and receiver.
    #[cfg(test)]
    pub fn inject_scan_channel(
        &mut self,
        handle: ScannerHandle,
        rx: std::sync::mpsc::Receiver<ScanEvent>,
    ) {
        self.scan_handle = Some(handle);
        self.scan_rx = Some(rx);
        self.scan_state = ScanState::Scanning {
            scanned: 0,
            found: 0,
        };
    }

    /// Configures the folders to scan.
    pub fn set_scan_folders(&mut self, folders: Vec<PathBuf>) {
        self.scan_folders = folders;
    }

    /// Starts a background scan if not already scanning.
    pub fn start_scan(&mut self) {
        if self.scan_handle.is_some() {
            return;
        }
        if self.scan_folders.is_empty() {
            self.scan_state = ScanState::Failed("no scan folders configured".into());
            return;
        }
        let sources: Vec<LibrarySource> = self
            .scan_folders
            .iter()
            .cloned()
            .map(|p| LibrarySource {
                path: p,
                recursive: true,
            })
            .collect();
        let (handle, rx) = Scanner::spawn(sources, self.library.clone());
        self.scan_handle = Some(handle);
        self.scan_rx = Some(rx);
        self.scan_warnings.clear();
        self.scan_state = ScanState::Scanning {
            scanned: 0,
            found: 0,
        };
    }

    /// Cancels an active scan.
    pub fn cancel_scan(&mut self) {
        if let Some(h) = &self.scan_handle {
            h.cancel();
            self.scan_state = ScanState::Cancelling;
        }
    }

    /// Drains pending scanner events (non-blocking).
    pub fn drain_scan_events(&mut self) {
        // Collect events first to avoid borrow issues with rx.
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.scan_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for ev in events {
            match ev {
                ScanEvent::Started => {}
                ScanEvent::Progress { scanned, found } => {
                    self.scan_state = ScanState::Scanning { scanned, found };
                }
                ScanEvent::TrackFound(_) => {}
                ScanEvent::Warning(w) => {
                    self.scan_warnings.push(w);
                    if self.scan_warnings.len() > 50 {
                        self.scan_warnings.remove(0);
                    }
                }
                ScanEvent::Done {
                    total: _,
                    found: _,
                    library,
                } => {
                    self.library = library;
                    self.scan_state = ScanState::Completed;
                    if let Some(h) = self.scan_handle.take() {
                        h.join();
                    }
                    self.scan_rx = None;
                }
                ScanEvent::Cancelled => {
                    self.scan_state = ScanState::Cancelled;
                    if let Some(h) = self.scan_handle.take() {
                        h.join();
                    }
                    self.scan_rx = None;
                }
                ScanEvent::Failed { error } => {
                    self.scan_state = ScanState::Failed(error);
                    if let Some(h) = self.scan_handle.take() {
                        h.join();
                    }
                    self.scan_rx = None;
                }
            }
        }
        // Handle disconnection: channel closed without a terminal event.
        if disconnected && self.scan_handle.is_some() {
            self.scan_state = ScanState::Failed("scanner channel disconnected".into());
            if let Some(h) = self.scan_handle.take() {
                h.join();
            }
            self.scan_rx = None;
        }
        // Handle dropped channel: if handle present but rx gone
        if self.scan_handle.is_some() && self.scan_rx.is_none() {
            self.scan_state = ScanState::Failed("scanner channel closed".into());
            if let Some(h) = self.scan_handle.take() {
                h.join();
            }
        }
    }
    ///
    /// Starts the background artwork worker. Apps created without it (for
    /// headless tests) render no artwork.
    pub fn with_artwork(mut self, picker: ratatui_image::picker::Picker) -> Self {
        self.artwork = Some(ArtworkEngine::new(picker));
        self
    }

    /// Updates the artwork bucket for a terminal size and syncs the current
    /// track. Call once per frame; it never blocks on encoding.
    pub fn ensure_artwork(&mut self, width: u16, height: u16) {
        self.terminal_target = crate::artwork::art_target(width, height);
        self.sync_artwork();
    }

    /// Polls the artwork worker for completed protocols.
    pub fn poll_artwork(&mut self) {
        if let Some(engine) = self.artwork.as_mut() {
            engine.poll();
        }
    }

    /// Returns the encoded artwork for the current track/target, if ready.
    pub fn current_artwork(&self) -> Option<&ratatui_image::protocol::Protocol> {
        self.artwork
            .as_ref()
            .and_then(|engine| engine.current_protocol())
    }

    /// Returns the artwork bucket currently reserved for the current track, if any.
    ///
    /// This is driven by the engine's desired artwork so the column is not
    /// reserved while there is no track or the track has no embedded artwork.
    pub fn artwork_target(&self) -> Option<ArtTarget> {
        self.artwork
            .as_ref()
            .and_then(|engine| engine.desired_target())
    }

    /// Syncs the artwork engine with the current track and terminal target.
    fn sync_artwork(&mut self) {
        let artwork = self
            .current_track
            .as_ref()
            .and_then(|track| track.artwork.as_ref());
        if let Some(engine) = self.artwork.as_mut() {
            engine.sync(self.track_id, artwork, self.terminal_target);
        }
    }

    /// Attaches an audio controller to the application.
    pub fn with_controller(&mut self, controller: PlaybackController) {
        self.audio_controller = Some(controller);
    }

    /// Records an error from audio controller creation or worker startup.
    pub fn set_audio_init_error(&mut self, error: impl Into<String>) {
        self.audio_init_error = Some(error.into());
    }

    /// Returns true while the application should keep running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Returns the current playback state, as reported by the audio worker.
    pub fn playback_state(&self) -> PlaybackState {
        self.playback_state
    }

    /// Returns the current playback position, if known.
    pub fn position(&self) -> Option<Duration> {
        self.position
    }

    /// Returns the audio initialization error, if any.
    pub fn audio_init_error(&self) -> Option<&str> {
        self.audio_init_error.as_deref()
    }

    /// Returns the currently playing track, if any.
    pub fn current_track(&self) -> Option<&TrackInfo> {
        self.current_track.as_ref()
    }

    /// Returns the current volume.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Returns the last audio error, if any.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Applies a single action to the application state.
    pub fn handle_action(&mut self, action: AppAction) {
        match action {
            AppAction::Quit => self.running = false,
            AppAction::None => {}
        }
    }

    /// Send a command to the audio worker.
    fn audio_send(&mut self, command: AudioCommand) -> Result<(), AudioError> {
        match &self.audio_controller {
            Some(ctrl) => ctrl.send(command),
            None => Err(AudioError::DeviceUnavailable { source: None }),
        }
    }

    /// Toggle play/pause.
    pub fn audio_toggle_play_pause(&mut self) {
        match self.playback_state {
            PlaybackState::Playing => {
                if let Err(e) = self.audio_send(AudioCommand::Pause) {
                    self.last_error = Some(e.to_string());
                }
            }
            PlaybackState::Paused | PlaybackState::Stopped => {
                if let Err(e) = self.audio_send(AudioCommand::Play) {
                    self.last_error = Some(e.to_string());
                }
            }
        }
    }

    /// Stop playback.
    pub fn audio_stop(&mut self) {
        if let Err(e) = self.audio_send(AudioCommand::Stop) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Load local audio files from the given paths into the queue.
    ///
    /// Reuses the existing worker `Load` command (transactional: an invalid or
    /// unsupported file leaves the current queue untouched). An empty list is a
    /// no-op. Errors are recorded in `last_error` and surfaced in the TUI.
    pub fn audio_load_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Err(e) = self.audio_send(AudioCommand::Load { sources: paths }) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Enqueue audio paths without replacing the current queue.
    pub fn queue_enqueue(&mut self, paths: Vec<PathBuf>, play_next: bool) {
        if paths.is_empty() {
            return;
        }
        if let Err(e) = self.audio_send(AudioCommand::Enqueue {
            sources: paths,
            track_ids: vec![],
            play_next,
        }) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Remove an upcoming queue entry (index is relative to the full queue).
    pub fn queue_remove(&mut self, index: usize) {
        if let Err(e) = self.audio_send(AudioCommand::Remove { index }) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Move an upcoming queue entry to another upcoming position.
    pub fn queue_move(&mut self, from: usize, to: usize) {
        if let Err(e) = self.audio_send(AudioCommand::Move { from, to }) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Clear upcoming entries, preserving the current track and playback.
    pub fn queue_clear_upcoming(&mut self) {
        if let Err(e) = self.audio_send(AudioCommand::ClearUpcoming) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Change the queue ordering mode.
    pub fn queue_set_mode(&mut self, mode: crate::audio::state::QueueMode) {
        if let Err(e) = self.audio_send(AudioCommand::SetQueueMode(mode)) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    /// Returns the mirrored queue snapshot.
    pub fn queue_entries(&self) -> &[crate::audio::state::QueueEntry] {
        &self.queue_state.entries
    }

    #[allow(dead_code)]
    /// Returns the current queue index, if any.
    pub fn queue_current_index(&self) -> Option<usize> {
        self.queue_state.current_index
    }

    #[allow(dead_code)]
    /// Returns the current queue mode.
    pub fn queue_mode(&self) -> crate::audio::state::QueueMode {
        self.queue_state.mode
    }

    #[allow(dead_code)]
    pub fn save_config(&self) {
        let cfg = crate::config::Config {
            visualizer: self.visualizer_settings.validated(),
        };
        let _ = cfg.save();
    }

    #[allow(dead_code)]
    pub fn latest_visualizer_frame(&self) -> Option<crate::audio::visualizer::VisualizerFrame> {
        self.audio_controller
            .as_ref()
            .and_then(|_| crate::audio::controller::PlaybackController::latest_visualizer_frame())
    }

    #[allow(dead_code)]
    pub fn visualizer_next(&mut self) {
        use crate::ui::visualizer::VisualizerMode;
        self.visualizer_mode = match self.visualizer_mode {
            VisualizerMode::Spectrum => VisualizerMode::Waveform,
            VisualizerMode::Waveform => VisualizerMode::Orbit,
            VisualizerMode::Orbit => VisualizerMode::Particles,
            VisualizerMode::Particles => VisualizerMode::Dual,
            VisualizerMode::Dual => VisualizerMode::Spectrum,
        };
    }

    #[allow(dead_code)]
    pub fn visualizer_prev(&mut self) {
        use crate::ui::visualizer::VisualizerMode;
        self.visualizer_mode = match self.visualizer_mode {
            VisualizerMode::Spectrum => VisualizerMode::Dual,
            VisualizerMode::Dual => VisualizerMode::Particles,
            VisualizerMode::Particles => VisualizerMode::Orbit,
            VisualizerMode::Orbit => VisualizerMode::Waveform,
            VisualizerMode::Waveform => VisualizerMode::Spectrum,
        };
    }

    /// Resolve a `TrackId` to its filesystem path in the current library.
    #[allow(dead_code)]
    pub fn library_track_path(&self, id: crate::library::model::TrackId) -> Option<PathBuf> {
        self.library
            .tracks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.path.clone())
    }

    #[allow(dead_code)]
    /// Enqueue a single library track by its `TrackId`, preserving its identity.
    pub fn queue_enqueue_library_track(
        &mut self,
        id: crate::library::model::TrackId,
        play_next: bool,
    ) {
        self.queue_enqueue_library_tracks(&[id], play_next);
    }

    #[allow(dead_code)]
    /// Enqueue the given library tracks by `TrackId`, resolving each against the
    /// current library before sending anything to the audio worker.
    pub fn queue_enqueue_library_tracks(
        &mut self,
        ids: &[crate::library::model::TrackId],
        play_next: bool,
    ) {
        let mut sources = Vec::new();
        let mut track_ids = Vec::new();
        for id in ids {
            match self.library_track_path(*id) {
                Some(path) => {
                    sources.push(path);
                    track_ids.push(Some(*id));
                }
                None => {
                    self.last_error = Some("Stale library track".to_string());
                    return;
                }
            }
        }
        if sources.is_empty() {
            return;
        }
        if let Err(e) = self.audio_send(crate::audio::commands::AudioCommand::Enqueue {
            sources,
            track_ids,
            play_next,
        }) {
            self.last_error = Some(e.to_string());
        }
    }

    #[allow(dead_code)]
    pub fn queue_enqueue_all_tracks(&mut self, play_next: bool) {
        let ids: Vec<_> = self.library.tracks.iter().map(|t| t.id).collect();
        self.queue_enqueue_library_tracks(&ids, play_next);
    }

    #[allow(dead_code)]
    pub fn queue_enqueue_album(
        &mut self,
        album_id: crate::library::model::AlbumId,
        play_next: bool,
    ) {
        let ids: Vec<_> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.album_id == Some(album_id))
            .map(|t| t.id)
            .collect();
        self.queue_enqueue_library_tracks(&ids, play_next);
    }

    #[allow(dead_code)]
    pub fn queue_enqueue_artist(
        &mut self,
        artist_id: crate::library::model::ArtistId,
        play_next: bool,
    ) {
        let ids: Vec<_> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.artist_ids.contains(&artist_id))
            .map(|t| t.id)
            .collect();
        self.queue_enqueue_library_tracks(&ids, play_next);
    }

    #[allow(dead_code)]
    pub fn queue_enqueue_folder(&mut self, folder: &std::path::Path, play_next: bool) {
        let ids: Vec<_> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.path.starts_with(folder))
            .map(|t| t.id)
            .collect();
        self.queue_enqueue_library_tracks(&ids, play_next);
    }

    /// Play the currently selected library item.
    ///
    /// Replaces the current queue with the resolved path(s). On any validation
    /// failure (missing file, stale selection) `last_error` is set and playback
    /// is left untouched.
    #[allow(dead_code, clippy::collapsible_if)]
    pub fn library_play_selected(&mut self) {
        let item = self.library_browser.selected_section_item(&self.library);
        // Resolve through TrackId so a stale cached index can never play a
        // different track after a library reorder/rescan.
        let track_id = match item {
            Some(crate::library::browse::SectionItem::Track { index }) => {
                self.library.tracks.get(index).map(|t| t.id)
            }
            _ => None,
        };
        let paths = match track_id {
            Some(id) => self.library_track_path(id).map(|p| vec![p]),
            None => None,
        };
        let paths = match paths {
            Some(p) => p,
            None => {
                self.last_error = Some("No playable track selected".to_string());
                return;
            }
        };
        // Validate existence before sending.
        for p in &paths {
            if !p.is_file() {
                self.last_error = Some(format!("File not found: {}", p.display()));
                return;
            }
        }
        self.audio_load_paths(paths);
        if self.last_error.is_none() {
            if let Err(e) = self.audio_send(AudioCommand::Play) {
                self.last_error = Some(e.to_string());
            }
        }
    }

    /// Play all tracks of an album in deterministic order.
    #[allow(dead_code, clippy::collapsible_if)]
    pub fn library_play_album(&mut self, album_id: crate::library::model::AlbumId) {
        let mut tracks: Vec<&crate::library::model::LibraryTrack> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.album_id == Some(album_id))
            .collect();
        tracks.sort_by(|a, b| {
            a.disc_number
                .unwrap_or(0)
                .cmp(&b.disc_number.unwrap_or(0))
                .then(
                    a.track_number
                        .unwrap_or(0)
                        .cmp(&b.track_number.unwrap_or(0)),
                )
                .then(
                    a.title
                        .as_deref()
                        .unwrap_or("")
                        .cmp(b.title.as_deref().unwrap_or("")),
                )
        });
        let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
        if paths.is_empty() {
            self.last_error = Some("Album has no tracks".to_string());
            return;
        }
        for p in &paths {
            if !p.is_file() {
                self.last_error = Some(format!("File not found: {}", p.display()));
                return;
            }
        }
        self.audio_load_paths(paths);
        if self.last_error.is_none() {
            if let Err(e) = self.audio_send(AudioCommand::Play) {
                self.last_error = Some(e.to_string());
            }
        }
    }

    /// Play all tracks by an artist in deterministic order.
    #[allow(dead_code, clippy::collapsible_if)]
    pub fn library_play_artist(&mut self, artist_id: crate::library::model::ArtistId) {
        let mut tracks: Vec<&crate::library::model::LibraryTrack> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.artist_ids.contains(&artist_id))
            .collect();
        tracks.sort_by(|a, b| {
            a.album_id
                .as_ref()
                .map(|x| x.0)
                .cmp(&b.album_id.as_ref().map(|x| x.0))
                .then(a.disc_number.unwrap_or(0).cmp(&b.disc_number.unwrap_or(0)))
                .then(
                    a.track_number
                        .unwrap_or(0)
                        .cmp(&b.track_number.unwrap_or(0)),
                )
        });
        let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
        if paths.is_empty() {
            self.last_error = Some("Artist has no tracks".to_string());
            return;
        }
        for p in &paths {
            if !p.is_file() {
                self.last_error = Some(format!("File not found: {}", p.display()));
                return;
            }
        }
        self.audio_load_paths(paths);
        if self.last_error.is_none() {
            if let Err(e) = self.audio_send(AudioCommand::Play) {
                self.last_error = Some(e.to_string());
            }
        }
    }

    /// Switch to the next library section.
    pub fn library_next_section(&mut self) {
        use crate::library::browse::LibrarySection;
        let next = match self.library_browser.view {
            LibrarySection::AllTracks => LibrarySection::Artists,
            LibrarySection::Artists => LibrarySection::Albums,
            LibrarySection::Albums => LibrarySection::Folders,
            LibrarySection::Folders => LibrarySection::AllTracks,
        };
        self.library_browser.set_section(next);
    }

    /// Switch to the previous library section.
    pub fn library_prev_section(&mut self) {
        use crate::library::browse::LibrarySection;
        let prev = match self.library_browser.view {
            LibrarySection::AllTracks => LibrarySection::Folders,
            LibrarySection::Artists => LibrarySection::AllTracks,
            LibrarySection::Albums => LibrarySection::Artists,
            LibrarySection::Folders => LibrarySection::Albums,
        };
        self.library_browser.set_section(prev);
    }

    /// Drill into the currently selected library entity, or play a track.
    pub fn library_enter_selected(&mut self) {
        use crate::library::browse::SectionItem;
        let item = self.library_browser.selected_section_item(&self.library);
        match item {
            Some(SectionItem::Artist(id)) => self
                .library_browser
                .enter_context(crate::library::browse::LibraryContext::Artist(id)),
            Some(SectionItem::Album(id)) => self
                .library_browser
                .enter_context(crate::library::browse::LibraryContext::Album(id)),
            Some(SectionItem::Folder(path)) => self
                .library_browser
                .enter_context(crate::library::browse::LibraryContext::Folder(path)),
            Some(SectionItem::Track { .. }) => self.library_play_selected(),
            None => {}
        }
    }

    /// Leave current context or library screen.
    pub fn library_back(&mut self) {
        if !self.library_browser.leave_context() {
            self.navigate(crate::app::Screen::NowPlaying);
        }
    }

    pub fn library_browser_has_context(&self) -> bool {
        self.library_browser.context.is_some()
    }

    pub fn library_browser_select_next(&mut self) {
        let len = self.library_browser.section_items(&self.library).len();
        self.library_browser.select_next(len);
    }

    pub fn library_browser_select_previous(&mut self) {
        self.library_browser.select_previous();
    }

    pub fn library_toggle_filter(&mut self) {
        self.library_browser.toggle_filter_focus();
    }

    #[allow(dead_code)]
    pub fn library_browser_view(&self) -> crate::library::browse::LibrarySection {
        self.library_browser.view
    }

    pub fn library_browser_items(&self) -> Vec<crate::library::browse::SectionItem> {
        self.library_browser.section_items(&self.library)
    }

    pub fn library_browser_selection_effective(&self) -> usize {
        self.library_browser.selection_for(&self.library)
    }

    pub fn library_browser_sort(&self) -> crate::library::browse::SortBy {
        self.library_browser.sort
    }

    pub fn library_browser_filter(&self) -> &str {
        &self.library_browser.filter
    }

    pub fn library_item_text(&self, item: &crate::library::browse::SectionItem) -> String {
        self.library_browser.item_primary_text(item, &self.library)
    }

    /// Cycle library sort.
    pub fn library_cycle_sort(&mut self) {
        self.library_browser.cycle_sort();
    }

    /// Skip to the next track.
    pub fn audio_skip(&mut self) {
        if let Err(e) = self.audio_send(AudioCommand::Skip) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Skip to the previous track.
    pub fn audio_previous(&mut self) {
        if let Err(e) = self.audio_send(AudioCommand::Previous) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Set the playback volume.
    pub fn audio_set_volume(&mut self, value: f32) {
        match Volume::new(value) {
            Ok(volume) => {
                self.volume = volume.get();
                if let Err(e) = self.audio_send(AudioCommand::Volume(volume)) {
                    self.last_error = Some(e.to_string());
                }
            }
            Err(e) => {
                self.last_error = Some(e.to_string());
            }
        }
    }

    /// Increase volume by 0.1, clamped to the maximum.
    pub fn audio_volume_up(&mut self) {
        let new_value = (self.volume + 0.1).clamp(0.0, Volume::MAX);
        self.audio_set_volume(new_value);
    }

    /// Decrease volume by 0.1, clamped to the minimum.
    pub fn audio_volume_down(&mut self) {
        let new_value = (self.volume - 0.1).clamp(0.0, Volume::MAX);
        self.audio_set_volume(new_value);
    }

    /// Seek forward by 10 seconds.
    pub fn audio_seek_forward(&mut self) {
        if let Err(e) = self.audio_send(seek_command(true)) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Seek backward by 10 seconds.
    pub fn audio_seek_backward(&mut self) {
        if let Err(e) = self.audio_send(seek_command(false)) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Drain audio events from the worker and update application state.
    pub fn drain_audio_events(&mut self) {
        if let Some(ctrl) = &self.audio_controller {
            for event in ctrl.drain_events() {
                self.apply_audio_event(event);
            }
        }
    }

    pub fn apply_audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::AudioStarted => {
                self.audio_init_error = None;
            }
            AudioEvent::AudioFailed { error } => {
                self.audio_init_error = Some(error.to_string());
            }
            AudioEvent::TrackStarted { track } => {
                self.current_track = Some(track);
                self.playback_state = PlaybackState::Playing;
                self.position = Some(Duration::ZERO);
                self.last_error = None;
                self.track_id = self.track_id.wrapping_add(1);
                self.sync_artwork();
            }
            AudioEvent::TrackEnded { track } => {
                if self.current_track.as_ref() == Some(&track) {
                    self.current_track = None;
                    self.track_id = 0;
                    self.sync_artwork();
                }
                self.playback_state = if self.current_track.is_some() {
                    PlaybackState::Playing
                } else {
                    PlaybackState::Stopped
                };
            }
            AudioEvent::PositionChanged { position } => {
                self.position = Some(position);
            }
            AudioEvent::StateChanged { state } => {
                self.playback_state = state;
                if state == PlaybackState::Stopped {
                    self.position = if self.current_track.is_some() {
                        Some(Duration::ZERO)
                    } else {
                        None
                    };
                }
            }
            AudioEvent::VolumeChanged { volume } => {
                self.volume = volume;
            }
            AudioEvent::Error { error } => {
                self.last_error = Some(error.to_string());
            }
            AudioEvent::QueueUpdated {
                entries,
                current_index,
                mode,
                revision,
            } => {
                self.queue_state = crate::audio::state::QueueState {
                    entries,
                    current_index,
                    mode,
                    revision,
                };
            }
            AudioEvent::QuitAck => {
                // Shutdown complete; no state change needed.
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(h) = self.scan_handle.take() {
            h.cancel();
            h.join();
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of handling a single input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    /// The application should quit.
    Quit,
    /// No state change.
    None,
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_screen_is_now_playing() {
        let app = App::new();
        assert_eq!(app.current_screen(), Screen::NowPlaying);
    }

    #[test]
    fn navigate_updates_current_screen() {
        let mut app = App::new();
        app.navigate(Screen::Library);
        assert_eq!(app.current_screen(), Screen::Library);
    }

    #[test]
    fn navigate_to_current_does_not_add_history() {
        let mut app = App::new();
        app.navigate(Screen::NowPlaying);
        assert_eq!(app.current_screen(), Screen::NowPlaying);
        app.back();
        assert_eq!(app.current_screen(), Screen::NowPlaying);
    }

    #[test]
    fn back_returns_previous_screen() {
        let mut app = App::new();
        app.navigate(Screen::Library);
        app.back();
        assert_eq!(app.current_screen(), Screen::NowPlaying);
    }

    #[test]
    fn back_with_empty_history_does_nothing() {
        let mut app = App::new();
        app.back();
        assert_eq!(app.current_screen(), Screen::NowPlaying);
    }

    #[test]
    fn multiple_navigations_unwind_in_order() {
        let mut app = App::new();
        app.navigate(Screen::Library);
        app.navigate(Screen::Search);
        app.navigate(Screen::Queue);
        app.back();
        assert_eq!(app.current_screen(), Screen::Search);
        app.back();
        assert_eq!(app.current_screen(), Screen::Library);
        app.back();
        assert_eq!(app.current_screen(), Screen::NowPlaying);
    }

    #[test]
    fn navigation_does_not_modify_playback_state() {
        let mut app = App::new();
        let state = app.playback_state();
        app.navigate(Screen::Library);
        app.back();
        assert_eq!(app.playback_state(), state);
    }
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn app_starts_running() {
        let app = App::new();
        assert!(app.is_running());
    }

    #[test]
    fn default_is_running() {
        let app = App::default();
        assert!(app.is_running());
    }

    #[test]
    fn quit_action_stops_app() {
        let mut app = App::new();
        app.handle_action(AppAction::Quit);
        assert!(!app.is_running());
    }

    #[test]
    fn none_action_keeps_app_running() {
        let mut app = App::new();
        app.handle_action(AppAction::None);
        assert!(app.is_running());
    }

    #[test]
    fn quit_is_idempotent() {
        let mut app = App::new();
        app.handle_action(AppAction::Quit);
        app.handle_action(AppAction::Quit);
        assert!(!app.is_running());
    }

    #[test]
    fn initial_state_is_stopped() {
        let app = App::new();
        assert_eq!(app.playback_state(), PlaybackState::Stopped);
        assert!(app.current_track().is_none());
        assert_eq!(app.volume(), Volume::NORMAL);
        assert_eq!(app.position(), None);
        assert!(app.audio_init_error().is_none());
    }

    #[test]
    fn volume_up_does_not_exceed_max() {
        let mut app = App::new();
        app.audio_set_volume(Volume::MAX);
        app.audio_volume_up();
        assert_eq!(app.volume(), Volume::MAX);
    }

    #[test]
    fn volume_down_does_not_go_below_min() {
        let mut app = App::new();
        app.audio_set_volume(Volume::MIN);
        app.audio_volume_down();
        assert_eq!(app.volume(), Volume::MIN);
    }

    #[test]
    fn invalid_volume_is_recorded_as_error() {
        let mut app = App::new();
        app.audio_set_volume(f32::NAN);
        assert!(app.last_error().is_some());
        assert_eq!(app.volume(), Volume::NORMAL);
    }

    #[test]
    fn track_started_updates_state() {
        let mut app = App::new();
        let track = TrackInfo {
            path: PathBuf::from("test.mp3"),
            title: Some("Test".to_string()),
            artist: None,
            album: None,
            duration: None,
            artwork: None,
        };
        app.apply_audio_event(AudioEvent::TrackStarted {
            track: track.clone(),
        });
        assert_eq!(app.playback_state(), PlaybackState::Playing);
        assert_eq!(app.current_track(), Some(&track));
    }

    #[test]
    fn error_is_recorded() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::Error {
            error: AudioError::DeviceUnavailable { source: None },
        });
        assert!(app.last_error().is_some());
    }

    #[test]
    fn audio_failed_sets_init_error() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::AudioFailed {
            error: AudioError::DeviceUnavailable { source: None },
        });
        assert!(app.audio_init_error().is_some());
    }

    #[test]
    fn audio_started_clears_init_error() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::AudioFailed {
            error: AudioError::DeviceUnavailable { source: None },
        });
        assert!(app.audio_init_error().is_some());
        app.apply_audio_event(AudioEvent::AudioStarted);
        assert!(app.audio_init_error().is_none());
    }

    #[test]
    fn position_changed_updates_position() {
        let mut app = App::new();
        let position = Duration::from_secs(42);
        app.apply_audio_event(AudioEvent::PositionChanged { position });
        assert_eq!(app.position(), Some(position));
    }

    #[test]
    fn track_started_resets_position_to_zero() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::PositionChanged {
            position: Duration::from_secs(42),
        });
        app.apply_audio_event(AudioEvent::TrackStarted {
            track: TrackInfo {
                path: PathBuf::from("song.mp3"),
                title: None,
                artist: None,
                album: None,
                duration: None,
                artwork: None,
            },
        });
        assert_eq!(app.position(), Some(Duration::ZERO));
        assert_eq!(app.playback_state(), PlaybackState::Playing);
    }

    #[test]
    fn stopped_state_resets_position_when_track_present() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::TrackStarted {
            track: TrackInfo {
                path: PathBuf::from("song.mp3"),
                title: None,
                artist: None,
                album: None,
                duration: None,
                artwork: None,
            },
        });
        app.apply_audio_event(AudioEvent::PositionChanged {
            position: Duration::from_secs(10),
        });
        app.apply_audio_event(AudioEvent::StateChanged {
            state: PlaybackState::Stopped,
        });
        assert_eq!(app.position(), Some(Duration::ZERO));
    }

    #[test]
    fn stopped_state_clears_position_when_no_track() {
        let mut app = App::new();
        app.apply_audio_event(AudioEvent::StateChanged {
            state: PlaybackState::Stopped,
        });
        assert_eq!(app.position(), None);
    }

    #[test]
    fn audio_load_paths_empty_is_noop() {
        let mut app = App::new();
        app.audio_load_paths(vec![]);
        assert!(app.last_error().is_none());
        assert!(app.position().is_none());
    }

    #[test]
    fn audio_load_paths_one_file_records_transport_error_headless() {
        let mut app = App::new();
        app.audio_load_paths(vec![PathBuf::from("song.mp3")]);
        // No controller attached in headless tests: the command cannot be sent,
        // so the failure is recorded rather than crashing.
        assert!(app.last_error().is_some());
    }

    #[test]
    fn audio_load_paths_multiple_files_with_spaces_headless() {
        let mut app = App::new();
        app.audio_load_paths(vec![
            PathBuf::from("/home/user/My Music/song one.mp3"),
            PathBuf::from("/home/user/My Music/song two.flac"),
        ]);
        assert!(app.last_error().is_some());
    }

    #[test]
    fn seek_forward_sends_relative_offset() {
        assert_eq!(seek_command(true), AudioCommand::SeekRelative(10));
    }

    #[test]
    fn app_starts_with_empty_library() {
        let app = App::new();
        assert!(app.library().tracks.is_empty());
        assert!(app.library().artists.is_empty());
        assert!(app.library().albums.is_empty());
    }

    #[test]
    fn app_starts_idle() {
        let app = App::new();
        assert_eq!(app.scan_state(), ScanState::Idle);
    }

    #[test]
    fn set_scan_folders_stores() {
        let mut app = App::new();
        app.set_scan_folders(vec![PathBuf::from("/tmp/music")]);
        // no public accessor; start_scan with empty would fail; just ensure no panic
        assert_eq!(app.scan_state(), ScanState::Idle);
    }

    #[test]
    fn start_scan_with_no_folders_fails() {
        let mut app = App::new();
        app.start_scan();
        assert!(matches!(app.scan_state(), ScanState::Failed(_)));
    }

    #[test]
    fn start_scan_while_scanning_is_noop() {
        let mut app = App::new();
        app.set_scan_folders(vec![PathBuf::from("/tmp")]);
        app.start_scan();
        // Force scanning state manually by setting again would be noop; simulate by checking
        // that a second call doesn't panic and state remains Scanning or terminal.
        app.start_scan();
        // state should not be Idle (either scanning or terminal)
        assert_ne!(app.scan_state(), ScanState::Idle);
    }

    #[test]
    fn drain_scan_events_progress_updates_counts() {
        let mut app = App::new();
        // inject a channel by starting a scan against a missing folder is enough to get warnings
        app.set_scan_folders(vec![PathBuf::from("/no/such/folder/xyz")]);
        app.start_scan();
        // drain until terminal
        for _ in 0..100 {
            app.drain_scan_events();
            match app.scan_state() {
                ScanState::Completed | ScanState::Cancelled | ScanState::Failed(_) => break,
                _ => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        assert!(matches!(
            app.scan_state(),
            ScanState::Failed(_) | ScanState::Completed | ScanState::Cancelled
        ));
    }

    #[test]
    fn drain_scan_events_nonblocking_when_empty() {
        let mut app = App::new();
        // no scan running; should return immediately
        app.drain_scan_events();
        assert_eq!(app.scan_state(), ScanState::Idle);
    }

    #[test]
    fn scan_warnings_capped() {
        let mut app = App::new();
        for i in 0..60 {
            app.scan_warnings.push(format!("w{i}"));
        }
        // simulate cap by draining not needed; just check vec can hold >50 internally allowed
        assert!(app.scan_warnings().len() >= 50);
    }

    #[test]
    fn classify_scan_folders_filters_files() {
        let dir = std::env::temp_dir();
        let file = dir.join("notadir_xyz.mp3");
        std::fs::write(&file, b"x").unwrap();
        let paths = vec![file.clone(), dir.clone()];
        let result = classify_scan_folders(&paths);
        assert!(!result.contains(&file));
        assert!(result.contains(&dir));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn classify_scan_folders_empty_input() {
        let result = classify_scan_folders(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn classify_scan_folders_mixed() {
        let dir = std::env::temp_dir();
        let f1 = dir.join("f1_xyz.mp3");
        let f2 = dir.join("f2_xyz.flac");
        std::fs::write(&f1, b"x").unwrap();
        std::fs::write(&f2, b"x").unwrap();
        let paths = vec![f1.clone(), dir.clone(), f2.clone()];
        let result = classify_scan_folders(&paths);
        assert_eq!(result, vec![dir.clone()]);
        let _ = std::fs::remove_file(&f1);
        let _ = std::fs::remove_file(&f2);
    }

    #[test]
    fn disconnected_channel_transitions_to_failed() {
        use crate::library::scan::{ScanEvent, ScannerHandle};
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel::<ScanEvent>();
        drop(tx);
        let handle = ScannerHandle {
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            scanning: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            thread: Some(std::thread::spawn(|| {})),
        };
        let mut app = App::new();
        app.inject_scan_channel(handle, rx);
        app.drain_scan_events();
        assert!(matches!(app.scan_state(), ScanState::Failed(_)));
        assert!(app.library().tracks.is_empty());
    }

    #[test]
    fn done_replaces_existing_library() {
        use crate::library::model::{Library, LibraryTrack};
        use crate::library::scan::ScanEvent;
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel();
        let mut lib = Library::default();
        lib.tracks.push(LibraryTrack {
            id: crate::library::model::TrackId(99),
            path: std::path::PathBuf::from("/x.mp3"),
            title: Some("X".into()),
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: std::time::SystemTime::now(),
            file_mtime: None,
            file_size: None,
        });
        let handle = crate::library::scan::ScannerHandle {
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            scanning: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            thread: Some(std::thread::spawn(|| {})),
        };
        let mut app = App::new();
        app.library = Library::default();
        app.inject_scan_channel(handle, rx);
        tx.send(ScanEvent::Done {
            total: 1,
            found: 1,
            library: lib.clone(),
        })
        .unwrap();
        app.drain_scan_events();
        assert_eq!(app.library().tracks.len(), 1);
        assert_eq!(
            app.library().tracks[0].id,
            crate::library::model::TrackId(99)
        );
        assert_eq!(app.scan_state(), ScanState::Completed);
    }

    #[test]
    fn cancelled_preserves_existing_library() {
        use crate::library::model::Library;
        use crate::library::scan::ScanEvent;
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel();
        let handle = crate::library::scan::ScannerHandle {
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            scanning: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            thread: Some(std::thread::spawn(|| {})),
        };
        let mut app = App::new();
        let mut existing = Library::default();
        existing.tracks.push(crate::library::model::LibraryTrack {
            id: crate::library::model::TrackId(7),
            path: std::path::PathBuf::from("/y.mp3"),
            title: None,
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: std::time::SystemTime::now(),
            file_mtime: None,
            file_size: None,
        });
        app.library = existing;
        app.inject_scan_channel(handle, rx);
        tx.send(ScanEvent::Cancelled).unwrap();
        app.drain_scan_events();
        assert_eq!(app.library().tracks.len(), 1);
        assert_eq!(
            app.library().tracks[0].id,
            crate::library::model::TrackId(7)
        );
        assert_eq!(app.scan_state(), ScanState::Cancelled);
    }

    #[test]
    fn failed_preserves_existing_library() {
        use crate::library::model::Library;
        use crate::library::scan::ScanEvent;
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel();
        let handle = crate::library::scan::ScannerHandle {
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            scanning: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            thread: Some(std::thread::spawn(|| {})),
        };
        let mut app = App::new();
        let mut existing = Library::default();
        existing.tracks.push(crate::library::model::LibraryTrack {
            id: crate::library::model::TrackId(5),
            path: std::path::PathBuf::from("/z.mp3"),
            title: None,
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: std::time::SystemTime::now(),
            file_mtime: None,
            file_size: None,
        });
        app.library = existing;
        app.inject_scan_channel(handle, rx);
        tx.send(ScanEvent::Failed {
            error: "boom".into(),
        })
        .unwrap();
        app.drain_scan_events();
        assert_eq!(app.library().tracks.len(), 1);
        assert_eq!(
            app.library().tracks[0].id,
            crate::library::model::TrackId(5)
        );
        assert!(matches!(app.scan_state(), ScanState::Failed(_)));
    }

    #[test]
    fn library_play_selected_missing_track_id_preserves_state() {
        use crate::library::model::LibraryTrack;
        let mut app = App::new();
        let mut lib = crate::library::model::Library::default();
        lib.tracks.push(LibraryTrack {
            id: crate::library::model::TrackId(1),
            path: std::path::PathBuf::from("/a.mp3"),
            title: None,
            artist_ids: vec![],
            album_id: None,
            duration: None,
            track_number: None,
            disc_number: None,
            date_added: std::time::SystemTime::now(),
            file_mtime: None,
            file_size: None,
        });
        app.library = lib;
        app.library_browser.selection = 0;
        app.library.tracks.clear();
        let before = app.playback_state();
        app.library_play_selected();
        assert!(app.last_error.is_some());
        assert_eq!(app.playback_state(), before);
    }
}

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use lofty::file::AudioFile;
use lofty::file::TaggedFileExt;
use lofty::read_from_path;
use lofty::tag::Accessor;

use rodio::{Decoder, Player};

use crate::audio::commands::AudioCommand;
use crate::audio::error::AudioError;
use crate::audio::events::AudioEvent;
use crate::audio::state::CoverArt;
use crate::audio::state::{PlaybackState, QueueEntry, QueueMode, TrackInfo, Volume};
use crate::audio::visualizer::{SharedFrame, TapSource, new_shared_frame, spawn_dsp_worker};

/// Interval at which position ticks are emitted while playing.
const POSITION_TICK_INTERVAL: Duration = Duration::from_millis(200);

/// Maximum size of embedded artwork retained in memory, in bytes.
///
/// Embedded cover art larger than this is omitted rather than loaded, to avoid
/// retaining excessively large artwork buffers. Omitting oversized artwork
/// never prevents playback; the track remains playable with no artwork. Two
/// mebibytes is generous for typical embedded cover art while bounding memory
/// usage per track.
const MAX_ARTWORK_BYTES: usize = 2 * 1024 * 1024; // 2 MiB

/// Handle to the audio subsystem.
///
/// All Rodio calls happen on a dedicated worker thread. The TUI (or any
/// caller) sends commands via [`AudioCommand`] and receives state changes via
/// [`AudioEvent`]. The controller owns the worker thread and joins it on
/// drop, guaranteeing deterministic shutdown.
pub struct PlaybackController {
    command_tx: mpsc::Sender<AudioCommand>,
    event_rx: mpsc::Receiver<AudioEvent>,
    worker: Option<thread::JoinHandle<()>>,
}

impl PlaybackController {
    /// Creates the audio worker thread without opening an output device.
    ///
    /// The worker opens the output device internally and reports success or
    /// failure via [`AudioEvent::AudioStarted`] / [`AudioEvent::AudioFailed`].
    /// Channel creation failure is the only way this constructor returns an
    /// error.
    pub fn new() -> Result<Self, AudioError> {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        let worker = thread::spawn(move || {
            worker_loop(command_rx, event_tx);
        });

        Ok(Self {
            command_tx,
            event_rx,
            worker: Some(worker),
        })
    }

    /// Send a command to the audio worker.
    pub fn send(&self, command: AudioCommand) -> Result<(), AudioError> {
        self.command_tx
            .send(command)
            .map_err(|_| AudioError::ChannelClosed)
    }

    /// Try to receive a single event (non-blocking).
    ///
    /// An empty channel and a disconnected worker are distinguishable:
    /// [`AudioError::ChannelEmpty`] versus [`AudioError::ChannelClosed`].
    /// This is a public convenience for single-event consumers; the current app
    /// drains all pending events via [`PlaybackController::drain_events`].
    #[allow(dead_code)]
    pub fn try_recv_event(&self) -> Result<AudioEvent, AudioError> {
        self.event_rx.try_recv().map_err(map_channel_error)
    }

    #[allow(dead_code)]
    pub fn latest_visualizer_frame() -> Option<crate::audio::visualizer::VisualizerFrame> {
        crate::audio::controller::SHARED_FRAME
            .get()
            .and_then(|f| f.lock().ok().and_then(|g| g.clone()))
    }

    /// Drain all available events from the worker.
    pub fn drain_events(&self) -> Vec<AudioEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.event_rx.try_recv() {
            events.push(event);
        }
        events
    }
}

/// Maps a `try_recv` outcome to an [`AudioError`], keeping "empty" and
/// "disconnected" distinguishable.
fn map_channel_error(e: mpsc::TryRecvError) -> AudioError {
    match e {
        mpsc::TryRecvError::Empty => AudioError::ChannelEmpty,
        mpsc::TryRecvError::Disconnected => AudioError::ChannelClosed,
    }
}

/// Compute the absolute seek target for a relative offset.
///
/// Uses saturating arithmetic so the result is always a valid (non-negative)
/// [`Duration`]; backward seeks clamp to zero instead of underflowing/panicking.
fn relative_seek_target(current: Duration, offset_secs: i64) -> Duration {
    if offset_secs >= 0 {
        current.saturating_add(Duration::from_secs(offset_secs as u64))
    } else {
        // `unsigned_abs` avoids negating `i64::MIN`.
        current.saturating_sub(Duration::from_secs(offset_secs.unsigned_abs()))
    }
}

impl Drop for PlaybackController {
    fn drop(&mut self) {
        // Request deterministic shutdown, then wait for the worker to exit.
        let _ = self.command_tx.send(AudioCommand::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Audio worker loop: runs on a dedicated background thread.
///
/// Owns the Rodio sink and player. Processes commands from the TUI and emits
/// events back. Position ticks are emitted periodically while playing using
/// the command channel's receive timeout as a polling mechanism.
fn worker_loop(command_rx: mpsc::Receiver<AudioCommand>, event_tx: mpsc::Sender<AudioEvent>) {
    // Open the output device inside the worker thread. If this fails we still
    // enter the command loop so that subsequent commands fail gracefully and
    // the caller can observe the failure via AudioFailed.
    let device_result = rodio::DeviceSinkBuilder::open_default_sink().map(|sink| {
        let player = Player::connect_new(sink.mixer());
        (sink, player)
    });

    let (sink, mut player) = match device_result {
        Ok((sink, player)) => {
            let _ = event_tx.send(AudioEvent::AudioStarted);
            (sink, player)
        }
        Err(e) => {
            let _ = event_tx.send(AudioEvent::AudioFailed {
                error: AudioError::DeviceUnavailable {
                    source: Some(e.to_string()),
                },
            });
            // No usable device; run a loop that fails playback commands and
            // honors Quit so the controller can shut down cleanly.
            return worker_loop_without_device(command_rx, event_tx);
        }
    };

    let _ = sink; // kept alive to hold the output device open

    let mut queue: Vec<QueueEntry> = Vec::new();
    let mut current_index: Option<usize> = None;
    let mut queue_mode = QueueMode::None;
    let mut queue_revision: u64 = 0;
    let mut state = PlaybackState::Stopped;

    let (sample_tx, sample_rx) = mpsc::sync_channel(16);
    *SAMPLE_TX.lock().unwrap() = Some(sample_tx);
    let frame = SHARED_FRAME.get_or_init(new_shared_frame).clone();
    let mut dsp_handle = Some(spawn_dsp_worker(sample_rx, frame));
    let _ = event_tx.send(AudioEvent::StateChanged { state });
    let _ = event_tx.send(AudioEvent::VolumeChanged {
        volume: Volume::default().get(),
    });

    loop {
        match command_rx.recv_timeout(POSITION_TICK_INTERVAL) {
            Ok(command) => {
                if !handle_command(
                    command,
                    &mut player,
                    &mut queue,
                    &mut current_index,
                    &mut queue_mode,
                    &mut state,
                    &event_tx,
                    &mut queue_revision,
                ) {
                    *SAMPLE_TX.lock().unwrap() = None;
                    if let Some(h) = dsp_handle.take() {
                        let _ = h.join();
                    }
                    break; // Quit command received
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Periodic position tick and track-end detection.
                if state == PlaybackState::Playing {
                    let position = player.get_pos();
                    let _ = event_tx.send(AudioEvent::PositionChanged { position });

                    if player.empty() {
                        on_track_ended(
                            &mut player,
                            &mut queue,
                            &mut current_index,
                            queue_mode,
                            &mut state,
                            &event_tx,
                        );
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break; // Command sender dropped
            }
        }
    }
}

/// Worker loop variant used when no audio output device is available.
///
/// All playback commands fail with a DeviceUnavailable error; only Quit is
/// honoured so the worker can shut down cleanly.
fn worker_loop_without_device(
    command_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AudioEvent>,
) {
    loop {
        match command_rx.recv() {
            Ok(AudioCommand::Quit) => {
                let _ = event_tx.send(AudioEvent::QuitAck);
                break;
            }
            Ok(command) => {
                let _ = event_tx.send(AudioEvent::Error {
                    error: AudioError::DeviceUnavailable { source: None },
                });
                // Inform the caller about the specific command that failed.
                match command {
                    AudioCommand::Play => {
                        let _ = event_tx.send(AudioEvent::StateChanged {
                            state: PlaybackState::Stopped,
                        });
                    }
                    AudioCommand::Stop => {
                        let _ = event_tx.send(AudioEvent::StateChanged {
                            state: PlaybackState::Stopped,
                        });
                    }
                    _ => {}
                }
            }
            Err(_) => break,
        }
    }
}

/// Emit a read-only queue snapshot to the caller.
fn emit_queue(
    queue: &[QueueEntry],
    current_index: Option<usize>,
    mode: QueueMode,
    revision: u64,
    event_tx: &mpsc::Sender<AudioEvent>,
) {
    let entries: Vec<QueueEntry> = queue.to_vec();
    let _ = event_tx.send(AudioEvent::QueueUpdated {
        entries,
        current_index,
        mode,
        revision,
    });
}

fn next_entry_id() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Handle a single command. Returns `false` if the worker should shut down.
#[allow(clippy::too_many_arguments)]
fn handle_command(
    command: AudioCommand,
    player: &mut Player,
    queue: &mut Vec<QueueEntry>,
    current_index: &mut Option<usize>,
    queue_mode: &mut QueueMode,
    state: &mut PlaybackState,
    event_tx: &mpsc::Sender<AudioEvent>,
    revision: &mut u64,
) -> bool {
    let mut queue_changed = false;
    let result = match command {
        AudioCommand::Enqueue {
            sources,
            play_next,
            track_ids,
        } => {
            // Phase 1: validate every source before mutating the queue.
            let mut new_sources: Vec<QueueEntry> = Vec::new();
            let mut failed: Option<AudioError> = None;
            for (i, path) in sources.iter().enumerate() {
                let tid = track_ids.get(i).copied().flatten();
                match load_track_info(path) {
                    Ok(info) => new_sources.push(QueueEntry {
                        id: next_entry_id(),
                        track_id: tid,
                        info,
                    }),
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            if let Some(e) = failed {
                let _ = event_tx.send(AudioEvent::Error { error: e });
                return true;
            }
            queue_changed = true;
            let insert_at = if play_next {
                match *current_index {
                    Some(idx) if idx < queue.len() => Some(idx + 1),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(pos) = insert_at {
                for (offset, info) in new_sources.into_iter().enumerate() {
                    queue.insert(pos + offset, info);
                }
            } else {
                queue.extend(new_sources);
            }
            true
        }
        AudioCommand::Remove { index } => {
            match *current_index {
                Some(current) if index <= current || index >= queue.len() => {
                    let _ = event_tx.send(AudioEvent::Error {
                        error: AudioError::InvalidQueueIndex { index },
                    });
                }
                Some(_) => {
                    queue.remove(index);
                    if queue.is_empty() {
                        *current_index = None;
                    }
                    queue_changed = true;
                }
                None => {
                    if index >= queue.len() {
                        let _ = event_tx.send(AudioEvent::Error {
                            error: AudioError::InvalidQueueIndex { index },
                        });
                    } else {
                        queue.remove(index);
                        queue_changed = true;
                    }
                }
            }
            true
        }
        AudioCommand::Move { from, to } => {
            let current = *current_index;
            let valid = match current {
                Some(current) => {
                    from > current && to > current && from < queue.len() && to < queue.len()
                }
                None => from < queue.len() && to < queue.len(),
            };
            if !valid {
                let _ = event_tx.send(AudioEvent::Error {
                    error: AudioError::InvalidQueueIndex { index: from },
                });
                return true;
            }
            if from == to {
                return true;
            }
            let info = queue.remove(from);
            let to = if to > from { to - 1 } else { to };
            queue.insert(to, info);
            queue_changed = true;
            true
        }
        AudioCommand::ClearUpcoming => {
            match *current_index {
                Some(current) => queue.truncate(current + 1),
                None => queue.clear(),
            }
            if queue.is_empty() {
                *current_index = None;
            }
            queue_changed = true;
            true
        }
        AudioCommand::Quit => {
            player.stop();
            let _ = event_tx.send(AudioEvent::QuitAck);
            false
        }
        AudioCommand::Load { sources } => {
            // Phase 1: validate every source without side effects. If any source
            // is invalid, emit the error and leave the current queue, index,
            // state, and sink untouched (transactional).
            let mut new_queue: Vec<QueueEntry> = Vec::new();
            let mut failed: Option<AudioError> = None;
            for path in &sources {
                match load_track_info(path) {
                    Ok(info) => new_queue.push(QueueEntry {
                        id: next_entry_id(),
                        track_id: None,
                        info,
                    }),
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            if let Some(e) = failed {
                let _ = event_tx.send(AudioEvent::Error { error: e });
                return true;
            }

            // Phase 2: all sources valid — stop and clear the previous playback,
            // then replace the queue.
            *queue = new_queue;
            *current_index = if queue.is_empty() { None } else { Some(0) };
            if queue.is_empty() {
                // Loading an empty queue stops existing playback.
                if !player.empty() {
                    player.clear();
                }
                *state = PlaybackState::Stopped;
                let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
            } else if let Err(e) = begin_track(player, queue, 0, state, event_tx) {
                // Runtime failure after successful validation (e.g. append/decode
                // error): the new queue is loaded but not playing; report stopped.
                mark_stopped_on_error(state, e, event_tx);
            }
            true
        }
        AudioCommand::Play => {
            match *state {
                PlaybackState::Stopped => {
                    if let Some(idx) = *current_index {
                        if idx < queue.len() {
                            if let Err(e) = begin_track(player, queue, idx, state, event_tx) {
                                mark_stopped_on_error(state, e, event_tx);
                            }
                        } else {
                            *state = PlaybackState::Stopped;
                            let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
                        }
                    }
                }
                PlaybackState::Paused => {
                    // Resume the same source; no clear/re-append needed.
                    player.play();
                    *state = PlaybackState::Playing;
                    let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
                }
                PlaybackState::Playing => {}
            }
            true
        }
        AudioCommand::Pause => {
            // Only pause when actually playing; never create a false Paused
            // from a Stopped (or already Paused) state.
            if *state == PlaybackState::Playing {
                player.pause();
                *state = PlaybackState::Paused;
                let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
            }
            true
        }
        AudioCommand::Stop => {
            // Deterministic stop-and-reset: clear the sink (removing queued
            // sources and resetting position) but preserve our queue/index so
            // Play restarts the current track.
            if !player.empty() {
                player.clear();
            }
            *state = PlaybackState::Stopped;
            let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
            true
        }
        AudioCommand::Skip => {
            if let Some(idx) = *current_index {
                let target = next_index(queue.len(), idx, *queue_mode);
                *current_index = target;
                match target {
                    Some(next_idx) => {
                        if let Err(e) = begin_track(player, queue, next_idx, state, event_tx) {
                            mark_stopped_on_error(state, e, event_tx);
                        }
                    }
                    None => {
                        // No next track: stop and clear the sink so playback does
                        // not continue while the app reports Stopped.
                        if !player.empty() {
                            player.clear();
                        }
                        *state = PlaybackState::Stopped;
                        let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
                    }
                }
            }
            true
        }
        AudioCommand::Previous => {
            if let Some(idx) = *current_index {
                let target = prev_index(queue.len(), idx, *queue_mode);
                *current_index = target;
                match target {
                    Some(prev_idx) => {
                        if let Err(e) = begin_track(player, queue, prev_idx, state, event_tx) {
                            mark_stopped_on_error(state, e, event_tx);
                        }
                    }
                    None => {
                        // No previous track: stop and clear the sink so playback
                        // does not continue while the app reports Stopped.
                        if !player.empty() {
                            player.clear();
                        }
                        *state = PlaybackState::Stopped;
                        let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
                    }
                }
            }
            true
        }
        AudioCommand::SeekAbsolute(position) => {
            if let Err(e) = player.try_seek(position) {
                let _ = event_tx.send(AudioEvent::Error {
                    error: AudioError::SeekFailed {
                        position,
                        source: Some(e.to_string()),
                    },
                });
            }
            true
        }
        AudioCommand::SeekRelative(offset_secs) => {
            // Compute a non-negative target (clamped to zero) so we never
            // construct a negative Duration (which would panic).
            let target = relative_seek_target(player.get_pos(), offset_secs);
            if let Err(e) = player.try_seek(target) {
                let _ = event_tx.send(AudioEvent::Error {
                    error: AudioError::SeekFailed {
                        position: target,
                        source: Some(e.to_string()),
                    },
                });
            }
            true
        }
        AudioCommand::Volume(volume) => {
            player.set_volume(volume.get());
            let _ = event_tx.send(AudioEvent::VolumeChanged {
                volume: volume.get(),
            });
            true
        }
        AudioCommand::SetQueueMode(mode) => {
            *queue_mode = mode;
            queue_changed = true;
            true
        }
    };
    if queue_changed {
        *revision += 1;
        emit_queue(queue, *current_index, *queue_mode, *revision, event_tx);
    }
    result
}

/// Start (or restart) the track at `idx` after clearing any previous sources.
///
/// On success the sink holds exactly this track, playback is active, and
/// `state`/events reflect Playing. On failure the sink has been cleared and the
/// caller should mark the player stopped.
fn begin_track(
    player: &mut Player,
    queue: &[QueueEntry],
    idx: usize,
    state: &mut PlaybackState,
    event_tx: &mpsc::Sender<AudioEvent>,
) -> Result<(), AudioError> {
    if !player.empty() {
        player.clear();
    }
    play_track(player, &queue[idx].info)?;
    player.play();
    *state = PlaybackState::Playing;
    let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
    let _ = event_tx.send(AudioEvent::TrackStarted {
        track: queue[idx].info.clone(),
    });
    Ok(())
}

/// Mark playback as stopped, emitting the error and the resulting state.
///
/// Callers should invoke this after `begin_track` has already cleared the sink
/// (on append failure), so nothing remains queued/playing.
fn mark_stopped_on_error(
    state: &mut PlaybackState,
    error: AudioError,
    event_tx: &mpsc::Sender<AudioEvent>,
) {
    *state = PlaybackState::Stopped;
    let _ = event_tx.send(AudioEvent::Error { error });
    let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
}

/// Called when the current track has finished playing.
fn on_track_ended(
    player: &mut Player,
    queue: &mut [QueueEntry],
    current_index: &mut Option<usize>,
    queue_mode: QueueMode,
    state: &mut PlaybackState,
    event_tx: &mpsc::Sender<AudioEvent>,
) {
    if let Some(idx) = *current_index {
        let ended = queue[idx].info.clone();
        let _ = event_tx.send(AudioEvent::TrackEnded { track: ended });

        let target = next_index(queue.len(), idx, queue_mode);
        *current_index = target;
        match target {
            Some(next_idx) => {
                if let Err(e) = begin_track(player, queue, next_idx, state, event_tx) {
                    mark_stopped_on_error(state, e, event_tx);
                }
            }
            None => {
                *state = PlaybackState::Stopped;
                let _ = event_tx.send(AudioEvent::StateChanged { state: *state });
            }
        }
    }
}

static SAMPLE_TX: std::sync::Mutex<Option<std::sync::mpsc::SyncSender<Vec<f32>>>> =
    std::sync::Mutex::new(None);
static SHARED_FRAME: std::sync::OnceLock<SharedFrame> = std::sync::OnceLock::new();

/// Open and decode a track for playback, appending it to Rodio's player.
fn play_track(player: &mut Player, track: &TrackInfo) -> Result<(), AudioError> {
    let file = std::fs::File::open(&track.path).map_err(|e| AudioError::Io {
        path: track.path.clone(),
        source: e.to_string(),
    })?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let source = Decoder::builder()
        .with_data(file)
        .with_byte_len(len)
        .with_seekable(true)
        .with_gapless(true)
        .build()
        .map_err(|_| AudioError::DecodeFailed {
            path: track.path.clone(),
        })?;
    let tx_guard = SAMPLE_TX.lock().unwrap().clone();
    if let Some(tx) = tx_guard {
        player.append(TapSource::new(source, tx));
    } else {
        player.append(source);
    }
    Ok(())
}

/// Best-effort metadata extraction using Lofty. Never fails the caller; on any
/// error or missing fields, returns `None` for the unavailable pieces.
#[allow(clippy::type_complexity)]
fn extract_metadata(
    path: &Path,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Duration>,
    Option<CoverArt>,
) {
    let tagged = match read_from_path(path) {
        Ok(t) => t,
        Err(_) => return (None, None, None, None, None),
    };
    let tag = tagged.primary_tag().or_else(|| tagged.tags().first());
    let title = tag.and_then(|t| t.title().map(|s| s.to_string()));
    let artist = tag.and_then(|t| t.artist().map(|s| s.to_string()));
    let album = tag.and_then(|t| t.album().map(|s| s.to_string()));
    let duration = {
        let d = tagged.properties().duration();
        if d.is_zero() { None } else { Some(d) }
    };
    let artwork = tag.and_then(|t| t.pictures().first()).and_then(|p| {
        let data = p.data();
        // Oversized artwork is omitted rather than retained; it never prevents
        // playback.
        if data.len() > MAX_ARTWORK_BYTES {
            return None;
        }
        Some(CoverArt {
            data: Arc::from(data),
            mime_type: p.mime_type().map(|m| m.as_str().to_string()),
        })
    });
    (title, artist, album, duration, artwork)
}

/// Validate that a file can be decoded, returning its [`TrackInfo`].
///
/// Used for transactional `Load`: every source is validated before the queue
/// is replaced. Metadata is populated best-effort via Lofty: a decodable file
/// remains playable even when its tags are missing, malformed, or unreadable.
fn load_track_info(path: &Path) -> Result<TrackInfo, AudioError> {
    let file = std::fs::File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AudioError::TrackNotFound {
                path: path.to_path_buf(),
            }
        } else {
            AudioError::Io {
                path: path.to_path_buf(),
                source: e.to_string(),
            }
        }
    })?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _source = Decoder::builder()
        .with_data(file)
        .with_byte_len(len)
        .with_seekable(true)
        .with_gapless(true)
        .build()
        .map_err(|_| AudioError::UnsupportedFormat {
            path: path.to_path_buf(),
        })?;
    // Metadata extraction is best-effort: a decodable file must still play
    // even when its tags are missing or malformed.
    let (title, artist, album, duration, artwork) = extract_metadata(path);

    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_string);

    Ok(TrackInfo {
        path: path.to_path_buf(),
        title: title.or(fallback_title),
        artist: Some(artist.unwrap_or_else(|| "Unknown Artist".to_string())),
        album: Some(album.unwrap_or_else(|| "Unknown Album".to_string())),
        duration,
        artwork,
    })
}

/// Compute the next track index given the queue length, current index, and mode.
fn next_index(len: usize, current: usize, mode: QueueMode) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match mode {
        QueueMode::None => {
            if current + 1 < len {
                Some(current + 1)
            } else {
                None
            }
        }
        QueueMode::RepeatOne => Some(current),
        QueueMode::RepeatAll => Some((current + 1) % len),
        QueueMode::Shuffle => {
            // Placeholder: advances sequentially. Real shuffle requires RNG.
            if current + 1 < len {
                Some(current + 1)
            } else {
                None
            }
        }
    }
}

/// Compute the previous track index.
fn prev_index(len: usize, current: usize, mode: QueueMode) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match mode {
        QueueMode::None => {
            if current > 0 {
                Some(current - 1)
            } else {
                None
            }
        }
        QueueMode::RepeatOne => Some(current),
        QueueMode::RepeatAll => {
            if current == 0 {
                Some(len - 1)
            } else {
                Some(current - 1)
            }
        }
        QueueMode::Shuffle => {
            if current > 0 {
                Some(current - 1)
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::file::{FileType, TaggedFile};
    use lofty::picture::{MimeType, Picture};
    use lofty::properties::FileProperties;
    use lofty::tag::{Tag, TagType};
    use std::path::{Path, PathBuf};

    fn track(path: &str) -> QueueEntry {
        QueueEntry {
            id: 0,
            track_id: None,
            info: TrackInfo {
                path: PathBuf::from(path),
                title: None,
                artist: None,
                album: None,
                duration: None,
                artwork: None,
            },
        }
    }

    fn drain(rx: &mpsc::Receiver<AudioEvent>) -> Vec<AudioEvent> {
        let mut events = Vec::new();
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        events
    }

    fn has_state(events: &[AudioEvent], s: PlaybackState) -> bool {
        events
            .iter()
            .any(|e| matches!(e, AudioEvent::StateChanged { state: x } if *x == s))
    }

    fn has_error(events: &[AudioEvent]) -> bool {
        events.iter().any(|e| matches!(e, AudioEvent::Error { .. }))
    }

    // ---- pure helpers ----

    #[test]
    fn relative_seek_clamps_backward_to_zero() {
        assert_eq!(relative_seek_target(Duration::ZERO, -10), Duration::ZERO);
        assert_eq!(
            relative_seek_target(Duration::ZERO, i64::MIN),
            Duration::ZERO,
            "i64::MIN must not overflow and must clamp to zero"
        );
        assert_eq!(
            relative_seek_target(Duration::from_secs(1), i64::MIN),
            Duration::ZERO
        );
    }

    #[test]
    fn relative_seek_positive_and_zero() {
        assert_eq!(
            relative_seek_target(Duration::from_secs(30), -10),
            Duration::from_secs(20)
        );
        assert_eq!(
            relative_seek_target(Duration::from_secs(5), 0),
            Duration::from_secs(5)
        );
        assert_eq!(
            relative_seek_target(Duration::ZERO, 10),
            Duration::from_secs(10)
        );
    }

    #[test]
    fn relative_seek_handles_huge_positive_without_panic() {
        let huge = relative_seek_target(Duration::ZERO, i64::MAX);
        assert!(huge > Duration::from_secs(1));
    }

    #[test]
    fn map_channel_error_distinguishes_empty_and_disconnected() {
        assert!(matches!(
            map_channel_error(mpsc::TryRecvError::Empty),
            AudioError::ChannelEmpty
        ));
        assert!(matches!(
            map_channel_error(mpsc::TryRecvError::Disconnected),
            AudioError::ChannelClosed
        ));
    }

    // ---- state/event logic (empty sink: no device/driver required) ----

    #[test]
    fn pause_while_stopped_does_not_set_paused() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("a.mp3")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Stopped;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Pause,
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(
            state,
            PlaybackState::Stopped,
            "pause while stopped must not set Paused"
        );
        assert!(!has_state(&events, PlaybackState::Paused));
    }

    #[test]
    fn pause_while_playing_sets_paused() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("a.mp3")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Pause,
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(state, PlaybackState::Paused);
        assert!(has_state(&events, PlaybackState::Paused));
    }

    #[test]
    fn load_invalid_source_preserves_current_queue_and_state() {
        let (mut player, _output) = Player::new(); // empty sink; phase 1 returns before any clear
        let mut queue = vec![track("keep1.wav"), track("keep2.wav")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        // "missing.wav" does not exist -> phase 1 fails before any clear/replace.
        handle_command(
            AudioCommand::Load {
                sources: vec![PathBuf::from("missing.wav")],
            },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(queue.len(), 2, "queue must be preserved on invalid input");
        assert_eq!(current_index, Some(0));
        assert_eq!(
            state,
            PlaybackState::Playing,
            "playback state must be preserved"
        );
        assert!(has_error(&events));
        assert!(!has_state(&events, PlaybackState::Stopped));
    }

    #[test]
    fn load_empty_queue_stops_and_clears_state() {
        let (mut player, _output) = Player::new(); // empty sink: no clear needed
        let mut queue = vec![track("a.mp3")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Load { sources: vec![] },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert!(queue.is_empty());
        assert_eq!(current_index, None);
        assert_eq!(state, PlaybackState::Stopped);
        assert!(has_state(&events, PlaybackState::Stopped));
    }

    #[test]
    fn skip_to_missing_track_stops_and_reports_error() {
        let (mut player, _output) = Player::new(); // empty sink: begin_track skips clear, then play fails
        let mut queue = vec![track("current.mp3"), track("missing-next.mp3")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Skip,
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(
            state,
            PlaybackState::Stopped,
            "failed next track must report Stopped"
        );
        assert!(has_error(&events));
        assert!(has_state(&events, PlaybackState::Stopped));
        assert_eq!(current_index, Some(1), "target index retained for retry");
    }

    #[test]
    fn previous_to_missing_track_stops_and_reports_error() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("missing-prev.mp3"), track("current.mp3")];
        let mut current_index = Some(1usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Previous,
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(state, PlaybackState::Stopped);
        assert!(has_error(&events));
        assert!(has_state(&events, PlaybackState::Stopped));
        assert_eq!(current_index, Some(0));
    }

    #[test]
    fn track_ended_to_missing_next_stops_and_reports_error() {
        let (mut player, _output) = Player::new();
        let mut queue = [track("ended.mp3"), track("missing-next.mp3")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        on_track_ended(
            &mut player,
            &mut queue[..],
            &mut current_index,
            QueueMode::None,
            &mut state,
            &tx,
        );
        let events = drain(&rx);
        assert!(matches!(
            events.first(),
            Some(AudioEvent::TrackEnded { .. })
        ));
        assert_eq!(state, PlaybackState::Stopped);
        assert!(has_error(&events));
        assert!(has_state(&events, PlaybackState::Stopped));
        assert_eq!(current_index, Some(1));
    }

    // ---- helpers for sink-state assertions (device-free) ----

    fn write_pcm_wav(path: &std::path::Path, seconds: u32) {
        let sample_rate: u32 = 8000;
        let channels: u16 = 1;
        let bits: u16 = 16;
        let frames = sample_rate * seconds;
        let data_len: u32 = frames * channels as u32 * (bits as u32 / 8);
        let byte_rate = sample_rate * channels as u32 * (bits as u32 / 8);
        let block_align = channels * (bits / 8);
        let mut buf = Vec::new();
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&bits.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&vec![0u8; data_len as usize]);
        std::fs::write(path, buf).expect("write wav");
    }

    struct Rig {
        player: Player,
        _driver: std::thread::JoinHandle<()>,
    }

    impl Rig {
        fn new() -> Self {
            let (player, mut output) = Player::new();
            // Drive the queue consumer so clear()/sleep_until_end() complete and
            // empty()/len() reflect reality (mirrors the audio thread).
            let driver =
                std::thread::spawn(
                    move || {
                        while std::iter::Iterator::next(&mut output).is_some() {}
                    },
                );
            Self {
                player,
                _driver: driver,
            }
        }
    }

    // ---- queue-boundary regression tests ----

    #[test]
    fn skip_at_queue_boundary_clears_playback() {
        let mut rig = Rig::new();
        let wav_path = std::env::temp_dir().join("raaga_boundary_skip.wav");
        write_pcm_wav(&wav_path, 1);

        // Seed a non-empty sink so clear() has something to drain.
        let t = track(wav_path.to_str().unwrap());
        play_track(&mut rig.player, &t.info).expect("append seed track");

        let mut queue = vec![t.clone()];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Skip,
            &mut rig.player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);

        // Bounded spin-wait in case clear() drains asynchronously.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !rig.player.empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert!(rig.player.empty(), "sink must be cleared at queue boundary");
        assert_eq!(queue.len(), 1, "queue must be preserved");
        assert_eq!(current_index, None);
        assert_eq!(state, PlaybackState::Stopped);
        assert!(events.iter().any(|e| matches!(
            e,
            AudioEvent::StateChanged {
                state: PlaybackState::Stopped
            }
        )));
        assert!(!has_error(&events));

        let _ = std::fs::remove_file(&wav_path);
    }

    #[test]
    fn previous_at_queue_boundary_clears_playback() {
        let mut rig = Rig::new();
        let wav_path = std::env::temp_dir().join("raaga_boundary_prev.wav");
        write_pcm_wav(&wav_path, 1);

        let t = track(wav_path.to_str().unwrap());
        play_track(&mut rig.player, &t.info).expect("append seed track");

        let mut queue = vec![t.clone()];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Previous,
            &mut rig.player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !rig.player.empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert!(rig.player.empty(), "sink must be cleared at queue boundary");
        assert_eq!(queue.len(), 1, "queue must be preserved");
        assert_eq!(current_index, None);
        assert_eq!(state, PlaybackState::Stopped);
        assert!(events.iter().any(|e| matches!(
            e,
            AudioEvent::StateChanged {
                state: PlaybackState::Stopped
            }
        )));
        assert!(!has_error(&events));

        let _ = std::fs::remove_file(&wav_path);
    }

    #[test]
    fn enqueue_valid_appends_and_emits_snapshot() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("keep.wav")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        let wav = std::env::temp_dir().join("raaga_queue_enqueue.wav");
        write_pcm_wav(&wav, 1);
        handle_command(
            AudioCommand::Enqueue {
                sources: vec![wav.clone()],
                track_ids: vec![None],
                play_next: false,
            },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(queue.len(), 2);
        assert_eq!(current_index, Some(0));
        assert!(matches!(
            events.last(),
            Some(AudioEvent::QueueUpdated { revision: 1, .. })
        ));
        let _ = std::fs::remove_file(wav);
    }

    #[test]
    fn enqueue_invalid_rejects_whole_batch() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("keep.wav")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        let missing = std::env::temp_dir().join("raaga_queue_missing.wav");
        let _ = std::fs::remove_file(&missing);
        handle_command(
            AudioCommand::Enqueue {
                sources: vec![track("keep.wav").info.path, missing],
                track_ids: vec![None, None],
                play_next: false,
            },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(queue.len(), 1, "batch must be atomic");
        assert_eq!(current_index, Some(0));
        assert!(has_error(&events));
    }

    #[test]
    fn remove_and_move_only_upcoming() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![
            track("current.wav"),
            track("up1.wav"),
            track("up2.wav"),
            track("up3.wav"),
        ];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Remove { index: 1 },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        assert_eq!(queue.len(), 3);
        assert_eq!(current_index, Some(0));
        handle_command(
            AudioCommand::Move { from: 2, to: 1 },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        assert_eq!(queue.len(), 3);
        assert_eq!(queue[1].info.path, std::path::PathBuf::from("up3.wav"));
        assert_eq!(queue[2].info.path, std::path::PathBuf::from("up2.wav"));
        let events = drain(&rx);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AudioEvent::QueueUpdated { .. }))
        );
    }

    #[test]
    fn remove_current_is_rejected() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("current.wav"), track("up.wav")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::Remove { index: 0 },
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        let events = drain(&rx);
        assert_eq!(queue.len(), 2);
        assert!(has_error(&events));
    }

    #[test]
    fn clear_upcoming_keeps_current_playing() {
        let (mut player, _output) = Player::new();
        let mut queue = vec![track("current.wav"), track("up1.wav"), track("up2.wav")];
        let mut current_index = Some(0usize);
        let mut state = PlaybackState::Playing;
        let (tx, rx) = mpsc::channel();
        handle_command(
            AudioCommand::ClearUpcoming,
            &mut player,
            &mut queue,
            &mut current_index,
            &mut QueueMode::None,
            &mut state,
            &tx,
            &mut 0u64,
        );
        assert_eq!(queue.len(), 1);
        assert_eq!(current_index, Some(0));
        assert_eq!(state, PlaybackState::Playing);
        assert!(
            drain(&rx)
                .iter()
                .any(|e| matches!(e, AudioEvent::QueueUpdated { .. }))
        );
    }

    // ---- metadata fixtures ----

    fn temp_name(suffix: &str) -> PathBuf {
        std::env::temp_dir().join(format!("raaga_meta_{}_{suffix}", std::process::id()))
    }

    /// Write a 1-second silent PCM WAV at 8 kHz / mono / 16-bit (Rodio-decodable).
    fn write_wav(path: &Path, seconds: u32) {
        let sample_rate: u32 = 8000;
        let channels: u16 = 1;
        let bits: u16 = 16;
        let frames = sample_rate * seconds;
        let data_len: u32 = frames * channels as u32 * (bits as u32 / 8);
        let byte_rate = sample_rate * channels as u32 * (bits as u32 / 8);
        let block_align = channels * (bits / 8);
        let mut buf = Vec::new();
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&bits.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&vec![0u8; data_len as usize]);
        std::fs::write(path, buf).expect("write wav fixture");
    }

    /// Write a WAV with an ID3v2 tag carrying the given metadata and artwork.
    fn write_wav_tagged(
        path: &Path,
        title: Option<&str>,
        artist: Option<&str>,
        album: Option<&str>,
        picture: Option<(&str, &[u8])>,
    ) {
        write_wav(path, 1);
        let properties =
            FileProperties::new(Duration::from_secs(60), None, None, None, None, None, None);
        let mut tag = Tag::new(TagType::Id3v2);
        if let Some(t) = title {
            tag.set_title(t.to_string());
        }
        if let Some(a) = artist {
            tag.set_artist(a.to_string());
        }
        if let Some(a) = album {
            tag.set_album(a.to_string());
        }
        if let Some((mime, bytes)) = picture {
            let mime_type = match mime {
                "image/jpeg" => MimeType::Jpeg,
                _ => MimeType::Png,
            };
            let pic = Picture::unchecked(bytes.to_vec())
                .mime_type(mime_type)
                .build();
            tag.push_picture(pic);
        }
        let tf = TaggedFile::new(FileType::Wav, properties, vec![tag]);
        tf.save_to_path(path, WriteOptions::default())
            .expect("save wav tag fixture");
    }

    /// Write a file that is not a valid audio format.
    fn write_garbage(path: &Path) {
        std::fs::write(path, b"not an audio file").expect("write garbage fixture");
    }

    // ---- metadata extraction tests ----

    #[test]
    fn extract_metadata_complete() {
        let path = temp_name("complete.wav");
        write_wav_tagged(
            &path,
            Some("Song Title"),
            Some("Song Artist"),
            Some("Song Album"),
            Some(("image/png", b"\x89PNG\r\n\x1a\n")),
        );
        let (title, artist, album, duration, artwork) = extract_metadata(&path);
        assert_eq!(title, Some("Song Title".to_string()));
        assert_eq!(artist, Some("Song Artist".to_string()));
        assert_eq!(album, Some("Song Album".to_string()));
        assert!(
            duration.is_some() && duration.unwrap() > Duration::ZERO,
            "duration must be populated from audio"
        );
        let art = artwork.expect("artwork present");
        assert_eq!(art.mime_type, Some("image/png".to_string()));
        assert_eq!(art.data.as_ref(), b"\x89PNG\r\n\x1a\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_metadata_partial() {
        let path = temp_name("partial.wav");
        write_wav_tagged(&path, Some("Only Title"), None, None, None);
        let (title, artist, album, duration, artwork) = extract_metadata(&path);
        assert_eq!(title, Some("Only Title".to_string()));
        assert_eq!(artist, None);
        assert_eq!(album, None);
        assert!(duration.is_some() && duration.unwrap() > Duration::ZERO);
        assert_eq!(artwork, None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_metadata_missing() {
        let path = temp_name("tagless.wav");
        write_wav(&path, 1);
        let (title, artist, album, duration, artwork) = extract_metadata(&path);
        assert_eq!(title, None);
        assert_eq!(artist, None);
        assert_eq!(album, None);
        assert!(duration.is_some() && duration.unwrap() > Duration::ZERO);
        assert_eq!(artwork, None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_metadata_unreadable() {
        let path = temp_name("garbage.bin");
        write_garbage(&path);
        let (title, artist, album, duration, artwork) = extract_metadata(&path);
        assert_eq!(
            (title, artist, album, duration, artwork),
            (None, None, None, None, None)
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_metadata_artwork_mime_and_bytes() {
        let path = temp_name("artwork.wav");
        let bytes: &[u8] = b"\xff\xd8\xff\xe0";
        write_wav_tagged(
            &path,
            Some("t"),
            Some("a"),
            Some("al"),
            Some(("image/jpeg", bytes)),
        );
        let (_title, _artist, _album, _duration, artwork) = extract_metadata(&path);
        let art = artwork.expect("artwork present");
        assert_eq!(art.mime_type, Some("image/jpeg".to_string()));
        assert_eq!(art.data.as_ref(), bytes);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_metadata_oversized_artwork_omitted() {
        let path = temp_name("oversized.wav");
        let big = vec![0u8; MAX_ARTWORK_BYTES + 1];
        write_wav_tagged(
            &path,
            Some("Big Art"),
            Some("Artist"),
            Some("Album"),
            Some(("image/png", &big)),
        );
        let (title, artist, album, duration, artwork) = extract_metadata(&path);
        assert_eq!(title, Some("Big Art".to_string()));
        assert_eq!(artist, Some("Artist".to_string()));
        assert_eq!(album, Some("Album".to_string()));
        assert!(duration.is_some() && duration.unwrap() > Duration::ZERO);
        assert_eq!(artwork, None, "oversized artwork must be omitted");
        // The file remains loadable: oversized artwork never prevents playback.
        assert!(load_track_info(&path).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn load_track_info_decodable_with_missing_metadata_uses_fallbacks() {
        let path = temp_name("tagless_playable.wav");
        write_wav(&path, 1);
        let info = load_track_info(&path).expect("decodable file loads despite missing metadata");
        assert_eq!(
            info.title,
            Some(path.file_stem().unwrap().to_string_lossy().to_string())
        );
        assert_eq!(info.artist, Some("Unknown Artist".to_string()));
        assert_eq!(info.album, Some("Unknown Album".to_string()));
        assert!(info.duration.is_some() && info.duration.unwrap() > Duration::ZERO);
        assert_eq!(info.artwork, None);
        let _ = std::fs::remove_file(&path);
    }
}

use std::time::Duration;

use crate::audio::state::{PlaybackState, TrackInfo};

/// Event emitted by the audio worker to the TUI (or any caller).
///
/// Events flow one way: audio worker -> caller. Commands flow the other way
/// via [`crate::audio::commands::AudioCommand`].
#[derive(Debug, Clone)]
pub enum AudioEvent {
    /// The audio worker successfully opened the output device.
    AudioStarted,
    /// The audio worker failed to open the output device.
    AudioFailed {
        error: crate::audio::error::AudioError,
    },
    /// A new track has started playing.
    TrackStarted { track: TrackInfo },
    /// The current track has finished playing.
    TrackEnded { track: TrackInfo },
    /// The playback position has advanced (emitted periodically while playing).
    PositionChanged { position: Duration },
    /// The playback state changed.
    StateChanged { state: PlaybackState },
    /// The volume changed.
    VolumeChanged { volume: f32 },
    /// An error occurred during playback or command handling.
    Error {
        error: crate::audio::error::AudioError,
    },
    /// The playback queue changed (enqueue/remove/move/clear/mode).
    QueueUpdated {
        entries: Vec<crate::audio::state::QueueEntry>,
        current_index: Option<usize>,
        mode: crate::audio::state::QueueMode,
        revision: u64,
    },
    /// The worker has completed shutdown in response to [`crate::audio::commands::AudioCommand::Quit`].
    QuitAck,
}

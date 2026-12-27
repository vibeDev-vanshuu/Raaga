use std::path::PathBuf;
use std::time::Duration;

use crate::audio::state::{QueueMode, Volume};

/// Command sent from the TUI (or any caller) to the audio worker thread.
///
/// Commands flow one way: caller -> audio worker. State flows back via
/// [`crate::audio::events::AudioEvent`].
#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    /// Replace the queue with the given sources transactionally.
    ///
    /// Every source is validated before the queue is replaced; if any source
    /// fails, the existing queue is left unchanged and an error is emitted.
    ///
    /// Note: the worker consumes this variant, but the TUI does not yet expose
    /// a load action, so it is not constructed by the current UI.
    #[allow(dead_code)]
    Load { sources: Vec<PathBuf> },
    /// Start or resume playback.
    Play,
    /// Pause playback.
    Pause,
    /// Stop playback and reset position while preserving the queue.
    Stop,
    /// Skip to the next track (respects [`QueueMode`]).
    Skip,
    /// Skip to the previous track (respects [`QueueMode`]).
    Previous,
    /// Seek to the absolute position in the current track.
    ///
    /// Consumed by the worker; the TUI issues relative seeks
    /// ([`AudioCommand::SeekRelative`]) until an absolute-seek binding exists.
    #[allow(dead_code)]
    SeekAbsolute(Duration),
    /// Seek relative to the current position. Negative values seek backward.
    SeekRelative(i64),
    /// Set the playback volume.
    Volume(Volume),
    /// Change the queue ordering mode.
    ///
    /// Consumed by the worker; the TUI does not yet expose a mode selector, so
    /// it is not constructed by the current UI.
    #[allow(dead_code)]
    SetQueueMode(QueueMode),
    /// Append sources to the end, or insert after the current track.
    ///
    /// All sources are validated before any insertion; on failure the existing
    /// queue is untouched and an `Error` is emitted.
    Enqueue {
        sources: Vec<PathBuf>,
        track_ids: Vec<Option<crate::library::model::TrackId>>,
        play_next: bool,
    },
    /// Remove an upcoming queue entry. The current entry cannot be removed.
    #[allow(dead_code)]
    Remove { index: usize },
    /// Move an upcoming entry to another upcoming position.
    #[allow(dead_code)]
    Move { from: usize, to: usize },
    /// Remove all entries after the current track, keeping playback intact.
    #[allow(dead_code)]
    ClearUpcoming,
    /// Deterministic shutdown: stop playback and exit the worker.
    Quit,
}

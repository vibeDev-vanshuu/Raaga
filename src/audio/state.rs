use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Current playback state of the audio engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    /// Nothing is playing.
    Stopped,
    /// A track is playing.
    Playing,
    /// Playback is paused.
    Paused,
}

/// Lightweight descriptor of a playable track.
///
/// Used to carry track metadata across the command/event boundary without
/// exposing Rodio types to the rest of the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    /// Filesystem path to the audio file.
    pub path: PathBuf,
    /// Track title, if available.
    pub title: Option<String>,
    /// Artist name, if available.
    pub artist: Option<String>,
    /// Album name, if available.
    pub album: Option<String>,
    /// Total duration, if detectable.
    pub duration: Option<Duration>,
    /// Embedded cover artwork (bytes + mime type), if present.
    pub artwork: Option<CoverArt>,
}

/// Embedded cover artwork extracted from a track's metadata.
///
/// The image data is stored behind an [`Arc`] so that cloning a [`TrackInfo`]
/// or emitting [`crate::audio::events::AudioEvent::TrackStarted`] does not
/// repeatedly copy potentially large artwork buffers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverArt {
    /// Raw image bytes, shared via reference counting.
    pub data: Arc<[u8]>,
    /// MIME type of the image, if known.
    pub mime_type: Option<String>,
}

/// Volume level, validated and clamped to `[0.0, 2.0]`.
///
/// Values below 0.0 are clamped to silence; values above 1.0 allow
/// amplification beyond normal level, up to 2.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume(f32);

impl Volume {
    /// Silence.
    pub const MIN: f32 = 0.0;
    /// Normal, unfiltered volume.
    pub const NORMAL: f32 = 1.0;
    /// Maximum permitted amplification.
    pub const MAX: f32 = 2.0;

    /// Creates a new `Volume`, clamping `value` to `[0.0, 2.0]`.
    ///
    /// Returns [`AudioError::InvalidVolume`] if `value` is NaN or infinite.
    pub fn new(value: f32) -> Result<Self, crate::audio::error::AudioError> {
        if value.is_nan() || value.is_infinite() {
            return Err(crate::audio::error::AudioError::InvalidVolume { value });
        }
        Ok(Self(value.clamp(Self::MIN, Self::MAX)))
    }

    /// Returns the raw f32 volume value.
    pub fn get(self) -> f32 {
        self.0
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self(Self::NORMAL)
    }
}

/// Queue ordering mode.
///
/// Integration point for shuffle and repeat. The actual queue storage and
/// index tracking live in the controller; this enum only describes the
/// ordering rule to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueueMode {
    /// Play tracks in order, stopping at the end.
    #[default]
    None,
    /// Repeat the current track indefinitely.
    #[allow(dead_code)]
    RepeatOne,
    /// Repeat the entire queue when it reaches the end.
    #[allow(dead_code)]
    RepeatAll,
    /// Play tracks in shuffled order.
    #[allow(dead_code)]
    Shuffle,
}

/// A single entry in the playback queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueEntry {
    /// Stable identity of this queue entry, independent of TrackId.
    pub id: u64,
    /// Library id when the source can be mapped to a library track.
    pub track_id: Option<crate::library::model::TrackId>,
    /// Playback metadata for this entry.
    pub info: TrackInfo,
}

/// Read-only queue snapshot owned by the audio worker and mirrored in App.
#[derive(Debug, Clone, Default)]
pub struct QueueState {
    #[allow(dead_code)]
    pub entries: Vec<QueueEntry>,
    #[allow(dead_code)]
    pub current_index: Option<usize>,
    #[allow(dead_code)]
    pub mode: QueueMode,
    #[allow(dead_code)]
    pub revision: u64,
}

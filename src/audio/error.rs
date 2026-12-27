use std::path::PathBuf;
use std::time::Duration;

/// Errors produced by the audio subsystem.
///
/// Every error carries enough context to be reported to the user through the
/// TUI. Errors are never silently swallowed.
#[derive(Debug, Clone)]
pub enum AudioError {
    /// No usable audio output device could be opened.
    DeviceUnavailable {
        /// The underlying Rodio/CPAL error, if available.
        source: Option<String>,
    },
    /// An audio file could not be found.
    TrackNotFound { path: PathBuf },
    /// The file format is not supported by Rodio's decoders.
    UnsupportedFormat { path: PathBuf },
    /// Decoding the file failed even though the format is recognized.
    DecodeFailed { path: PathBuf },
    /// Seeking to the given position failed.
    SeekFailed {
        position: Duration,
        /// The underlying Rodio seek error, if available.
        source: Option<String>,
    },
    /// A volume value outside the valid range was supplied.
    InvalidVolume { value: f32 },
    /// An I/O error occurred while accessing an audio file.
    Io { path: PathBuf, source: String },
    /// A queue operation referenced an invalid or non-upcoming index.
    InvalidQueueIndex { index: usize },
    /// The command/event channel is closed; the audio worker has exited.
    ChannelClosed,
    /// The event channel currently has no event to return (but is still open).
    ChannelEmpty,
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioError::DeviceUnavailable { source } => match source {
                Some(src) => write!(f, "no usable audio output device: {src}"),
                None => write!(f, "no usable audio output device"),
            },
            AudioError::TrackNotFound { path } => {
                write!(f, "track not found: {}", path.display())
            }
            AudioError::UnsupportedFormat { path } => {
                write!(f, "unsupported audio format: {}", path.display())
            }
            AudioError::DecodeFailed { path } => {
                write!(f, "failed to decode: {}", path.display())
            }
            AudioError::SeekFailed { position, source } => match source {
                Some(src) => write!(f, "seek to {:?} failed: {src}", position),
                None => write!(f, "seek to {:?} failed", position),
            },
            AudioError::InvalidVolume { value } => {
                write!(f, "invalid volume: {value} (must be between 0.0 and 2.0)")
            }
            AudioError::Io { path, source } => {
                write!(f, "I/O error accessing {}: {source}", path.display())
            }
            AudioError::InvalidQueueIndex { index } => {
                write!(f, "invalid queue index: {index}")
            }
            AudioError::ChannelClosed => {
                write!(f, "audio worker channel is closed")
            }
            AudioError::ChannelEmpty => write!(f, "no audio event available"),
        }
    }
}

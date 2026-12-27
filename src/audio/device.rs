/// Audio output device selection.
///
/// Currently only the default device is used; this type documents the future
/// integration point for user-selectable audio output devices without
/// requiring changes to the controller interface. Kept as a reserved seam
/// until device selection is implemented.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioDevice {
    /// Use the system default output device.
    #[default]
    Default,
    /// Use a specific named output device (resolved via CPAL).
    Named(&'static str),
}

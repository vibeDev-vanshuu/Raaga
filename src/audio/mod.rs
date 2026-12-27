//! Audio playback subsystem for RAAGA.
//!
//! The audio engine (Rodio 0.23.0) is fully isolated behind this module. The
//! rest of the application never interacts with Rodio directly; it communicates
//! with a background audio worker through [`AudioCommand`] (caller -> worker)
//! and [`AudioEvent`] (worker -> caller).
//!
//! Threading model:
//! - A dedicated worker thread owns the Rodio sink and player. All Rodio calls
//!   happen on this thread.
//! - The TUI thread sends commands and drains events; it never blocks on audio
//!   I/O.
//! - The worker is joined on [`PlaybackController`] drop, guaranteeing
//!   deterministic shutdown and terminal restore.
//!
//! # Module layout
//! - [`error`] — Dedicated audio error types.
//! - [`state`] — `PlaybackState`, `TrackInfo`, `Volume`, `QueueMode`.
//! - [`commands`] — `AudioCommand` enum (TUI -> worker).
//! - [`events`] — `AudioEvent` enum (worker -> TUI).
//! - [`controller`] — `PlaybackController` and the worker loop.
//! - [`device`] — Future audio-device selection seam.
//! - [`visualizer`] — Future visualizer/DSP integration seam.

pub mod commands;
pub mod controller;
pub mod device;
pub mod error;
pub mod events;
pub mod state;
pub mod visualizer;

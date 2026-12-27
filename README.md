# RAAGA

**A new rhythm for music.**

RAAGA is an open-source, terminal-first music ecosystem built with Rust.

The goal is simple: bring the richness of a modern music experience into the terminal — combining local music, streaming integrations, powerful playback controls, real-time visualizers, and a beautiful, customizable interface.

## Vision

RAAGA aims to make the terminal feel like a natural home for music.

- **Terminal-first:** A modern TUI designed around keyboard navigation, with mouse support.
- **Multiple music sources:** Local libraries and integrations with supported streaming services.
- **Personal library:** Artists, albums, tracks, playlists, liked songs, and listening history.
- **Powerful playback:** Queue management, shuffle, repeat, lyrics, and playback controls.
- **Live visualizers:** Real-time audio visualizations with multiple styles and customization.
- **Personalization:** Themes, accent colors, layouts, animations, and configurable shortcuts.
- **Offline support:** Local playback and caching where permitted.
- **Extensible:** A modular foundation for future providers and features.

These are project goals, not claims about features already implemented.

## Technology

- **Language:** Rust
- **Initial platform:** Linux
- **Interface:** Terminal user interface (TUI)

The architecture and dependencies will be selected as development progresses, with reliability, maintainability, and performance as priorities.

## Development Roadmap

1. Rust foundation and error handling.
2. Reliable local playback and library management.
3. Streaming-provider integrations.
4. Search, queues, playlists, lyrics, and related features.
5. Audio engine and visualizers.
6. TUI, themes, layouts, and animations.
7. Cross-platform builds, packaging, and release.
8. Final audit and release-readiness review.

## Project Status

**Early development — not ready for everyday use.**

RAAGA is being built from the ground up. Features will be implemented and tested incrementally.

### Terminal artwork

Embedded album art is decoded off the audio/TUI threads and rendered in the now-playing panel when the terminal is large enough: a 28x14-cell column at 72x23 or larger, or a 20x10-cell column at 56x19 or larger. Small terminals and tracks without embedded artwork omit the column entirely; while artwork is loading (or cannot be decoded), the column shows a placeholder.

Terminal graphics protocols are detected at startup before the alternate screen is entered. tmux/screen and known-problematic terminals fall back to halfblocks; an explicit `RAAGA_ARTWORK_PROTOCOL=auto|kitty|sixel|iterm2|halfblocks` overrides detection, and `RAAGA_ARTWORK=0` disables artwork. Encoded artwork is cached per track/size, and the audio worker is unchanged.

## Contributing

Contribution guidelines will be added as the project takes shape.

## License

A license has not yet been selected.

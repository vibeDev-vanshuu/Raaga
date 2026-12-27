# RAAGA — Agent Instructions

## Project
RAAGA is an open-source, terminal-first music ecosystem built with Rust.

- Linux first; macOS and Windows later.
- Modern, beautiful, keyboard-first TUI with mouse support.
- Local music playback and streaming-provider integrations.
- Extensible architecture without unnecessary complexity.

## Priorities
1. Correctness and reliability.
2. Clean, maintainable code.
3. Good performance and resource efficiency.
4. Visual design and polish.

Never sacrifice reliability for visual features.

## Coding Rules
- Write concise, readable, idiomatic Rust.
- Prefer simple solutions over unnecessary abstractions.
- Avoid bloated files, duplicated logic, and premature optimization.
- Use clear names and helpful comments where needed.
- Keep modules focused and responsibilities well-defined.
- Avoid adding dependencies without a good reason.
- Handle errors properly; do not silently ignore them.
- Never use placeholder implementations as if they were finished features.

## Development Workflow
- Inspect existing code before modifying it.
- Work in small, independently testable tasks.
- Explain significant implementation decisions before making them.
- Do not rewrite working code unnecessarily.
- Do not silently remove existing functionality.
- Never overwrite uncommitted user changes.
- Ask before major architectural changes, destructive operations,
  or introducing significant dependencies.
- Keep documentation updated when behaviour changes.

## Quality Checks
- Run formatting with `cargo fmt`.
- Run tests with `cargo test`.
- Run lint checks with `cargo clippy`.
- Fix warnings and investigate failures.
- Never claim a check passed unless it was actually executed.
- Add tests for important functionality and bug fixes.

## Security and Providers
- Never hardcode API keys, passwords, or tokens.
- Never commit secrets or personal credentials.
- Respect provider APIs, licensing, and terms of service.
- Do not assume a provider supports playback, downloads, or other capabilities.
- Verify external API behaviour before implementing integrations.

## Git Discipline
- Inspect `git status` before making changes.
- Keep changes focused and commits meaningful.
- Never force-push, delete branches, or discard user changes without approval.

## Project Roadmap
1. Rust foundation and error handling.
2. Reliable local playback and library management.
3. Streaming-provider integrations.
4. Search, queues, playlists, lyrics, and related features.
5. Audio engine and visualizers.
6. TUI, themes, layouts, and animations.
7. Cross-platform builds, packaging, and release.
8. Phase 0: final comprehensive audit and release-readiness review.

**Phase 0 must happen after implementation is complete. It is the final phase.**

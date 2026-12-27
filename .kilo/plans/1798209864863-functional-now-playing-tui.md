# RAAGA Milestone Plan: Functional Now-Playing TUI

**Goal:** Transform the minimal single-paragraph screen into a functional music-player TUI with dedicated track-info, playback-progress, and controls areas.

**Plan file:** `.kilo/plans/1798209864863-functional-now-playing-tui.md`

---

## Current state (inspected)

**`src/app.rs`** — Pure, headless-testable `App` holding `playback_state`, `current_track: Option<TrackInfo>`, `position: Option<Duration>`, `volume`, `audio_init_error`, `last_error`. `apply_audio_event` already wires `TrackStarted`/`TrackEnded`/`PositionChanged`/`StateChanged`/`VolumeChanged` from the audio worker into App state. Existing unit tests run without audio hardware. `current_track()` exposes `&TrackInfo` (title/artist/album/duration). `position()` exposes current playback time.

**`src/tui.rs`** — `Tui` handles raw mode/alternate screen/init/restore. `draw`/`handle_events` exist; keybindings (`q/Esc` quit, `space` play/pause, `s` stop, `n/p` next/prev, `+/-` vol, arrows seek) already call App methods. `render` is a single centered `Paragraph` showing state, track **filename only**, volume, position, and errors. No layout, no progress bar, no title/artist/album, no state-aware control labels. Private `format_duration` helper exists.

**`src/audio/state.rs`** — `TrackInfo { path, title, artist, album, duration, artwork }` where `artwork.data` is `Arc<[u8]>` (cheap to clone). `PlaybackState { Stopped, Playing, Paused }`. `Volume` clamped `[0.0, 2.0]`.

**`src/audio/events.rs`** — `AudioEvent::PositionChanged { position }` emitted every 200 ms while playing; `TrackStarted`/`TrackEnded` carry `TrackInfo`.

**`src/audio/controller.rs`** — Worker thread + `AudioCommand` enum preserved unchanged. `load_track_info`/`extract_metadata` are best-effort (decodable file plays even with missing/malformed metadata).

**Architectural issues to work around:**
- `render` is private to `tui.rs`; TestBackend tests must live in `tui.rs`'s `#[cfg(test)] mod tests` to access it.
- `position()` is `Option<Duration>` (None when no track / stopped without track); progress bar must handle missing duration and missing position.
- `TrackInfo.duration` is `Option<Duration>`; duration may be unknown.
- No album-art rendering (explicitly out of scope per constraints).

---

## Technical decisions

1. **Layout (Ratatui `Layout`):** Vertical `Layout` with four constraints:
   - Track info block: `Constraint::Min(0)` — grows with terminal height.
   - Progress block: `Constraint::Length(3)` — time labels + gauge.
   - Controls block: `Constraint::Length(3)` — keybindings + state label.
   - Status/footer block: `Constraint::Length(1)` — audio/init errors, volume.
   Responsive: if `frame.area().height` is below a compact threshold (e.g. 10 rows), collapse to a single-line compact render (track name + state + minimal controls) instead of panicking or overflowing.

2. **Track info panel:** Bordered `Block` titled "Now Playing" containing title / artist / album lines. Fallbacks: title → track filename; artist → "Unknown Artist"; album → "Unknown Album". Missing metadata shown as fallback, never blank. Formatting/fallback logic lives in `tui.rs` (presentation), keeping `App` pure per AGENTS.md.

3. **Progress bar:** `ratatui::widgets::Gauge` with ratio `clamp(position / duration, 0.0, 1.0)` and label `"{current} / {total}"`.
   - Duration known: ratio from `position()` / `current_track().duration`.
   - Duration unknown: ratio `0.0`, label `"{current} / --:--"`.
   - Stopped / no track: label `"--:-- / --:--"`, ratio `0.0`.
   - Updates "smoothly" via existing `PositionChanged` events (200 ms) drained each loop iteration; no new architecture needed.
   - Formatting via existing `format_duration` (`m:ss`).

4. **Controls panel:** Static keyboard shortcut line plus a state-aware action label:
   - `Playing` → "Pause (space)"; `Paused`/`Stopped` → "Play (space)".
   - Fixed shortcuts: `s` stop, `n` next, `p` previous, `←/→` seek, `+/-` volume, `q/Esc` quit.
   - Reflects `app.playback_state()` each frame; no command changes.

5. **Status/footer:** Single line showing `State: {playing|paused|stopped}  Vol: {n}%` and any `audio_init_error` / `last_error` (red-styled if errors exist). Unavailable audio device shown as error text, not a crash.

6. **No new dependencies:** Only `ratatui` (already a dependency). `TestBackend` from `ratatui::backend` for render tests.

7. **No changes to playback behavior, public API, or audio-worker architecture.** App gains no new public commands; UI only reads existing getters.

---

## Files affected

- `src/tui.rs` — rewrite `render` into layout + sub-renderers; add progress gauge, track info panel, state-aware controls, status/footer, compact mode, `#[cfg(test)]` TestBackend render tests.
- `src/app.rs` — likely no changes (existing getters sufficient). If a convenience accessor is desired, add only a read-only helper; prefer none to keep surface minimal.
- `src/audio/*` — no changes.

---

## Risks

| Risk | Mitigation |
|------|------------|
| Gauge ratio out of `[0,1]` panics | Clamp ratio to `0.0..=1.0`; guard division-by-zero when duration is zero/None. |
| Tiny terminal overflows layout | Compact mode below height threshold; `Constraint::Min(0)` prevents negative space. |
| Render test depends on private `render` | Place tests inside `tui.rs` `#[cfg(test)] mod tests`. |
| Progress stalls between ticks | PositionChanged is 200 ms; acceptable for a progress bar. No interpolation needed (keeps simple). |
| Volume >100% (up to 200%) looks odd | Display raw `app.volume() * 100.0` as already done; no clamp in UI. |

---

## Implementation stages (independently verifiable)

### Stage 1 — Layout skeleton + track info panel
Split `render` into a vertical `Layout` with four areas. Add `render_track_info` showing title/artist/album with fallbacks (filename / "Unknown Artist" / "Unknown Album") inside a bordered block titled "Now Playing". Progress/controls/status render placeholder text for now.
- Verification: `cargo test`, `cargo clippy`, `cargo fmt --check`; manual render doesn't panic; track title/artist/album visible when set.

### Stage 2 — Progress bar with time labels
Add `render_progress`: Gauge + `"{current} / {total}"` label. Handle known duration, unknown duration (`--:--`), stopped/no-track (`--:-- / --:--`). Reuse `format_duration`.
- Verification: `cargo test`; progress reflects `position()`/`duration`; unknown duration renders `--:--` without panic.

### Stage 3 — State-aware controls panel
Add `render_controls`: state-aware play/pause label + fixed shortcut line (stop/next/prev/seek/volume/quit). Label reads `app.playback_state()`.
- Verification: label says "Pause" when Playing, "Play" when Paused/Stopped; shortcuts listed.

### Stage 4 — Status/footer + errors + responsive compact mode
Add `render_status`: `State: X Vol: Y%` plus error lines. Add compact mode for terminals below height threshold (single-line track + state + controls). Errors styled distinctly.
- Verification: errors visible when `audio_init_error`/`last_error` set; small terminal renders compact without panic.

### Stage 5 — Tests + full validation
Add TestBackend render tests in `tui.rs`: renders track info, progress bar, controls, unknown-duration, stopped/no-track, error states, compact mode. Add any needed App-level tests. Run `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy --all-targets` — all must pass.

---

## Validation

- `cargo fmt --check` — clean
- `cargo check` — clean
- `cargo test` — all pass (existing App tests + new TUI render tests)
- `cargo clippy --all-targets` — clean, no new warnings
- No commits or pushes (per milestone constraint)

---

## Open questions (none blocking)

None — all required design decisions resolved. Proceed to implementation when ready; switch to an implementation-capable agent to edit files.

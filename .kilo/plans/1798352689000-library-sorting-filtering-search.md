# Plan: Phase 5 Stage 1 — Queue Architecture

## Goal
Reliable queue with add/remove/reorder/clear-upcoming, repeat/shuffle, safe failures, queue screen. Preserve PlaybackController/worker ownership.

## Ownership
- Audio worker is authoritative for playback queue: ordered `Vec<QueueEntry>`, current index, mode, shuffled order, revision.
- App holds a read-only UI snapshot (`QueueState`) updated only from worker events.
- Commands go through one mpsc channel to worker; commands are serialized, so order is preserved.
- UI never mutates playback queue directly. Snapshot divergence is possible only transiently and is corrected on next event.

## Data model
- `QueueEntry { track_id: Option<TrackId>, info: TrackInfo }` (add optional TrackId to TrackInfo or wrapper).
- `QueueState { entries, current_index, mode, revision }`.
- App keeps `last_error`, `queue_revision`.

## Commands/events
- New commands: `Enqueue { sources, play_next }`, `Remove { index }`, `Move { from, to }`, `ClearUpcoming`, `SetQueueMode(mode)`.
- `Load` remains replace-all. `Enqueue` appends/play-next without replacing current.
- New event: `QueueUpdated { entries, current_index, mode, revision }` plus existing `TrackStarted`/`StateChanged`/`Error`.
- Include revision/index in `TrackStarted`/end events to correlate.

## Behavior rules
- Enqueue: validate all sources first; any failure rejects entire batch atomically, preserves queue, emits `Error` + `QueueUpdated`.
- Remove/move only upcoming entries (index > current); reject current/invalid with `Error`; current playback untouched.
- Clear upcoming removes entries after current; current keeps playing.
- Next: advance per mode (None stop, RepeatOne repeat, RepeatAll wrap, Shuffle next in order). Previous: restart current if >3s, else previous; stop if none.
- Shuffle: deterministic order derived from entry order/hash (no new dep); mode change recomputes order if needed.
- Failed load mid-batch: no partial insertion.
- TrackId resolution: entries carry library TrackId when known; playback resolves via current library and falls back to path only if id absent. Stale id after rescan -> error, never wrong track.

## App/UI changes
- App: add `QueueState`, queue actions (`queue_enqueue`, `queue_remove`, `queue_move`, `queue_clear_upcoming`, `queue_set_mode`), drain/apply `QueueUpdated`.
- TUI: render Queue screen (already exists) with current/upcoming, scroll, empty state; keys: d remove, u/d move, c clear upcoming, m mode, n/p next/prev, space play/pause.
- Keep playback shortcuts global; queue-specific keys only on Queue screen.

## Edge cases
- Empty queue stop/prev/no-op.
- Removing last upcoming.
- Reorder to same index.
- Enqueue while paused (play_next=false) vs play_next=true.
- Rescan/library replacement: entries with stale ids rejected; path fallback only when valid.
- Device unavailable: commands still emit errors and queue unchanged.

## Test plan
- Worker unit tests: enqueue append/play-next, atomic reject on one bad source, remove/move/clear upcoming, modes, stop boundaries, failed load preserves queue/events.
- App tests: queue snapshot update, actions, stale TrackId, no playback regression.
- UI tests: queue render empty/current/narrow, key dispatch no conflict.
- Run fmt/check/test/clippy --all-targets -- -D warnings/build.

## Implementation stages
1. QueueEntry/QueueState + commands/events + worker queue ops + tests.
2. App queue snapshot/actions + event sync.
3. Queue screen UI + keyboard.
4. Repeat/shuffle edge cases and failure rollback.
5. Full regression suite.

## Out of scope
Persistence, providers, playlists, unrelated UI, new dependencies.
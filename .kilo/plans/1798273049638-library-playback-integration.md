# RAAGA Phase 4 — Stage 2: App Playback Integration Plan

## Goal
Integrate `LibraryBrowser` selections with existing `App` playback state without changing the audio worker's ownership of playback.

## Verified existing capabilities
- `AudioCommand::Load { sources: Vec<PathBuf> }` replaces the queue transactionally; invalid/unsupported files leave the current queue untouched and emit `AudioEvent::Error`.
- `AudioCommand::Play/Pause/Stop/Skip/Previous`, `SeekRelative`, `Volume`, `SetQueueMode`, `Quit`.
- `PlaybackController::send` forwards commands; events flow back via `AudioEvent`.
- `App::audio_load_paths`, `audio_toggle_play_pause`, `audio_skip`, etc. already exist; `last_error` surfaces failures.
- `LibraryTrack.path: PathBuf` resolves directly to a filesystem path. No separate ID→path mapping table exists.
- `TrackInfo` (audio state) is separate from `LibraryTrack`; conversion happens in worker on load.

## Required App state/API changes
- Add `library_browser: LibraryBrowser` field to `App` (guarded by existing scan state).
- Add `App` methods:
  - `library_play_selected(&mut self)` — resolve selected `SectionItem` to path(s), validate existence, call `audio_load_paths`, then `audio_send(Play)`. On validation failure, set `last_error`, leave playback untouched.
  - `library_play_album(&mut self, album_id)` — collect tracks where `album_id == Some(id)`, sort by `(disc_number, track_number, title)`, load paths.
  - `library_play_artist(&mut self, artist_id)` — collect tracks where `artist_ids.contains(artist_id)`, sort by album then track number.
  - `library_enqueue_selected` — DEFERRED (see below).
- Do not add queue append; existing worker has no append command.

## Command/event flow
1. User triggers play on library selection.
2. `App` resolves `LibraryBrowser::selected_item()` → `SectionItem`.
3. For a track: `vec![track.path]`. For album/artist: collect + sort paths.
4. Validate all paths exist and are files; if any missing, set `last_error`, abort (playback preserved).
5. Call `audio_load_paths(paths)` (Load transactional) then `audio_send(Play)`.
6. Worker emits `TrackStarted`/`StateChanged`; `App::drain_audio_events` updates `current_track`/`playback_state`.

## Queue semantics
- Playing a selection REPLACES the current queue (Load semantics). This matches existing `audio_load_paths`.
- No append support in worker; defer append to a future stage or add `AudioCommand::Enqueue` (smallest extension) only if needed. Recommend deferring to keep Stage 2 minimal.

## Error handling
- Missing file / unsupported format: validate before sending; if validation passes but worker fails, `AudioEvent::Error` → `last_error`. Queue untouched due to Load transactionality.
- Never mutate `Library` on playback failure.
- Preserve playback on failed validation (no Load sent).

## Stale selection prevention
- `LibraryBrowser` stores indices into `Library.tracks`. After a rescan, indices may shift. Mitigation: resolve by `TrackId` at play time (look up track by id in current library) rather than trusting cached index. If not found, set `last_error`, abort.

## File-by-file plan
1. `src/app.rs`: add `library_browser` field, init in `App::new`, add `library_play_selected`/`library_play_album`/`library_play_artist` methods, wire `selected_item`/`TrackId` resolution.
2. `src/library/browse.rs`: add `selected_item()` and `selected_track_id()` accessors; add `tracks_for_album`/`tracks_for_artist` helpers returning sorted `Vec<usize>`/`TrackId`.
3. `src/tui.rs`: bind Enter on library screen to `library_play_selected`; 1–4 sections already; show `last_error`.
4. Tests: add App tests for play-selected, album/artist ordering, missing-file preservation, stale-id handling.

## Regression tests
- Playing a track replaces queue and emits TrackStarted.
- Missing file sets last_error and does not change playback_state.
- Album playback order by disc/track number.
- Stale TrackId after rescan does not play wrong track.

## Risks / unresolved
- Audio worker Load transactionality must be confirmed for multi-file partial failures (verify in controller.rs).
- Whether Play should auto-start after Load (worker behavior) — confirm.
- TrackInfo vs LibraryTrack field mapping for Now Playing display.
- Append genuinely unsupported; deferred.
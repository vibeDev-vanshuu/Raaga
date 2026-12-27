# RAAGA Phase 4 — Library Experience (Implementation Plan)

## 1. Existing architecture and reusable functionality (verified from source)

### Application state — `src/app.rs`
- `Screen` enum: `Home, Library, Search, Queue, Playlists, NowPlaying` (default `NowPlaying`). `navigate()`/`back()`/`current_screen()` with a 50-entry history cap. `screen` and `nav_history` carry `#[allow(dead_code)]`; `screen` is already read by `tui.rs` to special-case the Library screen.
- `App` owns `library: Library` (public), `scan_state`, `scan_warnings`, `scan_handle`, `scan_rx`, `scan_folders`. Methods: `start_scan()`, `cancel_scan()`, `drain_scan_events()` (non-blocking `try_recv`), `set_scan_folders()`, `library()`, `scan_state()`, `scan_warnings()`. `Drop` cancels+joins the scan worker.
- Audio integration: `App` owns a `PlaybackController`; `audio_load_paths(vec![])` sends `AudioCommand::Load { sources }` which **replaces the audio queue transactionally** (validates all sources, or none). Playback starts at queue index 0. There is **no** append/add-to-queue command. Commands: Play/Pause/Stop/Skip/Previous/SeekRelative/SeekAbsolute/Volume/SetQueueMode/Quit. Events flow back via `AudioEvent` (TrackStarted, TrackEnded, PositionChanged, StateChanged, VolumeChanged, Error, ...).
- `audio_load_paths()` on a missing/invalid file records `last_error()` and leaves the queue unchanged.

### Library data model — `src/library/model.rs`
- `LibraryTrack { id: TrackId, path, title: Option<String>, artist_ids: Vec<ArtistId>, album_id: Option<AlbumId>, duration: Option<Duration>, date_added, file_mtime, file_size }`.
- `Artist { id: ArtistId, name: String }`, `Album { id: AlbumId, title, artist_id: Option<ArtistId>, year: Option<u32>, artwork_path: Option<PathBuf> }`, `Library { tracks, artists, albums, folders: Vec<PathBuf>, version }`.
- **No** `track_number`/`disc_number` on `LibraryTrack`. **No** folder→tracks mapping (folders is just a `Vec<PathBuf>`; grouping must be derived from `LibraryTrack.path` vs `Library.folders` at render time).
- `TrackInfo` (audio/state.rs) has a single `artist: Option<String>` — not `Vec`. Converting `LibraryTrack` → `TrackInfo` requires resolving `artist_ids` to names and collapsing to one string.

### Scanner — `src/library/scan.rs`
- `Scanner::spawn(sources, existing)` runs a background thread, returns `(ScannerHandle, Receiver<ScanEvent>)`.
- `ScanEvent`: `Started`, `Progress{scanned, found}`, `TrackFound(LibraryTrack)`, `Warning(String)`, `Done{total, found, library}`, `Cancelled`, `Failed{error}`.
- Reuses `TrackId` for unchanged files (mtime+size), allocates new IDs for new files, drops deleted files, dedupes paths, skips hidden files/symlinks, warns on unreadable folders and malformed metadata (non-fatal).
- Scanner populates `artist_ids` (single artist) and `album_id` (by title+first-artist). Does **not** populate `track_number`/`disc_number` and does **not** extract embedded artwork.

### TUI — `src/tui.rs`
- `handle_events()` global keys: q/Esc=quit, space=play/pause, s=stop, n=next, p=prev, +=vol up, -=vol down, l=start scan, c=cancel scan, Right/Left=seek. All other `Char` keys ignored.
- `render()`: compact mode if height < 10; if `screen == Library` → `render_library()` (counts + scan status + empty guidance + 3 warnings); otherwise the 4-panel now-playing layout.
- Reusable components in `src/ui/components.rs`: `panel_block()`, `metadata_line()`, `empty_state()`. Theme roles in `src/theme.rs`: TextPrimary/Secondary/Muted, Accent, AccentSecondary, Error, SelectionBg/Fg, Border, Surface, SurfaceAlt.

### Event loop — `src/main.rs`
- Each loop iteration: `ensure_artwork`, `poll_artwork`, `draw`, `handle_events`, `drain_audio_events`, `drain_scan_events`, `poll_artwork`. CLI audio files are loaded via `audio_load_paths()`; only directory args become scan folders (fallback `~/Music`).

## 2. Current limitations and confirmed gaps

### Data model gaps (blockers for correct browsing)
1. `LibraryTrack` lacks `track_number`/`disc_number` → album track lists cannot be ordered correctly. Scanner does not populate them from Lofty `Properties`.
2. `LibraryTrack.artist_ids` → `TrackInfo.artist` (single String) collapse needed; multiple artists join with ", ".
3. No folder→tracks mapping stored; must be derived by longest folder-prefix match on `LibraryTrack.path` vs `Library.folders`.
4. `Album.artwork_path` is always `None` (scanner never extracts embedded artwork) → album artwork in browse views unavailable without scanner changes or lazy extraction.

### UI gaps
5. Only a stats-only Library screen exists. No All Tracks / Artists / Albums / Folders lists, no selection, no scrolling, no detail views, no sorting/filtering.
6. `screen`/`nav_history` are dead-code-allowed; navigation keys for library sections don't exist.
7. No list/table component, no selected-row styling.
8. No "play selected track/album/artist" integration — `audio_load_paths()` replaces the queue (play is possible; append/add-to-queue is NOT supported by the audio worker).

### Keyboard gaps
9. No library navigation bindings; `l`/`c` are scan-only.

## 3. Proposed user experience and navigation flow

**Entry:** From Now Playing, press `l` to scan (if not already), then navigate to the Library screen. The Library screen opens on the **All Tracks** section.

**Sections (switchable within Library):** All Tracks → Artists → Albums → Folders.

**List behavior:** Each section renders a scrollable list. A highlighted row uses `SelectionBg`/`SelectionFg`. `j`/`k`/`Up`/`Down` move selection; the view scrolls to keep the selection visible.

**Opening:**
- Enter on a **track** → play that track (`audio_load_paths(vec![path])`, replacing the queue and starting playback; returns to Now Playing or stays in Library — recommend staying in Library and letting playback continue in background).
- Enter on an **artist** → open artist detail (shows that artist's tracks).
- Enter on an **album** → open album detail (shows that album's tracks, ordered by track number).
- Enter on a **folder** → open folder detail (shows that folder's tracks).
- `h` / Backspace / Esc → go back (clear detail, return to section picker). From the section picker, Esc → return to previous screen (`App::back()`).

**Play-all:** `P` (shift-p) in an artist/album/folder detail plays every track in that collection (replaces queue, plays first).

**Sorting:** `S` (shift-s) cycles the sort field (title → artist → album → duration → date added) within the current section. Defaults: All Tracks=date added desc, Artists=name, Albums=name, Folders=path.

**Filtering:** `/` toggles a filter input focused on the current list (filter matches title/artist/album case-insensitively). Enter/Esc exits filter focus. Filter text input is handled only when the Library screen is active and filter is focused.

**Empty states:** `empty_state("No tracks", theme)` style guidance when a section/detail has no items; "No music scanned. Press 'l' to scan." when the whole library is empty.

**Visuals:** One bordered panel per section/detail; minimal borders; section header above the list; scan status line kept from the existing `render_library`.

## 4. Proposed data/state changes

### `src/library/model.rs` (data)
- Add `track_number: Option<u32>` and `disc_number: Option<u32>` to `LibraryTrack`. (Verify Lofty `Properties::track_number()`/`disc_number()` exist in 0.26.0 before implementing.)
- Keep everything else unchanged. Do NOT add persistence.

### `src/library/browse.rs` (NEW — browsing logic, no Ratatui dependency)
- `LibrarySection { AllTracks, Artists, Albums, Folders }`
- `SortBy { Title, Artist, Album, Duration, DateAdded }`
- `LibraryContext { Artist(ArtistId), Album(AlbumId), Folder(PathBuf) }` — `None` = section picker list.
- `LibraryBrowser { view: LibrarySection, context: Option<LibraryContext>, selection: usize, scroll: usize, filter: String, sort: SortBy, filter_focused: bool }`
- Pure methods:
  - `section_items(&self, library: &Library) -> Vec<SectionItem>` — the list rows for the current view/context (tracks, artists, albums, or folders).
  - `filtered_and_sorted(...)`, `selected_item()`, `select_next()`, `select_previous()`, `scroll_to_selection()`, `toggle_filter_focus()`, `filter_push_char(c)`, `filter_backspace()`, `cycle_sort()`.
  - `tracks_for_context(context, library) -> Vec<&LibraryTrack>` (artist/album/folder filtering).
  - `artist_name(library, &[ArtistId]) -> String` (join with ", ", "Unknown Artist" if empty).
  - `group_tracks_by_folder(library) -> Vec<(PathBuf, Vec<&LibraryTrack>)>` (longest folder-prefix match).
- `SectionItem` enum: `Track(usize index into library.tracks)`, `Artist(ArtistId)`, `Album(AlbumId)`, `Folder(PathBuf)`. With derived display text and secondary text.

### `src/app.rs` (state + playback integration)
- Add `browser: LibraryBrowser` field.
- `library_track_to_track_info(&self, track: &LibraryTrack) -> TrackInfo` — resolves artist names, album title, duration; `artwork: None`.
- `play_selected_track(&mut self)` — `audio_load_paths(vec![selected_track.path])`.
- `play_selected_collection(&mut self)` — for artist/album/folder detail: collect paths of all tracks in context, `audio_load_paths(paths)`.
- `set_filter_focus`, filter char/backspace handlers delegating to `browser`.
- Keep `library`, `scan_*` unchanged.

### `src/tui.rs` (rendering + input)
- `render_library()`: section header + list + detail context + scan status + empty state + warnings (reuse existing structure).
- `render_track_list()`, `render_artist_list()`, `render_album_list()`, `render_folder_list()` — share one `render_list_rows()` helper taking `Vec<SectionItem>` + selection index.
- Selected row: `theme.style(Role::TextPrimary, Some(Role::SelectionBg), Modifier::BOLD)`; unselected: `theme.fg(Role::TextSecondary)`.
- `handle_events()`: when `screen == Library`, handle library keys first (`j`/`k`/`Up`/`Down`/`Enter`/`h`/`Backspace`/Esc/`1`-`4`/`P`/`S`/`/` + filter input chars), then fall through to global playback keys.
- Compact mode (height < 10): keep now-playing compact; Library screen in compact mode shows a single-line summary (reuse existing style).

## 5. File-by-file implementation plan

| File | Changes |
|------|---------|
| `src/library/model.rs` | Add `track_number`, `disc_number` to `LibraryTrack`. |
| `src/library/browse.rs` | NEW: `LibraryBrowser`, `LibrarySection`, `SortBy`, `LibraryContext`, `SectionItem`, pure browse logic + tests. |
| `src/library/scan.rs` | Populate `track_number`/`disc_number` from Lofty `Properties` in `extract_metadata` (verify API names first). |
| `src/app.rs` | Add `browser` field + playback integration methods (`play_selected_track`, `play_selected_collection`, `library_track_to_track_info`, filter handling). |
| `src/tui.rs` | Library list/detail rendering, selected-row styling, library keyboard handling in `handle_events`. |
| `src/main.rs` | No change expected (scan/events already wired). |
| `src/ui/components.rs` | No change (reuse `panel_block`, `metadata_line`, `empty_state`); inline list rows in `tui.rs` to avoid a component framework. |
| `src/theme.rs` | No change (existing `SelectionBg`/`SelectionFg` roles suffice). |

## 6. Keyboard shortcut proposal (Library screen only; no conflicts with global playback keys)

| Key | Action (in Library screen) |
|-----|----------------------------|
| `j` / `Down` | Select next row |
| `k` / `Up` | Select previous row |
| `Enter` | Play selected track; or open artist/album/folder detail |
| `h` / `Backspace` / `Esc` | Back (clear detail → section picker → previous screen) |
| `1` | All Tracks section |
| `2` | Artists section |
| `3` | Albums section |
| `4` | Folders section |
| `P` (shift-p) | Play all tracks in current detail (artist/album/folder) |
| `S` (shift-s) | Cycle sort field (title→artist→album→duration→date added) |
| `/` | Toggle filter input focus on current list |
| `Char c` (filter focused) | Append to filter text |
| `Backspace` (filter focused) | Remove last filter char |
| `Enter`/`Esc` (filter focused) | Exit filter focus |

Global playback keys (space, n, p, s, +, -, Right, Left) remain active in the Library screen.

## 7. Testing strategy

All tests run without an audio device (use `App::new()` directly; `audio_load_paths` with no controller records errors, doesn't panic).

### `src/library/browse.rs` (pure, no terminal)
- `section_items_all_tracks_returns_all_tracks`
- `section_items_artists_returns_unique_artists_with_counts`
- `section_items_albums_returns_unique_albums`
- `section_items_folders_groups_by_folder`
- `select_next_wraps_or_clamps`, `select_previous`
- `scroll_to_selection_keeps_selection_visible`
- `filter_matches_case_insensitive_title_artist_album`
- `sort_by_title_artist_album_duration_date`
- `artist_name_joins_multiple_artists`, `artist_name_unknown_when_empty`
- `filter_focus_toggle`, `filter_push_char_backspace`
- Empty library → empty items, no panic on selection.

### `src/app.rs`
- `play_selected_track_loads_single_path` (controller present or not; asserts `audio_load_paths` behavior / error recorded when no controller).
- `play_selected_collection_loads_all_tracks_of_album`
- `library_track_to_track_info_resolves_artist_names`

### `src/tui.rs` (buffer tests via TestBackend)
- `library_screen_renders_counts_and_empty_state`
- `library_screen_renders_track_list_with_selection_highlight`
- `library_screen_renders_artist_album_folder_sections`
- `library_screen_renders_detail_context_header`
- `library_compact_mode_does_not_panic`
- Existing now-playing tests must still pass (142 currently).

## 8. Implementation stages (ordered by dependency)

### Stage 1 — Model + browse logic (no UI)
- Add `track_number`/`disc_number` to `LibraryTrack`; verify Lofty API names; populate in `scan.rs` `extract_metadata`.
- Create `src/library/browse.rs` with `LibraryBrowser` + pure logic; unit tests.
- **Acceptance:** `cargo test` passes; browse logic produces correct items/sort/filter for a hand-built `Library`.

### Stage 2 — App playback integration
- Add `browser: LibraryBrowser` to `App`; `library_track_to_track_info`; `play_selected_track`; `play_selected_collection`; filter char/backspace.
- **Acceptance:** `cargo test`; play methods call `audio_load_paths` with correct paths; no controller = error recorded, no panic.

### Stage 3 — TUI rendering + keyboard
- Rewrite `render_library()` with sections, lists, detail context, selected-row styling, empty states.
- Add library keys to `handle_events()` (scoped to Library screen); fall-through to global playback keys.
- **Acceptance:** `cargo test` (incl. new buffer tests); `cargo clippy -D warnings`; `cargo fmt --check`; manual render at 120×40, 80×24, 40×12, 30×6.

### Stage 4 — Polish + validation
- Compact-mode Library summary line; section header styling; warning display in library.
- Run full test suite, clippy, fmt.

## 9. Risks and unresolved decisions

1. **Lofty `track_number`/`disc_number` API names** — must verify `Properties::track_number()`/`disc_number()` exist in lofty 0.26.0 before Stage 1. Fallback: omit fields and order albums by path/title.
2. **Album artwork in browse views** — `Album.artwork_path` is always `None`; scanner doesn't extract embedded artwork. Phase 4 shows placeholder/music-note in library lists; artwork appears only in Now Playing during playback. Lazy extraction on album select is a future enhancement (not Phase 4).
3. **Add-to-queue not supported** — audio worker only has `Load` (replace). "Play selected" replaces the queue and starts playback. True append (add-to-queue without interrupting) requires a new `AudioCommand` — explicitly out of scope for Phase 4.
4. **Filter text input** — requires capturing `Char`/`Backspace` in `handle_events` when filter-focused. Scoped to Library screen so global keys are unaffected.
5. **Selection persistence across section switches** — `selection` resets per section (simplest). Could remember per-section scroll; deferred.
6. **`Screen::Search`/`Queue`/`Playlists`** exist but are unimplemented; Phase 4 does not touch them.

## Verdict on scope
Everything above stays within Phase 4 constraints: no persistence, no providers, no playlists, no lyrics, no visualizers, no new themes, no settings, no new dependencies. Changes confined to `library/`, `app.rs`, `tui.rs`, and (optionally minimal) `scan.rs` field population.
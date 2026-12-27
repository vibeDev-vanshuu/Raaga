# Plan: Phase 4 Stage 3 — Library Browsing & Navigation

## Goal
Improve library browsing/navigation without changing playback, scanning, or theme architecture.

## Current behavior and gaps
- `LibraryBrowser` (src/library/browse.rs) already supports sections, context drill-down, selection, scroll, filter, sort.
- UI only renders a basic Library screen with counts; no section list, empty states beyond "no music".
- No keyboard bindings for section switching/back navigation in tui.rs.
- Selection/back behavior and narrow-terminal responsiveness not explicitly handled.

## Proposed changes
1. UI rendering (`src/tui.rs::render_library`, `src/ui/components.rs`):
   - Section tabs/header: All Tracks / Artists / Albums / Folders.
   - Section item list with primary/secondary text and selection highlight.
   - Empty states per section/context.
   - Compact/narrow layout fallback (stacked or truncated).
2. App state (`src/app.rs`):
   - Add helpers to switch section, enter selected entity context, go back, play selected/album/artist.
   - Preserve selection reset rules already in browser.
3. Keyboard (`src/tui.rs::handle_events`):
   - Tab/Shift+Tab or 1-4: switch sections.
   - Enter: drill into artist/album/folder or play track.
   - Backspace/Esc (in library): go back one context; if root, exit library.
   - j/k or arrows: move selection.
   - /: filter, sort key: cycle sort.
   - Avoid playback keys conflict: keep space/s/n/p for playback globally.

## Keyboard design
- Global playback: space, s, n, p, +/-, arrows seek.
- Library-only: Tab sections, Enter drill/play, Backspace back, / filter, o sort.
- Esc: back if in context else quit app (existing behavior).

## Tests needed
- Section switching resets/retains selection appropriately.
- Drill-down and back navigation context correctness.
- Empty states for each section.
- Narrow terminal render does not panic.
- Key handling doesn't trigger playback when typing filter.

## Risks
- Esc conflict between quit and back; resolve by context.
- Filter input capturing letters; disable global shortcuts while filter focused.
- Keep no new deps, no persistence.

## Validation
- cargo fmt, check, test, clippy --all-targets -- -D warnings, build.
# RAAGA — Visual Language & Component System

## Status
Plan only. No source modified. Ready for implementation.

## Goal
Evolve RAAGA's Now Playing TUI from functional to polished: a coherent, minimal, elegant visual identity built on the existing Midnight theme foundation, with reusable components, a typography hierarchy, consistent spacing/layout, and robust text overflow handling. Preserve the Midnight palette, playback/artwork/lifecycle behavior, and NoColor/ANSI support.

---

## 1. Current UI architecture assessment

- `src/tui.rs`: single `render()` splits the frame vertically into track info (`Min(0)`), progress (`Length 3`), controls (`Length 3`), status (`Length 1`). Compact (`<10` rows) → single-line `render_compact`. Each panel uses `theme.panel_block(title)` (bordered `Block`, surface bg, border color, `TextSecondary` title). Text built from raw `Span`/`Line`/`Paragraph`. No truncation — ratatui clips at panel bounds.
- `src/theme.rs`: Midnight `Palette` (18 RGB roles, unchanged), `ResolvedPalette`, `Role`, `ColorMode` (Truecolor/Ansi256/Ansi16/NoColor), `detect_color_mode()`/`detect_color_mode_from_env()`, `panel_block` helper, style helpers `fg`/`bg`/`style`.
- `src/app.rs`: `App` holds playback/track/position/volume/errors/artwork engine; `AppAction = Quit|None`. Rendering-independent.
- `src/artwork.rs`: `ArtworkEngine`, `ArtTarget` (LARGE 28x14, SMALL 20x10), `art_target()` bucket selection (large ≥72x23, small ≥56x19), picker detection, halfblocks fallback.
- `src/main.rs`: constructs theme, `Tui`, runs draw/event loop.

---

## 2. Identified visual and structural problems

1. **No component abstraction** — every panel is a standalone inline `render_*`; nothing reusable across future screens (Library, Search, Queue, Playlists, Settings).
2. **No typography hierarchy** — raw `Span`s with hardcoded labels ("Title: ", "Artist: ", "Album: "); no heading/label/value/muted/status distinction.
3. **Magic spacing values scattered** — `Length(3)`, `Length(1)`, `Min(0)`, `COMPACT_HEIGHT=10` in `render()`; no centralized padding/gutter rules.
4. **Primitive text handling** — `track_lines` builds full untruncated strings; long titles/artists/albums silently clipped by ratatui; compact mode builds one long line also clipped; no consistent truncation/ellipsis, no multi-width-aware truncation.
5. **Visual clutter** — `panel_block` draws a full bordered box around every panel (plus borders on progress/controls/status); feels like a generic dashboard, not a designed music UI.
6. **No empty states, no selection indicators, no section headings** as components.
7. **`controls_hint` preset strings with manual width math** — fragile, not extensible.

---

## 3. Proposed typography hierarchy (terminal capabilities only)

No arbitrary fonts; differentiate via `BOLD` modifier, color role, symbol prefix, and capitalization.
- `Heading` — section title: `TextSecondary` + `BOLD`. One per section.
- `Title` — track title: `TextPrimary` + `BOLD`.
- `MetadataLabel` — "Title:"/"Artist:"/"Album:": `TextMuted` + `BOLD`.
- `MetadataValue` — artist/album text: `TextSecondary`.
- `Body` — secondary info: `TextSecondary`.
- `Muted` — labels/placeholders/"No artwork": `TextMuted`.
- `Status` — playback state: `TextPrimary` or `Accent`.
- `Hint` — controls/keyboard shortcuts: `TextSecondary`.
- `Error` — `Error` role; `Success`/`Warning` reserved for future.
- `Selection` — `SelectionBg` + `SelectionFg` for future lists.

Symbols used sparingly, never for decoration alone: ▶/‖/■ (playback), ♪ (artwork placeholder), ←/→ (seek).

---

## 4. Proposed spacing & layout rules

Centralize in `src/ui/layout.rs`:
- Fixed row lengths: progress 3, controls 3, status 1 (keep current); track info `Min(0)`.
- `COMPACT_HEIGHT = 10` (keep).
- Horizontal inner padding: 1 cell (block border already provides 1); content starts after border.
- Artwork column: reserved width LARGE 28 / SMALL 20, adjacent to text; hidden below bucket minima (≥72x23 / ≥56x19).
- Minimum usable sizes: artwork hidden < 72x23 / < 56x19; compact < 10 rows; no rendering below ~20x5 (tests cover).
- No arbitrary spacing values in render code; all from constants.
- Flexible for future screens: vertical stack of sections; each section = optional `Heading` + content lines.

**Decision (no approval needed):** reduce border clutter — keep one bordered container where it adds structure, use borderless `section_header` + `metadata_line` inside panels instead of a bordered box per panel. Progress/controls/status keep minimal blocks to avoid a large visual change in one step.

---

## 5. Proposed reusable components

Small, practical, stateless functions — not a framework. Each takes `&ResolvedPalette` + data and returns `Line`/`Block`/`Paragraph` or renders directly.

- `panel_block(title, theme)` — keep existing (bordered `Block`, surface bg).
- `section_header(title, theme)` → `Line` (no border) for in-panel headings.
- `metadata_line(label, value, theme)` → `Line`: muted `BOLD` label + secondary value.
- `track_info_lines(app, theme)` → `Vec<Line>` (refactor `track_lines`).
- `progress_gauge(app, theme)` → keeps Gauge/paragraph logic.
- `controls_hint(play_label, width)` → keep existing preset logic.
- `status_line(app, theme)` → keep existing span logic.
- `empty_state(message, theme)` → centered placeholder `Paragraph`.
- `error_line(message, theme)` → error-colored `Line`.
- `selection_row(text, selected, theme)` → `Line` with `SelectionBg`/`SelectionFg` when selected (future lists).
- `divider(theme)` → horizontal rule `Line`.

**Why necessary:** each eliminates duplication and gives future screens a consistent visual language without a heavy component framework.

---

## 6. Text overflow & truncation strategy

New `src/ui/text.rs`:
- `truncate(text: &str, width: usize) -> String`: respects multi-width cell width (ratatui `Line::width`/`cell_width`), appends ellipsis "…" only when it fits (verify total display width ≤ width); returns original if it fits.
- Apply ellipsis truncation to track title, artist, album in `track_info_lines` where info loss matters.
- Apply to status line errors (1 row) — truncate long errors with ellipsis.
- Ratatui default clipping remains acceptable fallback; explicit truncation preferred for metadata.
- Tests: exact boundary, multi-width glyphs, ellipsis fits, no truncation when short.

---

## 7. Suggested file structure

- `src/theme.rs` — unchanged (palette, roles, resolution, detection).
- `src/ui/mod.rs` — new, re-exports layout/components/text.
- `src/ui/layout.rs` — new, spacing/layout constants.
- `src/ui/components.rs` — new, pure component functions.
- `src/ui/text.rs` — new, truncation + width helpers.
- `src/tui.rs` — refactor `render`/`render_*` to use ui components; reduce border clutter; apply truncation to metadata/status. Keep artwork adjacency and compact behavior.
- `src/main.rs` — unchanged.
- `src/app.rs` — unchanged.
- `src/artwork.rs` — unchanged.

---

## 8. Exact files that would need modification

- `src/ui/layout.rs` (new)
- `src/ui/mod.rs` (new)
- `src/ui/components.rs` (new)
- `src/ui/text.rs` (new)
- `src/tui.rs` (refactor)

No changes to `theme.rs`, `app.rs`, `artwork.rs`, `main.rs`.

---

## 9. Phased implementation sequence

- **Phase 1:** Extract layout constants (`src/ui/layout.rs`) — no visual change.
- **Phase 2:** Add text truncation utility (`src/ui/text.rs`) + unit tests.
- **Phase 3:** Add reusable components (`src/ui/components.rs`).
- **Phase 4:** Refactor `src/tui.rs` to use components; reduce border clutter; apply truncation to metadata/status.
- **Phase 5:** Tests + full validation (fmt, check, clippy `-D warnings`, test, PTY smoke 120×40 & 70×24).

---

## 10. Tests required per phase

- Phase 1: none (const extraction); existing tests must still pass.
- Phase 2: truncation exact-boundary, multi-width glyphs, ellipsis-fits, no-truncation-when-short.
- Phase 3: component rendering tests (block border/title, section header text, `metadata_line` label/value styles, `empty_state` centered, `error_line` color).
- Phase 4: existing tui tests must pass unchanged (artwork adjacency cell (29,1), compact mode, artwork buckets); new layout test asserting panels don't overlap and compact still renders.
- Phase 5: full validation suite.

---

## 11. Potential risks & compatibility concerns

- Reducing borders changes visual appearance (intended) but existing tests assert specific cell positions (e.g. `artwork_column_is_adjacent_to_text` cell (29,1) == "T", artwork column rects). Refactor must preserve artwork column geometry and adjacency.
- Truncation must not break artwork adjacency test or introduce ellipsis where tests expect full strings.
- No new dependencies; Ratatui only.
- Preserve Midnight palette RGB values — no changes to `Theme::midnight()`.
- Preserve NoColor/ANSI detection behavior.
- Compact layout (<10 rows) must remain functional.

---

## Open decisions (marked for implementation-time confirmation)

- Exact degree of border reduction: one outer container + borderless inner sections vs. keeping all four panels bordered. Recommended: reduce to one outer border where structure is needed, borderless inner sections for readability.
- Ellipsis character: "…" (verify cell width is 1); fallback to "..." if multi-width.

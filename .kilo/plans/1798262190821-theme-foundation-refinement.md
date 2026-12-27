# RAAGA — Theme Foundation Refinement

**Status:** Plan only. No source modified, no commits/pushes. Research and planning complete; ready for implementation.

**Goal:** Refactor the Midnight theme foundation (already implemented) to (1) auto-detect terminal colour capability instead of hardcoding Truecolor, (2) contrast-test resolved palettes in all three colour modes without changing the approved palette, (3) support the simplest possible runtime palette swap on `Tui`, and (4) audit text overflow across panels. Preserve the Midnight palette, visual identity, and TUI layout; add no dependencies.

---

## Current state findings

### `src/theme.rs`
- `ThemeId { Midnight }`, `ThemeMode { Dark, Light }`, `Palette` (18 RGB roles), `Theme::midnight()` with the approved hex values.
- `Theme::resolve(ColorMode) -> ResolvedPalette` maps every RGB role to `ratatui::style::Color` (Truecolor `Rgb`, Ansi256 `Indexed`, Ansi16 named/bright).
- `ResolvedPalette` exposes `color(role)`, `fg(role)`, `bg(role)`, `style(fg, bg, modifiers)`, `panel_block(title)`.
- `ColorMode` is constructed manually; there is **no detection** from environment/terminal.
- `Role`, `ThemeMode`, and `ColorMode` variants are `#[allow(dead_code)]` because only `Midnight`/`Truecolor` are used.
- Tests: palette values, WCAG AA on truecolor RGB palette, ANSI mapping structure, style helpers, ANSI256 ramp lookup. No resolved-colour contrast per mode; no env detection.

### `src/main.rs`
- `main()` hardcodes `Theme::midnight().resolve(ColorMode::Truecolor)` (line 27) and passes it to `Tui::with_theme`.
- No `COLORTERM`/`TERM`/`NO_COLOR`/`RAAGA_COLOR_MODE` reading. Follows the same env-var style as `src/artwork.rs` (`std::env::var`, `var_os`) but that logic does not exist here yet.

### `src/tui.rs`
- `Tui { terminal, theme: ResolvedPalette, raw_mode, alternate_screen }`; `theme` is set once in `Tui::with_theme` and read on every `draw` via `render(frame, app, &self.theme)`.
- **No runtime palette update mechanism** — no setter/getter; replacing the palette requires reconstructing `Tui`.
- `track_lines` emits full title/artist/album strings with no truncation.
- `render_status` builds one long `Line` (state + volume + errors); on a 1-row panel at narrow width it is horizontally clipped.
- `render_compact` builds one long status line; clipped on very narrow terminals.
- `controls_hint` shortens by `chars().count()` (Unicode scalar count), not display cell width; multi-width glyphs (`←/→`, `▶`, `‖`, `■`, `♪`) are counted as 1 cell, so the hint can exceed `inner_width` and be clipped at the border — a latent width-math bug.
- Ratatui `Paragraph`/`Line` clip at area bounds; text does **not** cross panel borders (no border-crossing bug observed), but long content is silently truncated on narrow terminals — visual incompleteness, not a panic.
- Tests render at (80,24),(40,10),(20,5),(120,40) with short strings only; no long-title/long-error/narrow-overflow cases.

### `Cargo.toml`
- Dependencies: `ratatui = "0.30.2"`, `rodio`, `lofty`, `ratatui-image`, `image`. No colour-detection or CLI/env parsing crate; none to be added.

---

## Proposed implementation steps (in order)

1. **Add colour-mode detection in `src/theme.rs`.**
   - Add `pub fn detect_color_mode() -> ColorMode` with precedence:
     1. `RAAGA_COLOR_MODE` env override (`truecolor`/`ansi256`/`ansi16`, case-insensitive; invalid → ignore and fall through).
     2. `NO_COLOR` set (non-empty) → `Ansi16` (conservative no-new-modes mapping; see decision 1).
     3. `COLORTERM` contains `truecolor` or `24bit` → `Truecolor`.
     4. `TERM` ends with `-256color` → `Ansi256`.
     5. Otherwise → `Ansi16`.
   - Keep `ColorMode::Truecolor/Ansi256/Ansi16`; do not add a `Monochrome` variant unless approved (decision 1).
   - Follow `src/artwork.rs` env-reading style (`std::env::var`, `var_os`).

2. **Wire detection into `src/main.rs`.**
   - Replace hardcoded `ColorMode::Truecolor` with `ColorMode::detect_color_mode()`; palette stays `Theme::midnight()`.

3. **Add post-conversion contrast tests in `src/theme.rs`.**
   - Resolve `Theme::midnight()` in all three modes.
   - For each mode, compute contrast of resolved text roles vs resolved `bg`/`surface` (convert `Indexed` back to RGB via the existing `ansi256_rgb`/`ANSI16_RGB` tables).
   - Assert essential minimums per mode (e.g. `text_primary` ≥ 4.5 vs `bg` in Truecolor; relaxed but documented floors in Ansi256/Ansi16 where quantization limits).
   - Do **not** alter any `Palette` hex value; surface quantization shortfalls as test assertions/comments, not silent palette edits.

4. **Add the simplest runtime palette update on `Tui` in `src/tui.rs`.**
   - Add `pub fn set_theme(&mut self, theme: ResolvedPalette)` that swaps `self.theme`; next `draw` uses it. No manager, registry, config, or settings abstraction.
   - `draw` already reads `self.theme` each frame, so no render-path change needed.

5. **Text overflow audit + minimal fix.**
   - Add TUI buffer tests rendering long title/artist/album (60+ chars), long error messages, and Unicode text at widths 20/40/60/80; assert no panic and assert text stays inside block bounds (verify ratatui clipping, no border crossing).
   - Fix `controls_hint` width math to use display/cell width (ratatui `width()`/cell semantics) and account for the 2 border columns, instead of `chars().count()`.
   - Defer ellipsis/truncation polish to a later decision (audit only this milestone; see decision 4).

6. **Verify.**
   - `cargo fmt --check`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
   - PTY smoke at `120x40` and `70x24` (no panic, intentional colours).

---

## Files likely to change

- `src/theme.rs` — `detect_color_mode()`, post-conversion contrast tests.
- `src/main.rs` — call detection instead of hardcoded Truecolor.
- `src/tui.rs` — `Tui::set_theme`, `controls_hint` width fix, overflow audit tests.

Not changing: `Cargo.toml` (no new deps), `src/app.rs` (theme stays out of `App`), `src/artwork.rs`.

---

## Tests to add or update

In `src/theme.rs`:
- `detect_color_mode_respects_env_overrides` (monkeypatch via `std::env::set_var`/`remove_var` or accept an optional env source for testability — keep it simple: set/unset env in test, restore after).
- `resolved_contrast_per_colour_mode` — text-role contrast vs bg/surface in Truecolor/Ansi256/Ansi16 with per-mode minimums.
- `midnight_palette_unchanged_after_conversion` — re-assert all 18 RGB hex values still match the approved palette (guard against silent edits).

In `src/tui.rs`:
- `long_title_artist_album_do_not_panic_or_cross_border` at narrow widths.
- `status_line_with_long_error_stays_in_bounds` at narrow width.
- `controls_hint_respects_cell_width_and_border_columns` — verify hint length ≤ `inner_width` for each preset.
- Update `render_buffer` helper if needed to keep using `Theme::midnight().resolve(ColorMode::Truecolor)` (default unchanged).

---

## Risks and compatibility concerns

- **ANSI quantization contrast loss:** Ansi16/Ansi256 cannot reproduce all Midnight hues; some roles (muted, secondary, progress track vs fill) may drop below WCAG targets. These are degraded-mode expectations; tests must document, not silently "fix" by altering the palette.
- **`NO_COLOR` → `Ansi16` still emits colour codes:** Strict NO_COLOR means no colour at all; mapping to Ansi16 is a conservative compromise avoiding a new `Monochrome` mode. Flagged for approval.
- **`TERM` heuristic unreliability:** `TERM=xterm` on a truecolor terminal yields Ansi16 (degraded but readable); the `RAAGA_COLOR_MODE` override lets users correct it.
- **No persistence:** `set_theme` applies only for the process lifetime; no config file/save (out of scope, by design).
- **Multi-width glyph width math:** `controls_hint` must use display cell width, not `chars().count()`; ratatui's `CellWidth`/`str_width` helpers are already available transitively.
- **Clipping vs wrapping:** Ratatui clips long single lines at area bounds; audit tests must distinguish "clipped but within border" (acceptable) from "crosses border" (bug).

---

## Decisions needing your approval before implementation

1. **`NO_COLOR` handling:** Map to `Ansi16` (conservative, no new mode) vs add a `Monochrome`/`NoColor` mode vs treat as error? Recommendation: `Ansi16`.
2. **`RAAGA_COLOR_MODE` override values/precedence:** Accept `truecolor`/`ansi256`/`ansi16`, checked before auto-detection, invalid values ignored? Recommendation: yes, override first, invalid ignored.
3. **Contrast-test strictness in Ansi16/Ansi256:** Hard-fail below threshold vs relaxed floor + documented shortfalls? Recommendation: assert `text_primary` ≥ 4.5 vs `bg` in all modes; relaxed/documented floor for muted/secondary in Ansi16/256.
4. **Scope of text-overflow fix:** Audit + `controls_hint` cell-width fix only this milestone; defer ellipsis/truncation polish? Recommendation: yes.
5. **Runtime palette API:** `Tui::set_theme(ResolvedPalette)` by value, no getter, no persistence? Recommendation: yes.

---

## Validation plan

- `cargo fmt --check` clean.
- `cargo check` clean.
- `cargo clippy --all-targets -- -D warnings` clean.
- `cargo test` all pass (existing 87 + new detection/contrast/overflow tests).
- PTY smoke at `120x40` and `70x24`: exit 0, no `panic`, colours render.

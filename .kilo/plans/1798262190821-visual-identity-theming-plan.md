# RAAGA — Visual Identity & Theming Foundation

**Status:** Implemented. `src/theme.rs` created; `src/tui.rs` and `src/main.rs` refactored to consume the Midnight theme; `cargo fmt --check`, `cargo check`, `cargo test` (87 passed), `cargo clippy --all-targets -- -D warnings`, and PTY smoke at `120x40`/`70x24` all green.

**Goal:** Give RAAGA a cohesive, premium, music-first terminal visual identity and a maintainable theming foundation that can support future layouts, features, light/dark modes, and optional artwork-derived accents without redesigning the audio or artwork pipelines.

**Design constraints:** Preserve the current Rust + Ratatui architecture and behavior; prefer simple, readable code; no new dependencies in the foundation; do not redesign playback, artwork decoding/encoding, or the audio worker; do not build a large UI framework.

---

## 1. Visual identity and design principles

### Recommended personality: “late-session listening”

RAAGA should feel like a carefully designed desktop music player that happens to live in a terminal: warm, intimate, precise, and calm. Think of a high-end audio app’s dark UI — soft surfaces, one warm energetic accent, restrained status color, and typography that carries the hierarchy — rather than a developer dashboard with boxes everywhere.

This fits RAAGA’s name and positioning: a music ecosystem, not a generic TUI. The identity should feel atmospheric and human, while remaining keyboard-first and terminal-native.

### Design principles

1. **Music first, chrome second.** The track, artwork, and playback state own attention. Panels, borders, and hints recede.
2. **One signature accent, reserved.** Use a single warm accent for energy, action, and brand moments. Teal is secondary/information. Semantic colors are for status only. This fits a music player’s need for a clear “play/energy” cue without rainbow noise.
3. **Depth through surfaces and borders, not shadows or gradients.** Terminal color/background steps create elevation; gradients are unnecessary and often muddy in 16/256-color terminals.
4. **Typography and alignment do the heavy lifting.** Bold, case, spacing, and alignment create hierarchy; color is an accent to that, not the sole signal.
5. **Terminal-native.** Use Unicode/icons with graceful ASCII fallbacks. Album artwork is the one raster/visual exception; do not pretend every terminal can display rich graphics.
6. **Calm and reliable.** No flashing, no unnecessary animation, no layout shift when artwork loads. Motion, if ever added, must respect terminal capability and user preference.
7. **Adaptive by default.** The default theme must be excellent in truecolor, 256-color, and 16-color terminals, dark and light, and across sizes. Important information never depends on color alone.
8. **Customizable without complexity.** Theme authors change semantic roles, not every widget. Defaults stay coherent.

### Signature elements (proposal)

- A restrained `RAAGA` wordmark/brand mark, used in the compact header/status context and future headers; not a full-screen banner.
- A warm amber accent as the “energy/play” color, with teal as a calm secondary for information and future visualizers.
- Album artwork presented as a fixed, centered art column (existing 28x14 / 20x10 buckets) inside the Now Playing panel; optional framing later, not a nested border in the foundation.
- A consistent glyph language: play/pause/stop, note, prev/next, seek, volume, warning/error/success. Glyphs are complemented by words or markers.
- Flat, rounded panel surfaces with low-contrast borders; focused panels get a focus border/marker.

### Explicitly out of scope for the foundation

Gradients, random accent colors, color-only status, a widget framework, animations by default, changes to the audio engine or artwork pipeline, and irreversible redesigns of the current now-playing layout.

---

## 2. Colour philosophy and default palette

### Philosophy

- **Dark-first, light-ready.** The default is a deep, blue-tinted dark surface with warm text. A light theme must be a first-class built-in later, not an afterthought.
- **Low-chrome surfaces.** Background is the canvas; panels use a slightly lighter surface; raised/selection states use a still-lighter surface. Borders are quiet; focus is explicit.
- **One accent.** Amber/amber-gold signals energy, play/brand, and focus. Teal is secondary/information. Do not introduce a third decorative hue.
- **Semantic color is reserved.** Success, warning, and error appear only for their meanings, always with text/icons so they are not color-only.
- **No pure black/white as the default.** Pure black can feel harsh and pure white can glare; use deep tinted darks and off-whites. High-contrast theme may use true black/white for accessibility.
- **Contrast first.** Text meets WCAG AA targets; large/UI components meet the lower target. Muted text is for non-essential metadata only.

### Default dark theme: “Midnight”

| Role | Hex | Used for | Notes |
|---|---|---|---|
| `bg` | `#0B0E13` | Application canvas | Deep blue-black, not pure black |
| `surface` | `#121824` | Panels/cards | One step above canvas |
| `surface_alt` | `#182030` | Raised rows, selection base, hover | Subtle elevation |
| `border` | `#26313F` | Default panel borders | Quiet separation |
| `border_focus` | `#F2B45C` | Focused panel/active control | Accent used sparingly |
| `text_primary` | `#E8ECF2` | Titles, primary values, key content | High contrast |
| `text_secondary` | `#A6B0BF` | Artist/album, labels/values, secondary copy | Readable secondary |
| `text_muted` | `#7C8798` | Metadata labels, hints, placeholders | Non-essential only |
| `accent` | `#F2B45C` | Brand/play energy, focus, active progress | Signature warm accent |
| `accent_secondary` | `#56C2B0` | Teal info, future visualizer accents | Calm secondary |
| `success` | `#7ED491` | Success states | With icon/text |
| `warning` | `#F0C66B` | Warnings | With icon/text |
| `error` | `#F07C86` | Errors/failure | With icon/text; current errors already include words |
| `selection_bg` | `#223047` | Selected list/row background | Plus marker/bold, not color alone |
| `selection_fg` | `#F5F7FA` | Text on selection | High contrast |
| `progress_track` | `#1B2432` | Progress track/background | Distinct from border |
| `progress_fill` | `#F2B45C` | Progress fill | Accent; may use secondary later |

Contrast: text/semantic roles are intended to clear WCAG AA (4.5:1) against `bg`/`surface`; UI accents/graphics target 3:1. Exact ratios must be asserted by tests. The accent is not used for essential body text unless a contrast test passes. `text_muted` is for non-essential metadata/hints, so it should never carry the only explanation of an error or state.

### Other built-in themes (proposal)

- **Daybreak (light):** warm paper background (`#F6F2EA`), off-white surfaces (`#FFFDF8`), dark warm text (`#20262C`), dark amber accent (`#B86A2C`), teal secondary (`#2C7A70`), muted text (`#6E767E`), error/warning darkened for contrast. Full values belong in code/theme data, not prose.
- **Contrast (high-contrast):** near-black canvas (`#000000`), white text, yellow accent (`#FFD700`), cyan secondary (`#00FFFF`), green/red semantic colors, gray borders, explicit selection background. Designed for accessibility and 16-color fallback testing.

Color use rules:

- Primary text for titles/values; secondary for artist/album/supporting copy; muted for labels/hints/placeholders.
- Accent for brand/energy/focus/active progress; not for every interactive element.
- Secondary teal for informational highlights and future visualizers, not status errors.
- Success/warning/error only with a visible word/icon; do not encode state by hue alone.
- Selection uses background plus a marker (`›` or similar) and bold/primary text.
- Borders distinguish panels; focus border/marker shows active context. Avoid colored borders around every panel.

---

## 3. Typography

Terminal fonts are monospace; RAAGA cannot control the user’s font. Hierarchy must come from weight, case, color, spacing, and alignment. Use bold for emphasis, dim/secondary colors for supporting text, and avoid italic (font support/synthesis varies) and underline except for future link-like affordances.

| Level | Recommended treatment | Why it fits RAAGA |
|---|---|---|
| Application identity | `RAAGA` wordmark, bold, accent or secondary; small, one line; optional glyph mark | Creates a calm brand signature without a banner |
| Track title | Bold, primary text, single line, ellipsis/truncation; dominant | The song is the center of attention |
| Artist / album | Regular, secondary text; labels muted; values aligned | Supports the title without competing |
| Section headings | Bold, title case (uppercase only for small labels/breadcrumbs), secondary/muted; panel titles live in borders | Gives structure without loud headings |
| Metadata | Muted labels, primary/secondary values; consistent label column; monospace alignment | Feels like a precise music player’s details |
| Playback status | Icon + word (`▶ playing`, `‖ paused`, `■ stopped`); icon accent optional, word readable | State is clear without color alone |
| Secondary hints | Muted/dim; key glyphs bold/accent, descriptions muted; only where useful | Keeps shortcuts available but secondary |
| Errors/warnings | Error/warning color plus explicit word/icon and message | Accessibility and clarity |

Unicode/icon fallback:

- Define a `GlyphSet` with Unicode and ASCII variants, selected at startup or by override. Examples: `▶/>`, `‖/||`, `■/#`, `♪/*`, `←/<`, `→/>`, `+/-`, `!/!`, `✕/x`, `✓/v`.
- Detect likely UTF-8 via environment/locale and terminal capability heuristics; provide an explicit override and safe fallback. Do not panic when glyphs are missing.
- Preserve current symbols (`♪`, `▶`, `‖`, `■`, `←/→`) where they work; add fallbacks rather than replacing them abruptly.
- No icon-only controls: every meaningful action/state has a text label or marker.

---

## 4. Spacing and layout language

### Spacing scale (terminal cells)

- `0`: no padding/gap.
- `1`: default panel inner padding (horizontal and, for text panels, vertical), compact separation.
- `2`: optional generous padding on wide screens/future layouts; not the default.
- Keep the existing vertical rhythm: Now Playing (flexible), Progress (3 rows), Controls (3 rows), Status (1 row). Do not add a global header that consumes rows before the art/metadata is established.
- Panel inner padding: 1 column horizontally for text/borders; 1 row vertically for text panels. Gauges/controls may use 0 vertical padding to preserve the 3-row panels. Art column keeps its fixed 28x14 / 20x10 target and centered box.
- Gaps between panels: borders already separate them; add a blank row only when height allows (e.g., tall terminals/future layouts), not by default. Preserve compact mode (`height < 10`) unchanged.

### Borders, surfaces, separators

- Rounded borders by default (`BorderType::Rounded`) with plain/ASCII fallback; low-contrast border color; focused panel uses focus border/marker.
- One border per panel; avoid nested boxes around the artwork initially. The artwork remains a fixed column inside Now Playing; framing can be a later visual refinement.
- Elevation through `bg` → `surface` → `surface_alt`; no simulated shadows or gradients.
- Use borders and spacing as separators, not horizontal rule characters throughout.

### Reusable patterns

- **Panel:** bordered block, title in the border, 1-cell inner padding, consistent title case, muted border, focus state when applicable.
- **List/selected row (future):** marker (`›`/space), selection background/surface, bold title, secondary metadata; not color-only. Keep rows aligned and predictable.
- **Progress:** 3-row panel; accent fill, `progress_track` background, time labels in primary/secondary; consider a custom bar or styled `Gauge` so the fill/track/label are explicit. Keep the current 3-row height and responsive behavior.
- **Status:** left state/volume; right-side error/hint on wide screens; collapse to left on narrow. Prefix errors with `error:`/icon; never truncate the only error explanation. Current error text already includes words, which should be preserved.
- **Empty/loading/placeholder:** deterministic placeholder (music note + “No artwork”) in the fixed art box; no layout shift when artwork arrives (already fixed). Empty states should explain what to do/key hint where relevant.
- **Alignment:** metadata left-aligned; artwork fixed; center only the artwork/placeholder and gauge label where appropriate. Avoid mixed center/left noise.

### Responsive behavior

- Preserve current breakpoints and behavior: compact below 10 rows; artwork 28x14 at >=72x23, 20x10 at >=56x19, otherwise no column; existing small-terminal fallback.
- Narrow widths: reduce horizontal padding/hints first, prioritize title/artist/controls/status, truncate non-essential metadata, keep essential status visible. Reuse/progressively improve the existing `controls_hint` presets.
- Short heights: compact single-line view; artwork omitted; no clipping of essential status.
- Wide screens: optional 2-cell padding/gaps and right-aligned hints; do not let the panel become a sparse dashboard.
- Test matrix: 120x40, 80x24, 70x24, 60x20, 40x12, 20x5; with/without artwork, loading, failed artwork, no track, errors, and compact. Preserve the no-layout-shift guarantee and artwork buckets.

---

## 5. Theme architecture

### Principles

- **Semantic roles, not raw colors in components.** Components ask for `text_primary`, `accent`, `border_focus`, etc.; the theme resolves them to terminal colors.
- **Data-driven and small.** A `Theme`/`Palette` of roles plus style helpers. No per-widget theme subclasses, CSS-like cascade, or widget framework.
- **Presentation concern.** The audio engine, artwork worker, and app state should not depend on theme internals. `Tui`/rendering owns the active theme; future settings can hold a theme id.

### Proposed model (start with one `src/theme.rs`)

```rust
pub enum ThemeId { Midnight, Daybreak, Contrast }

pub struct Theme {
    pub id: ThemeId,
    pub mode: ThemeMode, // Dark or Light
    pub palette: Palette, // semantic RGB roles
}

pub struct Palette {
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface_alt: Rgb,
    pub border: Rgb,
    pub border_focus: Rgb,
    pub text_primary: Rgb,
    pub text_secondary: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub accent_secondary: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
    pub selection_bg: Rgb,
    pub selection_fg: Rgb,
    pub progress_track: Rgb,
    pub progress_fill: Rgb,
}

pub enum ColorMode { Truecolor, Ansi256, Ansi16 }

pub struct ResolvedPalette {
    // same roles as ratatui::style::Color
}

impl Theme {
    pub fn resolve(&self, mode: ColorMode) -> ResolvedPalette;
    pub fn style(&self, role: Role, modifiers: Modifier) -> Style;
}
```

- Use `ratatui::style::{Color, Modifier, Style}`; no new dependencies.
- `Theme` stores RGB (or a small `Rgb` type) for custom-theme authoring; `resolve` maps to `Color::Rgb`, `Color::Indexed`, or ANSI named colors by `ColorMode`.
- Keep one file initially; split into `palette`/`color_mode`/`builtins` only if it exceeds roughly 500 lines or tests demand it.
- Built-ins: `Midnight` default, `Daybreak` light, `Contrast` high-contrast. Maybe a legacy/terminal theme only if testing shows a need; color-mode mapping covers most 16-color cases.
- Roles should cover every current use: background/surface/border/focus, primary/secondary/muted text, accent/secondary, semantic statuses, selection, progress track/fill. Add future roles (visualizer, lyric, selected row) only when features exist.

### Ownership and propagation

- Recommended: `Tui` owns the active `Theme`/`ResolvedPalette`; `Tui::draw(app)` passes it to `render`; `main` constructs/selects it before the loop. `App` remains state/playback/artwork ownership. This keeps presentation out of app logic and avoids threading theme changes through audio events.
- Alternative if future settings/command handling need theme state: store `ThemeId` in a small settings/config object and let `Tui` resolve it; do not put theme color logic in `App`.
- Render functions currently take `&App`; add `&ResolvedTheme` (or have `Tui` pass it). Replace hardcoded `Color::Red`, `DarkGray`, and default styles with role-based helpers. Keep layout logic separate from color choices.
- Theme changes: immediate swap and redraw is the foundation. Future settings/command can set the active theme; the next draw applies it. Animated transitions are optional later and must not affect audio/artwork workers. No terminal reset is required for a theme swap.
- Custom themes (later): a user file format (TOML/JSON) with named roles/hex values and optional overrides; parse/validate at startup or load; unknown/malformed input produces a clear error and falls back to the default (or refuses to start with a actionable message, decided by UX). No new dependency in the foundation; if a parser is added later, justify it (e.g., a TOML/JSON crate) and keep it optional.
- Validation: required roles present; hex/color parse; duplicate/unknown keys policy; contrast checks for text/UI roles; fallback theme on invalid custom input; no panics; warnings surfaced in status/log where appropriate.
- Tests: palette completeness, contrast ratios for built-ins, role/style resolution, truecolor/256/16 mapping, light/dark rendering via `TestBackend`, theme-switch redraw, invalid/unknown theme fallback, and regression tests that existing layout/artwork behavior is unchanged.

### Avoiding over-abstraction

Use semantic roles and a few helpers (`text`, `muted`, `accent`, `panel_block`, `selected`, `progress`) rather than a full styling DSL. Let components use ratatui widgets directly. A theme should answer “what color/weight is this?”, not dictate layout.

---

## 6. Adaptive artwork-colour strategy (optional, future)

- **Default:** the static Midnight accent. Artwork-derived accents are opt-in (setting/env/flag) and never required for a good experience.
- **Extraction:** after artwork decode (reusing the existing artwork pipeline), downscale to a small image (e.g., <=64x64), composite transparency over the theme background, and quantize (median cut or a small k-means) to 3–5 clusters. Choose a candidate with sufficient pixel coverage, saturation, and usable luminance; avoid near-neutral/black/white-dominant colors. Use a perceptual color space (OKLab/HSL) and contrast checks against `bg`, `surface`, and text roles.
- **Use:** derive only an accent (artwork frame/focus, maybe progress/play emphasis), not the background/text palette. Keep text/background from the base theme to guarantee readability. If the accent is used for text, require 4.5:1; for UI/graphics, 3:1; otherwise adjust lightness/hue or fall back to the base accent.
- **Fallback:** extraction failure, too-small artwork, insufficient contrast, ambiguous palette, or user toggle off → base accent. Never let adaptive color block loading or cause unreadable text.
- **Integration:** compute off the UI thread (artwork worker or a small task), cache per track/target, update on track/artwork change, restore base accent when no artwork/failure. Do not redesign the artwork pipeline; add a color extraction step to the existing decoded/encoded flow.
- **Risks:** busy/gradient art, skin/neutral tones, accent clashing with album art or the brand, and color-blind users. Keep semantic/status colors fixed and always pair color with text/icons. Provide a preview/reset and make the feature optional.

---

## 7. Terminal compatibility and accessibility

### Color

- Detect/choose `ColorMode`: truecolor when `COLORTERM=truecolor`/`24bit` or reliable terminal metadata; 256-color for `256color` terms; 16-color otherwise. Provide overrides (e.g., `RAAGA_COLOR_MODE`) and a safe fallback; heuristics can be wrong, so explicit override and degradation matter.
- Resolve RGB theme roles per mode: truecolor `Color::Rgb`; 256 curated/nearest `Color::Indexed`; 16 ANSI named/bright colors. Preserve semantic roles; accept a flatter 16-color look. Do not rely on the terminal to guess in a way that breaks contrast.
- Important information never depends on color: state words, icons/markers, error/warning text, selection markers, focus indicators. Test with color simulated/removed where practical.

### Glyphs/UTF-8

- Provide Unicode and ASCII glyph sets; detect/override UTF-8 support; use plain/ASCII borders and progress glyphs when needed. Preserve current symbols and add fallbacks.
- Test `LC_ALL=C`/`TERM=dumb`-like environments and narrow/short terminals for panics or broken layout.

### Accessibility

- Target WCAG AA for text (4.5:1) and UI components (3:1) for built-in themes; assert in tests. Do not use muted text for essential errors/states.
- High-contrast theme and a 16-color mode; no animation by default; future animation must respect a reduced-motion preference/terminal capability.
- Keep keyboard-first behavior and mouse support (if/when added) consistent with focus/selection indicators.
- Document limitations (tmux/graphics, color capabilities) and provide env overrides.

### Performance

- Resolve/construct styles once per theme/frame as appropriate; avoid per-cell allocation or repeated color mapping. Theme swaps should be cheap and redraw normally. Artwork/audio performance must not regress.

---

## 8. Phased implementation sequence

Each phase is small, independently testable, and leaves the build/tests green. No audio-engine or artwork-pipeline redesign.

1. **Proposal/approval (this plan).** Confirm visual direction, default palette, theme ownership, and the first task. No code.
2. **Theme foundation + default Midnight.** Add `src/theme.rs` with the semantic palette, built-in Midnight, color-mode resolution (start truecolor/ANSI mapping), style helpers, and contrast tests. Refactor current `tui.rs` rendering to use roles; preserve layout, artwork buckets, compact mode, and behavior. Add TUI/theme regression tests and PTY/manual checks at 120x40/70x24. **This is the recommended first implementation task.**
3. **Built-in light/high-contrast themes + selection.** Add Daybreak/Contrast, theme selection via env/CLI (and later settings), tests for switching/fallback and rendering in both modes. Preserve default behavior when no override is set.
4. **Terminal capability and glyph fallback.** Implement/extend color-mode detection and RGB→ANSI/256/truecolor resolution; add Unicode/ASCII glyph sets and border/progress fallbacks. Test 16/256/truecolor, UTF-8/non-UTF-8, and accessibility/contrast.
5. **Layout polish.** Apply spacing/padding/border/rounded/plain patterns, progress/selected/status/empty patterns, and responsive refinements. Preserve art centering/no-shift and compact behavior. Test the size matrix and artwork states.
6. **Custom themes and optional artwork accents.** If approved: custom theme loading/validation (with any necessary parser dependency decision) and opt-in artwork-derived accent. Add validation/fallback/cache/tests and docs. Keep the default theme complete without artwork.
7. **Future features/animations.** Visualizers, lyrics, library, playlists, settings, layouts, and optional animations consume the theme/layout tokens; no redesign. Animate only when capability/preference permits.

---

## 9. Risks, trade-offs, and decisions requiring your approval

| Decision | Recommendation | Why / risk | Approval |
|---|---|---|---|
| Default light vs dark | Dark-first Midnight, with Daybreak/Contrast built-in | Fits immersive music listening; light still available | Yes |
| Rounded/Unicode borders and glyphs | Rounded/Unicode with plain/ASCII fallback | More polish; some fonts/terminals render poorly; fallback needed | Yes |
| Accent-only artwork color vs full re-theming | Optional accent only; base text/background fixed | Preserves readability; full re-theming risks unreadable/clashing art | Yes |
| Custom themes and parser dependency | Defer custom file themes; built-ins + env/CLI first; add a parser only if justified | Avoids new dependency/complexity early; user customization later | Yes |
| 16-color fidelity | Accept flatter ANSI mapping, prioritize semantic roles/contrast | Truecolor nuance lost; readability preserved | Yes |
| Layout padding/gaps | 1-cell inner padding, no global gaps by default; optional wide-screen space | Improves polish; reduces text/art width; preserve compact/art buckets | Yes |
| Animations/transitions | None in foundation; optional later with capability/reduced-motion | Terminal flicker/capability risk; calm default | Yes |
| Scope of refactor | Incremental role-based refactor of current panels, not a rewrite | Limits regression risk; consistent enough if applied together | Yes |
| Theme ownership | `Tui` owns active theme; `App` stays state/playback | Keeps presentation separate; settings can hold an id later | Yes |
| Contrast targets/muted text | AA for text/UI; muted for non-essential only; tests assert | Accessibility; may require slight palette adjustments | Yes |
| Brand mark/header placement | Subtle wordmark/status or panel title; no new global header initially | Preserves vertical space; a header may crowd small terminals | Yes |
| Env/CLI overrides | Support theme and color-mode overrides; document them | Heuristics can be wrong; user control | Yes |

---

## 10. Files likely to be created or modified

- **New:** `src/theme.rs` — theme/palette/color-mode/style helpers, built-ins, validation/contrast tests. May split later.
- **Modify:** `src/tui.rs` — pass/resolve theme, replace hardcoded colors/styles with roles, apply spacing/border/progress/status/selected patterns, preserve layout/art/compact behavior.
- **Modify:** `src/main.rs` — construct/select theme (built-in/default, env/CLI override), pass to `Tui`; handle invalid theme input with fallback/error.
- **Possible:** `src/app.rs` only if theme/settings state is needed; recommendation is to keep `App` state/playback and let `Tui` own the active theme.
- **Tests:** unit tests in `src/theme.rs`; TUI buffer/color tests in `src/tui.rs`; optional PTY/manual harness for 16/256/truecolor, light/dark, sizes, and artwork states.
- **Docs:** README/AGENTS/plan updates once behavior is implemented; not part of the foundation code unless requested.
- **No new dependencies** in phases 1–4. A custom-theme parser (phase 6) would need a clear justification and approval; artwork accent extraction can reuse the existing `image`/artwork code.

---

## Recommended first implementation task (exact, not yet implemented)

**Create the theme foundation and refactor the current TUI to consume it without changing layout or behavior.**

Concretely:

1. Add `src/theme.rs` with:
   - `ThemeId`/`ThemeMode`, `Palette` semantic RGB roles (the Midnight values above), `ColorMode`, and `ResolvedPalette` mapping to ratatui `Color`.
   - The default dark `Midnight` theme plus style/role helpers (`text_primary`, `text_secondary`, `text_muted`, `accent`, `accent_secondary`, semantic statuses, selection, progress track/fill, border/focus).
   - Unit tests for palette completeness, role resolution, and WCAG contrast targets for Midnight; keep truecolor/ANSI mapping tests minimal at this stage.
2. Update `src/tui.rs` so `render`/panel functions receive the resolved theme and replace hardcoded `Color::Red`/`DarkGray`/default styles with theme roles. Preserve the existing layout, compact mode, artwork buckets/centering, no-layout-shift behavior, and all current text/hints.
3. Update `src/main.rs` to construct the default Midnight theme and pass it into `Tui`/rendering (no config file yet).
4. Add/extend tests: existing suite stays green; add theme role/contrast tests and a TUI test that the default theme renders without layout/artwork regressions.
5. Run `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo clippy --all-targets -- -D warnings`; repeat the 120x40 and 70x24 PTY smoke checks to confirm the visual change is intentional and nothing regressed.

Do not implement this task until the design direction and the approval items above are confirmed.
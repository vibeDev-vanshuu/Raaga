# RAAGA Milestone Plan: Terminal Album Artwork Rendering

**Status:** Plan only. No source files, dependencies, or build outputs were changed; no commits or pushes. Implementation requires an implementation-capable agent.

**Goal:** Display album artwork in the Now-Playing TUI using the existing `TrackInfo.artwork` (`Arc<[u8]>` + MIME), with a clean fallback, responsive layout, no audio-worker or UI-event-loop blocking, and no full-screen redesign.

**Constraints:** preserve the background audio worker and UI separation; reuse existing artwork metadata and Arc storage; avoid unnecessary dependencies; Linux first without needlessly blocking macOS/Windows; no animations or player redesign; do not change playback behavior.

## 1. Terminal rendering protocols

| Protocol | Terminals with QA in ratatui-image | Strengths | Limits / risks | Detection |
|---|---|---|---|---|
| Kitty Graphics | Kitty, Ghostty (with placeholders), Rio (placeholders) | Efficient, high quality, chunking, stateful image IDs, good animation support | Not supported by many terminals; tmux passthrough is unreliable; some terminals implement only placeholders | `KITTY_WINDOW_ID`/query via Picker |
| SIXEL | xterm (`-ti 340`), foot, mlterm, Black Box | Broad-ish Linux support, immediate-mode | Can be slow; color/palette/quality limits; SIXEL on the last row can scroll (ratatui-image issue #57); some terminals claim support but glitch (Konsole) | terminfo/`TERM`/query via Picker |
| iTerm2 inline image | iTerm2, WezTerm, Rio, Bobcat | Simple base64 PNG/JPEG, good quality, widely used on macOS | Not supported by many Linux terminals; Warp does not work correctly per ratatui-image | `TERM_PROGRAM=iTerm2`/query via Picker |
| Unicode half-blocks | Universal (UTF-8 terminal) | Works everywhere; no protocol; integrates as normal ratatui cells | Lower effective resolution (half-block vertical resolution); needs truecolor for good color; cell aspect ratio | Always available |

**Decision:** prefer the protocol selected by `ratatui_image::picker::Picker`; use halfblocks as the universal fallback. For tmux/screen and known-bad terminals, force halfblocks by default (graphics passthrough is unreliable and may show placeholders or corrupt the screen). Provide an explicit override for testing/power users.

## 2. Recommended Rust libraries and rationale

- **`ratatui-image` 12.0.0 (stable; 13.0.0-rc.4 exists), MIT, MSRV 1.86.** The best fit: ratatui widgets for Kitty, SIXEL, iTerm2, and halfblocks; `Picker` for protocol/font-size detection; `Image` + `Protocol` for stateless fixed-size rendering; `StatefulImage` + `ThreadProtocol` for dynamic areas. It requires `ratatui ^0.30.1` and `image 0.25.x`, compatible with the project's ratatui 0.30.x. Its default features include `chafa-dyn`, which dynamically links libchafa (system dependency). The README recommends `--no-default-features --features image-defaults,crossterm` (or a variation) to avoid libchafa; audit features and target builds. Ratatui itself has no native image widget; ratatui-image is the integration layer.
- **`image` 0.25.x, dual MIT/Apache-2.0.** Use directly for decoding (and possibly encoding/square crop) because ratatui-image consumes a `DynamicImage`. Add it with `default-features = false` and explicit formats (start with PNG/JPEG; add WebP/GIF only if needed). Feature unification with ratatui-image's image dependency avoids duplicate major versions. `fast_image_resize` is optional only if benchmarking shows a need; ratatui-image handles resize/encode in the recommended path. `icy_sixel` comes through ratatui-image; no separate Kitty/iTerm2 crate is needed.
- **`viuer` 0.15.0 (MIT) is not recommended.** It supports multiple protocols but "dumps" images and is not ratatui-aware, making it difficult to integrate with ratatui's diff renderer. `yazi-adapter` and Überzug++ are stateful/CLI-oriented and inappropriate here. Implementing encoders from scratch is possible but adds significant work and risk.
- Licensing: ratatui-image MIT; image dual MIT/Apache-2.0; icy_sixel and other transitive dependencies are permissive. Run a feature/license audit in stage 0; avoid GPL/AGPL transitive dependencies.

## 3. Proposed architecture and data flow

**Current source pipeline (do not change the audio worker):**
- `src/audio/controller.rs` extracts the first embedded picture into `CoverArt { data: Arc<[u8]>, mime_type }`, capped at 2 MiB (`MAX_ARTWORK_BYTES`), and emits it in `AudioEvent::TrackStarted { track }`.
- `TrackInfo` carries the artwork by Arc; cloning/emitting does not copy the bytes.
- The audio worker must not decode or encode artwork; that work belongs off both the audio and UI threads.

**New `src/artwork.rs` module:**
- Pure helpers for the artwork target/layout, job/result keys, and cache policy.
- A dedicated artwork worker thread (one worker is sufficient; optionally a small pool later) that owns the `Picker` and performs decode → normalize → encode.
- Job: `{ job_id, track_id, artwork: Arc<[u8]>, mime: Option<String>, target: Target }`.
- Result: `{ job_id, track_id, protocol: Protocol }` or a failure marker. The UI thread receives non-blocking and stores only results matching the current track/target.
- App: add an `ArtworkEngine` (job sender, result receiver, current `Protocol`, current key, track ID, bounded cache, in-flight flag). On `TrackStarted`, increment an App-local `track_id`, clear/replace the current artwork, and enqueue a job if artwork exists. Poll results each event-loop iteration and accept only current-key results. On `TrackEnded` matching the current track, clear the artwork. On a layout bucket change, enqueue a new job for the same track (or show a placeholder, depending on the chosen policy).
- TUI: split the existing "Now Playing" block's inner area horizontally into an art column and a text column. Render `Image::new(&protocol)` (stateless, cheap) when a current-key protocol exists; otherwise render a deterministic placeholder (e.g., centered music note / "No artwork") in the reserved art column. Compact mode (height < 10) remains unchanged with no artwork. Do not mutate state inside `render`; compute the target before drawing and poll/enqueue in the event loop.
- Target sizing: use fixed cell buckets so the stateless `Image` + `Protocol` path can be used and encoding is predictable. Recommendation: large `28×14` when the terminal is large enough (e.g., width ≥ 72, height ≥ 23), small `20×10` when moderately sized (e.g., width ≥ 56, height ≥ 19), otherwise hide artwork. The art box is reserved whenever visible, so there is no layout shift. These thresholds are initial and tunable; keep a minimum text width so metadata remains readable. If dynamic sizing is required later, switch to `StatefulImage` + `ThreadProtocol` (offloaded resize/encode) rather than encoding during render.
- Normalization: decode, verify dimensions, center-crop to square (album art is usually square and cropping avoids distortion), then let ratatui-image resize/encode to the target cells with `Resize::Fit`. Decide transparent/background handling (opaque background vs preserving alpha) and test it. Do not estimate duration or invent image content.
- Track identity: use an App-local monotonically increasing `u64` on `TrackStarted`; do not add a field to `TrackInfo`/audio events (that would ripple through the controller and tests). Job IDs and track IDs suppress stale results after track changes/retries.
- Errors: missing, malformed, unsupported, or oversized artwork is non-fatal and renders the placeholder. Do not spam the audio status line; optional debug/trace logging only. Playback commands/events remain unchanged.

**Flow:** main creates/detects `Picker` before `Tui::new` → starts artwork worker/engine → App receives `TrackStarted` → enqueues decode/encode job → worker decodes/offloads → returns `Protocol` → App stores it if current → Tui renders `Image`/placeholder → track end/resize/track change invalidates stale work.

## 4. Terminal capability detection strategy

- Call `Picker::from_query_stdio()` before entering raw mode/alternate screen and before reading stdin events (the Picker requires this ordering). Use a short timeout/options (e.g., 100–250 ms) so a non-responsive terminal cannot hang startup; on error/timeout, fall back to `Picker::halfblocks()`. Consume/discard replies before the event loop. Cache the choice for the process lifetime; do not query per frame or per resize.
- The Picker determines the protocol and font size. Graphics protocols need a usable font size; if font size cannot be determined, prefer halfblocks (halfblocks has a documented 4:8 fallback and should work without font-size detection). If no protocol is detected, use halfblocks.
- Force halfblocks when `TMUX`/`STY` is set (or the Picker reports tmux) unless an explicit override is provided; graphics through tmux may not display and can show placeholders. Apply a conservative denylist for known-problematic terminals (Warp, Konsole, Alacritty, Contour, ctx) based on `TERM_PROGRAM`/`TERM`, preferring halfblocks. Trust the Picker for QA'd terminals (Kitty, Ghostty, foot, xterm, iTerm2, WezTerm, Rio, mlterm, Black Box) but verify in stage 0/manual matrix.
- Require a TTY and reasonable `TERM`/UTF-8; for halfblocks, require truecolor support (`COLORTERM=truecolor`/`24bit` or equivalent). If truecolor or UTF-8 is unavailable, show the placeholder rather than emitting potentially wrong colors/glyphs. Graphics protocols rely on the terminal's own support.
- Prefer detection before the alternate screen/raw mode to avoid interfering with TUI input/screen state. If it must happen later, isolate the query, consume replies, and restore prior terminal state; do not leave pending responses that the key reader would interpret as input.
- Optional env overrides: `RAAGA_ARTWORK_PROTOCOL=auto|kitty|sixel|iterm2|halfblocks` and possibly `RAAGA_ARTWORK=0` to disable artwork. Useful for debugging and tmux/passthrough cases; document them. Re-encode on target-size bucket changes; do not re-probe the protocol on resize.

## 5. Cache and memory-management strategy

- Do not copy artwork: pass a clone of the `Arc<[u8]>` to the worker (cheap refcount). The controller/queue already retains the original bytes (up to 2 MiB per track, pre-existing); the artwork feature must not add another full copy.
- Decode guards: before full decode, inspect the image decoder dimensions and estimated decoded pixel count; reject zero/huge dimensions or a decoded pixel budget above a safe cap (e.g., 64 MP / ~32 MiB) to prevent decompression bombs, even though source bytes are capped at 2 MiB. Reject malformed/unsupported data. Use sniffing rather than trusting MIME alone, but can use MIME as a hint. Start with PNG/JPEG; add formats only after validating dependency/licensing impact.
- Encode once per `(track_id, target bucket, protocol)` in the worker; the UI never decodes/encodes per frame. Use `Image` + `Protocol` for fixed buckets, so rendering is a cheap widget draw.
- Cache in the App/engine (or worker, whichever keeps ownership simple): a bounded LRU keyed by `(track_id, target, protocol)`, capped by entries (e.g., 4) and, if measurable, total encoded bytes (e.g., 16 MiB); evict LRU. A hit skips the worker/job. The current protocol may be the cache entry or a separate field. A content-hash key can later reuse artwork across reloads, but track IDs are sufficient for the initial milestone and avoid hashing/pointer-reuse issues.
- Memory: transient decoded `DynamicImage` per job is dropped after encoding; the job's Arc is dropped after the result. Cached encoded `Protocol` data is the main extra memory; bound it. Measure with a 2 MiB JPEG/PNG and the largest supported target. The original queue artwork memory is separate and pre-existing; do not hide it inside this feature. If the cache budget is tight, reduce entries/target size or disable the cache.
- Stale work: one in-flight job (or a small bounded queue) and newest-wins/last-job-wins policy; results carry job/track IDs and are discarded if stale. Track end/queue replacement logically cancels acceptance of old results. Avoid unbounded queues and redundant re-encodes.
- Shutdown: drop job senders, join/stop the worker in `App::drop` or after the main loop. A bounded in-flight decode/encode may complete at shutdown; do not block the UI loop. Decode failures send a failure result/placeholder, never panic.

## 6. Files expected to change

- `Cargo.toml` (+ `Cargo.lock` via the build): add `ratatui-image` 12.0.0 with explicit features (recommend `default-features = false` plus needed protocol/backend features, avoiding `chafa-dyn`/libchafa; verify whether `image-defaults` is needed or add a direct `image` with PNG/JPEG), and `image` 0.25 with explicit format features. No other new dependencies by default.
- `src/main.rs`: create/detect the `Picker` before `Tui::new`/raw mode/alternate screen, with timeout/fallback and tmux/known-bad policy; construct/pass the artwork engine/worker; ensure startup ordering and shutdown/join; optional env overrides.
- `src/app.rs`: add the artwork engine/state (current protocol/key, track ID, job/result channels, bounded cache, in-flight state), enqueue on track/layout changes, poll results non-blocking, expose a read-only artwork accessor; keep audio state/commands/playback behavior unchanged. Add headless tests for key/result/stale/cache/placeholder logic.
- `src/tui.rs`: split the track-info inner area into responsive art/text columns, render `Image` or placeholder, keep the existing vertical progress/controls/status layout and compact mode; add layout/render tests and preserve existing controls/progress behavior.
- `src/artwork.rs` (new): protocol picker/worker, job/result types, decode guard, square normalization, encode, cache, stale handling, shutdown, and pure layout/key tests.
- `src/audio/controller.rs`, `src/audio/state.rs`, `src/audio/events.rs`: no changes required; artwork already flows through `TrackInfo`/`TrackStarted`. Prefer an App-local track ID over modifying audio types.
- `README.md`/docs (recommended): terminal support matrix, halfblocks fallback, tmux/known-bad limitations, env overrides, dependency/licensing notes, performance/memory expectations, manual test steps.

## 7. Implementation stages with independent tests

**Stage 0 — Dependency/protocol spike (no app behavior changes).** Add the dependencies in a throwaway branch/worktree, audit features (no libchafa/system dependency), verify ratatui-image 12 + ratatui 0.30.x + image 0.25 compatibility, and exercise `Picker::from_query_stdio`/font-size detection in Kitty, Ghostty, foot, xterm, iTerm2, WezTerm, and tmux. Measure startup latency, decode/encode time for representative 2 MiB PNG/JPEG artwork, and memory. Verify the fixed-bucket `Image` + `Protocol` render path. Tests/verification: `cargo check`, feature tree, protocol/font-size output, screenshots/manual runs, timeout behavior with a non-responsive terminal; no TUI/audio changes yet.

**Stage 1 — Offloaded artwork pipeline.** Implement `src/artwork.rs`: worker, job/result channels, decode with dimension/pixel guards, square crop, ratatui-image encode, stale-result handling, bounded cache, placeholder/failure. Tests: generated PNG/JPEG decode/encode; malformed/unsupported/oversized/huge-dimension inputs; missing artwork; target buckets; cache hit/stale suppression; ensure the UI/event loop is not blocked by enqueue/poll (use a slow/decoding test seam or assert no synchronous work on the UI thread); deterministic halfblocks render in `TestBackend`.

**Stage 2 — TUI integration/layout.** Add the art/text split, buckets, reserved placeholder column, protocol swap on track change, and re-encode on bucket change. Keep progress/controls/status unchanged and compact mode unchanged. Tests: `TestBackend` at 80×24, 120×40, 60×20, 40×12, 20×5; assert art/placeholder presence, no panic, readable text/min width, existing controls/progress assertions still pass, and no layout shift when artwork becomes available. Include a test that track changes do not display the previous track's protocol and that resize bucket changes enqueue/replace correctly.

**Stage 3 — Detection/compatibility.** Test the policy function with injected env/terminfo (TTY/no TTY, tmux/screen, known-bad terminals, truecolor/UTF-8 missing, query failure/timeout), the fallback to halfblocks, and override behavior. Verify the Picker is queried before raw/alternate and replies are consumed; no hang at startup. Manual matrix: Kitty/Ghostty/foot/xterm/iTerm2/WezTerm/tmux-fallback; verify no playback-control regressions (space, s/n/p, arrows, +/-, q/Esc) and progress updates.

**Stage 4 — Edge cases, performance, memory.** Test track changes during decode/encode, resize during work, quit while the worker is busy, repeated same track, cache eviction/memory cap, non-square/transparent images, SIXEL last-line avoidance (art not on the last row), and audio-event parity. Benchmark decode/encode and UI tick latency with the worker busy; validate the memory cap. Add any needed tests for shutdown/join. Keep the audio worker unchanged and verify existing audio/app tests still pass.

**Stage 5 — Docs/manual validation/full checks.** Update README/docs (matrix, limitations, env overrides, perf/memory), run manual screenshots in supported terminals and the halfblocks fallback, and run `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy --all-targets`; all must pass with no new warnings. No commits or pushes.

Each stage should leave the build/tests green and must not alter playback behavior. Real-graphics protocol output is terminal-dependent; automated tests should target the pure pipeline/layout/fallback (halfblocks/TestBackend), while protocol-specific verification uses manual/screenshot tests (or ratatui-image's screenshot harness) rather than raw escape-sequence snapshots.

## 8. Potential risks and unresolved decisions

1. **tmux/screen and known-bad terminals:** graphics may not display or may corrupt the screen. Recommended default: force halfblocks in tmux/screen and for Warp/Konsole/Alacritty/Contour/ctx, with an explicit override. Decide whether to ever attempt tmux passthrough; do not silently show placeholders.
2. **Dependency/features:** ratatui-image 12.0.0 is stable but 13.0.0-rc.4 exists; default features include `chafa-dyn`/libchafa. Pin 12.0.0 unless a specific fix requires 13; audit features and target builds to avoid a runtime libchafa dependency. Confirm image format coverage (PNG/JPEG vs WebP/GIF) and licensing.
3. **Decode bombs/limits:** the 2 MiB source cap does not prevent decompression bombs. Set/validate dimension and decoded-pixel caps; decide behavior for huge/oversized artwork (placeholder vs omit) and supported formats.
4. **Square crop vs fit/letterbox:** center-crop guarantees a square, non-distorted image but can cut non-square art; fit/letterbox preserves the whole image but may show background/transparency. Recommend center-crop for album art, with the background/transparency policy decided and tested.
5. **Fixed buckets vs dynamic resize:** buckets keep the stateless `Image` + `Protocol` path simple and fast, but may flash a placeholder on bucket changes. `StatefulImage` + `ThreadProtocol` handles dynamic areas but adds render-time state/worker complexity. Choose buckets first; switch only if needed.
6. **Cache/memory:** cache key, entry/byte caps, and whether to cache in the worker or engine need measurement. The pre-existing 2 MiB-per-track artwork in the audio queue is separate and could dominate memory; this plan does not change it. A content-hash cache is optional.
7. **Detection/quality:** font-size query failure/timeout, truecolor/UTF-8 availability, Picker quirks (WezTerm/Rio/Ghostty placeholders, Warp/Konsole), SIXEL slowness/last-line scroll, and kitty/iTerm2 terminal differences. Use conservative fallbacks and manual verification.
8. **Testing real protocols:** CI may lack graphical terminals; rely on pipeline/layout/fallback unit tests plus manual/screenshot matrix. Do not snapshot raw escape sequences.
9. **Audio/worker boundaries:** artwork extraction already happens on the audio worker during metadata loading (existing behavior); decode/encode must not be added there. Worker lifecycle/shutdown and the UI loop's polling must not delay playback commands or position ticks. If the single worker becomes a bottleneck, add a bounded pool, not unbounded concurrency.
10. **macOS/Windows:** the stack is portable via ratatui/crossterm/ratatui-image, but graphics support varies (Windows Terminal SIXEL support is version-dependent; Terminal.app/iTerm2/Ghostty/Kitty differ). Linux-first validation, then compile/manual checks on macOS/Windows; do not promise graphics everywhere.
11. **Out of scope:** full-screen redesign, animations, audio/controller/queue changes, disk/persistent cache, external child processes (chafa/ffmpeg), and unrelated streaming/lyrics features.

**Validation:** `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo clippy --all-targets` must pass (no new warnings), existing tests must remain green, and manual protocol/playback checks must pass. No commits or pushes.

## 9. Implementation status (completed)

Implemented in the working tree. No commit or push was made.

- `Cargo.toml`/`Cargo.lock`: `ratatui-image` 12.0.0 with `default-features = false` + `crossterm` only (no `chafa-dyn`/libchafa), and `image` 0.25 with `default-features = false` + `png`/`jpeg`. Feature audit confirms no libchafa/system dependency and no extra image formats.
- `src/artwork.rs` (new): dedicated worker thread, job/result channels, two-pass decode with dimension/pixel/allocation limits, center-crop to the target display aspect (derived from the picker font size), ratatui-image encode, 4-entry LRU cache, stale-key suppression, failure backoff, deterministic shutdown, and startup detection with tmux/known-bad halfblocks fallback plus env overrides.
- `src/app.rs`: engine ownership, non-blocking sync/poll, App-local track IDs, and desired-target tracking so the artwork column is not reserved without a track or embedded artwork.
- `src/tui.rs`: horizontal art/text split inside the existing now-playing block, centered placeholder, unchanged progress/controls/status/compact layouts.
- `src/main.rs`: picker detection before `Tui::new`/raw mode, per-frame `ensure_artwork`/`poll_artwork`.
- Tests: layout/crop/decode guards, engine encode/cache/stale/failure-backoff, TUI renders at 80x24/60x20/40x12, track-change clearing, PNG/JPEG. 77 tests pass.
- Manual PTY smoke: MP3 with embedded JPEG cover at 120x40 renders halfblocks truecolor artwork plus metadata; a no-track terminal reserves no column and shows no placeholder.

Deviations/notes: crop uses the target display aspect rather than assuming square cells (square for standard 1:2 cell metrics, no distortion on unusual fonts); the cache key is `(track_id, target)` because the protocol type is fixed per engine lifetime; halfblocks degrades to 256 colors on non-truecolor terminals instead of showing a placeholder (TTY/UTF-8 are still required); failure backoff and env overrides were added beyond the core design.

Validation: `cargo fmt --check`, `cargo check`, `cargo build`, `cargo test` (77 passed), and `cargo clippy --all-targets -- -D warnings` (clean). No commits or pushes.
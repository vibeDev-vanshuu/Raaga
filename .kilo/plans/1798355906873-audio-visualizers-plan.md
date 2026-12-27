# RAAGA Linux Release Packaging (Plan)

## 1. Current state
- Cargo package `raaga` 0.1.0, edition 2024.
- Binary target default (`raaga`).
- Dependencies: ratatui, rodio, lofty, ratatui-image, image, rustfft, serde, toml.
- Runtime audio: rodio/cpal requires ALSA/Pulse/PipeWire dev/runtime libs on Linux.

## 2. Recommended strategy
Prioritize:
1. Native Linux tarball (generic x86_64/aarch64) — simplest, widest compatibility.
2. Arch PKGBUILD (AUR) — minimal, users build locally with system deps.
3. Debian .deb via cargo-deb (optional) — convenience.
4. AppImage last (complex due audio libs) unless needed.

## 3. Required files
- `packaging/raaga.desktop` (Name, Exec, Icon, Categories=Audio;Music)
- `packaging/raaga.png` (icon)
- `packaging/PKGBUILD` (Arch)
- Optional `Cargo.toml` metadata: description, license, repository, authors.
- Optional `debian/` via cargo-deb config in Cargo.toml.

## 4. Build commands
- Native release: `cargo build --release`
- Arch: `makepkg -si` in packaging dir (depends on cargo, alsa-lib, pulseaudio/pipewire)
- Deb: `cargo deb` (after adding cargo-deb dev-dependency? or install cargo-deb)
- Tarball: `tar -czf raaga-0.1.0-linux-x86_64.tar.gz -C target/release raaga`

## 5. Runtime dependencies (Linux)
- `alsa-lib` (libasound) at minimum; PulseAudio/PipeWire optional via cpal features.
- Terminal with UTF-8; optional sixel/kitty for artwork.
- No config preinstalled; created at runtime under ~/.config/raaga.

## 6. Versioning/artifacts
- Artifact name: `raaga-0.1.0-linux-<arch>.tar.gz`
- Include binary + desktop file + icon + README/LICENSE.

## 7. Risks
- ALSA runtime availability; headless/no-audio systems fail gracefully (already handled).
- AppImage bundling native audio libs is fragile; prefer tarball/PKGBUILD.
- No code signing; checksums recommended.

## 8. Validation
- `cargo build --release`, run binary, `ldd` check, test on clean VM/container.
- Verify config path and Music scan on installed binary.

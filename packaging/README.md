# RAAGA Arch Linux Packaging

## Prerequisites
- `base-devel` (makepkg, fakeroot, binutils, etc.)
- `cargo` and `rust` (Rust toolchain)
- `alsa-lib` (runtime audio backend; ALSA is the default CPAL/Rodio backend on Linux)
- Optional runtime audio backends (PulseAudio, PipeWire, JACK): detected by CPAL at runtime; install the one matching your system if ALSA is not available. These are not declared as hard dependencies because Rodio selects the backend dynamically.

## Build
From the repository root:
```
cargo build --release
```

To build the Arch package:
```
cd packaging
makepkg -f
```
The resulting `raaga-0.1.0-1-<arch>.pkg.tar.zst` (and `raaga-debug-...`) is produced in `packaging/`.

## Install
Do not install as root unless you trust the package:
```
sudo pacman -U raaga-0.1.0-1-<arch>.pkg.tar.zst
```

## Launch
- Terminal: `raaga`
- Desktop: application menu entry "RAAGA" (Categories: Audio;Music)

## Notes
- Configuration is created at runtime under `~/.config/raaga/config.toml` (or `$XDG_CONFIG_HOME/raaga/config.toml`).
- On Windows the config directory is `%APPDATA%\raaga\config.toml`; on macOS `~/Library/Application Support/raaga/config.toml`.
- The default scan folder is `~/Music` if it exists; command-line paths are also accepted.
- Without an audio device, playback commands fail gracefully and the TUI still runs.
- No application icon is shipped; the desktop entry omits `Icon=`.

## Verified
- `makepkg -f` builds the package successfully on Linux x86_64.
- Package contents: `usr/bin/raaga` (mode 755), `usr/share/applications/raaga.desktop` (mode 644).
- Runtime dependency declared: `alsa-lib`.

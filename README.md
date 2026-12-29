<img src="macos/AppIcon.svg" width="128" alt="MyVid icon">

# MyVid

A QuickTime-style video player for macOS, written in Rust. It uses AVFoundation and AVKit, the
frameworks behind QuickTime Player, so it plays what macOS itself can: MP4, MOV, M4V, HLS streams,
common audio files, and AVI if macOS knows the codec inside. It can't play MKV or WebM.

## Build and run

    ./macos/bundle.sh        # builds dist/MyVid.app
    open dist/MyVid.app

Or without a bundle: `cargo run --release -- movie.mp4`. The Rust version is pinned to 1.101.0 in
`rust-toolchain.toml`.

## Shortcuts

| Key | Action |
| --- | --- |
| Space | Play or pause |
| J / K / L | Rewind, pause, fast forward (again for faster) |
| ← / → | Previous or next frame |
| ⇧← / ⇧→ | Skip 10 seconds |
| ⌥← / ⌥→ | Go to beginning or end |
| ↑ / ↓ / M | Volume, mute |
| ⌥⌘L | Loop |
| ⌃⌘F | Full screen |
| ⌘1 / ⌘3 / ⌘+ / ⌘- | Actual size, fit to screen, bigger, smaller |
| ⌘I | Movie Inspector |
| ⌘O / ⌘L | Open file, open web address |

## Code

- `src/app.rs`: launching, opening files, recent items
- `src/player.rs`: one player window and its controls
- `src/menu.rs`: the menu bar
- `src/inspector.rs`: the Movie Inspector
- `src/layout.rs`, `src/format.rs`: sizing and text formatting, with unit tests
- `macos/`: the app bundle and its icon. Run `macos/icon.sh` after changing `AppIcon.svg`

<img src="macos/AppIcon.svg" width="128" alt="MyVid icon">

# MyVid

A QuickTime-style video player for macOS, written in Rust. It uses AVFoundation and AVKit, the
frameworks behind QuickTime Player, so it plays what macOS itself can: MP4, MOV, M4V, HLS streams,
common audio files, and AVI if macOS knows the codec inside. It can't play MKV or WebM.

## Compared with QuickTime Player

Both apps are built on AVFoundation and AVKit, so expect the same formats, the same picture quality
and very similar controls. Both have looping, playback speeds, Float on Top and a Movie Inspector.

The main difference is that MyVid only plays. QuickTime Player can also:

- record movies, audio and the screen
- edit: trim, split, rotate, flip, join clips, and remove the audio or video
- save, export and share
- open image sequences
- jump between chapters, show timecodes and frame numbers, and go to an exact one
- show spatial video

MyVid adds a few things for watching:

- skip 10 seconds with ⇧← and ⇧→
- a menu setting for whether videos start playing when you open them
- files and web addresses can be given on the command line: `myvid movie.mp4`

It is also small enough to read and change: under 2,000 lines of Rust.

This was checked against QuickTime Player 10.5 on macOS 27.3. MyVid is an independent project and has
no connection to Apple.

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

## License

MIT, see [LICENSE](LICENSE).

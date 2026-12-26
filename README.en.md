# Lueur

*Spotify, rethought, redesigned and better optimized.*

A Spotify client for Windows, written in Rust, with no embedded browser. Requires a Spotify Premium account.

[Français](README.md)

![A playlist page with the current cover on the right](docs/accueil.png)

| Synced lyrics | "Karaoke" style, "Neon" animation |
|---|---|
| ![](docs/paroles.png) | ![](docs/karaoke.png) |

The screenshots show an invented library.

## Install

Download `Lueur-Setup.zip` from the [releases](../../releases), open it and run `Lueur-Setup.exe`. The program is
not signed, so Windows may show a warning the first time.

## Features

- Liked songs, playlists, albums, artists and song search; queue, shuffle, repeat
- Lyrics from LRCLIB, word by word when timings exist; five styles, six animations
- Colours taken from the current cover, or from a Spicetify theme (colours only)
- Cover panel on the right, playlist sidebar that shrinks to covers only
- Soft changes when skipping, pausing or seeking; adjustable crossfade between songs (with Soloist)
- Logo that beats to the PC's sound output; nothing is recorded or sent
- Keyboard media keys, even in the background; Ctrl + arrows for volume and skipping
- 10-band equaliser (built-in engine only), Discord status
- French, English, German, Italian and Spanish

Lueur does not change your account: create playlists and like songs in Spotify.

## Two playback engines

The built-in engine uses librespot, which is not an official Spotify interface. Spotify refuses playback through
it on some accounts. Lueur detects this and offers Soloist, Spotify's own headless player, instead of working
around the refusal. Soloist is not included: Lueur downloads it from Spotify and asks for your own API key. The
library goes through librespot in both cases, so use it knowingly.

## Build

Install Rust (https://rustup.rs) with the Visual Studio C++ tools, then:

    cargo build --release
    cargo test
    cargo run --features demo        # the interface with an invented library, no account

`target\release\lueur.exe` renamed to `Lueur-Setup.exe` is the installer. The code comments and the file guide
are in French, see [README.md](README.md).

Independent project, not affiliated with Spotify AB. MIT licence; fonts, icons and palettes: see `licenses/`.

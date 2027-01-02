# Vynz

**English** · [Türkçe](README.tr.md)

A lightweight multi-source desktop music player written in Rust and Slint.
It plays from YouTube Music and SoundCloud, imports Spotify playlists, and shows
time-synced lyrics karaoke-style. Supports Linux and Windows.

## Features

- **Playback:** Uses `libmpv`; prepares the next song in advance (gapless
  playback) and caches the songs you listen to on disk at a limited speed.
- **Self-contained resolver:** On first launch it sets up an isolated `uv` +
  Python + [`yt-dlp`](https://github.com/yt-dlp/yt-dlp) +
  [`ytmusicapi`](https://github.com/sigma67/ytmusicapi) + `deno` environment in
  the Vynz data folder; it does not touch your system Python and silently updates
  `yt-dlp` every few days.
- **Home page:** A local recommendation algorithm based on your listening
  history, radio, moods and genres, artist and album pages.
- **Lyrics:** Time-synced lines, word-by-word fill, optional translation, and a
  "Now Playing" stage with large cover art.
- **Playlist import:** Spotify (link or data export JSON), YouTube Music,
  SoundCloud, CSV (with the native system file picker).
- **Audio:** 10-band equalizer (with presets), crossfade between songs, volume
  normalization.
- **Downloads:** Download songs or entire playlists and listen without an
  internet connection.
- **Appearance:** Accent color taken automatically from the cover or fixed, five
  dark backgrounds. On Windows, the system accent color can optionally follow the
  current song's cover (based on [Lux](https://github.com/YCHstudio/Lux)).
- **Self-updating:** When a new version is out, it is downloaded in a small
  window at startup, verified, and the app reopens; no need to download it
  manually from GitHub.
- **Desktop integration:** MPRIS on Linux (media keys, `playerctl`), SMTC on
  Windows (media keys and the system media panel), resume where you left off,
  metered connection and battery awareness.

## Installation

Prebuilt binaries are available on the
[Releases](https://github.com/LURIDD/vynz/releases) page:

- **Windows (x86_64), installer:** Run `vynz-windows-x86_64-setup.exe`. It does not
  ask for administrator rights and installs for your user only.
- **Windows (x86_64), portable:** Extract `vynz-windows-x86_64.zip` to a folder and
  run `vynz.exe` (`libmpv-2.dll` is included). On first launch the resolver
  environment is set up automatically in `%LOCALAPPDATA%\vynz\runtime`.
- **Linux (x86_64), install script:** Installs to `~/.local/share/vynz-app` without
  administrator rights, verifies `SHA256SUMS`, and adds the `vynz` command, an
  application menu entry and an icon:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/LURIDD/vynz/main/packaging/linux/install.sh | sh
  ```

  To uninstall:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/LURIDD/vynz/main/packaging/linux/install.sh | sh -s -- --uninstall
  ```

- **Linux (x86_64), manual install (without the script):** Download
  `vynz-linux-x86_64.tar.gz` from [Releases](https://github.com/LURIDD/vynz/releases),
  verify it against `SHA256SUMS`, extract it to a folder and run the `vynz` binary.
- **Linux dependencies:** `libmpv` must be installed on your system (Arch/CachyOS:
  `mpv`, Debian/Ubuntu: `libmpv2`, Fedora: `mpv-libs`, openSUSE: `libmpv2`).
  `webkit2gtk-4.1` is optional and only needed for the in-app sign-in window.

### Windows SmartScreen warning

Vynz's Windows files are not code-signed yet (see
[Code signing policy](#code-signing-policy)), so Windows may show a "Windows
protected your PC" warning on first launch: you can continue with **More info →
Run anyway**. You can use `SHA256SUMS` to verify that the file you downloaded is
identical to the one on the release page:

```powershell
Get-FileHash .\vynz-windows-x86_64-setup.exe -Algorithm SHA256
```

### Versions

Versions follow the `0.MINOR.PATCH` format: new features increase `MINOR` (0.3.0),
fixes alone increase `PATCH` (0.2.1). Tags containing a hyphen (`v0.3.0-beta.1`)
are pre-releases and are not visible to the in-app updater.

## Building from source

### Linux

- Rust (2024 edition) and the `libmpv` development headers (`mpv` / `libmpv-dev`)
- Optional: `cava` (live spectrum on the profile screen), `nmcli` (pauses background
  caching on metered connections)

```sh
cargo build --release
./target/release/vynz
```

### Windows

- Rust (MSVC) and `libmpv-2.dll` + `mpv.lib` (see
  [`.github/workflows/build.yml`](.github/workflows/build.yml))

## Languages

The interface is available in Turkish, English and Brazilian Portuguese. By default
it follows your system language (English if the language is not supported); you can
change it under Settings → Appearance → Language. To add a new language or fix a
translation, see [`lang/README.md`](lang/README.md).

## Lyrics sources

- [Unison](https://unison.betterlyrics.org): the Better Lyrics community's lyrics
  database. It is queried first; for syllable-timed (TTML) lyrics the karaoke fill
  uses the real timings. Lyrics are shown with a **Lyrics from Unison** label linked
  to the song's page and the name of the person who submitted them. Unison data is
  used under the
  [Unison Community License 1.0](https://github.com/better-lyrics/unison/blob/master/LICENSE-DATA.md):
  it is free and only for personal, non-profit or open-source use. Downloaded lyrics
  are cached locally using ETags, and lyrics removed from Unison are also deleted
  from the cache.
- YouTube Music
- [LRCLIB](https://lrclib.net)

## Legal notice

Vynz is an independent, free and open-source project. It is not affiliated with,
endorsed by or sponsored by Google, YouTube, YouTube Music, SoundCloud, Spotify or
Discord. Vynz does not host or distribute any music; content is played by connecting
directly from the user's computer to these services. Users are responsible for using
these services in accordance with their terms. All trademarks and logos mentioned
belong to their respective owners. Lyrics are the property of their authors and
publishers.

If you are a rights holder and have a request about any content or feature, please
[open an issue](https://github.com/LURIDD/vynz/issues) or write to the address on
[vynz.space/terms](https://vynz.space/terms); requests are handled promptly.

## Code signing policy

Windows releases are built and signed from this repository on GitHub Actions;
details, team roles and privacy information are in
[CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org) *(application pending;
current releases are unsigned)*.

## Team & Contributors

- **[LURIDD](https://github.com/LURIDD)** — Developer and project lead
- **[qualitq](https://github.com/qualitq)** — Idea consultant and Windows testing

## License

The Windows accent color feature (`src/winaccent.rs`) is based on
[Lux](https://github.com/YCHstudio/Lux) by YCHstudio.

The code is licensed under [MIT](LICENSE). The fonts in `ui/fonts` are distributed
under the [SIL Open Font License 1.1](ui/fonts/OFL.txt).

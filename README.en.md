# Musicol

[Русский](README.md) · [English](README.en.md) · [中文](README.zh.md)

A local music player for Windows written in Rust: egui + rodio + SQLite.
No telemetry; everything is stored in `%APPDATA%\Musicol`.

## Download and install

1. Take `Musicol.exe` from the `release` folder (or the Releases page) and run it.
2. Add a music folder: the “+” button in the header.
3. Want to download tracks from platforms? Install the plugin: `downloads-plugin.zip` →
   **Settings → System → Extensions → Install from folder or .zip** →
   “Check” → “Download through it”. Short guide:
   [`docs/PLUGIN_DOWNLOAD_SHORT.md`](docs/PLUGIN_DOWNLOAD_SHORT.md).

The official (main) build **contains no downloader and no account login**: no
`yt-dlp`, no `ffmpeg`, no platform bypass code. Downloads are a separate extension
installed by the user. Development sources can build the full variant
(`cargo build --release`), but the official one is what gets published on GitHub.
Details: [`docs/PUBLISHING.md`](docs/PUBLISHING.md).

## Features

| | |
|---|---|
| Library | folders, tags, covers, artists, albums, search; rescan only changed files |
| Player | transport, seek bar, volume, pitch-preserving speed, crossfade, gapless |
| Audio | output device selection, WASAPI exclusive, 10-band equalizer, ReplayGain from tags and measured |
| Formats | mp3, flac, m4a, opus, ogg, wav; single-file albums via `.cue` |
| Lyrics | auto search, local `.lrc` next to the track, synced highlight, `−0.5/+0.5` offset, full-screen karaoke, click a line to seek, save `.lrc` |
| Downloads | via plugin: search and download from YouTube, SoundCloud, Yandex Music; release date, queue, duration check, tags and cover |
| Tagging | “Find track” (Deezer, iTunes, MusicBrainz, SoundCloud, Yandex), cover choices, tag editor, batch repair |
| Playlists | own, smart (recently added, most played, never played + custom rules: genre, year, duration, date, plays, favorites), covers, `.m3u` import/export |
| Statistics | plays for 30 days: hours, top artists, top tracks, daily bars |
| Artists | avatars from SoundCloud/Yandex Music with disk cache and a person placeholder |
| Appearance | presets, custom palette, gradient, background image, waves, fonts, rounding, list density |
| System | tray, mini player, Windows media keys (SMTC), autostart, custom and global hotkeys (including mouse buttons), back/forward navigation, portable mode, file associations, settings export/import |
| Extensions | external programs via the `plugin.toml` protocol: search, download and UI screens; guide — [`docs/PLUGIN_GUIDE.md`](docs/PLUGIN_GUIDE.md) |
| Data | daily library backup with restore from Settings, `tools\backup.cmd` for a full backup |
| Languages | Russian, English, Chinese — whole UI translated, switchable on the fly |
| Scrobbling & status | ListenBrainz, Discord Rich Presence (track, artist, time) |

## How it differs from other players

| | Musicol | MusicBee | foobar2000 | Dopamine |
|---|---|---|---|---|
| Filling the library from the app | **yes** (three platforms, queue; via plugin) | no | no | no |
| Tag and cover repair | **yes** (“Find track”, Deezer/iTunes/MusicBrainz) | partly, via plugins | no | no |
| Synced lyrics and karaoke | **yes** | no | plugin | no |
| Smart playlists | yes, three built-in + custom rules | **more rules** | plugin | no |
| Plugin and theme ecosystem | extensions via own protocol | **large** | **huge** | no |
| Equalizer, ReplayGain, WASAPI | yes | **more complete (ASIO, DSP)** | **reference** | partly |
| Cross-platform | no, Windows | no | Windows (other OS builds exist) | Windows, macOS, Linux |
| Size and startup | 25 MB, one exe | ~10 MB | ~5 MB | ~60 MB |

In short: they have maturity and ecosystem; we have downloading, tagging and
appearance in one app.

## Extensions and downloads

The official build **does not contain** `yt-dlp`, `ffmpeg` or download code.
Downloads are a separate extension: [Settings → System → Extensions] → install
`downloads-plugin.zip` → “Check” → “Download through it”. The plugin finds or
downloads `yt-dlp.exe` and `ffmpeg` itself with SHA-256 verification; they are not
bundled with Musicol.

- `crates/downloads-plugin` — ready Rust extension (`downloader.exe`).
- `examples/downloads-plugin` — Python protocol example.
- `examples/visualizer-plugin` — UI screen example (`capabilities = ["ui"]`).
- Guide: [`docs/PLUGIN_GUIDE.md`](docs/PLUGIN_GUIDE.md), protocol: [`docs/PLUGINS.md`](docs/PLUGINS.md),
  short guide: [`docs/PLUGIN_DOWNLOAD_SHORT.md`](docs/PLUGIN_DOWNLOAD_SHORT.md).

- yt-dlp — Unlicense: https://github.com/yt-dlp/yt-dlp
- ffmpeg — separate program (LGPL/GPL): https://ffmpeg.org/legal.html

Downloading from platforms may violate their terms of use. You are responsible for
your use. Not affiliated with YouTube, SoundCloud, Yandex Music or rights holders.

## AI notice

Almost everything in this project — code, UI, texts and documentation — was made
with the help of artificial intelligence. Bugs, oddities and rough edges are
possible: use with care and back up your music and settings. Bug reports are welcome.

## Bug reports

Found a bug or something does not work? Report it in GitHub Issues (https://github.com/Flopic-topic/Musicol/issues) or email **botftthree@gmail.com** with the subject **Musicol**. Please attach `musicol.log` (and `crash.log` if present) from `%APPDATA%\Musicol\` — it helps to find the bug faster.

## Donate

- DonationAlerts: https://www.donationalerts.com/r/8flopic_topic8
- DonateX: https://donatex.gg/donate/ZimerRU

Crypto:

- **TRON (TRC20):** `TKPmpnkdTdsBP6DDTVpnPNa7zYVkuXve1o`
- **GRAM (TONCOIN):** `UQAjYtMlg6jd9BkPUeZTaXmdiT-5Vcm8RDCk3VrdIAgNE_-Y`
- **BITCOIN (BTC):** `bc1qehhmvv85sk4y0zhppujrr4hjadrvs0k06cumqt`
- **ETHEREUM (ETH):** `0xEa8bF28178FF9D5e0a1AF86f5544CC6829ad9171`

## For developers

### Build

```bash
cargo test --workspace                  # 227 tests, no network
cargo build --release --no-default-features   # official build (no downloader, no login)
cargo build --release                   # full development build (built-in downloader)
```

Output: `target\x86_64-pc-windows-gnu\release\musicol.exe`. Use the
`--no-default-features` build for publishing.

## Packages

| Package | Contents |
| --- | --- |
| `src\` | window: `app`, `ui`, `mini`, `keys`, `icons`, `system` |
| `crates\musicol-core` | model, database, audio, tags, theme, paths |
| `crates\musicol-fetch` | covers, lyrics, platforms, downloads |
| `crates\musicol-tokens` | account tokens and browser login |

Dependencies flow one way: window → network → core → tokens.

## Author, version and signing

- Author: **Flopic_topic**
- Version: **0.1-0.3R1B** (exe properties → Details → Product version)
- License: MIT ([LICENSE](LICENSE))

The exe is **not code-signed** yet (a code-signing certificate is needed). So
SmartScreen says “Windows protected your PC” — expected: click “More info” → “Run
anyway”.

## Docs

`docs/PRODUCT.md` — what and why; `docs/ARCHITECTURE.md` — architecture;
`docs/PITFALLS.md` — bugs and rules; `docs/CORE.md` — package split;
`docs/TESTING.md` — tests; `docs/ROLLBACK.md` — rollback; `docs/VPN.md` — VPN process
list; `docs/AGENT_LESSONS.md` — process lessons; `docs/BUGS.md` — bug registry;
`docs/FEATURES.md` — feature plan.

License — MIT (`LICENSE`).

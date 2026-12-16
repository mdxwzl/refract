<p align="center">
  <img src="apps/desktop/app-icon.png" width="112" alt="Refract logo" />
</p>

<h1 align="center">Refract</h1>

<p align="center">
  <b>Convert, download and reshape files. Locally.</b><br/>
  A tiny desktop app and CLI that turns any file into the one you need, without uploading anything.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows-7c5cff">
  <img alt="Rust" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-22d3ee">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-60a5fa">
  <img alt="Made with Claude" src="https://img.shields.io/badge/made%20with-Claude-a78bfa">
</p>

---

## Why Refract?

Online converters upload your files to someone else's server, show you ads and make you wait.
Refract runs **entirely on your PC**: drop a file, pick a format, done. No account, no upload, no tracking.

- **~200 formats, 3,600+ direct conversions.** Images, video, audio, documents, ebooks, data, archives, subtitles, fonts, 3D.
- **Smart routes.** Refract plans multi-step conversions on its own (for example `docx → pdf → png`) and picks the fastest chain.
- **Compress.** Shrink images, GIFs, videos and audio with one slider. You see the new size before you start, and every encoder setting is there if you want it.
- **Download videos and music.** Paste a link from YouTube, TikTok, Instagram, X, Twitch, Vimeo, Reddit, SoundCloud or 1,000+ other sites and get an MP4 or MP3. Trim it, grab whole playlists or subtitles, or convert it straight into something else.
- **Subtitles from speech.** Turn any video or song into SRT, VTT or a plain transcript with Whisper, fully offline.
- **Presets.** Save the settings you use all the time and apply them with one click.
- **Lives in your tray.** A small window in the screen spot you choose, a global shortcut to open it, and it stays out of your way.
- **Fast and native.** Written in Rust. Most conversions happen in-process, heavy lifting is handed to proven tools such as FFmpeg and LibreOffice.

## Install

1. Download `Refract_x.y.z_x64-setup.exe` from the **Releases** page.
2. Run it. No admin rights needed, it installs for your user only.
3. On first start, pick the optional engines you want (FFmpeg, LibreOffice, yt-dlp, …). Refract installs them for you via `winget`.

> Windows SmartScreen may warn because the installer isn't code-signed yet: click **More info → Run anyway**.

## Using the app

| Do this | How |
|---|---|
| Convert files | Drop them on the window (or click **Files** / **Folder**), choose a target, press **Convert** |
| Convert everything to one format | **All to…** in the bottom bar |
| Download a video or song (YouTube, TikTok, Instagram…) | Click **Download from link**, or press <kbd>Ctrl</kbd>+<kbd>V</kbd> with a link on your clipboard |
| Make a file smaller | **Compress** on the home page, or right-click a file |
| Fit a file under a size | **Fit under** 8 / 10 / 25 / 50 MB in the Compress view |
| Subtitles from speech | Right-click a video or song → **Generate subtitles** |
| Tweak quality, size, bitrate… | The sliders icon on a file |
| Everything else | <kbd>Ctrl</kbd>+<kbd>K</kbd> opens the command palette |
| Show / hide Refract from anywhere | Set your own shortcut in **Settings → Open shortcut** |

Closing the window sends Refract to the tray. Left-click the tray icon to bring it back, right-click → **Quit** to exit.

## Engines

Refract has a lot built in. Optional engines unlock more formats and are detected automatically:

| Engine | Unlocks |
|---|---|
| *built in* | PNG, JPG, WebP, AVIF, HEIC, JPEG XL, RAW, PSD, SVG, PDF, audio, JSON/YAML/TOML/XML/CSV/XLSX, ZIP/TAR, subtitles, fonts, 3D |
| FFmpeg | Video and audio conversion |
| yt-dlp | Downloads from YouTube and 1,000+ sites |
| Gifsicle | Smaller GIFs (lossy, colors, frames) |
| Whisper (whisper.cpp) | Subtitles and transcripts from speech, offline |
| LibreOffice | Word, Excel, PowerPoint, OpenDocument |
| Pandoc | Markdown, LaTeX, reStructuredText, … |
| Calibre | EPUB, MOBI, AZW3 and other ebooks |
| Ghostscript | PostScript, EPS, PDF compression |
| Inkscape | Illustrator, EMF/WMF, CorelDRAW |
| ImageMagick | Rare image formats |
| 7-Zip | RAR, CAB, ISO |
| Tesseract | OCR (searchable PDFs, image → text) |

## Command line

```powershell
refract photo.heic photo.jpg                    # target inferred from the extension
refract *.png --to webp -o quality=80           # batch
refract ./raw --recursive --to jpg --out ./export -j 8
refract talk.mp4 --to mp3 -o bitrate=192k
refract download <url>                          # MP4 (H.264)
refract download <url> --audio --quality 320    # MP3
refract download <url> --to gif                 # download, then convert
refract formats docx                            # what can docx become?
refract route pages png                         # show the planned chain
refract doctor                                  # which engines are available
refract tools install ffmpeg                    # install an engine via winget
```

Install the CLI for your user (adds it to `PATH`):

```powershell
cargo build --release -p refract-cli
.\scripts\install-cli.ps1
```

## Building from source

You need **Rust** (stable), **Node.js 20+** and **pnpm**.

```powershell
cd apps/desktop
pnpm install
pnpm tauri dev      # run in development
pnpm tauri build    # installer in target/release/bundle/nsis
```

Run the checks before a pull request:

```powershell
cargo fmt --all
cargo clippy --workspace -- -D warnings
cargo test --workspace
cd apps/desktop; pnpm check
```

### How it's built

| Path | What |
|---|---|
| `crates/refract-core` | Format registry, detection, `Backend` trait, route planner (Dijkstra over a conversion graph), job engine, tool discovery |
| `crates/refract-native-media` | Images, SVG, PDF and audio (in-process) |
| `crates/refract-native-data` | Data, tables, text, archives, subtitles, fonts, 3D (in-process) |
| `crates/refract-external` | Engines that drive external tools, plus downloads and engine installs |
| `crates/refract-compress` | Compression for images, GIFs (gifsicle), video and audio, with size estimates |
| `crates/refract-backends` | Wires every backend into one `Engine` |
| `crates/refract-cli` | The `refract` command |
| `apps/desktop` | Tauri 2 + Svelte 5 desktop app |

Every engine only declares *edges* ("I can turn X into Y at cost N"). The planner finds the cheapest route, so adding one engine improves every conversion that can pass through it. See [CLAUDE.md](CLAUDE.md) for the rules a new backend follows.

## Roadmap

- GPU-accelerated Whisper and larger models out of the box
- macOS and Linux builds

Already in: presets, offline Whisper subtitles, fit to size (e.g. under 8 MB), Explorer right-click menu, compression with a live size estimate, trimming, playlists and subtitles for downloads, history, watch folders, copy to clipboard and ShareX upload.

Ideas and pull requests are welcome.

## Made with Claude

Refract was designed and written together with **[Claude](https://claude.ai)**, Anthropic's AI, in Claude Code: the architecture, the Rust engines, the desktop app, the design and this README. A human decided what to build and how it should feel; Claude did most of the typing and reviewing.

## Responsible use

Only download content you have the rights to. Refract is a tool; you are responsible for how you use it and for respecting the terms of the sites you download from.

## License

[MIT](LICENSE-MIT). External engines keep their own licenses and are installed separately.

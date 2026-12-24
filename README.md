<p align="center">
  <img src="apps/desktop/app-icon.png" width="112" alt="Refract logo" />
</p>

<h1 align="center">Refract</h1>

<p align="center">
  <b>Convert, download and reshape files. Locally.</b><br/>
  A tiny desktop app and CLI that turns any file into the one you need, without uploading anything.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-7c5cff">
  <img alt="Rust" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-22d3ee">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-60a5fa">
  <img alt="Made with Claude" src="https://img.shields.io/badge/made%20with-Claude-a78bfa">
</p>

<p align="center">
  <img src="docs/screenshots/home.webp" width="760" alt="Refract start page with all tools" />
</p>

---

## Why Refract?

Online converters upload your files to someone else's server, show you ads and make you wait.
Refract runs **entirely on your computer**: drop a file, pick a format, done. No account, no upload, no tracking.

- **~200 formats, 3,600+ direct conversions.** Images, video, audio, documents, ebooks, data, archives, subtitles, fonts, 3D.
- **Smart routes.** Refract plans multi-step conversions on its own (for example `docx → pdf → png`) and picks the fastest chain.
- **Compress.** Shrink images, GIFs, videos and audio with one slider. You see the new size before you start, and every encoder setting is there if you want it.
- **Download videos and music.** Paste a link from YouTube, TikTok, Instagram, X, Twitch, Vimeo, Reddit, SoundCloud or 1,000+ other sites and get an MP4 or MP3. Trim it, grab whole playlists or subtitles, or convert it straight into something else.
- **Subtitles from speech.** Turn any video or song into SRT, VTT or a plain transcript with Whisper, fully offline.
- **PDF tools.** Merge PDFs and images, split, extract, delete or rotate pages, make scans searchable (OCR) and shrink big PDFs.
- **Edit images.** Crop, rotate, flip, resize, remove the background with a small local AI model (and touch it up with a brush), and copy the text out of any picture (or just the part you mark).
- **Video tools.** Cut clips into MP4, GIF or WebM on a filmstrip timeline, mute, extract audio, join videos, burn in subtitles and change the speed.
- **Audio tools.** Even out loudness (streaming, podcast, broadcast), trim on the waveform, fade in and out, cut silence, change tempo or pitch, join and split.
- **Metadata.** See and edit dates (created, modified, date taken), tags and document info, or strip everything (including GPS) in one click.
- **Presets.** Save the settings you use all the time and apply them with one click.
- **Lives in your tray.** A small window in the screen spot you choose, a global shortcut to open it, and it stays out of your way.
- **Fast and native.** Written in Rust. Most conversions happen in-process, heavy lifting is handed to proven tools such as FFmpeg and LibreOffice.

## A quick tour

| | |
|---|---|
| <img src="docs/screenshots/queue.webp" alt="File queue with a target format per file" /> **Convert anything.** Drop a mix of files, pick a target for each or one for all. | <img src="docs/screenshots/download.webp" alt="Download view" /> **Download.** Paste a link, choose MP4 or MP3 and the quality the video really has. |
| <img src="docs/screenshots/compress.webp" alt="Compress view with size estimate" /> **Compress.** One slider, the new size before you start, and a before / after preview. | <img src="docs/screenshots/video.webp" alt="Video tools with filmstrip timeline" /> **Video.** Cut on the filmstrip, extract or remove sound, subtitles, speed. |
| <img src="docs/screenshots/image.webp" alt="Image editor" /> **Image.** Remove the background, crop, resize, read text from the picture. | <img src="docs/screenshots/audio.webp" alt="Audio tools with waveform" /> **Audio.** Loudness, trim, fades, silence, tempo, pitch, join and split. |
| <img src="docs/screenshots/pdf.webp" alt="PDF tools with page thumbnails" /> **PDF.** Rotate, extract, split, merge and OCR with page previews. | <img src="docs/screenshots/metadata.webp" alt="Metadata editor" /> **Metadata.** Edit dates, camera info and tags, or strip it all. |

## Install

### Windows

1. Download `Refract_x.y.z_x64-setup.exe` from the [Releases](https://github.com/mdxwzl/refract/releases/latest) page.
2. Run it. No admin rights needed, it installs for your user only.
3. On first start, pick the optional engines you want (FFmpeg, LibreOffice, yt-dlp, …). Refract installs them for you via `winget`.

New versions show up inside the app: click **Update and restart** and Refract installs them itself.

> Windows SmartScreen may warn because the installer isn't code-signed yet: click **More info → Run anyway**.

### macOS

Needs macOS 14 or newer on Apple silicon.

1. Download `Refract_x.y.z_aarch64.dmg` from the [Releases](https://github.com/mdxwzl/refract/releases/latest) page, open it and drag Refract into **Applications**.
2. The app isn't notarized by Apple yet, so macOS blocks the first start: open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. New versions are announced in the app and link to the download.
3. On first start, pick the optional engines you want. Refract installs them with [Homebrew](https://brew.sh), so install that first if you don't have it.

What differs from Windows: files are sent to Refract with **Open With** in Finder instead of an Explorer menu entry, text in pictures is read by Apple's Vision framework, and ShareX upload is Windows only. In the shortcuts below, use <kbd>⌘</kbd> for <kbd>Ctrl</kbd>.

## Using the app

| Do this | How |
|---|---|
| Convert files | Drop them on the window (or click **Files** / **Folder**), choose a target, press **Convert** |
| Convert everything to one format | **All to…** in the bottom bar |
| Download a video or song (YouTube, TikTok, Instagram…) | **Download** in the sidebar, or press <kbd>Ctrl</kbd>+<kbd>V</kbd> with a link on your clipboard |
| Make a file smaller | **Compress** in the sidebar, or right-click a file |
| Fit a file under a size | **Fit under** 8 / 10 / 25 / 50 MB in the Compress view |
| Subtitles from speech | Right-click a video or song → **Generate subtitles** |
| Image, video, audio and PDF tools | Pick the tool in the sidebar, or right-click a file |
| Copy text out of a picture | **Image** → **Text in picture** (whole picture or a marked area) |
| Edit or remove metadata | Right-click a file → **Edit metadata…** / **Remove metadata** |
| Merge PDFs or join videos | Queue them, then right-click → **Merge** / **Join** |
| Is my site supported? | Download view → **supported sites**, or `refract sites <name>` |
| Paste a screenshot | <kbd>Ctrl</kbd>+<kbd>V</kbd> on the window |
| Tweak quality, size, bitrate… | The sliders icon on a file |
| Everything else | <kbd>Ctrl</kbd>+<kbd>K</kbd> opens the command palette |
| Show / hide Refract from anywhere | Set your own shortcut in **Settings → Open shortcut** |
| Keep your window size | **Settings → Window size → Save current size** |

Closing the window sends Refract to the tray (the menu bar on macOS). Left-click the tray icon to bring it back, right-click → **Quit** to exit.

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
refract tools install ffmpeg                    # install an engine
refract compress clip.gif --target-size 8       # fit under 8 MB
refract sites tiktok                            # is a site supported?
refract download <url> --audio --whisper        # MP3 plus subtitles from speech
refract pdf merge a.pdf b.pdf scan.jpg -o all.pdf
refract pdf ocr scan.pdf --lang eng             # make a scan searchable
refract image remove-bg portrait.jpg            # transparent PNG
refract video clip movie.mp4 --start 0:05 --end 0:12 --to gif
refract meta photo.jpg --all-dates "2024-05-01 12:00"
refract meta strip *.jpg --gps-only             # remove location only
refract *.png --to webp --name "{date}_{name}_{n:2}"
refract watch ./inbox --to pdf                  # convert new files as they arrive
```

Install the CLI for your user (adds it to `PATH`):

```powershell
cargo build --release -p refract-cli
.\scripts\install-cli.ps1
```

On macOS: `cargo install --path crates/refract-cli` puts it into `~/.cargo/bin`.

## Building from source

You need **Rust** (stable), **Node.js 20+** and **pnpm**.

```powershell
cd apps/desktop
pnpm install
pnpm tauri dev      # run in development
pnpm tauri build    # installer in target/release/bundle (nsis on Windows, dmg on macOS)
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
- Signed and notarized macOS builds
- Linux builds

Already in: PDF tools, image editing, video tools, metadata editing, file name patterns, clipboard paste, drag-out, in-app updates, presets, offline Whisper subtitles, fit to size (e.g. under 8 MB), Explorer right-click menu, compression with a live size estimate, trimming, playlists and subtitles for downloads, history, watch folders, copy to clipboard and ShareX upload.

Ideas and pull requests are welcome.

## Made with Claude

Refract was designed and written together with **[Claude](https://claude.ai)**, Anthropic's AI, in Claude Code: the architecture, the Rust engines, the desktop app, the design and this README. A human decided what to build and how it should feel; Claude did most of the typing and reviewing.

## Responsible use

Only download content you have the rights to. Refract is a tool; you are responsible for how you use it and for respecting the terms of the sites you download from.

## License

[MIT](LICENSE-MIT). External engines keep their own licenses and are installed separately.

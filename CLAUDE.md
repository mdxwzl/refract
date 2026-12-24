# refract — notes for contributors (human and AI)

Local-first file toolbox: convert between formats, compress images/GIFs/video/audio, and download video or audio from YouTube, TikTok and 1000+ other sites (yt-dlp). Rust workspace + Tauri 2 desktop app + `refract` CLI.

## Layout
- `crates/refract-core` — format registry (`formats_table.rs`), detection, `Backend` trait, route planner (`graph.rs`), `Engine` (runs routes), external tool discovery (`tools.rs`). Change its public API only when necessary and keep it backwards compatible.
- `crates/refract-native-media` — in-process image / vector / PDF / audio backends.
- `crates/refract-native-data` — in-process data, archive, subtitle, font, text backends.
- `crates/refract-external` — backends that spawn external tools (ffmpeg, soffice, pandoc, ebook-convert, gs, inkscape, magick, 7z).
- `crates/refract-compress` — size reduction per type (images, GIF via gifsicle, video/audio via FFmpeg), the slider levels, advanced options and size estimates.
- `crates/refract-pdf` — PDF tools on lopdf: merge (PDFs + images), split, extract, delete, rotate, info, and OCR (Ghostscript render + Tesseract). PDF compression lives in `refract-compress` (Ghostscript).
- `crates/refract-meta` — read, edit and strip metadata (file times, EXIF/GPS, audio tags, video and PDF info).
- `crates/refract-backends` — `all()` / `engine()` aggregating every backend.
- `crates/refract-cli` — the `refract` binary.
- `apps/desktop` — Tauri 2 + Svelte 5 GUI (convert queue, compress view, URL downloads, history, watch folders, tray, ShareX upload).

## Working on the desktop app
- Iterate in dev mode: `pnpm tauri dev` in `apps/desktop` (hot reload). Build installers only when a release is wanted.

## Changelog and releases
- `CHANGELOG.md` (English) is the text of the GitHub releases. Every change a user can notice gets an entry under `## [Unreleased]` in the same commit as the change: `### Added`, `### Changed`, `### Fixed` or `### Removed`. Leave out groups without entries.
- Write for users, one short line per change: what they can do now or what works again, not which code changed. Leave out refactoring, CI and docs.
- To release: compare `git log <last tag>..HEAD` with `[Unreleased]` and add what is missing, rename that heading to `## [x.y.z] - YYYY-MM-DD` and put an empty `## [Unreleased]` above it. If nothing changed for users, say so in one sentence.
- Then set the version in `Cargo.toml`, `apps/desktop/package.json` and `apps/desktop/src-tauri/tauri.conf.json`, run `cargo update --offline -w`, commit as `Release vX.Y.Z` and push main (ask the owner first). The workflow creates the tag; never push one.
- The changelog is also built into the app, which shows it after an update (`src-tauri/src/whats_new.rs`), so keep to the format: `### Group`, `- entry`, only `**bold**` and `` `code` `` inside.
- `scripts/release-notes.sh x.y.z` prints what the release will say. The workflow uses it too and stops when the section is missing or empty.

## Updates
- The Windows app installs new releases itself (`src-tauri/src/updater.rs`, tauri-plugin-updater). It needs `latest.json` in the GitHub release; without it the app only links to the release page. macOS always links.
- The release workflow signs the installer when the secret `TAURI_SIGNING_PRIVATE_KEY` is set (`tauri.updater.conf.json`). The public key is in `tauri.conf.json`. If the private key is lost, installed apps can never update themselves again.
- To try it in dev mode, set `REFRACT_UPDATE_URL` to a local `latest.json`.

## Backend rules
- Every crate exposes `pub fn backends() -> Vec<BackendRef>`.
- Edges use canonical format ids from `formats_table.rs` (e.g. `jpg`, not `jpeg`; `tar.gz`). Unknown ids are silently dropped by the graph — check with the `every_edge_uses_known_formats` style test.
- Cost: `COST_NATIVE` (10) for in-process, `COST_EXTERNAL` (30) for spawned tools, `COST_HEAVY` (60) for LibreOffice/Calibre; add `COST_LOSSY_PENALTY` for edges that lose structure.
- `multi_output` edges (PDF → pages, archive → extracted files) write `numbered_output(output, n)` siblings or exactly `output` if there is one result, and return all written paths.
- Always write to `req.output` (the engine moves it into place). Use `ctx.scratch` for temp files. Call `ctx.progress(f)` and `ctx.check_cancel()?` in loops.
- External processes: `refract_core::tools::find(key)` for the path, `tools::command(path)` (no console window) and `tools::run(tool, cmd, ctx.cancel_token())` (cancel + stderr tail in errors). Never invoke through a shell.
- Options: describe with `OptionSpec` in `Backend::options`, read with `req.options.i64_or("quality", 85)` etc. Keys are kebab-case; reuse common keys: `quality` (1–100), `width`, `height`, `dpi`, `bitrate`, `sample-rate`, `channels`, `fps`, `pages`, `compression-level`.
- Video re-encoding runs through `gpu::run` (`refract-external/src/gpu.rs`): build the arguments for libx264, it swaps in the graphics card when the user wants that and falls back on errors. Compression stays on the processor.
- Errors: `refract_core::Error::other(e)` / `Error::tool(..)`; no panics on bad input.

## macOS
- `tauri.macos.conf.json` is merged over `tauri.conf.json`: native title bar (overlay, traffic lights), `.app` + `.dmg`, ad-hoc signature. Its `windows` entry replaces the whole list, so keep both files in step.
- Apps started from Finder get a minimal `PATH`. Always look tools up with `tools::find` and start them with `tools::command`, which add the Homebrew folders.
- Engines are installed with Homebrew (`ToolInfo::brew`). FFmpeg and ImageMagick use the keg-only `-full` formulas: the plain ones lack libass, libvorbis and libwebp, or OpenJPEG and librsvg.
- UI wording that differs (⌘, Mac, Homebrew) goes into `src/lib/locales/mac.ts`, shortcuts through `keys()` in `src/lib/platform.ts`.
- Over SSH, build with `CI=true pnpm tauri build`: laying out the DMG window needs a Finder session.

## Conventions
- `cargo fmt` (max_width 120), `cargo clippy --workspace --all-targets -- -D warnings` clean (extra lints are set in the root `Cargo.toml`).
- Tests next to code; sample files are generated in tests (don't commit large binaries). Small fixtures go in `tests/corpus/`.
- Windows is the primary platform; keep code cross-platform.

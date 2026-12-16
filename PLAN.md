# refract — Project Plan

> A fast, local-first toolbox for files: convert every format that can sensibly become another one, compress images, GIFs, video and audio, and download video or audio from YouTube, TikTok, Instagram and 1000+ other sites.
> Desktop GUI for everyone, `refract` CLI for power users. Written in Rust.

Status: **in progress**. Convert, compress and download are built (2026-12-16).

---

## 1. Goals and non-goals

**Goals**
- Convert between as many formats as possible: images, audio, video, documents, spreadsheets, presentations, ebooks, archives, vectors, fonts, data/markup, subtitles, 3D, CAD (later).
- **Compress.** Make images, GIFs, video and audio smaller with one slider, a live size estimate and full advanced controls.
- **Download.** Save video or audio from YouTube, TikTok, Instagram, X, Twitch, Vimeo and 1000+ other sites (yt-dlp), with quality, trimming, playlists and subtitles.
- **Local and private.** Files never leave the machine. Unlike Convertio there are no uploads, no size limits and no queue.
- **Fast.** Native Rust for the common paths, parallel batch processing, streaming I/O, and no Electron.
- **Friendly GUI.** Drop files, pick a target, done. Sensible defaults, and advanced options are there but out of the way.
- **Power-user CLI.** Scriptable, pipe-friendly, globbing, batch jobs, JSON output, presets.

**Non-goals (v1)**
- No cloud or web service.
- No full editing features (cropping, filters, timelines). Simple trimming of downloads and size-reducing compression are in; anything beyond that may come later.
- No exotic proprietary formats that have no open decoder.

---

## 2. The key architectural insight

Convertio supports roughly 300 formats and about 25,600 conversion pairs. Nobody writes 25,600 converters. They:
1. **Decode** into a small set of *intermediate representations* (IRs), then
2. **Encode** from the IR to the target, and
3. **Chain** backends when no direct path exists (e.g. `.pages → .docx → .pdf → .png`).

refract does the same thing with a **conversion graph**:

- **Nodes** = formats (`png`, `mp4`, `docx`, …).
- **Edges** = a backend that can turn format A into format B. Each edge has a *cost* (speed and quality loss) and *capabilities* (lossless? keeps metadata? multi-page?).
- A request `X → Y` runs a **weighted shortest-path search** (Dijkstra) over the graph to find the best route. Adding one backend adds many edges at once, so the number of supported pairs grows multiplicatively.
- The GUI's "convert to…" menu is just *every node reachable from X*, grouped by category.

```
           ┌──────────── Conversion Graph (petgraph) ─────────────┐
 input ──► │ detect ─► plan route ─► run steps (temp files/pipes) │ ──► output
           └──────────────────────────────────────────────────────┘
                     ▲ edges registered by backends
   ┌─────────┬─────────┬──────────┬──────────┬──────────┬─────────┐
   │ native  │ ffmpeg  │LibreOffice│ pandoc  │ calibre  │ 7-zip … │
   │ (Rust)  │         │ headless │          │          │         │
   └─────────┴─────────┴──────────┴──────────┴──────────┴─────────┘
```

### Hybrid backend strategy
Pure Rust can't cover everything. Video codecs, Office documents and ebooks need mature external engines. So:

| Tier | What | Why |
|---|---|---|
| **Native (in-process Rust crates)** | Images, data formats, archives, subtitles, fonts, basic audio, PDF raster/merge | Zero dependencies, fastest, always available |
| **Bundled/managed tools** | FFmpeg, (later) libvips | Audio and video are a core feature, so it must just work |
| **Optional external tools** (detected on PATH, or downloaded on demand with the user's consent) | LibreOffice (`soffice --headless`), Pandoc, Calibre `ebook-convert`, Inkscape, Ghostscript, ImageMagick, Assimp | Huge format coverage. Too big or licence-awkward to bundle |

The GUI shows conversions that would need a missing tool as **"needs LibreOffice — Install"** instead of hiding them. The CLI has `refract doctor` to list what is available.

---

## 3. Tech stack

| Concern | Choice | Notes |
|---|---|---|
| Language | Rust (stable, edition 2024) | Cargo workspace |
| **GUI** | **Tauri 2 + Svelte 5 + TypeScript + Tailwind** *(recommended)* | Modern, polished UI with smooth animations, native drag-drop and small binaries (~10 MB versus Electron's 150 MB). The Rust core is called directly via commands/events. |
| GUI alternative | Slint or iced (pure Rust) | Smaller and more "all-Rust", but slower to reach a polished, modern look. See §9, decision 1. |
| CLI | `clap` v4 (derive), `indicatif` progress bars, `console`/`owo-colors`, `clap_complete` shell completions | |
| Async / parallelism | `tokio` (process orchestration, job queue), `rayon` (CPU-bound native work) | |
| Graph | `petgraph` | Dijkstra over format nodes |
| Format detection | `infer` (magic bytes) + extension + `mime_guess`, with our own signature table for edge cases | Never trust the extension alone |
| Errors / logging | `thiserror` (lib), `anyhow` (bins), `tracing` | |
| Config | `serde` + `toml`, `directories` for paths | User presets, tool paths |
| Testing | `insta` snapshots, `assert_cmd` for the CLI, a golden-file corpus, `criterion` benches | |
| Packaging | Tauri bundler (MSI/NSIS, DMG, AppImage/deb), `cargo-dist` for the CLI (winget, Homebrew, scoop) | |

### Native Rust crates per category (Tier 1)
- **Raster images:** `image` (PNG, JPEG, GIF, BMP, ICO, TIFF, WebP, TGA, PNM, QOI, HDR, EXR, DDS, farbfeld), `ravif`/`rav1e` (AVIF encode), `jxl-oxide` (JPEG XL decode), `heic` / `libheif-rs` (HEIC/HEIF), `rawloader`/`rawler` (camera RAW: CR2, NEF, ARW, DNG…), `psd` (PSD read), `fast_image_resize`, `oxipng`/`mozjpeg` (optimised output)
- **Vector:** `resvg`/`usvg` (SVG → PNG/PDF), `svg2pdf`
- **PDF:** `pdfium-render` (PDF → images/text, high fidelity), `lopdf` (merge/split), `printpdf`/`typst` (generate PDFs from images/text)
- **Data/markup:** `serde_json`, `serde_yaml`, `toml`, `quick-xml`, `csv`, `calamine` (XLSX/XLS/ODS read), `rust_xlsxwriter`, `pulldown-cmark`/`comrak` (Markdown → HTML), `rmp-serde` (MessagePack), `ciborium` (CBOR), `parquet`/`arrow` (Parquet, Arrow, CSV ↔ Parquet)
- **Archives:** `zip`, `tar`, `flate2`, `bzip2`, `xz2`/`liblzma`, `zstd`, `sevenz-rust`, `unrar` (extract only, because of the licence)
- **Audio:** `symphonia` (decode MP3, FLAC, WAV, OGG, AAC, ALAC…), `hound` (WAV), `rubato` (resample), with FFmpeg for encodes Rust can't do well
- **Subtitles:** SRT/VTT/ASS/SSA/SUB, using our own small parsers (they're simple)
- **Fonts:** `ttf-parser`, `woff2` / `allsorts` (TTF ↔ OTF ↔ WOFF ↔ WOFF2)
- **Text encodings:** `encoding_rs` (Latin-1 ↔ UTF-8, etc.)
- **3D (phase 4):** `tobj` (OBJ), `gltf`, `stl_io`, `ply-rs`, and Assimp for everything else

### External engines (Tiers 2 and 3)
| Engine | Covers |
|---|---|
| **FFmpeg** | All audio and video: MP4, MKV, WebM, MOV, AVI, FLV, WMV, MP3, AAC, OGG, Opus, FLAC, WMA, M4A, GIF↔video, video → audio, frame extraction |
| **LibreOffice headless** | DOC, DOCX, ODT, RTF, WPD, Pages(*), XLS, XLSX, ODS, Numbers(*), PPT, PPTX, ODP, Key(*), VSD, PUB → PDF/HTML/etc. |
| **Pandoc** | Markdown, reStructuredText, LaTeX, HTML, DOCX, ODT, EPUB, Org, AsciiDoc, MediaWiki, Jupyter, man… |
| **Calibre `ebook-convert`** | EPUB, MOBI, AZW3, FB2, LIT, PDB, LRF, CBZ/CBR, TXT |
| **Ghostscript** | PS, EPS, PDF/A, PDF compression |
| **Inkscape** | AI, CDR (partial), EMF, WMF, SVG ↔ PDF/EPS |
| **ImageMagick / libvips** | Long tail of rare image formats (PCX, XCF, DPX, JP2, …) |

(*) Apple iWork support in LibreOffice is partial.

Target for v1.0: **200+ formats and 10,000+ conversion pairs** when all optional tools are installed, and **~80 formats with no external tools** apart from the bundled FFmpeg.

---

## 4. Workspace layout

```
refract/
├─ Cargo.toml                  # workspace
├─ crates/
│  ├─ refract-core/                 # formats registry, detection, graph, planner, job engine, traits
│  ├─ refract-backends/             # one module per backend (feature-flagged)
│  │   ├─ native_image/  native_data/  native_archive/  native_audio/
│  │   ├─ native_pdf/    native_font/  native_subtitle/
│  │   └─ ffmpeg/  libreoffice/  pandoc/  calibre/  ghostscript/  inkscape/  magick/
│  ├─ ts-tools/                # discovery, version checks and managed downloads of external tools
│  └─ refract-cli/                  # `refract` binary
├─ apps/
│  └─ desktop/                 # Tauri 2 app
│      ├─ src-tauri/           # thin Rust layer that calls refract-core
│      └─ src/                 # Svelte 5 UI
├─ tests/corpus/               # sample files per format (small, licence-clean)
└─ docs/
```

### Core abstractions (sketch)
```rust
pub struct FormatId(&'static str);            // "png", "docx", …
pub struct Format { id, name, category, mime, extensions, magic: Option<Sig> }

pub trait Backend: Send + Sync {
    fn id(&self) -> &'static str;
    fn available(&self) -> Availability;      // Ready | Missing{tool} | Outdated
    fn edges(&self) -> Vec<Edge>;             // (from, to, cost, caps)
    fn options(&self, edge: &Edge) -> OptionSchema;  // drives both CLI flags and GUI controls
    fn convert(&self, job: &Step, ctx: &mut Ctx) -> Result<Output>;  // progress + cancel via ctx
}
```
`OptionSchema` is a single declarative description of the options (quality, bitrate, DPI, page range, resolution…). **The GUI renders it automatically and the CLI parses it as `-o key=value`**, so a new backend gets UI and CLI support for free.

---

## 5. UX

### Desktop GUI
Design language: clean, airy and modern, in the spirit of Raycast/Linear/Arc. Light and dark themes that follow the OS, one accent colour, Inter/system font, subtle motion, keyboard-first.

**Main flow (single window):**
1. **Drop zone** (the whole window accepts drops), plus "Browse" and paste from clipboard. Folders are expanded recursively.
2. **File queue.** Each row shows a thumbnail or icon, the name, the detected format, and a **target format picker**. The picker is a searchable popover grouped by category (Image, Document, Audio…), with "recent" and "popular" at the top.
3. **"Convert all to…"** for batch: one picker applies to every compatible file.
4. **Options drawer** (collapsed by default) with presets such as *Web-optimised*, *Max quality*, *Small file*, plus the auto-generated advanced controls.
5. **Convert.** Each row shows parallel progress bars, an ETA, and cancel/retry buttons. When it finishes: *Show in folder* and *Open*.
6. **Output location:** next to the original (default), a chosen folder, or "ask each time". Name collisions are resolved automatically (`file (1).png`) and the original is never overwritten silently.

**Extras:**
- **Command palette** (`Ctrl/Cmd+K`): "convert to webp", "open settings", …
- **Tools panel:** see which engines are installed and install missing ones with one click.
- **History** of recent jobs, with a re-run button.
- **OS integration (phase 3):** "Convert with refract" in the right-click menu of Explorer/Finder, plus a tray "quick convert".
- **i18n** from day 1 (EN + DE to start).

### CLI (`refract`)
```bash
refract photo.heic photo.jpg                   # infer target from output extension
refract *.png --to webp                        # batch, written next to the source files
refract ./raw/ --to jpg -o quality=85 --out ./export --recursive -j 8
refract talk.mp4 --to mp3 -o bitrate=192k
refract report.docx --to pdf
cat data.json | refract - --from json --to yaml > data.yaml   # stdin/stdout
refract formats                                # list every format
refract formats docx                           # what can docx become?
refract route pages png                        # show the chosen conversion route
refract info file.xyz                          # detected format, metadata
refract doctor                                 # list installed/missing engines
refract tools install libreoffice              # managed install where supported
refract preset save web -o quality=80 -o max-width=1920
refract ... --preset web --json                # machine-readable output for scripts
refract completions powershell|bash|zsh|fish
```
Principles: sensible defaults, `--dry-run`, `--overwrite`/`--skip-existing`, non-zero exit codes per failure class, quiet by default when piped, and progress bars in a TTY.

---

## 6. Performance and robustness
- Planner and graph are built once at startup (lazily); detection reads only the first 4 KB.
- A batch job queue with a global concurrency limit (CPU count for native work, fewer for heavy FFmpeg/LibreOffice jobs). LibreOffice runs as a **persistent headless instance** (UNO/`unoserver`-style), so it doesn't pay the 2–3 s cold start for every file.
- Stream wherever possible (pipes between steps). Otherwise use temp files in a per-job scratch directory that is always cleaned up.
- Cancellation via `CancellationToken`, and child processes are killed on cancel.
- Every external process runs with timeouts, with stderr captured into a readable error message.
- Security: never execute anything from input files. External tools are invoked with argument arrays, never through a shell. Untrusted Office files run with macros disabled.

---

## 7. Licensing and distribution
- refract itself: **MIT**.
- FFmpeg: ship an **LGPL build** (dynamically linked or as a sidecar binary), or download it on first run. Avoid GPL-only codecs (x264/x265) in the bundled build. They are available if the user points us at their own FFmpeg.
- LibreOffice (MPL), Pandoc (GPL), Calibre (GPL), Ghostscript (AGPL), and unrar's licence are all invoked as **separate processes and never bundled or linked**. This keeps refract licence-clean.
- pdfium: BSD, so it's fine to bundle.

---

## 8. Roadmap

### Phase 0 — Foundations (≈1 week)
- Workspace, CI (GitHub Actions: Windows/macOS/Linux, clippy, fmt, tests), core types, format registry, detection, graph planner, `Backend` trait, `OptionSchema`.
- `refract formats | route | info | doctor`.

### Phase 1 — Native MVP + CLI (≈2 weeks)
- Native backends for images (incl. HEIC/AVIF/WebP/JXL decode/RAW), SVG, data formats (JSON/YAML/TOML/XML/CSV/XLSX), archives, subtitles, fonts, and PDF ↔ images.
- Complete `refract convert` with batch, globbing, stdin/stdout, presets and JSON output.
- Golden-file test corpus and benchmarks.

### Phase 2 — Desktop GUI (≈2–3 weeks)
- Tauri app: drop zone, queue, format picker, options drawer, progress, settings, themes, command palette, history.
- Thumbnails/previews.

### Phase 3 — External engines (≈2–3 weeks)
- FFmpeg (bundled sidecar): full audio/video matrix with progress parsed from `-progress`.
- LibreOffice, Pandoc, Calibre, Ghostscript, Inkscape, ImageMagick adapters.
- Tool discovery and managed installs (`refract tools install`, GUI "Install" buttons).
- Multi-hop routes exercised end-to-end.

### Phase 4 — Polish and reach
- Installers + auto-update, winget/Homebrew/scoop, shell context menu, tray quick-convert.
- 3D, CAD (DXF), OCR (Tesseract: image/PDF → text/searchable PDF), and extras such as PDF merge/split/compress.
- Plugin story: declarative TOML "recipe" backends for wrapping any CLI tool without writing Rust.

---

## 9. Decisions needed from you

1. **GUI framework:** Tauri 2 + Svelte *(recommended: best path to a really polished modern UI)* or a pure-Rust UI (Slint/iced)?
2. **External engines:** is the hybrid approach OK (bundle FFmpeg, optional LibreOffice/Pandoc/Calibre…)? It's the only realistic way to get close to Convertio's coverage.
3. **Platforms:** Windows-first with macOS/Linux kept working in CI, or all three equal from the start?
4. **Licence** for refract: MIT/Apache-2.0 dual?
5. **Name of the CLI binary:** `refract` (short) or `refract`?

//! Command-line definition (clap) and argv normalisation.

use clap::{ArgAction, Args, Parser, Subcommand};
use clap_complete::Shell;
use std::ffi::OsString;

const EXAMPLES: &str = "\
Examples:
  refract photo.heic --to jpg                 convert next to the input
  refract photo.heic photo.jpg                input and output file
  refract *.png --to webp -o quality=80       batch with options
  refract scan.png --to pdf -o via=tesseract  force a specific backend (see `refract route`)
  refract docs/ -r --to pdf -O out/           whole folder tree into out/
  refract talk.mp4 --to srt -o model=small -o language=de   offline speech-to-text subtitles
  cat a.csv | refract - --from csv --to json  stdin to stdout
  refract compress clip.gif --target-size 8   shrink a GIF, image, PDF, video or audio file
  refract pdf merge a.pdf scan.jpg -o all.pdf merge PDFs and images (also split, extract, rotate, ocr)
  refract video clip talk.mp4 --start 0:05 --end 0:12   a GIF of those seconds (also mute, join, subs, speed)
  refract audio normalize podcast.mp3 --target podcast   loudness to -16 LUFS (also trim, fade, silence, split ...)
  refract download <URL> --audio              save a video's audio as MP3
  refract meta photo.jpg                      show dates, EXIF, tags; edit with --set, remove with `meta strip`
  refract sites tiktok                        is my site supported for downloads?
  refract formats png                         what can a PNG become?
  refract options png webp                    every option of a conversion
  refract watch ~/Downloads --to webp         convert new files automatically
  refract doctor                              which backends and tools are ready";

#[derive(Parser, Debug)]
#[command(
    name = "refract",
    version,
    about = "refract: convert, compress and download files, all on your PC.",
    long_about = "refract: convert, compress and download files, all on your PC.\n\n\
        Convert between 400+ formats, shrink images, GIFs, video and audio, download video or audio from \
        YouTube, TikTok and 1000+ other sites, and make subtitles from speech (Whisper). Nothing leaves \
        your machine.\n\n\
        Running `refract <files> --to <format>` is shorthand for `refract convert`.",
    after_help = EXAMPLES,
    arg_required_else_help = true,
    subcommand_required = true
)]
pub struct Cli {
    /// More logging (-v info, -vv debug, -vvv trace).
    #[arg(short, long, action = ArgAction::Count, global = true)]
    pub verbose: u8,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Convert files (default when no subcommand is given).
    Convert(ConvertArgs),
    /// Compress images, GIFs, PDFs, video and audio in their own format with one strength level.
    Compress(CompressArgs),
    /// PDF tools: merge, split, extract, delete or rotate pages, OCR, info.
    Pdf(PdfArgs),
    /// Light video tools: clip to GIF/MP4/WebM, mute, join, burn in subtitles, speed, rotate, extract audio.
    Video(VideoArgs),
    /// Audio tools: normalize loudness, trim, fade, remove silence, volume, speed, pitch, mono/stereo, join, split.
    Audio(AudioArgs),
    /// Light image editing: crop, rotate, flip, resize, remove the background.
    Image(ImageArgs),
    /// Download a video or audio from a URL (`YouTube` and many other sites), optionally with subtitles.
    Download(DownloadArgs),
    /// Show, edit or remove a file's metadata: dates, EXIF/GPS, audio tags, video and PDF info.
    Meta(MetaArgs),
    /// List the sites downloads work for, or check whether a link is supported.
    Sites(SitesArgs),
    /// Convert new files in a folder automatically (runs until Ctrl+C).
    Watch(WatchArgs),
    /// Save the image on the clipboard (a screenshot, say) as PNG, or convert it to another format.
    Paste(PasteArgs),
    /// List formats, or the targets a format can be converted to.
    Formats(FormatsArgs),
    /// Show the planned route between two formats and its options.
    Route(RouteArgs),
    /// List every option (key, values, default) of a conversion.
    Options(RouteArgs),
    /// Detect a file's format and show what it can become.
    Info(InfoArgs),
    /// Check backends and external tools.
    #[command(after_help = "Examples:\n  refract doctor\n  refract doctor --json")]
    Doctor(JsonFlag),
    /// List or install external tools (ffmpeg, yt-dlp, Whisper, ...).
    #[command(
        subcommand,
        after_help = "Examples:\n  refract tools list                          what is installed (and which Whisper models)\n  refract tools install ffmpeg\n  refract tools update yt-dlp                 yt-dlp -U (or winget / brew upgrade)\n  refract tools install yt-dlp --yes\n  refract tools install whisper --model small"
    )]
    Tools(ToolsCmd),
    /// Manage saved presets for convert and compress.
    #[command(
        subcommand,
        after_help = "Examples:\n  refract preset save web --to webp -o quality=80          then: refract photo.png --preset web\n  refract preset save small-web --kind compress --level 70 -o max-width=1920\n                                                           then: refract compress a.jpg --preset small-web\n  refract preset list\n  refract preset rm web"
    )]
    Preset(PresetCmd),
    /// Generate shell completions (bash, zsh, fish, powershell, elvish).
    #[command(after_help = "Example:\n  refract completions powershell | Out-String | Invoke-Expression")]
    Completions {
        /// Target shell.
        shell: Shell,
    },
}

pub const SUBCOMMANDS: &[&str] = &[
    "convert",
    "compress",
    "pdf",
    "video",
    "audio",
    "image",
    "download",
    "meta",
    "sites",
    "watch",
    "paste",
    "formats",
    "route",
    "options",
    "info",
    "doctor",
    "tools",
    "preset",
    "completions",
    "help",
];

#[derive(Args, Debug, Clone, Default)]
#[command(after_help = "\
Examples:
  refract convert a.png b.png --to webp
  refract convert 'photos/*.heic' --to jpg -o quality=90 -O out/
  refract convert in/ --recursive --to mp3 -j 4 --dry-run
  refract convert report.docx --to pdf --json
  refract convert *.png --to webp --name '{date}_{name}_{n:3}'   rename while converting: 2024-05-01_cat_001.webp
  refract convert talk.mp4 --to srt -o model=small -o language=de   Whisper subtitles (`refract tools install whisper`)
  refract convert photo.png --to webp --preset web   saved settings (`refract preset save --help`)
  refract options png webp                          list the -o keys for a conversion

Exit codes: 0 ok, 1 some failed, 2 usage error, 3 tool missing, 130 cancelled.")]
pub struct ConvertArgs {
    /// Input files, directories, globs, or `-` for stdin.
    #[arg(value_name = "INPUT", required = true)]
    pub inputs: Vec<String>,
    /// Target format (id or extension, e.g. png, mp3, docx).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// Source format (otherwise detected from the content). Required for stdin.
    #[arg(short, long, value_name = "FMT")]
    pub from: Option<String>,
    /// Output directory, output file (single input), or `-` for stdout.
    #[arg(short = 'O', long = "out", value_name = "DIR|FILE")]
    pub out: Option<String>,
    /// Conversion option, repeatable (see `refract route <from> <to>`); `-o via=<backend>` forces an engine.
    #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
    pub options: Vec<String>,
    /// Apply a saved convert preset (explicit -o options win).
    #[arg(short, long, value_name = "NAME")]
    pub preset: Option<String>,
    /// Parallel jobs (default: CPU count, max 8).
    #[arg(short, long, value_name = "N")]
    pub jobs: Option<usize>,
    /// Descend into directories.
    #[arg(short, long)]
    pub recursive: bool,
    /// Replace existing output files (default: pick a unique name).
    #[arg(long, conflicts_with = "skip_existing")]
    pub overwrite: bool,
    /// Skip inputs whose output already exists.
    #[arg(long)]
    pub skip_existing: bool,
    /// Output file name pattern, e.g. "{date}_{name}_{n:3}". Tokens: {name} {n} {date} {time} {created} {width} {height} {format} {ext}.
    #[arg(long, value_name = "PATTERN")]
    pub name: Option<String>,
    /// Counter offset for `{n}` (used by `watch`).
    #[arg(skip)]
    pub name_offset: usize,
    /// Show what would be done without converting.
    #[arg(long)]
    pub dry_run: bool,
    /// Print one JSON object per file (JSON Lines).
    #[arg(long)]
    pub json: bool,
    /// Only print errors.
    #[arg(short, long)]
    pub quiet: bool,
}

#[derive(Args, Debug, Clone)]
#[command(after_help = "\
Examples:
  refract download https://youtu.be/dQw4w9WgXcQ                    MP4 into the current folder
  refract download <URL> --audio --quality 192                     MP3 at 192 kbit/s
  refract download <URL> --quality 720 --out ~/Videos              MP4 up to 720p
  refract download <URL> --audio --to flac                         then convert to FLAC
  refract download <URL> --quality 2160                            4K (VP9/AV1 in MP4)
  refract download <URL> --start 1:23 --end 2:10                   only that part
  refract download <PLAYLIST-URL> --playlist -O ~/Music --audio    whole playlist, as MP3
  refract download <URL> --sub-langs en,fr                         embed English+French subtitles (or `all`)
  refract download <URL> --audio --whisper --whisper-language en   subtitles (.srt) from the speech

Check a site first with `refract sites --check <URL>`.
Requires yt-dlp (`refract tools install yt-dlp`); MP3 and merging also need ffmpeg.")]
pub struct DownloadArgs {
    /// Link to the video or audio.
    #[arg(value_name = "URL")]
    pub url: String,
    /// Download audio only, as MP3.
    #[arg(short, long)]
    pub audio: bool,
    /// Video: best (H.264, plays everywhere), 2160 (4K, VP9/AV1), 1080, 720, 480, 360 (max height). Audio: best, 320, 192, 128 (kbit/s).
    #[arg(short, long, value_name = "Q")]
    pub quality: Option<String>,
    /// Output directory (default: current directory).
    #[arg(short = 'O', long = "out", value_name = "DIR")]
    pub out: Option<std::path::PathBuf>,
    /// Convert the download to this format afterwards (e.g. webm, flac, wav). Not with --whisper.
    #[arg(short, long, value_name = "FMT", conflicts_with = "whisper")]
    pub to: Option<String>,
    /// Start of the part to keep (e.g. 1:23 or 83.5).
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// End of the part to keep.
    #[arg(long, value_name = "TIME")]
    pub end: Option<String>,
    /// Download the whole playlist, as MP3 named after it.
    #[arg(long)]
    pub playlist: bool,
    /// Download and embed subtitles (video only; English and German unless --sub-langs is given).
    #[arg(long)]
    pub subs: bool,
    /// Subtitle languages to embed, comma separated: en,de,pt-BR or `all` (implies --subs).
    #[arg(long, value_name = "LIST")]
    pub sub_langs: Option<String>,
    /// Write an .srt from the speech with Whisper after the download (offline; `refract tools install whisper`).
    #[arg(long)]
    pub whisper: bool,
    /// Whisper model: tiny, base, small or medium (default: base).
    #[arg(long, value_name = "NAME", requires = "whisper")]
    pub whisper_model: Option<String>,
    /// Spoken language for Whisper, e.g. en, de, or auto (default: auto).
    #[arg(long, value_name = "CODE", requires = "whisper")]
    pub whisper_language: Option<String>,
    /// Only print errors.
    #[arg(long)]
    pub quiet: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract compress photo.jpg                       level 50, writes photo-compressed.jpg
  refract compress clip.gif --level 80             stronger
  refract compress movie.mp4 -o codec=h265 -o max-height=720
  refract compress song.wav -o bitrate=128 --out ~/Music
  refract compress clip.gif --target-size 8        fit under 8 MB (also jpg, png, webp, avif, video)
  refract compress photo.jpg --preset small-web    saved compress preset
  refract compress --list-options mp4              every advanced option of a format
  refract compress --list-options gif --json       the same, machine readable

Advanced options are the same keys the app shows; `--list-options <format>` prints them with their values.
Supported: jpg, png, webp, avif, gif, pdf, mp4, mov, mkv, webm, mp3, m4a, ogg, opus, wav, flac.")]
pub struct CompressArgs {
    /// Files to compress.
    #[arg(required_unless_present = "list_options", value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    /// Compression strength, 0 (light) to 100 (strong). Default 50, or the preset's.
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub level: Option<u8>,
    /// Fit under this many MB (images, GIF, PDF, video); same as `-o mode=size -o target-size=N`.
    #[arg(short = 't', long, value_name = "MB")]
    pub target_size: Option<f64>,
    /// Apply a saved compress preset (explicit --level and -o win).
    #[arg(short, long, value_name = "NAME")]
    pub preset: Option<String>,
    /// Print the advanced options of this format (key, values, default) and exit.
    #[arg(long, value_name = "FMT", conflicts_with_all = ["files", "target_size", "preset", "out"])]
    pub list_options: Option<String>,
    /// With --list-options: machine-readable output.
    #[arg(long, requires = "list_options")]
    pub json: bool,
    /// Advanced option, repeatable (e.g. -o quality=70 -o codec=h265).
    #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
    pub options: Vec<String>,
    /// Output directory (default: next to each input).
    #[arg(short = 'O', long = "out", value_name = "DIR")]
    pub out: Option<std::path::PathBuf>,
    /// Output file name pattern instead of `<name>-compressed`, e.g. "{name}_small" (tokens: see `refract convert --help`).
    #[arg(long, value_name = "PATTERN")]
    pub name: Option<String>,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract pdf info report.pdf                     pages, page size, encrypted?, has a text layer?
  refract pdf merge a.pdf b.pdf photo.jpg -o all.pdf   PDFs and images, in the order given
  refract pdf merge *.jpg --a4 -o album.pdf       every image on an A4 page
  refract pdf split book.pdf                      one file per page into book-split/
  refract pdf split book.pdf --ranges 1-3,4-      one file per range
  refract pdf extract book.pdf --pages 1-3,8      keep only these pages (order as written)
  refract pdf delete book.pdf --pages 2           remove pages
  refract pdf rotate scan.pdf --angle 90          all pages, or --pages 1,3
  refract pdf ocr scan.pdf --lang deu+eng         make a scanned PDF searchable (Tesseract)
  refract compress report.pdf --target-size 2     shrink a PDF (Ghostscript)

Pages: `1-3,5,7-` (a trailing dash runs to the last page). Outputs go next to the input unless -o / -O is given;
existing files are never overwritten.")]
pub struct PdfArgs {
    #[command(subcommand)]
    pub sub: PdfSub,
}

#[derive(Subcommand, Debug)]
pub enum PdfSub {
    /// Merge PDFs and images (one page each) into one PDF, in the order given.
    Merge(PdfMergeArgs),
    /// Split into one file per page, or per range.
    Split(PdfSplitArgs),
    /// Keep only the given pages.
    Extract(PdfPagesArgs),
    /// Remove the given pages.
    Delete(PdfPagesArgs),
    /// Rotate pages clockwise.
    Rotate(PdfRotateArgs),
    /// Make a scanned PDF searchable (renders pages, runs Tesseract).
    Ocr(PdfOcrArgs),
    /// Show pages, page size, encryption and whether the PDF has text.
    Info(PdfInfoArgs),
}

#[derive(Args, Debug)]
pub struct PdfMergeArgs {
    /// PDFs and images, in page order.
    #[arg(required = true, value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    /// Output file (default: merged.pdf next to the first file).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
    /// Put every image on an A4 page instead of sizing the page to the image.
    #[arg(long)]
    pub a4: bool,
}

#[derive(Args, Debug)]
pub struct PdfSplitArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// One file per range, e.g. 1-3,4-,9 (default: one file per page).
    #[arg(long, value_name = "RANGES")]
    pub ranges: Option<String>,
    /// Output folder (default: <name>-split next to the file).
    #[arg(short = 'O', long = "out-dir", value_name = "DIR")]
    pub out_dir: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct PdfPagesArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Pages, e.g. 1-3,8 or 5-.
    #[arg(long, required = true, value_name = "PAGES")]
    pub pages: String,
    /// Output file (default: next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct PdfRotateArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Degrees clockwise.
    #[arg(long, required = true, value_parser = ["90", "180", "270"], value_name = "DEGREES")]
    pub angle: String,
    /// Only these pages (default: all).
    #[arg(long, value_name = "PAGES")]
    pub pages: Option<String>,
    /// Output file (default: <name>-rotated.pdf).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct PdfOcrArgs {
    #[arg(value_name = "FILE", required_unless_present = "list_langs")]
    pub file: Option<std::path::PathBuf>,
    /// Tesseract language(s), e.g. eng or deu+eng.
    #[arg(long, default_value = "eng", value_name = "LANG")]
    pub lang: String,
    /// Resolution pages are rendered at.
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u32).range(72..=600), value_name = "DPI")]
    pub dpi: u32,
    /// Output file (default: <name>-ocr.pdf).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
    /// List the installed OCR languages and exit.
    #[arg(long, conflicts_with = "out")]
    pub list_langs: bool,
}

#[derive(Args, Debug)]
pub struct PdfInfoArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(
    args_conflicts_with_subcommands = true,
    after_help = "\
Examples:
  refract meta photo.jpg                                   show every field
  refract meta photo.jpg --json                            the same, machine readable
  refract meta photo.jpg --set date-taken=\"2024-05-01 12:00:00\" gps=remove
  refract meta photo.jpg --set created=2024-05-01 modified=2024-05-01   (creation time: Windows and macOS)
  refract meta song.mp3 --set title=Intro artist=Me album=Demo year=2024
  refract meta report.pdf --set author=\"Jane Doe\" title=Report
  refract meta clip.mp4 --set creation-time=\"2024-05-01 12:00\"
  refract meta photo.jpg --all-dates \"2024-05-01 12:00\"      file times and the format's own date
  refract meta strip photo.jpg                             remove EXIF, GPS, XMP, IPTC
  refract meta strip *.jpg --gps-only                      remove only the location
  refract meta strip song.mp3 --keep-cover

Dates are local time: \"YYYY-MM-DD HH:MM:SS\", \"YYYY-MM-DD HH:MM\" or \"YYYY-MM-DD\".
Keys depend on the file (see `refract meta <file>`). `date` means the date taken (photo), creation time
(video) or creation date (PDF); `year` is the audio date. A key with an empty value (`--set title=`), or
`gps=remove` / `cover=remove`, removes it. Files are edited in place and keep their times unless you set them."
)]
pub struct MetaArgs {
    #[command(subcommand)]
    pub sub: Option<MetaSub>,
    /// File to show or edit.
    #[arg(value_name = "FILE")]
    pub file: Option<std::path::PathBuf>,
    /// Change fields, e.g. --set title=Intro artist=Me (repeatable).
    #[arg(long = "set", value_name = "KEY=VALUE", num_args = 1.., action = ArgAction::Append, requires = "file")]
    pub set: Vec<String>,
    /// Set every date of the file (file times and the format's own date).
    #[arg(long, value_name = "DATETIME", requires = "file")]
    pub all_dates: Option<String>,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum MetaSub {
    /// Remove metadata in place (EXIF/GPS/XMP/IPTC, audio tags, video and PDF info).
    #[command(after_help = "\
Examples:
  refract meta strip photo.jpg
  refract meta strip 'trip/*.jpg' --gps-only
  refract meta strip photo.jpg --no-keep-orientation
  refract meta strip song.flac --keep-cover")]
    Strip(MetaStripArgs),
}

#[derive(Args, Debug)]
pub struct MetaStripArgs {
    /// Files (globs allowed).
    #[arg(value_name = "FILE", required = true)]
    pub files: Vec<String>,
    /// Remove only the location (GPS).
    #[arg(long)]
    pub gps_only: bool,
    /// Audio: keep the cover art.
    #[arg(long)]
    pub keep_cover: bool,
    /// Images: also remove the orientation tag (photos may then show rotated).
    #[arg(long)]
    pub no_keep_orientation: bool,
    /// Machine-readable output (JSON Lines).
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract sites                                 every supported site
  refract sites tiktok                          search by name
  refract sites --check https://youtu.be/abc    is this link supported?
  refract sites --json | jq length              machine-readable list

The list comes from yt-dlp (`refract tools install yt-dlp`) and is cached per yt-dlp version.
Exit code with --check: 0 supported, 1 not supported.")]
pub struct SitesArgs {
    /// Only sites whose name contains this text (case-insensitive).
    #[arg(value_name = "QUERY", conflicts_with = "check")]
    pub query: Option<String>,
    /// Tell whether this link can be downloaded.
    #[arg(long, value_name = "URL")]
    pub check: Option<String>,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug, Clone)]
#[command(after_help = "\
Examples:
  refract watch ~/Downloads --to webp                 convert new images as they arrive
  refract watch inbox/ --to mp3 -o bitrate=192 -O out/
  refract watch shots/ --to jpg --preset web --recursive

Files that are still being written (.part, .crdownload, ...) wait until they are complete.
Existing files are left alone. Stop with Ctrl+C.")]
pub struct WatchArgs {
    /// Folder to watch.
    #[arg(value_name = "DIR")]
    pub dir: std::path::PathBuf,
    /// Target format for every new file (files of other kinds that cannot become it are reported and skipped).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// Conversion option, repeatable (see `refract options <from> <to>`).
    #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
    pub options: Vec<String>,
    /// Apply a saved convert preset.
    #[arg(short, long, value_name = "NAME")]
    pub preset: Option<String>,
    /// Output directory (default: next to each file).
    #[arg(short = 'O', long = "out", value_name = "DIR")]
    pub out: Option<std::path::PathBuf>,
    /// Output file name pattern, e.g. "{date}_{name}" (tokens: see `refract convert --help`).
    #[arg(long, value_name = "PATTERN")]
    pub name: Option<String>,
    /// Also watch sub-folders.
    #[arg(short, long)]
    pub recursive: bool,
}

#[derive(Args, Debug, Clone, Default)]
pub struct JsonFlag {
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract formats                  every known format
  refract formats --category audio
  refract formats docx             targets for DOCX (missing tools shown in yellow)")]
pub struct FormatsArgs {
    /// Show the targets this format can be converted to.
    pub format: Option<String>,
    /// Only this category (image, audio, video, document, ...).
    #[arg(short, long, value_name = "CAT")]
    pub category: Option<String>,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract route docx png        steps, backends and options for DOCX -> PNG
  refract options png webp      only the options (-o key=value) of PNG -> WEBP
  refract route docx epub --json")]
pub struct RouteArgs {
    /// Source format (id or extension).
    pub from: String,
    /// Target format.
    pub to: String,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract info photo.heic
  refract info report.docx --json")]
pub struct InfoArgs {
    /// File to inspect.
    pub file: std::path::PathBuf,
    /// Machine-readable output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug, Clone)]
#[command(after_help = "\
Examples:
  refract paste                       save the clipboard image as clipboard.png here
  refract paste --to jpg              convert it to JPG
  refract paste --to webp -O shots/   into another folder

Windows, macOS and Linux clipboards are supported; only images are read.")]
pub struct PasteArgs {
    /// Target format (default: save as PNG).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// Output folder (default: the current folder).
    #[arg(short = 'O', long = "out", value_name = "DIR")]
    pub out: Option<String>,
    /// Replace an existing clipboard file instead of picking a unique name.
    #[arg(long)]
    pub overwrite: bool,
}

#[derive(Subcommand, Debug)]
pub enum ToolsCmd {
    /// List known external tools and whether they were found.
    List(JsonFlag),
    /// Update yt-dlp (it goes stale quickly; fixes most "unable to extract" errors).
    Update {
        /// What to update: `yt-dlp` (default) or `all`.
        #[arg(default_value = "yt-dlp")]
        key: String,
    },
    /// Install a tool (winget, Homebrew or a direct download).
    Install {
        /// Tool key, e.g. ffmpeg, pandoc (see `refract tools list`).
        key: String,
        /// Don't ask for confirmation.
        #[arg(short, long)]
        yes: bool,
        /// For `whisper`: also download this speech model (tiny, base, small, medium). Default: base.
        #[arg(long, value_name = "NAME")]
        model: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum PresetCmd {
    /// Save (or replace) a preset for `convert` or `compress`.
    Save {
        /// Preset name.
        name: String,
        /// What the preset is for.
        #[arg(short, long, value_enum, default_value = "convert")]
        kind: PresetKindArg,
        /// Option, repeatable (see `refract options` / `refract compress --list-options`).
        #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
        options: Vec<String>,
        /// Convert presets: default target format.
        #[arg(short, long, value_name = "FMT")]
        to: Option<String>,
        /// Compress presets: strength 0 (light) to 100 (strong).
        #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=100))]
        level: Option<u8>,
    },
    /// List saved presets.
    List,
    /// Delete a preset.
    Rm {
        /// Preset name.
        name: String,
    },
}

#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKindArg {
    Convert,
    Compress,
}

/// Make `refract a.png --to jpg` work: insert `convert` unless the first real
/// argument is a subcommand (or a help/version flag).
pub fn normalize_args(args: Vec<OsString>) -> Vec<OsString> {
    let mut i = 1;
    while let Some(a) = args.get(i).and_then(|a| a.to_str()) {
        if matches!(a, "-v" | "-vv" | "-vvv" | "--verbose") {
            i += 1;
        } else {
            break;
        }
    }
    let Some(first) = args.get(i) else { return args };
    let s = first.to_string_lossy();
    if SUBCOMMANDS.contains(&s.as_ref()) || matches!(s.as_ref(), "-h" | "--help" | "-V" | "--version") {
        return args;
    }
    let mut out = args;
    out.insert(i, "convert".into());
    out
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract image crop photo.jpg --aspect 16:9          centered crop       -> photo-cropped.jpg
  refract image crop photo.jpg --rect 100,50,800,600  x,y,width,height in pixels
  refract image rotate photo.jpg --angle 90           clockwise           -> photo-rotated.jpg
  refract image flip photo.jpg --horizontal           mirror left-right
  refract image resize photo.jpg --width 800          height follows
  refract image resize photo.jpg --fit 1920x1080      fit inside a box
  refract image resize photo.jpg --percent 50
  refract image remove-bg portrait.jpg                transparent PNG     -> portrait-nobg.png
  refract image remove-bg portrait.jpg --color '#ffffff' --feather 2

Outputs go next to the input (-o FILE, -O DIR to choose); existing files are never overwritten. --in-place
replaces the input instead. Background removal runs a small model locally; install it once with
`refract tools install bg-model` (4.7 MB).")]
pub struct ImageArgs {
    #[command(subcommand)]
    pub sub: ImageSub,
}

#[derive(Subcommand, Debug)]
pub enum ImageSub {
    /// Crop to a pixel rectangle or a centered aspect ratio.
    Crop(ImageCropArgs),
    /// Rotate clockwise by 90, 180 or 270 degrees.
    Rotate(ImageRotateArgs),
    /// Mirror horizontally or vertically.
    Flip(ImageFlipArgs),
    /// Resize by width, height, percent or to fit a box (Lanczos3).
    Resize(ImageResizeArgs),
    /// Remove the background with a local AI model (transparent PNG/WebP, or a solid colour).
    RemoveBg(ImageRemoveBgArgs),
}

/// Where the edited file goes.
#[derive(Args, Debug)]
pub struct ImageOut {
    /// Output file (default: <name>-<suffix>.<ext> next to the input).
    #[arg(short, long, value_name = "FILE", conflicts_with_all = ["out_dir", "in_place"])]
    pub out: Option<std::path::PathBuf>,
    /// Output folder.
    #[arg(short = 'O', long = "out-dir", value_name = "DIR", conflicts_with = "in_place")]
    pub out_dir: Option<std::path::PathBuf>,
    /// Replace the input file.
    #[arg(long)]
    pub in_place: bool,
}

#[derive(Args, Debug)]
pub struct ImageCropArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Pixel rectangle x,y,width,height.
    #[arg(long, value_name = "X,Y,W,H", conflicts_with = "aspect", required_unless_present = "aspect")]
    pub rect: Option<String>,
    /// Centered crop to this ratio: 1:1, 4:3, 16:9, 9:16, 3:2 ...
    #[arg(long, value_name = "W:H")]
    pub aspect: Option<String>,
    #[command(flatten)]
    pub out: ImageOut,
}

#[derive(Args, Debug)]
pub struct ImageRotateArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Degrees clockwise.
    #[arg(long, required = true, value_parser = ["90", "180", "270"], value_name = "DEGREES")]
    pub angle: String,
    #[command(flatten)]
    pub out: ImageOut,
}

#[derive(Args, Debug)]
pub struct ImageFlipArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Mirror left-right.
    #[arg(long, conflicts_with = "vertical", required_unless_present = "vertical")]
    pub horizontal: bool,
    /// Mirror top-bottom.
    #[arg(long)]
    pub vertical: bool,
    #[command(flatten)]
    pub out: ImageOut,
}

#[derive(Args, Debug)]
pub struct ImageResizeArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// New width in pixels (height follows).
    #[arg(long, conflicts_with_all = ["height", "percent", "fit"])]
    pub width: Option<u32>,
    /// New height in pixels (width follows).
    #[arg(long, conflicts_with_all = ["percent", "fit"])]
    pub height: Option<u32>,
    /// Scale both sides, e.g. 50.
    #[arg(long, conflicts_with = "fit")]
    pub percent: Option<f64>,
    /// Fit inside `WxH` (e.g. 1920x1080), keeping the aspect ratio.
    #[arg(long, value_name = "WxH")]
    pub fit: Option<String>,
    #[command(flatten)]
    pub out: ImageOut,
}

#[derive(Args, Debug)]
pub struct ImageRemoveBgArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Fill with a colour (#rrggbb) instead of making the background transparent.
    #[arg(long, value_name = "COLOR")]
    pub color: Option<String>,
    /// Soften the cut-out edge by this many pixels (0 = off).
    #[arg(long, value_name = "PX", default_value_t = 1.0)]
    pub feather: f32,
    #[command(flatten)]
    pub out: ImageOut,
}

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract video clip talk.mp4 --start 0:05 --end 0:12                 GIF, 12 fps, 480 px wide, optimized
  refract video clip talk.mp4 --start 1:00 --end 1:30 --to mp4        accurate cut, re-encoded to H.264
  refract video clip talk.mp4 --start 1:00 --end 1:30 --to mp4 --fast keyframe cut, stream copy (instant)
  refract video clip talk.mp4 --start 5 --to webm --width 720         WebM from 5 s to the end
  refract video mute holiday.mp4                                      same video, no sound (video is copied)
  refract video audio talk.mp4 --to mp3                               extract the audio (mp3, m4a, wav, flac, opus)
  refract video join a.mp4 b.mp4 c.mp4 -o all.mp4                     in the order given (copy when formats match)
  refract video subs talk.mp4 --srt talk.srt --font-size 28           burn in a subtitle file (srt, vtt, ass)
  refract video subs talk.mp4 --whisper --model base --language de    transcribe offline first, then burn in
  refract video speed clip.mp4 --factor 2                             2x faster (0.25 to 16; sound keeps its pitch)
  refract video rotate phone.mp4 --angle 90                           rotate clockwise (90, 180, 270)

Times are seconds, m:ss or h:mm:ss. Outputs go next to the input (-clip, -muted, -joined, -subtitled, -2x, -rotated)
and existing files are never overwritten. Requires FFmpeg; GIF optimizing uses gifsicle when installed; --whisper
needs `refract tools install whisper`.")]
pub struct VideoArgs {
    #[command(subcommand)]
    pub sub: VideoSub,
}

#[derive(Subcommand, Debug)]
pub enum VideoSub {
    /// Cut a clip and save it as GIF, MP4 or `WebM`.
    Clip(VideoClipArgs),
    /// Remove the audio track (the picture is copied, not re-encoded).
    Mute(VideoOneArgs),
    /// Save the audio track as MP3, M4A, WAV, FLAC or Opus.
    Audio(VideoAudioArgs),
    /// Join videos in the order given.
    Join(VideoJoinArgs),
    /// Burn subtitles into the picture, from a file or generated with Whisper.
    Subs(VideoSubsArgs),
    /// Play faster or slower.
    Speed(VideoSpeedArgs),
    /// Rotate the picture clockwise.
    Rotate(VideoRotateArgs),
}

#[derive(Args, Debug)]
pub struct VideoOneArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Output file (default: next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoClipArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Start of the clip (default: the beginning).
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// End of the clip (default: the end).
    #[arg(long, value_name = "TIME")]
    pub end: Option<String>,
    /// Output type: gif, mp4 or webm (default: from --out, else gif).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// GIF frame rate.
    #[arg(long, default_value_t = 12, value_parser = clap::value_parser!(u32).range(1..=60))]
    pub fps: u32,
    /// Width in pixels, never upscaled (default: 480 for GIF, the original size for MP4/WebM).
    #[arg(long, value_name = "PX")]
    pub width: Option<u32>,
    /// MP4 only: cut without re-encoding (instant, but starts at the nearest keyframe).
    #[arg(long)]
    pub fast: bool,
    /// GIF: play once instead of looping.
    #[arg(long)]
    pub no_loop: bool,
    /// GIF: skip the gifsicle optimizing pass.
    #[arg(long)]
    pub no_optimize: bool,
    /// Output file (default: <name>-clip.<type> next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoAudioArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// mp3, m4a, wav, flac or opus.
    #[arg(short, long, value_name = "FMT", default_value = "mp3")]
    pub to: String,
    /// Output file (default: next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoJoinArgs {
    /// Two or more videos, in playing order.
    #[arg(required = true, num_args = 2.., value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    /// Output file (default: <first name>-joined.<ext> next to the first video).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoSubsArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Subtitle file (.srt, .vtt or .ass).
    #[arg(long, value_name = "FILE", required_unless_present = "whisper", conflicts_with = "whisper")]
    pub srt: Option<std::path::PathBuf>,
    /// Generate the subtitles from the speech with Whisper (offline).
    #[arg(long)]
    pub whisper: bool,
    /// Whisper model: tiny, base, small, medium.
    #[arg(long, default_value = "base", requires = "whisper")]
    pub model: String,
    /// Whisper spoken language (auto, en, de, ...).
    #[arg(long, default_value = "auto", requires = "whisper")]
    pub language: String,
    /// Font size (24 is about 8% of the picture height).
    #[arg(long, default_value_t = 24)]
    pub font_size: u32,
    /// Distance of the text from the bottom edge, same scale as the font size.
    #[arg(long, default_value_t = 20)]
    pub margin: u32,
    /// Output file (default: <name>-subtitled.mp4 next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoSpeedArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// 2 = twice as fast, 0.5 = half speed (0.25 to 16).
    #[arg(long, value_name = "X", allow_negative_numbers = false)]
    pub factor: f64,
    /// Output file (default: <name>-<factor>x.mp4 next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

#[derive(Args, Debug)]
pub struct VideoRotateArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Degrees clockwise: 90, 180 or 270.
    #[arg(long, default_value_t = 90)]
    pub angle: i32,
    /// Output file (default: <name>-rotated.mp4 next to the input).
    #[arg(short, long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

// ───────────────────────────── audio ─────────────────────────────

#[derive(Args, Debug)]
#[command(after_help = "\
Examples:
  refract audio normalize talk.mp3 --target podcast                   EBU R128 two-pass loudness: -16 LUFS, -1 dBTP
  refract audio normalize song.flac --target streaming                -14 LUFS (also: broadcast = -23, or any number like -18)
  refract audio trim take.wav --start 0:05 --end 1:20                 accurate cut (re-encoded)
  refract audio fade song.mp3 --in 2 --out 3                          2 s fade-in, 3 s fade-out
  refract audio silence talk.mp3 --threshold -45 --min 0.5            remove every silence of 0.5 s or more
  refract audio silence talk.mp3 --edges-only                         only trim silence at the start and end
  refract audio volume song.mp3 --db 3                                3 dB louder (negative = quieter)
  refract audio speed book.m4a --factor 1.25                          25% faster, pitch kept (0.5 to 4)
  refract audio pitch song.mp3 --semitones -2                         two semitones lower, same speed (-12 to 12)
  refract audio mono interview.wav                                    mix stereo down to mono (also: stereo, --rate 44100)
  refract audio join a.mp3 b.mp3 c.mp3 -o album.mp3                   in the order given, re-encoded
  refract audio split lecture.mp3 --every 10m                         lecture-part-01.mp3, -part-02 ... (copies, no quality loss)
  refract audio trim take.wav --start 5 --to mp3 -O out/              another format into another folder
  refract audio fade song.mp3 --in 2 --name '{name}_{date}'           name pattern, like `refract convert --name`

Times are seconds, m:ss or h:mm:ss. Outputs go next to the input (-normalized, -trimmed, -faded, -nosilence, -volume,
-speed, -pitch, -mono, -stereo, -joined, -part-01) in the input's format unless --to is given (mp3, m4a, opus, ogg,
flac, wav); existing files are never overwritten. Requires FFmpeg.")]
pub struct AudioArgs {
    #[command(subcommand)]
    pub sub: AudioSub,
}

#[derive(Subcommand, Debug)]
pub enum AudioSub {
    /// Match a loudness target (EBU R128 two-pass loudnorm).
    Normalize(AudioNormalizeArgs),
    /// Cut out a part (accurate, re-encoded).
    Trim(AudioTrimArgs),
    /// Fade in and/or out.
    Fade(AudioFadeArgs),
    /// Remove silence (everywhere, or only at the start and end).
    Silence(AudioSilenceArgs),
    /// Louder or quieter by a number of decibels.
    Volume(AudioVolumeArgs),
    /// Play faster or slower without changing the pitch.
    Speed(AudioSpeedArgs),
    /// Raise or lower the pitch without changing the speed.
    Pitch(AudioPitchArgs),
    /// Mix down to mono (or convert the sample rate).
    Mono(AudioChannelArgs),
    /// Convert to stereo (or convert the sample rate).
    Stereo(AudioChannelArgs),
    /// Join audio files in the order given.
    Join(AudioJoinArgs),
    /// Split into chunks of a fixed length.
    Split(AudioSplitArgs),
}

/// Where an audio result goes.
#[derive(Args, Debug, Default)]
pub struct AudioOut {
    /// Output file (default: <name>-<suffix>.<ext> next to the input).
    #[arg(short = 'o', long = "output", value_name = "FILE", conflicts_with_all = ["out_dir", "name"])]
    pub out: Option<std::path::PathBuf>,
    /// Output folder.
    #[arg(short = 'O', long = "out-dir", value_name = "DIR")]
    pub out_dir: Option<std::path::PathBuf>,
    /// Output format: mp3, m4a, opus, ogg, flac or wav (default: the input's).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// Output file name pattern, e.g. "{name}_{date}". Tokens: {name} {n} {date} {time} {created} {format} {ext}.
    #[arg(long, value_name = "PATTERN")]
    pub name: Option<String>,
}

#[derive(Args, Debug)]
pub struct AudioNormalizeArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// streaming (-14 LUFS), podcast (-16), broadcast (-23) or a number in LUFS.
    #[arg(long, value_name = "T", default_value = "streaming", allow_negative_numbers = true)]
    pub target: String,
    /// True-peak ceiling in dBTP.
    #[arg(long, value_name = "DB", default_value_t = -1.0, allow_negative_numbers = true)]
    pub true_peak: f64,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioTrimArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Start (default: the beginning).
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// End (default: the end).
    #[arg(long, value_name = "TIME")]
    pub end: Option<String>,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioFadeArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Fade-in length in seconds.
    #[arg(long = "in", value_name = "SECONDS", default_value_t = 0.0)]
    pub fade_in: f64,
    /// Fade-out length in seconds.
    #[arg(long = "out", value_name = "SECONDS", default_value_t = 0.0)]
    pub fade_out: f64,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioSilenceArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Quieter than this counts as silence (dB).
    #[arg(long, value_name = "DB", default_value_t = -45.0, allow_negative_numbers = true)]
    pub threshold: f64,
    /// Silences shorter than this many seconds stay.
    #[arg(long, value_name = "SECONDS", default_value_t = 0.5)]
    pub min: f64,
    /// Only remove silence at the start and the end.
    #[arg(long)]
    pub edges_only: bool,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioVolumeArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Gain in dB: 3 is louder, -3 quieter (may clip when raised; `normalize` is safer).
    #[arg(long, value_name = "DB", allow_negative_numbers = true)]
    pub db: f64,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioSpeedArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// 1.25 = 25% faster, 0.8 = slower (0.5 to 4).
    #[arg(long, value_name = "X")]
    pub factor: f64,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioPitchArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Semitones up or down (-12 to 12).
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    pub semitones: f64,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioChannelArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Also change the sample rate (Hz).
    #[arg(long, value_name = "HZ")]
    pub rate: Option<u32>,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioJoinArgs {
    /// Two or more audio files, in playing order.
    #[arg(required = true, num_args = 2.., value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    #[command(flatten)]
    pub out: AudioOut,
}

#[derive(Args, Debug)]
pub struct AudioSplitArgs {
    #[arg(value_name = "FILE")]
    pub file: std::path::PathBuf,
    /// Length of each chunk: 90, 90s, 10m, 1h or 1:30:00.
    #[arg(long, value_name = "LENGTH")]
    pub every: String,
    #[command(flatten)]
    pub out: AudioOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(v: &[&str]) -> Vec<String> {
        normalize_args(v.iter().map(OsString::from).collect()).into_iter().map(|s| s.to_string_lossy().into()).collect()
    }

    #[test]
    fn implicit_convert() {
        assert_eq!(norm(&["refract", "a.png", "--to", "jpg"]), ["refract", "convert", "a.png", "--to", "jpg"]);
        assert_eq!(norm(&["refract", "-v", "a.png"]), ["refract", "-v", "convert", "a.png"]);
        assert_eq!(norm(&["refract", "-", "--from", "csv"]), ["refract", "convert", "-", "--from", "csv"]);
    }

    #[test]
    fn explicit_subcommands_untouched() {
        assert_eq!(norm(&["refract", "formats", "png"]), ["refract", "formats", "png"]);
        assert_eq!(norm(&["refract", "--help"]), ["refract", "--help"]);
        assert_eq!(norm(&["refract", "-vv", "doctor"]), ["refract", "-vv", "doctor"]);
        assert_eq!(norm(&["refract"]), ["refract"]);
    }

    #[test]
    fn parses_convert() {
        let cli = Cli::try_parse_from(norm(&[
            "refract",
            "a.png",
            "b.png",
            "--to",
            "webp",
            "-o",
            "quality=80",
            "-j",
            "3",
            "-r",
        ]))
        .unwrap();
        let Command::Convert(c) = cli.command else { panic!() };
        assert_eq!(c.inputs, ["a.png", "b.png"]);
        assert_eq!(c.to.as_deref(), Some("webp"));
        assert_eq!(c.options, ["quality=80"]);
        assert_eq!(c.jobs, Some(3));
        assert!(c.recursive);
    }

    #[test]
    fn overwrite_conflicts_with_skip() {
        assert!(Cli::try_parse_from(["refract", "convert", "a", "--overwrite", "--skip-existing"]).is_err());
    }
}

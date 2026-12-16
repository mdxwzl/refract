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
  refract compress clip.gif --target-size 8   shrink a GIF, image, video or audio file
  refract download <URL> --audio              save a video's audio as MP3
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
    /// Compress images, GIFs, video and audio in their own format with one strength level.
    Compress(CompressArgs),
    /// Download a video or audio from a URL (YouTube and many other sites), optionally with subtitles.
    Download(DownloadArgs),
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
        after_help = "Examples:\n  refract tools list                          what is installed (and which Whisper models)\n  refract tools install ffmpeg\n  refract tools update yt-dlp                 yt-dlp -U (or winget upgrade)\n  refract tools install yt-dlp --yes\n  refract tools install whisper --model small"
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
    "download",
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
Supported: jpg, png, webp, avif, gif, mp4, mov, mkv, webm, mp3, m4a, ogg, opus, wav, flac.")]
pub struct CompressArgs {
    /// Files to compress.
    #[arg(required_unless_present = "list_options", value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    /// Compression strength, 0 (light) to 100 (strong). Default 50, or the preset's.
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub level: Option<u8>,
    /// Fit under this many MB (images, GIF, video); same as `-o mode=size -o target-size=N`.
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
    /// Install a tool (winget or a direct download).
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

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
  refract formats png                         what can a PNG become?
  refract route docx epub                     how would it be converted?
  refract doctor                              which backends and tools are ready";

#[derive(Parser, Debug)]
#[command(
    name = "refract",
    version,
    about = "refract: convert any file to any format, locally.",
    long_about = "refract: a local-first universal file converter.\n\n\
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
    /// Compress files in their own format (images, GIF, video, audio) with one strength level.
    Compress(CompressArgs),
    /// Download a video or audio from a URL (YouTube and many other sites) with yt-dlp.
    Download(DownloadArgs),
    /// List formats, or the targets a format can be converted to.
    Formats(FormatsArgs),
    /// Show the planned route between two formats and its options.
    Route(RouteArgs),
    /// Detect a file's format and show what it can become.
    Info(InfoArgs),
    /// Check backends and external tools.
    Doctor(JsonFlag),
    /// List or install external tools (ffmpeg, pandoc, ...).
    #[command(subcommand)]
    Tools(ToolsCmd),
    /// Manage saved option presets.
    #[command(subcommand)]
    Preset(PresetCmd),
    /// Generate shell completions.
    Completions {
        /// Target shell.
        shell: Shell,
    },
}

pub const SUBCOMMANDS: &[&str] = &[
    "convert",
    "compress",
    "download",
    "formats",
    "route",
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
    /// Apply a saved preset (explicit -o options win).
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
  refract download <URL> --audio --to flac                         download, then convert to FLAC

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
    /// Convert the download to this format afterwards (e.g. webm, flac, wav).
    #[arg(short, long, value_name = "FMT")]
    pub to: Option<String>,
    /// Start of the part to keep (e.g. 1:23 or 83.5).
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// End of the part to keep.
    #[arg(long, value_name = "TIME")]
    pub end: Option<String>,
    /// Download the whole playlist into a folder named after it.
    #[arg(long)]
    pub playlist: bool,
    /// Download and embed English and German subtitles (video only).
    #[arg(long)]
    pub subs: bool,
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
  refract compress clip.gif -o mode=size -o target-size=8   fit under 8 MB (also jpg, png, webp, avif, video)

Advanced options are the same keys the app shows (see them in the Compress view).")]
pub struct CompressArgs {
    /// Files to compress.
    #[arg(required = true, value_name = "FILE")]
    pub files: Vec<std::path::PathBuf>,
    /// Compression strength, 0 (light) to 100 (strong).
    #[arg(short, long, default_value_t = 50, value_parser = clap::value_parser!(u8).range(0..=100))]
    pub level: u8,
    /// Advanced option, repeatable (e.g. -o quality=70 -o codec=h265).
    #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
    pub options: Vec<String>,
    /// Output directory (default: next to each input).
    #[arg(short = 'O', long = "out", value_name = "DIR")]
    pub out: Option<std::path::PathBuf>,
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
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
#[command(after_help = "Example:\n  refract route docx png")]
pub struct RouteArgs {
    pub from: String,
    pub to: String,
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct InfoArgs {
    pub file: std::path::PathBuf,
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum ToolsCmd {
    /// List known external tools and whether they were found.
    List(JsonFlag),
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
    /// Save (or replace) a preset.
    Save {
        name: String,
        #[arg(short = 'o', long = "option", value_name = "KEY=VALUE")]
        options: Vec<String>,
        /// Default target format for this preset.
        #[arg(short, long, value_name = "FMT")]
        to: Option<String>,
    },
    /// List saved presets.
    List,
    /// Delete a preset.
    Rm { name: String },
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

//! Video encoding on the graphics card. The commands are built for the software encoders; when the user allows it and
//! the card can do it, [`run`] swaps the encoder in the finished command and falls back to the original on any error.
//!
//! Compressing does not come through here: at the same size the software encoders look better.

use crate::ffmpeg::run_ffmpeg_in;
use refract_core::{Ctx, Error, Result, tools};
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Allow or forbid the graphics card for everything that runs from now on (off at the start).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    Nvidia,
    Intel,
    Amd,
}

const ALL: [Gpu; 3] = [Gpu::Nvidia, Gpu::Amd, Gpu::Intel];

impl Gpu {
    /// What the hardware encoder is called, for the settings page.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA NVENC",
            Self::Intel => "Intel Quick Sync",
            Self::Amd => "AMD AMF",
        }
    }

    fn encoder(self) -> &'static str {
        match self {
            Self::Nvidia => "h264_nvenc",
            Self::Intel => "h264_qsv",
            Self::Amd => "h264_amf",
        }
    }

    /// Quality settings that match `crf` of libx264; `None` when the command sets a bitrate.
    fn quality(self, crf: Option<u32>) -> Vec<String> {
        // Measured on 1080p: with +6 NVENC is a little closer to the original than libx264 (SSIM) and the file about
        // as large; with the same number it is several times larger.
        let offset = if self == Self::Nvidia { 6 } else { 0 };
        // 0 means "automatic" for some of them
        let q = crf.map(|c| (c + offset).clamp(1, 51).to_string());
        let args: Vec<&str> = match (self, q.as_deref()) {
            (Self::Nvidia, Some(q)) => {
                vec!["-preset", "p4", "-tune", "hq", "-spatial-aq", "1", "-rc", "vbr", "-cq", q, "-b:v", "0"]
            }
            (Self::Nvidia, None) => vec!["-preset", "p4", "-tune", "hq", "-spatial-aq", "1", "-rc", "vbr"],
            (Self::Intel, Some(q)) => vec!["-preset", "medium", "-global_quality", q],
            (Self::Intel, None) => vec!["-preset", "medium"],
            (Self::Amd, Some(q)) => {
                vec!["-quality", "quality", "-rc", "cqp", "-qp_i", q, "-qp_p", q, "-qp_b", q]
            }
            (Self::Amd, None) => vec!["-quality", "quality", "-rc", "vbr_peak"],
        };
        args.into_iter().map(String::from).collect()
    }

    /// Does the encoder really work here? `FFmpeg` lists all of them whatever card is installed, so encode a moment.
    fn works(self, ffmpeg: &Path) -> bool {
        let mut cmd = tools::command(ffmpeg);
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=0.2", "-c:v", self.encoder()])
            .args(self.quality(Some(23)))
            .args(["-pix_fmt", self.pix_fmt(), "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.status().is_ok_and(|s| s.success())
    }

    fn pix_fmt(self) -> &'static str {
        if self == Self::Intel { "nv12" } else { "yuv420p" }
    }
}

/// The hardware encoder of this computer. Tried out once per `FFmpeg`, which takes a second.
pub fn detect() -> Option<Gpu> {
    static FOUND: Mutex<Option<(std::path::PathBuf, Option<Gpu>)>> = Mutex::new(None);
    if cfg!(target_os = "macos") {
        return None;
    }
    let ffmpeg = tools::find("ffmpeg")?;
    let mut slot = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((path, gpu)) = slot.as_ref()
        && *path == ffmpeg
    {
        return *gpu;
    }
    let gpu = ALL.into_iter().find(|g| crate::has_encoder(g.encoder()) && g.works(&ffmpeg));
    tracing::debug!("video encoding on the graphics card: {gpu:?}");
    *slot = Some((ffmpeg, gpu));
    gpu
}

/// `args` with libx264 replaced by the encoder of `gpu`; `None` when the command does not use libx264, or asks for the
/// slowest presets, which are about the smallest file.
fn with_gpu(args: &[OsString], gpu: Gpu) -> Option<Vec<OsString>> {
    let at = args.windows(2).position(|w| w[0] == "-c:v" && w[1] == "libx264")?;
    let mut out: Vec<OsString> = args[..at].to_vec();
    let mut crf = None;
    let mut rest = Vec::new();
    let mut it = args[at + 2..].iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("-crf") => crf = Some(it.next()?.to_str()?.parse().ok()?),
            Some("-preset") => {
                if matches!(it.next()?.to_str()?, "slower" | "veryslow") {
                    return None;
                }
            }
            Some("-pix_fmt") => {
                it.next()?;
                rest.extend(["-pix_fmt".into(), gpu.pix_fmt().into()]);
            }
            _ => rest.push(a.clone()),
        }
    }
    out.extend(["-c:v".into(), gpu.encoder().into()]);
    out.extend(gpu.quality(crf).into_iter().map(OsString::from));
    out.extend(rest);
    Some(out)
}

/// Like [`run_ffmpeg_in`], on the graphics card if that is allowed and possible.
pub(crate) fn run(ffmpeg: &Path, args: &[OsString], ctx: &Ctx, total: Option<f64>, cwd: Option<&Path>) -> Result<()> {
    if ENABLED.load(Ordering::Relaxed)
        && args.iter().any(|a| a == "libx264")
        && let Some(fast) = detect().and_then(|gpu| with_gpu(args, gpu))
    {
        match run_ffmpeg_in(ffmpeg, &fast, ctx, total, cwd) {
            // e.g. a frame size the card cannot do, or too many encoders at once
            Err(e) if !matches!(e, Error::Cancelled) => {
                tracing::info!("the graphics card could not encode this ({e}), using the processor");
            }
            done => return done,
        }
    }
    run_ffmpeg_in(ffmpeg, args, ctx, total, cwd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Vec<OsString> {
        s.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn swaps_the_encoder_and_keeps_the_rest() {
        let a = os("-i in.mkv -c:v libx264 -crf 20 -preset medium -pix_fmt yuv420p -vf scale=-2:720 -c:a aac out.mp4");
        let nv = with_gpu(&a, Gpu::Nvidia).unwrap();
        let want = "-i in.mkv -c:v h264_nvenc -preset p4 -tune hq -spatial-aq 1 -rc vbr -cq 26 -b:v 0 \
                    -pix_fmt yuv420p -vf scale=-2:720 -c:a aac out.mp4";
        assert_eq!(nv, os(want));
        let qsv = with_gpu(&a, Gpu::Intel).unwrap();
        assert!(qsv.windows(2).any(|w| w[0] == "-pix_fmt" && w[1] == "nv12"));
    }

    #[test]
    fn keeps_a_bitrate_and_never_asks_for_automatic_quality() {
        let a = os("-i a -c:v libx264 -b:v 4M -preset fast b.mp4");
        let nv = with_gpu(&a, Gpu::Nvidia).unwrap();
        assert!(nv.windows(2).any(|w| w[0] == "-b:v" && w[1] == "4M"));
        assert!(!nv.iter().any(|x| x == "-cq" || x == "0"));
        let best = with_gpu(&os("-i a -c:v libx264 -crf 0 b.mp4"), Gpu::Nvidia).unwrap();
        assert!(best.windows(2).any(|w| w[0] == "-cq" && w[1] == "6"));
    }

    #[test]
    fn leaves_other_commands_alone() {
        assert_eq!(with_gpu(&os("-i a -c copy b.mp4"), Gpu::Nvidia), None);
        assert_eq!(with_gpu(&os("-i a -c:v libvpx-vp9 -crf 30 b.webm"), Gpu::Nvidia), None);
        assert_eq!(with_gpu(&os("-i a -c:v libx264 -crf 20 -preset veryslow b.mp4"), Gpu::Nvidia), None);
    }
}

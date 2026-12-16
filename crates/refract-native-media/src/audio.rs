//! `native-audio`: decode with symphonia, write WAV (hound) or FLAC (flacenc).

use crate::util::guard;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{Fft, FixedSync, Resampler};
use std::path::{Path, PathBuf};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub struct NativeAudio;

/// Formats symphonia (with all features) can decode.
const READ: &[&str] = &["mp3", "wav", "flac", "ogg", "aac", "m4a", "m4r", "alac", "aiff", "caf", "mka", "mp2"];
const WRITE: &[&str] = &["wav", "flac"];

struct Pcm {
    rate: u32,
    channels: usize,
    /// Interleaved samples in -1.0..=1.0.
    samples: Vec<f32>,
}

fn decode(path: &Path, ext: &str, ctx: &Ctx) -> Result<Pcm> {
    let file = std::fs::File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| Error::Other(format!("unsupported or corrupt audio file: {e}")))?;
    let track = format.default_track(TrackType::Audio).ok_or_else(|| Error::other("no audio track found"))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| Error::other("the audio track has no codec parameters"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| Error::Other(format!("unsupported audio codec: {e}")))?;

    let mut out = Pcm { rate: 0, channels: 0, samples: Vec::new() };
    let mut buf: Vec<f32> = Vec::new();
    let mut n = 0u32;
    loop {
        if n.is_multiple_of(64) {
            ctx.check_cancel()?;
        }
        n = n.wrapping_add(1);
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                if out.samples.is_empty() {
                    return Err(Error::Other(format!("audio read error: {e}")));
                }
                break;
            }
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(b) => {
                let spec = b.spec();
                let ch = spec.channels().count();
                if out.channels == 0 {
                    out.rate = spec.rate();
                    out.channels = ch;
                } else if ch != out.channels || spec.rate() != out.rate {
                    continue; // mid-stream format change: ignore the odd packets
                }
                b.copy_to_vec_interleaved::<f32>(&mut buf);
                out.samples.extend_from_slice(&buf);
            }
            Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
            Err(e) => return Err(Error::Other(format!("audio decode error: {e}"))),
        }
    }
    if out.channels == 0 || out.samples.is_empty() {
        return Err(Error::other("the file contains no decodable audio"));
    }
    Ok(out)
}

fn remix(p: &mut Pcm, target: usize) {
    if target == 0 || target == p.channels {
        return;
    }
    let src = p.channels;
    let frames = p.samples.len() / src;
    let mut out = Vec::with_capacity(frames * target);
    for f in p.samples.chunks_exact(src) {
        match target {
            1 => out.push(f.iter().sum::<f32>() / src as f32),
            _ => {
                if src == 1 {
                    out.extend_from_slice(&[f[0], f[0]]);
                } else {
                    out.extend_from_slice(&[f[0], f[1]]);
                }
            }
        }
    }
    p.samples = out;
    p.channels = target;
}

fn resample(p: &mut Pcm, rate: u32) -> Result<()> {
    if rate == p.rate {
        return Ok(());
    }
    let frames = p.samples.len() / p.channels;
    let mut rs =
        Fft::<f32>::new(p.rate as usize, rate as usize, 1024, p.channels, FixedSync::Input).map_err(Error::other)?;
    let input = InterleavedOwned::new_from(std::mem::take(&mut p.samples), p.channels, frames).map_err(Error::other)?;
    let out = rs.process_all(&input, frames, None).map_err(Error::other)?;
    p.samples = out.take_data();
    p.rate = rate;
    Ok(())
}

fn to_ints(samples: &[f32], bits: u32) -> Vec<i32> {
    let max = ((1i64 << (bits - 1)) - 1) as f32;
    samples.iter().map(|s| (s.clamp(-1.0, 1.0) * max).round() as i32).collect()
}

fn write_wav(out: &Path, p: &Pcm, bits: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: p.channels as u16,
        sample_rate: p.rate,
        bits_per_sample: bits as u16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(out, spec).map_err(Error::other)?;
    for s in to_ints(&p.samples, bits) {
        w.write_sample(s).map_err(Error::other)?;
    }
    w.finalize().map_err(Error::other)
}

fn write_flac(out: &Path, p: &Pcm, bits: u32) -> Result<()> {
    if p.channels > 8 {
        return Err(Error::other("FLAC supports at most 8 channels"));
    }
    let ints = to_ints(&p.samples, bits);
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|e| Error::Other(format!("FLAC config error: {e:?}")))?;
    let source = flacenc::source::MemSource::from_samples(&ints, p.channels, bits as usize, p.rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| Error::Other(format!("FLAC encoding failed: {e:?}")))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| Error::Other(format!("FLAC writing failed: {e:?}")))?;
    let mut bytes = sink.as_slice().to_vec();
    // flacenc records the (shorter) last block as the minimum block size, which makes strict
    // decoders (symphonia) treat the stream as variable-blocksize. Fixed-blocksize streams must
    // have min == max, so copy max over min.
    if bytes.len() > 12 && bytes.starts_with(b"fLaC") {
        bytes[8] = bytes[10];
        bytes[9] = bytes[11];
    }
    std::fs::write(out, bytes)?;
    Ok(())
}

impl Backend for NativeAudio {
    fn id(&self) -> &'static str {
        "native-audio"
    }
    fn name(&self) -> &'static str {
        "Built-in audio converter (Symphonia)"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(READ, WRITE, COST_NATIVE + 5)
    }
    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int("sample-rate", "Sample rate (Hz)", 8000, 192000, 44100)
                .help("Leave unset to keep the original rate"),
            OptionSpec::int("channels", "Channels", 1, 2, 2).help("1 = mono, 2 = stereo; unset keeps the original"),
            OptionSpec::choice("bit-depth", "Bit depth", &[("16", "16-bit"), ("24", "24-bit")], "16").advanced(),
        ]
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let ext = req.input.extension().and_then(|e| e.to_str()).unwrap_or(req.from.primary_ext()).to_ascii_lowercase();
        let mut pcm = guard("audio decoder", || decode(req.input, &ext, ctx))?;
        ctx.progress(0.5);
        if let Some(c) = req.options.i64("channels") {
            remix(&mut pcm, c.clamp(1, 2) as usize);
        }
        if let Some(r) = req.options.i64("sample-rate").filter(|r| *r > 0) {
            guard("audio resampler", || resample(&mut pcm, r as u32))?;
        }
        ctx.progress(0.8);
        ctx.check_cancel()?;
        let bits = if req.options.i64("bit-depth") == Some(24) { 24 } else { 16 };
        match req.to.id {
            "wav" => write_wav(req.output, &pcm, bits)?,
            "flac" => guard("FLAC encoder", || write_flac(req.output, &pcm, bits))?,
            other => return Err(Error::Unsupported(format!("cannot write {other}"))),
        }
        ctx.progress(1.0);
        Ok(vec![req.output.to_path_buf()])
    }
}

//! Pure mapping from the 0..=100 compression level to concrete encoder settings.

use serde::{Deserialize, Serialize};

fn lerp(a: f64, b: f64, level: u8) -> f64 {
    a + (b - a) * (level.min(100) as f64 / 100.0)
}

/// JPEG / WebP / AVIF quality: 92 (light) down to 35 (strong).
pub fn image_quality(level: u8) -> u8 {
    lerp(92.0, 35.0, level).round() as u8
}

/// PNG palette size. `None` = lossless optimisation only (low levels).
pub fn png_colors(level: u8) -> Option<u32> {
    if level < 35 {
        return None;
    }
    let t = (level - 35) as f64 / 65.0;
    // 256 -> 32, geometric so the steps feel even
    Some((256.0 * (32.0f64 / 256.0).powf(t)).round() as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GifSettings {
    /// gifsicle `--lossy` strength; 0 = off
    pub lossy: u32,
    pub colors: u32,
    /// keep one frame in N (1 = keep all)
    pub keep_every: u32,
    /// output size in percent of the original
    pub scale: u32,
}

/// Optional per-setting overrides (from the advanced controls); `None` = follow the slider.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GifOverrides {
    pub lossy: Option<u32>,
    pub colors: Option<u32>,
    pub keep_every: Option<u32>,
    pub scale: Option<u32>,
}

impl GifSettings {
    pub fn with(mut self, o: &GifOverrides) -> Self {
        if let Some(v) = o.lossy {
            self.lossy = v.min(200);
        }
        if let Some(v) = o.colors {
            self.colors = v.clamp(2, 256);
        }
        if let Some(v) = o.keep_every {
            self.keep_every = v.clamp(1, 4);
        }
        if let Some(v) = o.scale {
            self.scale = v.clamp(10, 100);
        }
        self
    }
}

/// Most effective methods first: lossy LZW and colours, then frame dropping, resizing only at the top.
pub fn gif_settings(level: u8) -> GifSettings {
    let lossy = if level < 8 { 0 } else { lerp(20.0, 200.0, level).round() as u32 };
    let colors = match level {
        0..=29 => 256,
        30..=54 => 128,
        55..=74 => 64,
        _ => 32,
    };
    let keep_every = match level {
        0..=59 => 1,
        60..=84 => 2,
        _ => 3,
    };
    let scale = match level {
        0..=84 => 100,
        85..=94 => 75,
        _ => 50,
    };
    GifSettings { lossy, colors, keep_every, scale }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSettings {
    pub crf: u32,
    /// cap on the video height; `None` = keep the resolution
    pub max_height: Option<u32>,
    pub audio_kbps: u32,
}

pub fn video_settings(level: u8, webm: bool) -> VideoSettings {
    // x264 CRF 23 -> 34; VP9 CRF 31 -> 42
    let crf = if webm { lerp(31.0, 42.0, level) } else { lerp(23.0, 34.0, level) }.round() as u32;
    let max_height = match level {
        0..=39 => None,
        40..=69 => Some(1080),
        70..=89 => Some(720),
        _ => Some(480),
    };
    let audio_kbps = lerp(160.0, 96.0, level).round() as u32;
    VideoSettings { crf, max_height, audio_kbps }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_quality_range() {
        assert_eq!(image_quality(0), 92);
        assert_eq!(image_quality(100), 35);
        assert!(image_quality(50) > 55 && image_quality(50) < 70);
    }

    #[test]
    fn png_palette_only_at_higher_levels() {
        assert_eq!(png_colors(0), None);
        assert_eq!(png_colors(34), None);
        assert_eq!(png_colors(35), Some(256));
        assert_eq!(png_colors(100), Some(32));
        assert!(png_colors(70).unwrap() < png_colors(40).unwrap());
    }

    #[test]
    fn gif_levels_get_stronger() {
        let a = gif_settings(0);
        assert_eq!((a.lossy, a.colors, a.keep_every, a.scale), (0, 256, 1, 100));
        let m = gif_settings(50);
        assert!(m.lossy > 80 && m.lossy < 130);
        assert_eq!((m.colors, m.keep_every, m.scale), (128, 1, 100));
        let s = gif_settings(100);
        assert_eq!((s.lossy, s.colors, s.keep_every, s.scale), (200, 32, 3, 50));
        for l in 0..100u8 {
            let (x, y) = (gif_settings(l), gif_settings(l + 1));
            assert!(y.lossy >= x.lossy && y.colors <= x.colors && y.keep_every >= x.keep_every && y.scale <= x.scale);
        }
    }

    #[test]
    fn gif_overrides_only_touch_their_field() {
        let base = gif_settings(50);
        let o = GifOverrides { colors: Some(32), ..Default::default() };
        let s = base.with(&o);
        assert_eq!(s.colors, 32);
        assert_eq!((s.lossy, s.keep_every, s.scale), (base.lossy, base.keep_every, base.scale));
        let wild = GifOverrides { lossy: Some(999), colors: Some(1000), keep_every: Some(0), scale: Some(0) };
        let s = base.with(&wild);
        assert_eq!((s.lossy, s.colors, s.keep_every, s.scale), (200, 256, 1, 10));
    }

    #[test]
    fn video_levels() {
        let a = video_settings(0, false);
        assert_eq!((a.crf, a.max_height, a.audio_kbps), (23, None, 160));
        let b = video_settings(100, false);
        assert_eq!((b.crf, b.max_height, b.audio_kbps), (34, Some(480), 96));
        assert_eq!(video_settings(75, false).max_height, Some(720));
        assert_eq!(video_settings(0, true).crf, 31);
    }
}

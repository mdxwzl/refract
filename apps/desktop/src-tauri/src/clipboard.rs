//! Files on the clipboard (what Explorer and Finder put there on "Copy", and the other way round) and pictures.

use image::DynamicImage;

/// Files copied in Explorer (`CF_HDROP`) or Finder, as paths. Empty when the clipboard holds none.
#[cfg(windows)]
pub fn read_files() -> Vec<String> {
    clipboard_win::get_clipboard::<Vec<String>, _>(clipboard_win::formats::FileList).unwrap_or_default()
}

#[cfg(target_os = "macos")]
pub fn read_files() -> Vec<String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get().file_list())
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn read_files() -> Vec<String> {
    Vec::new()
}

/// Replace the clipboard's content with these files (they exist).
#[cfg(windows)]
pub fn write_files(paths: &[String]) -> Result<(), String> {
    use clipboard_win::{Clipboard, Setter, formats};
    let _clip = Clipboard::new_attempts(10).map_err(|e| format!("Clipboard is busy: {e}"))?;
    clipboard_win::raw::empty().map_err(|e| format!("Could not copy: {e}"))?;
    formats::FileList.write_clipboard(paths).map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(target_os = "macos")]
pub fn write_files(paths: &[String]) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set().file_list(paths)).map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn write_files(_paths: &[String]) -> Result<(), String> {
    Err("Copying files is only supported on Windows and macOS".into())
}

/// Replace the clipboard's content with a picture. Programs that know transparency take the PNG, the others a
/// plain bitmap on white.
#[cfg(windows)]
pub fn write_image(img: &DynamicImage) -> Result<(), String> {
    use clipboard_win::{Clipboard, formats, raw};
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let dib = to_dib(img);
    let _clip = Clipboard::new_attempts(10).map_err(|e| format!("Clipboard is busy: {e}"))?;
    raw::empty().map_err(|e| format!("Could not copy: {e}"))?;
    if let Some(f) = clipboard_win::register_format("PNG") {
        raw::set_without_clear(f.get(), png.get_ref()).map_err(|e| format!("Could not copy: {e}"))?;
    }
    raw::set_without_clear(formats::CF_DIB, &dib).map_err(|e| format!("Could not copy: {e}"))
}

/// `CF_DIB` data: BITMAPINFOHEADER and 24-bit rows, bottom-up, each padded to 4 bytes.
#[cfg(windows)]
fn to_dib(img: &DynamicImage) -> Vec<u8> {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let stride = (w as usize * 3).next_multiple_of(4);
    let size = stride * h as usize;
    let mut out = Vec::with_capacity(40 + size);
    out.extend(40u32.to_le_bytes());
    out.extend(w.to_le_bytes());
    out.extend(h.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((size as u32).to_le_bytes());
    out.extend([0u8; 16]);
    for row in rgba.rows().rev() {
        for p in row {
            let on_white = |c: u8| ((c as u32 * p[3] as u32 + 255 * (255 - p[3] as u32) + 127) / 255) as u8;
            out.extend([on_white(p[2]), on_white(p[1]), on_white(p[0])]);
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[cfg(target_os = "macos")]
pub fn write_image(img: &DynamicImage) -> Result<(), String> {
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_image(arboard::ImageData { width, height, bytes: rgba.into_raw().into() }))
        .map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn write_image(_img: &DynamicImage) -> Result<(), String> {
    Err("Copying pictures is only supported on Windows and macOS".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn dib_is_bottom_up_bgr_on_white() {
        let mut i = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
        i.put_pixel(0, 1, Rgba([0, 0, 0, 0]));
        let d = to_dib(&DynamicImage::ImageRgba8(i));
        // header, then two rows of 9 bytes padded to 12
        assert_eq!(d.len(), 40 + 2 * 12);
        assert_eq!(d[40..46], [255, 255, 255, 30, 20, 10]);
        assert_eq!(d[52..55], [30, 20, 10]);
    }
}

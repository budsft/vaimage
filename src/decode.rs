//! Image decoding. Formats are detected from magic bytes; common formats are
//! decoded in Rust (libjpeg-turbo for JPEG with DCT-domain downscaling, the
//! `image` crate for the rest), everything else goes through Qt's
//! QImageReader (which picks up kimageformats: JXL, AVIF, HEIF, RAW, PSD…).

use std::io::Cursor;

use crate::bridge::ffi;
use crate::frame::{Frame, Pixels};

/// Largest texture side we upload. Bigger images are shown through a
/// pyramid of tiles (see `pyramid`).
pub const MAX_TEXTURE_SIDE: u32 = 16384;

/// Largest full-resolution decode (256 MP, 1 GiB of RGBA); bigger images are
/// decoded at a reduced size.
pub const MAX_PIXELS: u64 = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Crate(image::ImageFormat),
    Qt,
}

const RAW_EXTS: &[&str] = &[
    "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "dng", "orf", "rw2", "raf", "pef", "srw", "x3f",
    "3fr", "erf", "kdc", "mos", "mrw", "iiq", "rwl",
];

/// Extensions we consider images when listing directories / archives.
pub const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "qoi",
    "tga", "pbm", "pgm", "ppm", "pnm", "pam", "hdr", "jxl", "avif", "avifs", "heic", "heif", "svg",
    "svgz", "psd", "psb", "kra", "ora", "exr", "xcf", "pcx", "ras", "sgi", "rgb", "rgba", "bw", "jp2",
    "j2k", "dds", "pic", "pfm", "xpm", "xbm", "cur", "ani", "jxr", "wbmp", "cr2", "cr3", "nef", "nrw",
    "arw", "srf", "sr2", "dng", "orf", "rw2", "raf", "pef", "srw", "x3f", "3fr", "erf", "kdc", "mos",
    "mrw", "iiq", "rwl",
];

pub fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_image_name(name: &str) -> bool {
    IMAGE_EXTS.contains(&ext_of(name).as_str())
}

pub fn sniff(data: &[u8], name: &str) -> Kind {
    use image::ImageFormat as F;
    let ext = ext_of(name);
    if RAW_EXTS.contains(&ext.as_str()) {
        return Kind::Qt;
    }
    let s = |m: &[u8]| data.starts_with(m);
    if s(&[0xFF, 0xD8, 0xFF]) {
        Kind::Jpeg
    } else if s(b"\x89PNG\r\n\x1a\n") {
        Kind::Crate(F::Png)
    } else if s(b"GIF87a") || s(b"GIF89a") {
        Kind::Crate(F::Gif)
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Kind::Crate(F::WebP)
    } else if s(b"BM") {
        Kind::Crate(F::Bmp)
    } else if s(b"II*\0") || s(b"MM\0*") {
        Kind::Crate(F::Tiff)
    } else if s(&[0, 0, 1, 0]) {
        Kind::Crate(F::Ico)
    } else if s(b"qoif") {
        Kind::Crate(F::Qoi)
    } else if s(b"#?RADIANCE") || s(b"#?RGBE") {
        Kind::Crate(F::Hdr)
    } else if data.len() > 2 && data[0] == b'P' && (b'1'..=b'7').contains(&data[1]) {
        Kind::Crate(F::Pnm)
    } else if ext == "tga" {
        Kind::Crate(F::Tga)
    } else {
        Kind::Qt
    }
}

/// SVG is rasterised by Qt with a QPainter, and QPainter reads the
/// application font, so it needs a live QGuiApplication: decoding one any
/// earlier crashes.
pub fn needs_qt_app(data: &[u8], name: &str) -> bool {
    let ext = ext_of(name);
    if ext == "svg" || ext == "svgz" {
        return true;
    }
    if sniff(data, name) != Kind::Qt {
        return false;
    }
    let head = &data[..data.len().min(4096)];
    head.windows(4).any(|w| w.eq_ignore_ascii_case(b"<svg"))
}

/// `target`: viewport size in device pixels used to pick a reduced decode
/// size. `None` decodes at full resolution.
pub fn decode(data: &[u8], name: &str, target: Option<(u32, u32)>) -> Result<Frame, String> {
    let kind = sniff(data, name);
    let res = match kind {
        Kind::Jpeg => decode_jpeg(data, target),
        Kind::Crate(fmt) => decode_crate(data, fmt),
        Kind::Qt => decode_qt(data, name, target),
    };
    match res {
        Ok(f) => {
            let mut f = cap_pixels(f);
            if let Kind::Crate(fmt) = kind {
                f.animated = crate::anim::is_animated(data, fmt);
            }
            if f.width.max(f.height) > MAX_TEXTURE_SIDE {
                f.levels = crate::pyramid::build(&f);
            }
            Ok(f)
        }
        // Rust decoders are strict; give Qt a chance with odd files.
        Err(e) if kind != Kind::Qt => decode_qt(data, name, target).map_err(|e2| format!("{e}; {e2}")),
        Err(e) => Err(e),
    }
}

fn cap_pixels(mut f: Frame) -> Frame {
    while f.width as u64 * f.height as u64 > MAX_PIXELS {
        f = crate::pyramid::half(&f);
    }
    f
}

fn exif_orientation(data: &[u8]) -> u8 {
    let Ok(ex) = exif::Reader::new().read_from_container(&mut Cursor::new(data)) else {
        return 1;
    };
    ex.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .filter(|v| (1..=8).contains(v))
        .map_or(1, |v| v as u8)
}

fn swaps_axes(orientation: u8) -> bool {
    (5..=8).contains(&orientation)
}

fn decode_jpeg(data: &[u8], target: Option<(u32, u32)>) -> Result<Frame, String> {
    use turbojpeg::{Decompressor, Image, PixelFormat};
    let mut d = Decompressor::new().map_err(|e| e.to_string())?;
    let header = d.read_header(data).map_err(|e| e.to_string())?;
    let (w, h) = (header.width as u32, header.height as u32);
    let orientation = exif_orientation(data);

    // Choose the smallest DCT scaling factor that still covers the viewport.
    let mut factor = turbojpeg::ScalingFactor::ONE;
    // Previews must fit one texture; full decodes only the pixel budget.
    let limit = |sw: usize, sh: usize| match target {
        Some(_) => sw as u32 <= MAX_TEXTURE_SIDE && sh as u32 <= MAX_TEXTURE_SIDE,
        None => (sw as u64) * (sh as u64) <= MAX_PIXELS,
    };
    let mut factors = Decompressor::supported_scaling_factors();
    factors.retain(|f| f.num() <= f.denom());
    factors.sort_by(|a, b| (a.num() * b.denom()).cmp(&(b.num() * a.denom())));
    if let Some((tw, th)) = target {
        let (tw, th) = if swaps_axes(orientation) { (th, tw) } else { (tw, th) };
        // Enough to show the whole image fitted to the screen; anything more
        // (zooming, fill / fit-width modes) triggers a full decode on demand.
        let need = f64::min(tw as f64 / w as f64, th as f64 / h as f64);
        if need < 1.0 {
            if let Some(f) = factors.iter().find(|f| f.num() as f64 / f.denom() as f64 >= need) {
                factor = *f;
            }
        }
    }
    // Never exceed the size limit.
    if !limit(factor.scale(w as usize), factor.scale(h as usize)) {
        if let Some(f) = factors.iter().rev().find(|f| limit(f.scale(w as usize), f.scale(h as usize))) {
            factor = *f;
        }
    }
    d.set_scaling_factor(factor).map_err(|e| e.to_string())?;
    let sw = factor.scale(w as usize);
    let sh = factor.scale(h as usize);
    let pitch = sw * 4;
    let mut pixels = vec![0u8; pitch * sh];
    let img = Image { pixels: &mut pixels[..], width: sw, pitch, height: sh, format: PixelFormat::RGBA };
    d.decompress(data, img).map_err(|e| e.to_string())?;
    Ok(Frame {
        pixels: Pixels::Owned(pixels),
        width: sw as u32,
        height: sh as u32,
        stride: pitch,
        has_alpha: false,
        orientation,
        src_width: w,
        src_height: h,
        animated: false,
        levels: Vec::new(),
    })
}

fn decode_crate(data: &[u8], fmt: image::ImageFormat) -> Result<Frame, String> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::with_format(Cursor::new(data), fmt);
    // The default 512 MiB allocation limit is below our MAX_PIXELS budget.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(3 << 30);
    reader.limits(limits);
    let mut dec = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = dec.orientation().map(|o| o.to_exif()).unwrap_or(1);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    let (src_w, src_h) = (img.width(), img.height());
    let px = src_w as u64 * src_h as u64;
    if px > MAX_PIXELS {
        let s = (MAX_PIXELS as f64 / px as f64).sqrt();
        img = img.thumbnail((src_w as f64 * s) as u32, (src_h as f64 * s) as u32);
    }
    let has_alpha = img.color().has_alpha();
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if has_alpha {
        premultiply(&mut rgba);
    }
    Ok(Frame {
        pixels: Pixels::Owned(rgba.into_raw()),
        width: w,
        height: h,
        stride: w as usize * 4,
        has_alpha,
        orientation,
        src_width: src_w,
        src_height: src_h,
        animated: false,
        levels: Vec::new(),
    })
}

pub(crate) fn premultiply(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u16;
        if a != 255 {
            p[0] = ((p[0] as u16 * a + 127) / 255) as u8;
            p[1] = ((p[1] as u16 * a + 127) / 255) as u8;
            p[2] = ((p[2] as u16 * a + 127) / 255) as u8;
        }
    }
}

fn decode_qt(data: &[u8], name: &str, target: Option<(u32, u32)>) -> Result<Frame, String> {
    let (tw, th) = target.map_or((0, 0), |(w, h)| (w as i32, h as i32));
    let ext = ext_of(name);
    // Previews fit one texture; full decodes are bounded by cap_pixels later.
    let max_side = if target.is_some() { MAX_TEXTURE_SIDE as i32 } else { 1 << 16 };
    let q = ffi::qt_decode(data, &ext, tw, th, max_side);
    let Some(r) = q.as_ref() else {
        return Err("qt decoder unavailable".into());
    };
    if !r.ok() {
        return Err(format!("unsupported or corrupt image ({})", r.error()));
    }
    let (width, height, stride, has_alpha) = (r.width(), r.height(), r.stride(), r.has_alpha());
    let (src_width, src_height) = (r.source_width(), r.source_height());
    Ok(Frame {
        width,
        height,
        stride,
        has_alpha,
        orientation: 1,
        src_width,
        src_height,
        animated: false,
        levels: Vec::new(),
        pixels: Pixels::Qt(q),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffing() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0], "x.bin"), Kind::Jpeg);
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n....", "a.jpg"), Kind::Crate(image::ImageFormat::Png));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ", "a"), Kind::Crate(image::ImageFormat::WebP));
        assert_eq!(sniff(b"II*\0", "photo.dng"), Kind::Qt);
        assert_eq!(sniff(b"\0\0\0\x0cJXL ", "a.jxl"), Kind::Qt);
    }

    #[test]
    fn png_roundtrip_premultiplied() {
        let mut img = image::RgbaImage::new(3, 2);
        img.put_pixel(0, 0, image::Rgba([200, 100, 50, 128]));
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
        let f = decode_crate(&buf, image::ImageFormat::Png).unwrap();
        assert_eq!((f.width, f.height, f.has_alpha), (3, 2, true));
        assert_eq!(&f.bytes()[0..4], &[100, 50, 25, 128]);
    }
}

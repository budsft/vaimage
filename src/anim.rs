//! Animated GIF / APNG / WebP playback.
//!
//! The first frame is decoded and shown like any still image. While it is on
//! screen a [`Player`] thread streams the remaining frames with the `image`
//! crate's `AnimationDecoder` and hands each one over when it is due. Frames
//! are kept in memory up to a budget so short loops cost no CPU after the
//! first pass; longer animations are re-decoded on every loop.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{AnimationDecoder, ImageFormat};

use crate::decode::MAX_TEXTURE_SIDE;
use crate::frame::{Frame, Pixels};

/// Decoded frames kept for looping without re-decoding.
const LOOP_CACHE_BYTES: usize = 128 << 20;

/// Cheap check (no pixel decoding) whether `data` holds more than one frame.
pub fn is_animated(data: &[u8], fmt: ImageFormat) -> bool {
    match fmt {
        ImageFormat::Gif => gif_frame_count(data, 2) > 1,
        ImageFormat::Png => apng_frames(data) > 1,
        ImageFormat::WebP => webp_animated(data),
        _ => false,
    }
}

/// Count GIF image descriptors (up to `limit`) by walking the block structure.
fn gif_frame_count(d: &[u8], limit: usize) -> usize {
    if d.len() < 13 {
        return 0;
    }
    let mut p = 13;
    if d[10] & 0x80 != 0 {
        p += 3 << ((d[10] & 7) + 1); // global colour table
    }
    let skip_sub_blocks = |mut p: usize| -> Option<usize> {
        loop {
            let n = *d.get(p)? as usize;
            p += 1 + n;
            if n == 0 {
                return Some(p);
            }
        }
    };
    let mut frames = 0;
    while let Some(&b) = d.get(p) {
        match b {
            0x21 => match skip_sub_blocks(p + 2) {
                Some(q) => p = q,
                None => break,
            },
            0x2C => {
                frames += 1;
                if frames >= limit {
                    break;
                }
                let Some(&flags) = d.get(p + 9) else { break };
                p += 10;
                if flags & 0x80 != 0 {
                    p += 3 << ((flags & 7) + 1); // local colour table
                }
                match skip_sub_blocks(p + 1) {
                    Some(q) => p = q,
                    None => break,
                }
            }
            _ => break, // 0x3B trailer or garbage
        }
    }
    frames
}

/// APNG frame count from the `acTL` chunk (0 for plain PNG).
fn apng_frames(d: &[u8]) -> u32 {
    let mut p = 8;
    while p + 8 <= d.len() {
        let len = u32::from_be_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
        let ty = &d[p + 4..p + 8];
        if ty == b"acTL" && p + 12 <= d.len() {
            return u32::from_be_bytes([d[p + 8], d[p + 9], d[p + 10], d[p + 11]]);
        }
        if ty == b"IDAT" {
            return 0;
        }
        p += 12 + len;
    }
    0
}

/// WebP extended header with the animation flag set.
fn webp_animated(d: &[u8]) -> bool {
    d.len() > 20 && &d[12..16] == b"VP8X" && d[20] & 0x02 != 0
}

/// Stops the playback thread when dropped.
pub struct Player {
    stop: Arc<AtomicBool>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Play an animation from its second frame on. `load` fetches the file
/// (run on the player thread); `show` is called with each frame when it is
/// due, and returning false ends playback.
pub fn play(
    name: String,
    load: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    show: impl Fn(Arc<Frame>) -> bool + Send + 'static,
) -> Player {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let _ = std::thread::Builder::new().name("anim".into()).spawn(move || {
        let Some(data) = load() else { return };
        if let crate::decode::Kind::Crate(fmt) = crate::decode::sniff(&data, &name) {
            run(&data, fmt, &flag, &show);
        }
    });
    Player { stop }
}

type Decoded = (Arc<Frame>, Duration);

fn frames<'a>(data: &'a [u8], fmt: ImageFormat) -> Option<Box<dyn Iterator<Item = Option<Decoded>> + 'a>> {
    let conv = move |r: image::ImageResult<image::Frame>| -> Option<Decoded> {
        let f = r.ok()?;
        let (n, d) = f.delay().numer_denom_ms();
        let ms = if d == 0 { 0.0 } else { n as f64 / d as f64 };
        // Browsers treat GIF delays of 0-10 ms as 100 ms; so do we.
        let ms = if (ms <= 10.0 && fmt == ImageFormat::Gif) || ms <= 0.0 { 100.0 } else { ms };
        let mut buf = f.into_buffer();
        let (w, h) = buf.dimensions();
        if w.max(h) > MAX_TEXTURE_SIDE {
            return None;
        }
        crate::decode::premultiply(&mut buf);
        let frame = Frame {
            pixels: Pixels::Owned(buf.into_raw()),
            width: w,
            height: h,
            stride: w as usize * 4,
            has_alpha: true,
            orientation: 1,
            src_width: w,
            src_height: h,
            animated: true,
            levels: Vec::new(),
        };
        Some((Arc::new(frame), Duration::from_secs_f64(ms / 1000.0)))
    };
    let c = Cursor::new(data);
    let it: Box<dyn Iterator<Item = Option<Decoded>>> = match fmt {
        ImageFormat::Gif => Box::new(image::codecs::gif::GifDecoder::new(c).ok()?.into_frames().map(conv)),
        ImageFormat::Png => Box::new(image::codecs::png::PngDecoder::new(c).ok()?.apng().ok()?.into_frames().map(conv)),
        ImageFormat::WebP => Box::new(image::codecs::webp::WebPDecoder::new(c).ok()?.into_frames().map(conv)),
        _ => return None,
    };
    Some(it)
}

/// Sleep until `due`, waking up regularly to notice a stop request.
fn wait(due: Instant, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = Instant::now();
        if now >= due {
            return true;
        }
        std::thread::sleep((due - now).min(Duration::from_millis(50)));
    }
}

fn run(data: &[u8], fmt: ImageFormat, stop: &AtomicBool, show: &dyn Fn(Arc<Frame>) -> bool) {
    // The first frame is already on screen; it was shown "now".
    let mut due = Instant::now();
    let mut cache: Vec<Decoded> = Vec::new();
    let mut cache_bytes = 0usize;
    let mut cache_complete = false;
    let mut first_pass = true;
    loop {
        if cache_complete {
            // Short animation: loop from memory.
            for (f, delay) in &cache {
                if !wait(due, stop) || !show(f.clone()) {
                    return;
                }
                due = next_due(due, *delay);
            }
            continue;
        }
        let Some(it) = frames(data, fmt) else { return };
        let mut count = 0usize;
        let mut caching = first_pass;
        for item in it {
            let Some((f, delay)) = item else { return };
            count += 1;
            if caching {
                cache_bytes += f.byte_size();
                if cache_bytes > LOOP_CACHE_BYTES {
                    caching = false;
                    cache = Vec::new();
                } else {
                    cache.push((f.clone(), delay));
                }
            }
            if first_pass && count == 1 {
                // Already displayed by the viewer; just honour its delay.
                due = next_due(due, delay);
                continue;
            }
            if !wait(due, stop) || !show(f) {
                return;
            }
            due = next_due(due, delay);
        }
        if count <= 1 {
            return;
        }
        cache_complete = first_pass && caching;
        first_pass = false;
    }
}

/// Advance the schedule; if we fell far behind (suspend, slow decode), resync
/// instead of fast-forwarding through missed frames.
fn next_due(due: Instant, delay: Duration) -> Instant {
    let next = due + delay;
    let now = Instant::now();
    if now > next + Duration::from_millis(250) {
        now + delay
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Rgba, RgbaImage};

    fn gif(frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            for i in 0..frames {
                let img = RgbaImage::from_pixel(4, 3, Rgba([i as u8 * 40, 0, 0, 255]));
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
        }
        out
    }

    #[test]
    fn detects_animated_gif() {
        assert!(!is_animated(&gif(1), ImageFormat::Gif));
        assert!(is_animated(&gif(3), ImageFormat::Gif));
        assert_eq!(gif_frame_count(&gif(5), 100), 5);
    }

    #[test]
    fn streams_frames_with_delays() {
        let data = gif(3);
        let v: Vec<_> = frames(&data, ImageFormat::Gif).unwrap().collect();
        assert_eq!(v.len(), 3);
        let (f, d) = v[1].as_ref().unwrap();
        assert_eq!((f.width, f.height, f.animated), (4, 3, true));
        assert_eq!(*d, Duration::from_millis(50));
    }

    #[test]
    fn webp_and_png_flags() {
        assert!(!webp_animated(b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0"));
        let mut x = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        x.extend_from_slice(&[0x02, 0, 0, 0]);
        assert!(webp_animated(&x));
        assert_eq!(apng_frames(b"\x89PNG\r\n\x1a\n"), 0);
    }
}

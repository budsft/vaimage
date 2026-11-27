//! Image pyramids for pictures larger than one GPU texture.
//!
//! A frame wider or taller than `MAX_TEXTURE_SIDE` gets a list of levels,
//! each half the size of the previous one, down to a base that fits in a
//! single modest texture. The canvas shows the base like any other frame and,
//! when zoomed in, draws 1024 px tiles from the level whose pixels best match
//! the screen, so only about a screenful of texels is on the GPU at any zoom.

use std::sync::Arc;

use crate::frame::{Frame, Pixels};

/// The smallest level has no side longer than this.
pub const BASE_SIDE: u32 = 4096;

/// Levels 1.. (half, quarter, …) of `full`, ending at the base level.
pub fn build(full: &Frame) -> Vec<Arc<Frame>> {
    let mut levels: Vec<Arc<Frame>> = Vec::new();
    loop {
        let prev = levels.last().map_or(full, |f| f.as_ref());
        if prev.width.max(prev.height) <= BASE_SIDE {
            break;
        }
        levels.push(Arc::new(half(prev)));
    }
    levels
}

/// 2x box downscale of premultiplied RGBA (odd edges average what exists).
pub fn half(src: &Frame) -> Frame {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let (dw, dh) = (sw.div_ceil(2), sh.div_ceil(2));
    let dstride = dw * 4;
    let mut out = vec![0u8; dstride * dh];
    let px = src.bytes();
    let sstride = src.stride;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let rows_per = dh.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (chunk_i, chunk) in out.chunks_mut(rows_per * dstride).enumerate() {
            s.spawn(move || {
                for (r, row) in chunk.chunks_mut(dstride).enumerate() {
                    let y = (chunk_i * rows_per + r) * 2;
                    let y1 = (y + 1).min(sh - 1);
                    let (a, b) = (&px[y * sstride..], &px[y1 * sstride..]);
                    for x in 0..dw {
                        let x0 = x * 2 * 4;
                        let x1 = ((x * 2 + 1).min(sw - 1)) * 4;
                        for c in 0..4 {
                            let sum = a[x0 + c] as u32 + a[x1 + c] as u32 + b[x0 + c] as u32 + b[x1 + c] as u32;
                            row[x * 4 + c] = ((sum + 2) / 4) as u8;
                        }
                    }
                }
            });
        }
    });
    Frame {
        pixels: Pixels::Owned(out),
        width: dw as u32,
        height: dh as u32,
        stride: dstride,
        has_alpha: src.has_alpha,
        orientation: src.orientation,
        src_width: src.src_width,
        src_height: src.src_height,
        animated: false,
        levels: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&f(x, y));
            }
        }
        Frame {
            pixels: Pixels::Owned(v),
            width: w,
            height: h,
            stride: w as usize * 4,
            has_alpha: false,
            orientation: 1,
            src_width: w,
            src_height: h,
            animated: false,
            levels: Vec::new(),
        }
    }

    #[test]
    fn half_averages_and_handles_odd_sizes() {
        let f = frame(3, 3, |x, y| [(x * 100) as u8, (y * 100) as u8, 0, 255]);
        let h = half(&f);
        assert_eq!((h.width, h.height), (2, 2));
        // top-left block: x in {0,1}, y in {0,1}
        assert_eq!(&h.bytes()[0..4], &[50, 50, 0, 255]);
        // bottom-right: single source pixel (2,2)
        assert_eq!(&h.bytes()[12..16], &[200, 200, 0, 255]);
    }

    #[test]
    fn pyramid_ends_at_base() {
        let f = frame(BASE_SIDE * 2 + 10, 8, |_, _| [1, 2, 3, 255]);
        let lv = build(&f);
        assert_eq!(lv.len(), 2);
        assert!(lv.last().unwrap().width <= BASE_SIDE);
        assert_eq!(lv[0].width, (BASE_SIDE * 2 + 10).div_ceil(2));
    }
}

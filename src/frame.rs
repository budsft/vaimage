//! Decoded image frames and the small registry used to hand them to the
//! C++ render item without copying pixel data.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use crate::bridge::ffi::QtDecoded;

/// Pixel storage. Always 4 bytes per pixel, RGBA order; premultiplied when
/// `has_alpha` is set, otherwise the 4th byte is 0xFF (RGBX).
pub enum Pixels {
    Owned(Vec<u8>),
    Qt(cxx::UniquePtr<QtDecoded>),
}

// SAFETY: QtDecoded wraps an immutable QImage that is never touched again
// after decoding; QImage is implicitly shared and safe to read from any thread.
unsafe impl Send for Pixels {}
unsafe impl Sync for Pixels {}

pub struct Frame {
    pub pixels: Pixels,
    /// Size of the pixel buffer (may be a reduced-size preview).
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub has_alpha: bool,
    /// EXIF orientation (1..=8) still to be applied at display time.
    pub orientation: u8,
    /// Size of the full image, as stored (before orientation).
    pub src_width: u32,
    pub src_height: u32,
    /// First frame of an animation (GIF/APNG/WebP); see `anim`.
    pub animated: bool,
    /// For images larger than one texture: downscaled levels (half, quarter,
    /// …), the last one small enough to show whole. See `pyramid`.
    pub levels: Vec<Arc<Frame>>,
}

impl Frame {
    pub fn bytes(&self) -> &[u8] {
        match &self.pixels {
            Pixels::Owned(v) => v,
            Pixels::Qt(q) => q.as_ref().map(|q| q.pixels()).unwrap_or(&[]),
        }
    }

    pub fn byte_size(&self) -> usize {
        self.stride * self.height as usize + self.levels.iter().map(|l| l.byte_size()).sum::<usize>()
    }

    /// What to upload as the canvas' main texture: the frame itself, or the
    /// base level of its pyramid when it is too large for one texture.
    pub fn display_frame(self: &Arc<Self>) -> Arc<Frame> {
        self.levels.last().cloned().unwrap_or_else(|| self.clone())
    }

    pub fn is_full_res(&self) -> bool {
        self.width >= self.src_width && self.height >= self.src_height
    }

    /// Whether this frame has enough pixels to show the whole image fitted
    /// to a `target` sized viewport (device pixels).
    pub fn covers(&self, target: (u32, u32)) -> bool {
        if self.is_full_res() || self.width.max(self.height) as f64 >= crate::decode::MAX_TEXTURE_SIDE as f64 * 0.98 {
            return true;
        }
        let (tw, th) = if (5..=8).contains(&self.orientation) { (target.1, target.0) } else { target };
        let need = f64::min(tw as f64 / self.src_width as f64, th as f64 / self.src_height as f64).min(1.0);
        self.width as f64 >= self.src_width as f64 * need * 0.98
    }
}

/// Opaque handle given to C++; keeps the frame alive while the render
/// thread may still be uploading it.
pub struct FrameHandle(Option<Arc<Frame>>);

impl FrameHandle {
    pub fn valid(&self) -> bool {
        self.0.is_some()
    }
    fn f(&self) -> Option<&Frame> {
        self.0.as_deref()
    }
    pub fn width(&self) -> u32 {
        self.f().map_or(0, |f| f.width)
    }
    pub fn height(&self) -> u32 {
        self.f().map_or(0, |f| f.height)
    }
    pub fn stride(&self) -> usize {
        self.f().map_or(0, |f| f.stride)
    }
    pub fn has_alpha(&self) -> bool {
        self.f().is_some_and(|f| f.has_alpha)
    }
    pub fn orientation(&self) -> u8 {
        self.f().map_or(1, |f| f.orientation)
    }
    pub fn src_width(&self) -> u32 {
        self.f().map_or(0, |f| f.src_width)
    }
    pub fn src_height(&self) -> u32 {
        self.f().map_or(0, |f| f.src_height)
    }
    pub fn pixels(&self) -> &[u8] {
        self.f().map_or(&[], |f| f.bytes())
    }
    /// Identity of the underlying frame (stable while it is alive), so the
    /// canvas can recognise a frame whose texture it already uploaded.
    pub fn key(&self) -> u64 {
        self.0.as_ref().map_or(0, |f| Arc::as_ptr(f) as usize as u64)
    }
    /// Pyramid levels including the full-size frame (level 0).
    pub fn level_count(&self) -> u32 {
        self.f().map_or(0, |f| 1 + f.levels.len() as u32)
    }
    pub fn level(&self, i: u32) -> Box<FrameHandle> {
        let f = match (&self.0, i) {
            (Some(f), 0) => Some(f.clone()),
            (Some(f), i) => f.levels.get(i as usize - 1).cloned(),
            _ => None,
        };
        Box::new(FrameHandle(f))
    }
    pub fn clone_handle(&self) -> Box<FrameHandle> {
        Box::new(FrameHandle(self.0.clone()))
    }
}

static NEXT_ID: AtomicI64 = AtomicI64::new(1);
static REGISTRY: Mutex<Vec<(i64, Arc<Frame>)>> = Mutex::new(Vec::new());
const REGISTRY_KEEP: usize = 8;

/// Make a frame available to the render item under a fresh id.
pub fn publish(frame: Arc<Frame>) -> i64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut reg = REGISTRY.lock().unwrap();
    reg.push((id, frame));
    let excess = reg.len().saturating_sub(REGISTRY_KEEP);
    reg.drain(..excess);
    id
}

pub fn frame_acquire(id: i64) -> Box<FrameHandle> {
    let reg = REGISTRY.lock().unwrap();
    let f = reg.iter().rev().find(|(i, _)| *i == id).map(|(_, f)| f.clone());
    Box::new(FrameHandle(f))
}

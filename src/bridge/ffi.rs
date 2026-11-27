//! Plain FFI between Rust and the hand-written C++ parts: Qt-based decoding
//! fallback, application setup helpers, and frame handles for the canvas.

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("vaimage/cpp/helpers.h");

        type QtDecoded;
        fn ok(self: &QtDecoded) -> bool;
        fn width(self: &QtDecoded) -> u32;
        fn height(self: &QtDecoded) -> u32;
        fn stride(self: &QtDecoded) -> usize;
        fn has_alpha(self: &QtDecoded) -> bool;
        fn source_width(self: &QtDecoded) -> u32;
        fn source_height(self: &QtDecoded) -> u32;
        fn pixels(self: &QtDecoded) -> &[u8];
        fn error(self: &QtDecoded) -> String;

        /// Decode with QImageReader. `target_*` > 0 requests a reduced size
        /// covering that box (if the format supports scaled reads).
        fn qt_decode(data: &[u8], ext: &str, target_w: i32, target_h: i32, max_side: i32) -> UniquePtr<QtDecoded>;

        /// Must run before QGuiApplication is created.
        fn app_prepare();
        /// Install application metadata; after QGuiApplication exists.
        fn app_setup();
        /// Leave the Qt event loop.
        fn app_quit();
        /// Copy RGBA pixels (premultiplied if `alpha`) to the clipboard.
        fn copy_image_to_clipboard(px: &[u8], width: u32, height: u32, stride: usize, alpha: bool);
        fn copy_text_to_clipboard(text: &str);
    }

    extern "Rust" {
        type FrameHandle;
        fn frame_acquire(id: i64) -> Box<FrameHandle>;
        fn valid(self: &FrameHandle) -> bool;
        fn width(self: &FrameHandle) -> u32;
        fn height(self: &FrameHandle) -> u32;
        fn stride(self: &FrameHandle) -> usize;
        fn has_alpha(self: &FrameHandle) -> bool;
        fn orientation(self: &FrameHandle) -> u8;
        fn src_width(self: &FrameHandle) -> u32;
        fn src_height(self: &FrameHandle) -> u32;
        fn pixels(self: &FrameHandle) -> &[u8];
        fn key(self: &FrameHandle) -> u64;
        fn level_count(self: &FrameHandle) -> u32;
        fn level(self: &FrameHandle, i: u32) -> Box<FrameHandle>;
        fn clone_handle(self: &FrameHandle) -> Box<FrameHandle>;
    }
}

pub use ffi::*;

use crate::frame::{frame_acquire, FrameHandle};

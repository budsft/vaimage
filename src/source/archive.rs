//! libarchive-backed source (rar/rar5, 7z, tar.*, lzh, iso, …).
//!
//! libarchive is a streaming reader, so we keep one open cursor and walk it
//! forward; going backwards reopens the archive. Image entries that are passed
//! over shortly before the requested one are kept in a small byte cache, so
//! out-of-order requests from parallel prefetch workers stay cheap even for
//! solid archives.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{sorted_by_name, Source};
use crate::decode::is_image_name;

#[allow(non_camel_case_types)]
#[repr(C)]
struct archive {
    _p: [u8; 0],
}
#[allow(non_camel_case_types)]
#[repr(C)]
struct archive_entry {
    _p: [u8; 0],
}

#[link(name = "archive")]
extern "C" {
    fn archive_read_new() -> *mut archive;
    fn archive_read_support_filter_all(a: *mut archive) -> c_int;
    fn archive_read_support_format_all(a: *mut archive) -> c_int;
    fn archive_read_open_filename(a: *mut archive, path: *const c_char, block: usize) -> c_int;
    fn archive_read_next_header(a: *mut archive, e: *mut *mut archive_entry) -> c_int;
    fn archive_read_data(a: *mut archive, buf: *mut c_void, size: usize) -> isize;
    fn archive_read_data_skip(a: *mut archive) -> c_int;
    fn archive_read_free(a: *mut archive) -> c_int;
    fn archive_error_string(a: *mut archive) -> *const c_char;
    fn archive_entry_pathname_utf8(e: *mut archive_entry) -> *const c_char;
    fn archive_entry_pathname(e: *mut archive_entry) -> *const c_char;
    fn archive_entry_filetype(e: *mut archive_entry) -> u32;
    fn archive_entry_size(e: *mut archive_entry) -> i64;
}

const ARCHIVE_OK: c_int = 0;
const ARCHIVE_EOF: c_int = 1;
const ARCHIVE_WARN: c_int = -20;
const AE_IFREG: u32 = 0o100000;
/// How many image entries before the target are kept when walking past them.
const STASH_WINDOW: usize = 6;
const STASH_MAX_BYTES: usize = 256 << 20;
/// Archives up to this size keep every image's bytes from the listing pass
/// (which has to decompress solid archives anyway), making reads instant.
const PRELOAD_MAX_ARCHIVE: u64 = 256 << 20;

struct Reader {
    a: *mut archive,
    /// Archive-order index of the next header to be read.
    next: usize,
}
// SAFETY: the libarchive handle is only used while holding the source's mutex.
unsafe impl Send for Reader {}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { archive_read_free(self.a) };
    }
}

impl Reader {
    fn open(path: &Path) -> io::Result<Self> {
        let c = CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)?;
        unsafe {
            let a = archive_read_new();
            if a.is_null() {
                return Err(io::Error::other("archive_read_new failed"));
            }
            archive_read_support_filter_all(a);
            archive_read_support_format_all(a);
            let r = Reader { a, next: 0 };
            if archive_read_open_filename(a, c.as_ptr(), 1 << 16) != ARCHIVE_OK {
                return Err(r.error());
            }
            Ok(r)
        }
    }

    fn error(&self) -> io::Error {
        let s = unsafe { archive_error_string(self.a) };
        let msg = if s.is_null() { "archive error".into() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() };
        io::Error::other(msg)
    }

    /// Returns (is_regular_file, name, size_hint) for the next header, or None at EOF.
    fn next_header(&mut self) -> io::Result<Option<(bool, String, usize)>> {
        let mut e: *mut archive_entry = std::ptr::null_mut();
        let r = unsafe { archive_read_next_header(self.a, &mut e) };
        if r == ARCHIVE_EOF {
            return Ok(None);
        }
        if r != ARCHIVE_OK && r != ARCHIVE_WARN {
            return Err(self.error());
        }
        self.next += 1;
        unsafe {
            let mut p = archive_entry_pathname_utf8(e);
            if p.is_null() {
                p = archive_entry_pathname(e);
            }
            let name = if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
            let regular = archive_entry_filetype(e) & 0o170000 == AE_IFREG;
            let size = archive_entry_size(e).max(0) as usize;
            Ok(Some((regular, name, size)))
        }
    }

    fn read_data(&mut self, size_hint: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(size_hint.min(512 << 20));
        let mut chunk = vec![0u8; 1 << 18];
        loop {
            let n = unsafe { archive_read_data(self.a, chunk.as_mut_ptr().cast(), chunk.len()) };
            if n < 0 {
                return Err(self.error());
            }
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&chunk[..n as usize]);
        }
    }

    fn skip(&mut self) {
        unsafe { archive_read_data_skip(self.a) };
    }
}

struct State {
    cursor: Option<Reader>,
    stash: HashMap<usize, Vec<u8>>,
    stash_bytes: usize,
}

pub struct ArchiveSource {
    path: PathBuf,
    /// (archive-order header index, name), naturally sorted.
    entries: Vec<(usize, String)>,
    image_order: Vec<usize>,
    /// Bytes captured during the listing pass, by archive index.
    preloaded: HashMap<usize, Vec<u8>>,
    state: Mutex<State>,
}

impl ArchiveSource {
    pub fn open(path: &Path) -> io::Result<Self> {
        let preload = std::fs::metadata(path).is_ok_and(|m| m.len() <= PRELOAD_MAX_ARCHIVE);
        let mut preloaded = HashMap::new();
        let mut r = Reader::open(path)?;
        let mut raw = Vec::new();
        while let Some((regular, name, size)) = r.next_header()? {
            let idx = r.next - 1;
            if regular && is_image_name(&name) && !name.starts_with("__MACOSX/") {
                raw.push((idx, name));
                if preload {
                    preloaded.insert(idx, r.read_data(size)?);
                    continue;
                }
            }
            r.skip();
        }
        let names: Vec<String> = raw.iter().map(|e| e.1.clone()).collect();
        let entries: Vec<(usize, String)> = sorted_by_name(&names).into_iter().map(|i| raw[i].clone()).collect();
        let mut image_order: Vec<usize> = entries.iter().map(|e| e.0).collect();
        image_order.sort_unstable();
        Ok(Self {
            path: path.to_path_buf(),
            entries,
            image_order,
            preloaded,
            state: Mutex::new(State { cursor: None, stash: HashMap::new(), stash_bytes: 0 }),
        })
    }

    fn read_archive_index(&self, target: usize) -> io::Result<Vec<u8>> {
        if let Some(buf) = self.preloaded.get(&target) {
            return Ok(buf.clone());
        }
        let mut st = self.state.lock().unwrap();
        if let Some(buf) = st.stash.remove(&target) {
            st.stash_bytes -= buf.len();
            return Ok(buf);
        }
        if st.cursor.as_ref().is_none_or(|c| c.next > target) {
            st.cursor = Some(Reader::open(&self.path)?);
        }
        // Image entries within STASH_WINDOW before the target get kept.
        let pos = self.image_order.partition_point(|&i| i < target);
        let keep_from = self.image_order[pos.saturating_sub(STASH_WINDOW)..pos].first().copied().unwrap_or(target);
        loop {
            let st_ref = &mut *st;
            let cur = st_ref.cursor.as_mut().unwrap();
            let Some((_, _, size)) = cur.next_header()? else {
                st_ref.cursor = None;
                return Err(io::ErrorKind::NotFound.into());
            };
            let idx = cur.next - 1;
            if idx == target {
                return cur.read_data(size);
            }
            if idx >= keep_from && self.image_order.binary_search(&idx).is_ok() && !st_ref.stash.contains_key(&idx) {
                let data = cur.read_data(size)?;
                if st_ref.stash_bytes + data.len() <= STASH_MAX_BYTES {
                    st_ref.stash_bytes += data.len();
                    st_ref.stash.insert(idx, data);
                }
            } else {
                cur.skip();
            }
        }
    }
}

impl Source for ArchiveSource {
    fn len(&self) -> usize {
        self.entries.len()
    }
    fn name(&self, i: usize) -> String {
        self.entries.get(i).map(|e| e.1.clone()).unwrap_or_default()
    }
    fn read(&self, i: usize) -> io::Result<Vec<u8>> {
        let (ai, _) = self.entries.get(i).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        self.read_archive_index(*ai)
    }
    fn container(&self) -> &Path {
        &self.path
    }
    fn is_archive(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tar_out_of_order() {
        let dir = std::env::temp_dir().join(format!("vaimage-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/sub")).unwrap();
        for (n, body) in [("p10.png", "ten"), ("p2.png", "two"), ("sub/p1.jpg", "one"), ("notes.txt", "x")] {
            std::fs::write(dir.join("src").join(n), body).unwrap();
        }
        let tar = dir.join("t.tar");
        let ok = std::process::Command::new("tar").arg("-cf").arg(&tar).arg("-C").arg(dir.join("src")).arg(".").status().unwrap();
        assert!(ok.success());
        let s = ArchiveSource::open(&tar).unwrap();
        let names: Vec<String> = (0..s.len()).map(|i| s.name(i)).collect();
        assert_eq!(names, vec!["./p2.png", "./p10.png", "./sub/p1.jpg"]);
        assert_eq!(s.read(2).unwrap(), b"one");
        assert_eq!(s.read(0).unwrap(), b"two");
        assert_eq!(s.read(1).unwrap(), b"ten");
        assert_eq!(s.read(0).unwrap(), b"two");
        std::fs::remove_dir_all(&dir).ok();
    }
}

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
use std::sync::{Arc, Condvar, Mutex};

use super::{sorted_by_name, Source, MAX_PREALLOC};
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
/// Archives up to this size get every image's bytes preloaded, making reads
/// instant and out-of-order prefetch cheap even for solid archives.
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
        let msg = if s.is_null() {
            "archive error".into()
        } else {
            unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
        };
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
        let mut out = Vec::with_capacity(size_hint.min(MAX_PREALLOC));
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

/// Image bytes captured ahead of time, by archive index.
#[derive(Default)]
struct PreloadState {
    data: HashMap<usize, Vec<u8>>,
    /// Archive index of the next header the background preloader will read.
    pos: usize,
    /// A background preloader is still running.
    active: bool,
    /// The source is gone: stop preloading.
    stop: bool,
}

#[derive(Default)]
struct Preload {
    st: Mutex<PreloadState>,
    cv: Condvar,
}

/// Compressed tar streams: listing them means decompressing all of them.
const STREAM_EXTS: &[&str] = &["gz", "tgz", "bz2", "tbz2", "tbz", "xz", "txz", "zst", "tzst", "lz", "lzma", "tlz"];
/// For those, the first image is shown before the listing ends only if the
/// first few image entries arrive in sorted order (i.e. it is page 1).
const SORTED_PROBE: usize = 4;

fn wanted(regular: bool, name: &str) -> bool {
    regular && is_image_name(name) && !name.starts_with("__MACOSX/")
}

pub struct ArchiveSource {
    path: PathBuf,
    /// (archive-order header index, name), naturally sorted.
    entries: Vec<(usize, String)>,
    image_order: Vec<usize>,
    preload: Arc<Preload>,
    state: Mutex<State>,
}

impl Drop for ArchiveSource {
    fn drop(&mut self) {
        self.preload.st.lock().unwrap().stop = true;
        self.preload.cv.notify_all();
    }
}

impl ArchiveSource {
    /// Formats with an index or skippable entries (7z, rar, plain tar, iso…)
    /// are listed without decompressing, and a background thread preloads
    /// image bytes in archive order. Compressed tar streams can only be
    /// listed by decompressing them, so that single pass keeps the bytes;
    /// `on_first` then gets the first image early if the archive looks sorted.
    pub fn open(path: &Path, on_first: Option<super::OnFirst<'_>>) -> io::Result<Self> {
        let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= PRELOAD_MAX_ARCHIVE);
        let stream = STREAM_EXTS.contains(&crate::decode::ext_of(&path.to_string_lossy()).as_str());
        let preload = Arc::new(Preload::default());
        let raw = if stream {
            Self::list_stream(path, small, &preload, on_first)?
        } else {
            if small {
                Self::spawn_preloader(path, &preload);
            }
            Self::list_skipping(path)?
        };
        let names: Vec<String> = raw.iter().map(|e| e.1.clone()).collect();
        let entries: Vec<(usize, String)> = sorted_by_name(&names).into_iter().map(|i| raw[i].clone()).collect();
        let mut image_order: Vec<usize> = entries.iter().map(|e| e.0).collect();
        image_order.sort_unstable();
        Ok(Self {
            path: path.to_path_buf(),
            entries,
            image_order,
            preload,
            state: Mutex::new(State { cursor: None, stash: HashMap::new(), stash_bytes: 0 }),
        })
    }

    fn list_skipping(path: &Path) -> io::Result<Vec<(usize, String)>> {
        let mut r = Reader::open(path)?;
        let mut raw = Vec::new();
        while let Some((regular, name, _)) = r.next_header()? {
            if wanted(regular, &name) {
                raw.push((r.next - 1, name));
            }
            r.skip();
        }
        Ok(raw)
    }

    fn list_stream(
        path: &Path,
        keep: bool,
        preload: &Preload,
        mut on_first: Option<super::OnFirst<'_>>,
    ) -> io::Result<Vec<(usize, String)>> {
        let mut r = Reader::open(path)?;
        let mut raw: Vec<(usize, String)> = Vec::new();
        let mut first: Option<Vec<u8>> = None;
        let mut data_map = HashMap::new();
        while let Some((regular, name, size)) = r.next_header()? {
            let idx = r.next - 1;
            if !wanted(regular, &name) {
                r.skip();
                continue;
            }
            let probing = on_first.is_some() && raw.len() < SORTED_PROBE;
            if keep || probing {
                let data = r.read_data(size)?;
                if raw.is_empty() && on_first.is_some() {
                    first = Some(data.clone());
                }
                if keep {
                    data_map.insert(idx, data);
                }
            } else {
                r.skip();
            }
            raw.push((idx, name));
            if on_first.is_some() && raw.len() == SORTED_PROBE {
                Self::report_if_sorted(&raw, &mut first, &mut on_first);
            }
        }
        // Fewer images than the probe size: the listing is complete anyway.
        preload.st.lock().unwrap().data = data_map;
        Ok(raw)
    }

    fn report_if_sorted(
        raw: &[(usize, String)],
        first: &mut Option<Vec<u8>>,
        on_first: &mut Option<super::OnFirst<'_>>,
    ) {
        let sorted = raw.windows(2).all(|w| crate::natsort::natural_cmp(&w[0].1, &w[1].1).is_le());
        if let (true, Some(cb), Some(data)) = (sorted, on_first.take(), first.take()) {
            cb(&raw[0].1, &data);
        }
        *on_first = None;
    }

    fn spawn_preloader(path: &Path, preload: &Arc<Preload>) {
        let path = path.to_path_buf();
        let p = preload.clone();
        p.st.lock().unwrap().active = true;
        let run = move || -> io::Result<()> {
            let mut r = Reader::open(&path)?;
            while let Some((regular, name, size)) = r.next_header()? {
                let idx = r.next - 1;
                let data = if wanted(regular, &name) {
                    Some(r.read_data(size)?)
                } else {
                    r.skip();
                    None
                };
                let mut st = p.st.lock().unwrap();
                if st.stop {
                    break;
                }
                if let Some(d) = data {
                    st.data.insert(idx, d);
                }
                st.pos = idx + 1;
                drop(st);
                p.cv.notify_all();
            }
            Ok(())
        };
        let p2 = preload.clone();
        let _ = std::thread::Builder::new().name("archive-preload".into()).spawn(move || {
            let _ = run();
            p2.st.lock().unwrap().active = false;
            p2.cv.notify_all();
        });
    }

    fn read_archive_index(&self, target: usize) -> io::Result<Vec<u8>> {
        {
            // Preloaded, or about to be: the preloader is decompressing towards
            // it anyway, so wait rather than start a second decompressor.
            let mut p = self.preload.st.lock().unwrap();
            loop {
                if let Some(buf) = p.data.get(&target) {
                    return Ok(buf.clone());
                }
                if !(p.active && p.pos <= target) {
                    break;
                }
                p = self.preload.cv.wait(p).unwrap();
            }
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

    fn fixture(tag: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vaimage-test-{}-{tag}", std::process::id()));
        for (n, body) in files {
            let p = dir.join("src").join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        dir
    }

    /// tar with members in exactly the given order.
    fn tar(dir: &Path, out: &str, members: &[&str]) -> PathBuf {
        let path = dir.join(out);
        let ok = std::process::Command::new("bsdtar")
            .arg("-acf")
            .arg(&path)
            .arg("-C")
            .arg(dir.join("src"))
            .args(members)
            .status()
            .unwrap();
        assert!(ok.success());
        path
    }

    #[test]
    fn reads_tar_out_of_order() {
        let files = [("p10.png", "ten"), ("p2.png", "two"), ("sub/p1.jpg", "one"), ("notes.txt", "x")];
        let dir = fixture("plain", &files);
        let t = tar(&dir, "t.tar", &["p10.png", "notes.txt", "sub/p1.jpg", "p2.png"]);
        let s = ArchiveSource::open(&t, None).unwrap();
        let names: Vec<String> = (0..s.len()).map(|i| s.name(i)).collect();
        assert_eq!(names, vec!["p2.png", "p10.png", "sub/p1.jpg"]);
        assert_eq!(s.read(2).unwrap(), b"one");
        assert_eq!(s.read(0).unwrap(), b"two");
        assert_eq!(s.read(1).unwrap(), b"ten");
        assert_eq!(s.read(0).unwrap(), b"two");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn compressed_stream_reports_first_image_only_when_sorted() {
        let files: Vec<(String, String)> = (1..=6).map(|i| (format!("p{i}.png"), format!("page {i}"))).collect();
        let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let dir = fixture("stream", &refs);
        let in_order = tar(&dir, "sorted.tar.gz", &["p1.png", "p2.png", "p3.png", "p4.png", "p5.png", "p6.png"]);
        let shuffled = tar(&dir, "shuffled.tar.gz", &["p4.png", "p1.png", "p2.png", "p3.png", "p5.png", "p6.png"]);

        let mut first = None;
        let s = ArchiveSource::open(&in_order, Some(&mut |n: &str, d: &[u8]| first = Some((n.to_owned(), d.to_vec()))))
            .unwrap();
        assert_eq!(first, Some(("p1.png".to_owned(), b"page 1".to_vec())));
        assert_eq!(s.read(5).unwrap(), b"page 6");

        let mut called = false;
        let s = ArchiveSource::open(&shuffled, Some(&mut |_: &str, _: &[u8]| called = true)).unwrap();
        assert!(!called, "an unsorted archive must not show a provisional page");
        assert_eq!(s.name(0), "p1.png");
        assert_eq!(s.read(0).unwrap(), b"page 1");
        std::fs::remove_dir_all(&dir).ok();
    }
}

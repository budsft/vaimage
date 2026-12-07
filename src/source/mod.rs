//! Image sources: a plain directory, a zip-family archive (random access), or
//! anything libarchive can read (rar, 7z, tar, …; sequential access).

mod archive;
mod fs;
mod zip;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use self::fs::{FsSource, SortKey};

pub trait Source: Send + Sync {
    fn len(&self) -> usize;
    /// Display name of entry `i` (file name, or path inside an archive).
    fn name(&self, i: usize) -> String;
    fn read(&self, i: usize) -> io::Result<Vec<u8>>;
    /// The directory or archive file this source represents.
    fn container(&self) -> &Path;
    fn is_archive(&self) -> bool;
    /// Filesystem path of entry `i`, when it is a real file.
    fn file_path(&self, _i: usize) -> Option<PathBuf> {
        None
    }
}

pub const ARCHIVE_EXTS: &[&str] = &[
    "zip", "cbz", "rar", "cbr", "7z", "cb7", "tar", "cbt", "tgz", "tbz2", "txz", "tzst", "gz", "bz2", "xz", "zst",
    "lzh", "lha", "iso",
];
const ZIP_EXTS: &[&str] = &["zip", "cbz"];

/// Most memory to reserve from an entry's size in the archive's headers. They can claim anything, and
/// a failed allocation aborts the process. Bigger entries still load; the buffer grows as they are read.
const MAX_PREALLOC: usize = 512 << 20;

pub fn is_archive_path(p: &Path) -> bool {
    let ext = crate::decode::ext_of(&p.to_string_lossy());
    ARCHIVE_EXTS.contains(&ext.as_str())
}

/// Open a directory or an archive as a source.
pub fn open_container(path: &Path, sort: SortKey) -> io::Result<Arc<dyn Source>> {
    open_container_with(path, sort, None)
}

/// Callback that receives the first image's name and bytes while an archive is still being listed.
pub type OnFirst<'a> = &'a mut dyn FnMut(&str, &[u8]);

/// Like `open_container`; for archives that must be listed sequentially,
/// `on_first` gets the first image's name and bytes as soon as they are read.
pub fn open_container_with(path: &Path, sort: SortKey, on_first: Option<OnFirst<'_>>) -> io::Result<Arc<dyn Source>> {
    if path.is_dir() {
        return Ok(Arc::new(FsSource::list(path, sort)?));
    }
    let ext = crate::decode::ext_of(&path.to_string_lossy());
    if ZIP_EXTS.contains(&ext.as_str()) {
        // Some ".cbz" files are actually rar/7z; if zip fails, let libarchive try.
        if let Ok(s) = zip::ZipSource::open(path) {
            return Ok(Arc::new(s));
        }
    }
    Ok(Arc::new(archive::ArchiveSource::open(path, on_first)?))
}

/// Next/previous sibling container (sub-directory or archive) of `path` in
/// its parent directory, in natural order.
pub fn sibling_container(path: &Path, forward: bool) -> Option<PathBuf> {
    let parent = path.parent()?;
    let mut items: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir() || is_archive_path(p))
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    items.sort_by(|a, b| crate::natsort::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    let pos = items.iter().position(|p| p == path)?;
    let next = if forward { pos.checked_add(1)? } else { pos.checked_sub(1)? };
    items.get(next).cloned()
}

/// Sort entry names naturally and return the permutation.
pub(crate) fn sorted_by_name(names: &[String]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..names.len()).collect();
    idx.sort_by(|&a, &b| crate::natsort::natural_cmp(&names[a], &names[b]));
    idx
}

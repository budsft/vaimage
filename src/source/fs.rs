use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Source;
use crate::decode::is_image_name;
use crate::natsort::natural_cmp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    NameDesc,
    Modified,
    ModifiedDesc,
    Size,
    SizeDesc,
}

impl SortKey {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::NameDesc,
            2 => Self::Modified,
            3 => Self::ModifiedDesc,
            4 => Self::Size,
            5 => Self::SizeDesc,
            _ => Self::Name,
        }
    }
}

pub struct FsSource {
    dir: PathBuf,
    files: Vec<PathBuf>,
}

impl FsSource {
    /// A source containing a single file; used to show the first image
    /// before the directory has been listed.
    pub fn single(file: &Path) -> Self {
        Self { dir: file.parent().unwrap_or(Path::new("/")).to_path_buf(), files: vec![file.to_path_buf()] }
    }

    pub fn list(dir: &Path, sort: SortKey) -> io::Result<Self> {
        let mut entries: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
        for e in std::fs::read_dir(dir)? {
            let Ok(e) = e else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_image_name(&name) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            if ft.is_dir() || (ft.is_symlink() && path.is_dir()) {
                continue;
            }
            let (size, mtime) = if matches!(sort, SortKey::Name | SortKey::NameDesc) {
                (0, SystemTime::UNIX_EPOCH)
            } else {
                let m = e.metadata().ok();
                (m.as_ref().map_or(0, |m| m.len()), m.and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH))
            };
            entries.push((path, name, size, mtime));
        }
        entries.sort_by(|a, b| match sort {
            SortKey::Name => natural_cmp(&a.1, &b.1),
            SortKey::NameDesc => natural_cmp(&b.1, &a.1),
            SortKey::Modified => a.3.cmp(&b.3).then_with(|| natural_cmp(&a.1, &b.1)),
            SortKey::ModifiedDesc => b.3.cmp(&a.3).then_with(|| natural_cmp(&a.1, &b.1)),
            SortKey::Size => a.2.cmp(&b.2).then_with(|| natural_cmp(&a.1, &b.1)),
            SortKey::SizeDesc => b.2.cmp(&a.2).then_with(|| natural_cmp(&a.1, &b.1)),
        });
        Ok(Self { dir: dir.to_path_buf(), files: entries.into_iter().map(|e| e.0).collect() })
    }

    pub fn index_of(&self, file: &Path) -> Option<usize> {
        self.files.iter().position(|f| f == file)
    }
}

impl Source for FsSource {
    fn len(&self) -> usize {
        self.files.len()
    }
    fn name(&self, i: usize) -> String {
        self.files.get(i).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
    fn read(&self, i: usize) -> io::Result<Vec<u8>> {
        let p = self.files.get(i).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        std::fs::read(p)
    }
    fn container(&self) -> &Path {
        &self.dir
    }
    fn is_archive(&self) -> bool {
        false
    }
    fn file_path(&self, i: usize) -> Option<PathBuf> {
        self.files.get(i).cloned()
    }
}

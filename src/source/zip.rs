use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{sorted_by_name, Source};
use crate::decode::is_image_name;

/// Zip / CBZ with random access through the central directory.
pub struct ZipSource {
    path: PathBuf,
    archive: Mutex<zip::ZipArchive<BufReader<File>>>,
    /// (index in zip, display name), naturally sorted.
    entries: Vec<(usize, String)>,
}

impl ZipSource {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = BufReader::new(File::open(path)?);
        let mut archive = zip::ZipArchive::new(file).map_err(io::Error::other)?;
        let mut raw: Vec<(usize, String)> = Vec::new();
        for i in 0..archive.len() {
            let Ok(f) = archive.by_index_raw(i) else { continue };
            if f.is_dir() {
                continue;
            }
            let name = f.name().to_string();
            if is_image_name(&name) && !name.starts_with("__MACOSX/") {
                raw.push((i, name));
            }
        }
        let names: Vec<String> = raw.iter().map(|e| e.1.clone()).collect();
        let entries = sorted_by_name(&names).into_iter().map(|i| raw[i].clone()).collect();
        Ok(Self { path: path.to_path_buf(), archive: Mutex::new(archive), entries })
    }
}

impl Source for ZipSource {
    fn len(&self) -> usize {
        self.entries.len()
    }
    fn name(&self, i: usize) -> String {
        self.entries.get(i).map(|e| e.1.clone()).unwrap_or_default()
    }
    fn read(&self, i: usize) -> io::Result<Vec<u8>> {
        let (zi, _) = self.entries.get(i).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut a = self.archive.lock().unwrap();
        let mut f = a.by_index(*zi).map_err(io::Error::other)?;
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf)?;
        Ok(buf)
    }
    fn container(&self) -> &Path {
        &self.path
    }
    fn is_archive(&self) -> bool {
        true
    }
}

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{sorted_by_name, Source, MAX_PREALLOC};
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
            let Ok(name) = f.name().map(|n| n.into_owned()) else { continue };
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
        let mut buf = Vec::with_capacity(f.size().min(MAX_PREALLOC as u64) as usize);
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

#[cfg(test)]
mod tests {
    use super::*;
    use ::zip::write::SimpleFileOptions;
    use ::zip::{CompressionMethod, ZipWriter};
    use std::io::Write;

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("vaimage-test-{}-{tag}.zip", std::process::id()))
    }

    #[test]
    fn reads_each_compression_method() {
        let path = temp("methods");
        let body = b"vaimage ".repeat(5000);
        let mut w = ZipWriter::new(File::create(&path).unwrap());
        for (name, method) in [
            ("p10.png", CompressionMethod::Stored),
            ("p2.png", CompressionMethod::Deflated),
            ("sub/p1.jpg", CompressionMethod::Bzip2),
            ("notes.txt", CompressionMethod::Stored),
            ("p3.png", CompressionMethod::Zstd),
        ] {
            w.start_file(name, SimpleFileOptions::default().compression_method(method)).unwrap();
            w.write_all(name.as_bytes()).unwrap();
            w.write_all(&body).unwrap();
        }
        w.finish().unwrap();

        let s = ZipSource::open(&path).unwrap();
        let names: Vec<String> = (0..s.len()).map(|i| s.name(i)).collect();
        assert_eq!(names, vec!["p2.png", "p3.png", "p10.png", "sub/p1.jpg"]);
        for i in [3, 0, 2, 1] {
            assert_eq!(s.read(i).unwrap(), [names[i].as_bytes(), &body].concat());
        }
        std::fs::remove_file(&path).ok();
    }

    /// A zip with one stored 3-byte entry whose central directory claims it unpacks to `claimed` bytes.
    fn lying_zip(claimed: u64) -> Vec<u8> {
        let (name, body, crc) = (b"p1.png", b"one", 0x7a6c_86f1_u32);
        let mut z = Vec::new();
        let u16s = |z: &mut Vec<u8>, v: &[u16]| v.iter().for_each(|n| z.extend(n.to_le_bytes()));
        let u32s = |z: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|n| z.extend(n.to_le_bytes()));
        // Local header: version, flags, method, time, date; crc, sizes; name and extra lengths.
        z.extend(b"PK\x03\x04");
        u16s(&mut z, &[45, 0, 0, 0, 0x21]);
        u32s(&mut z, &[crc, 3, 3]);
        u16s(&mut z, &[6, 0]);
        z.extend(name);
        z.extend(body);
        // Central directory: the real size is in the zip64 extra field.
        let cd = z.len() as u32;
        z.extend(b"PK\x01\x02");
        u16s(&mut z, &[45, 45, 0, 0, 0, 0x21]);
        u32s(&mut z, &[crc, 3, u32::MAX]);
        u16s(&mut z, &[6, 12, 0, 0, 0]);
        u32s(&mut z, &[0, 0]);
        z.extend(name);
        u16s(&mut z, &[1, 8]);
        z.extend(claimed.to_le_bytes());
        let cd_len = z.len() as u32 - cd;
        z.extend(b"PK\x05\x06");
        u16s(&mut z, &[0, 0, 1, 1]);
        u32s(&mut z, &[cd_len, cd]);
        u16s(&mut z, &[0]);
        z
    }

    /// Reserving the claimed size up front would abort the process, which can't be caught.
    #[test]
    fn survives_a_huge_claimed_size() {
        let path = temp("lying");
        for claimed in [1 << 46, u64::MAX] {
            std::fs::write(&path, lying_zip(claimed)).unwrap();
            let s = ZipSource::open(&path).unwrap();
            assert_eq!(s.len(), 1);
            // Reading what is there or reporting an error are both fine.
            if let Ok(data) = s.read(0) {
                assert_eq!(data, b"one");
            }
        }
        std::fs::remove_file(&path).ok();
    }
}

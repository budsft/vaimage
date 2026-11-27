//! Work that starts before Qt is up: the first image is decoded on a
//! background thread while QGuiApplication / the QML engine initialise.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::frame::Frame;
use crate::source::is_archive_path;

pub static START: OnceLock<Instant> = OnceLock::new();

pub fn elapsed_ms() -> f64 {
    START.get().map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0)
}

pub enum Target {
    /// An image file: show it, then list its directory.
    File(PathBuf),
    /// A directory or archive.
    Container(PathBuf),
}

pub type EarlyResult = (Result<Arc<Frame>, String>, f64);

pub struct Startup {
    pub target: Target,
    pub early: Option<mpsc::Receiver<EarlyResult>>,
    pub sort_mode: i32,
    pub bench: Option<usize>,
    /// (output path, comma separated key ops) for --screenshot.
    pub screenshot: Option<(String, String)>,
}

static STARTUP: Mutex<Option<Startup>> = Mutex::new(None);

pub fn begin(
    path: Option<PathBuf>,
    screen: (u32, u32),
    sort_mode: i32,
    bench: Option<usize>,
    screenshot: Option<(String, String)>,
) {
    let Some(path) = path else { return };
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let target = if path.is_dir() || is_archive_path(&path) {
        Target::Container(path)
    } else {
        Target::File(path)
    };
    let early = match &target {
        Target::File(p) => {
            let (tx, rx) = mpsc::channel();
            let p = p.clone();
            std::thread::Builder::new()
                .name("early-decode".into())
                .spawn(move || {
                    let t0 = Instant::now();
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let res = std::fs::read(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|d| crate::decode::decode(&d, &name, Some(screen)))
                        .map(Arc::new);
                    let _ = tx.send((res, t0.elapsed().as_secs_f64() * 1000.0));
                })
                .ok();
            Some(rx)
        }
        Target::Container(_) => None,
    };
    *STARTUP.lock().unwrap() = Some(Startup { target, early, sort_mode, bench, screenshot });
}

pub fn take() -> Option<Startup> {
    STARTUP.lock().unwrap().take()
}

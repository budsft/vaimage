//! Work that starts before Qt is up: the first image is decoded on a
//! background thread while QGuiApplication / the QML engine initialise.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::frame::Frame;
use crate::source::is_archive_path;

pub static START: OnceLock<Instant> = OnceLock::new();

/// --bench-interval: pause between benchmark navigations (and before exit),
/// so steps are user-paced and memory can be sampled from outside.
/// -f / --fullscreen on the command line.
pub static START_FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub static BENCH_INTERVAL_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn elapsed_ms() -> f64 {
    START.get().map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0)
}

pub enum Target {
    /// An image file: show it, then list its directory.
    File(PathBuf),
    /// A directory or archive.
    Container(PathBuf),
}

/// libglvnd initialises every installed EGL vendor when a display is opened.
/// On a machine whose only GPU is driven by the NVIDIA proprietary driver,
/// Mesa's vendor (libgallium + libLLVM, ~80 MB) is loaded for nothing and
/// costs ~20-35 ms of startup. In that case, point glvnd at NVIDIA only.
/// Skipped if the user configured glvnd themselves, on hybrid GPU systems,
/// or with VAIMAGE_KEEP_EGL_VENDORS set.
pub fn prefer_nvidia_egl() {
    use std::env::var_os;
    if var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_some()
        || var_os("__EGL_VENDOR_LIBRARY_DIRS").is_some()
        || var_os("VAIMAGE_KEEP_EGL_VENDORS").is_some()
    {
        return;
    }
    let Ok(nodes) = std::fs::read_dir("/sys/class/drm") else { return };
    let mut drivers = nodes
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        .map(|e| std::fs::read_link(e.path().join("device/driver")).ok().and_then(|p| p.file_name().map(|n| n.to_owned())));
    let mut any = false;
    if !drivers.all(|d| {
        any = true;
        d.is_some_and(|n| n == "nvidia")
    }) || !any
    {
        return;
    }
    let vendor = ["/etc/glvnd/egl_vendor.d", "/usr/share/glvnd/egl_vendor.d"].iter().find_map(|dir| {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.extension().is_some_and(|x| x == "json")
                && std::fs::read_to_string(p).is_ok_and(|s| s.contains("libEGL_nvidia"))
        })
    });
    if let Some(v) = vendor {
        // SAFETY: called first thing in main(), before any other thread starts.
        std::env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", v);
    }
}

pub type EarlyResult = (Result<Arc<Frame>, String>, f64);

/// Early-decode "error" for files that can only be decoded once Qt is up;
/// the regular loader picks them up then.
pub const DEFERRED: &str = "deferred until Qt is up";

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
                        .and_then(|d| {
                            if crate::decode::needs_qt_app(&d, &name) {
                                return Err(DEFERRED.into());
                            }
                            crate::decode::decode(&d, &name, Some(screen))
                        })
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

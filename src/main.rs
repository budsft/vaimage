//! vaimage — a fast, minimal image and archive viewer.

mod anim;
mod bridge;
mod config;
mod decode;
mod frame;
mod loader;
mod natsort;
mod pyramid;
mod source;
mod startup;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
use std::time::Instant;

const USAGE: &str = "\
vaimage [OPTIONS] [FILE | DIRECTORY | ARCHIVE]

Options:
  -f, --fullscreen
                 start in fullscreen
  --bench N      print timings: first frame, then N navigations; then exit
  --bench-interval MS
                 wait MS between benchmark navigations (default 0)
  --screenshot PATH [OPS]
                 after the first frame, apply OPS (e.g. fit3,r), save
                 the window to PATH and exit (for testing)
  -h, --help     show this help
  -V, --version  show version
";

fn main() {
    let _ = startup::START.set(Instant::now());

    let mut path = None;
    let mut bench = None;
    let mut shot = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--bench" => bench = Some(args.next().and_then(|n| n.parse().ok()).unwrap_or(10)),
            "-f" | "--fullscreen" => startup::START_FULLSCREEN.store(true, std::sync::atomic::Ordering::Relaxed),
            "--bench-interval" => {
                let ms = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                startup::BENCH_INTERVAL_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
            }
            "--screenshot" => {
                let p = args.next().unwrap_or_else(|| "vaimage-shot.png".into());
                let ops = args.next().unwrap_or_default();
                shot = Some((p, ops));
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!("vaimage {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            s if s.starts_with('-') && s.len() > 1 && !std::path::Path::new(s).exists() => {
                eprintln!("vaimage: unknown option {s}");
            }
            _ if path.is_none() => path = Some(bridge::viewer::decode_url(&a)),
            _ => {}
        }
    }

    // Before any thread exists (set_var is only sound single-threaded).
    startup::prefer_nvidia_egl();

    // Start decoding the first image right away, in parallel with Qt startup.
    let cfg = config::load();
    let screen = (cfg.screen_width.max(640) as u32, cfg.screen_height.max(480) as u32);
    startup::begin(path, screen, cfg.sort_mode, bench, shot);

    bridge::ffi::app_prepare();
    let mut app = QGuiApplication::new();
    bridge::ffi::app_setup();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/Vaimage/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}

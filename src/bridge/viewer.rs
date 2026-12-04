//! `Viewer` QML element: owns the current source (directory / archive), the
//! navigation position and the background loader.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i64, frame_id)]
        /// The image likely to be shown next, once decoded (texture pre-upload).
        #[qproperty(i64, preload_frame_id)]
        /// Full-size frame with a tile pyramid (images larger than one texture), or 0.
        #[qproperty(i64, tile_frame_id)]
        #[qproperty(i32, index)]
        #[qproperty(i32, count)]
        #[qproperty(QString, file_name)]
        #[qproperty(QString, file_path)]
        #[qproperty(QString, container_name)]
        #[qproperty(QString, container_path)]
        #[qproperty(bool, is_archive)]
        #[qproperty(bool, loading)]
        #[qproperty(QString, error_text)]
        #[qproperty(i32, image_width)]
        #[qproperty(i32, image_height)]
        #[qproperty(f64, decode_ms)]
        #[qproperty(i32, prefetch_ahead)]
        #[qproperty(i32, prefetch_behind)]
        #[qproperty(i32, cache_mb)]
        #[qproperty(bool, cross_container)]
        #[qproperty(bool, wrap_around)]
        #[qproperty(i32, sort_mode)]
        #[qproperty(i32, viewport_width)]
        #[qproperty(i32, viewport_height)]
        #[qproperty(bool, bench_active)]
        /// Constant: the window should open fullscreen (-f).
        #[qproperty(bool, start_fullscreen)]
        #[qproperty(QString, screenshot_path)]
        #[qproperty(QString, screenshot_ops)]
        type Viewer = super::ViewerRust;

        #[qinvokable]
        fn next(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn prev(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn first(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn last(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn go_to(self: Pin<&mut Viewer>, index: i32);
        #[qinvokable]
        fn next_container(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn prev_container(self: Pin<&mut Viewer>);
        /// Open a file, directory or archive (path or file:// URL).
        #[qinvokable]
        fn open(self: Pin<&mut Viewer>, path: &QString);
        #[qinvokable]
        fn reload(self: Pin<&mut Viewer>);
        /// Called by the canvas when the zoom exceeds the preview resolution.
        #[qinvokable]
        fn request_full_resolution(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn copy_image(self: &Viewer);
        #[qinvokable]
        fn copy_path(self: &Viewer);
        /// Bench mode: the frame for the current image has been presented.
        #[qinvokable]
        fn presented(self: Pin<&mut Viewer>);
        #[qinvokable]
        fn quit(self: &Viewer);

        /// Emitted when a new image (not just a resolution upgrade) is shown.
        #[qsignal]
        fn image_changed(self: Pin<&mut Viewer>);
    }

    impl cxx_qt::Threading for Viewer {}
    impl cxx_qt::Initialize for Viewer {}
}

use core::pin::Pin;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::anim;
use crate::bridge::ffi;
use crate::frame::{self, Frame};
use crate::loader::{Key, Loader};
use crate::source::{self, FsSource, SortKey, Source};
use crate::startup::{self, Target};

struct Inner {
    loader: Loader,
    source: Option<Arc<dyn Source>>,
    source_id: u64,
    current: usize,
    direction: i32,
    want_full: bool,
    /// Frame currently on screen: (source id, index, frame).
    shown: Option<(u64, usize, Arc<Frame>)>,
    /// Startup file and its early-decoded frame, until the listing arrives.
    startup_file: Option<PathBuf>,
    startup_frame: Option<Arc<Frame>>,
    /// Index in the current source whose decode is still running on the
    /// early-decode thread (so the loader must not decode it again).
    startup_pending: Option<usize>,
    switching: bool,
    /// Frame handed to the canvas as `preload_frame_id`.
    preloaded: Option<Arc<Frame>>,
    /// Animation playing for (source id, index); dropping it stops playback.
    anim: Option<(u64, usize, anim::Player)>,
    anim_token: u64,
    /// Container opens: each gets a token; the first image of a sequentially
    /// listed archive is shown provisionally while the listing runs.
    open_token: u64,
    installed_token: u64,
    provisional: Option<(u64, String, Arc<Frame>)>,
    /// A viewport change is queued (width and height are applied together).
    target_pending: bool,
    nav_t0: Instant,
    bench_left: usize,
    bench_first_done: bool,
}

pub struct ViewerRust {
    frame_id: i64,
    preload_frame_id: i64,
    tile_frame_id: i64,
    index: i32,
    count: i32,
    file_name: QString,
    file_path: QString,
    container_name: QString,
    container_path: QString,
    is_archive: bool,
    loading: bool,
    error_text: QString,
    image_width: i32,
    image_height: i32,
    decode_ms: f64,
    prefetch_ahead: i32,
    prefetch_behind: i32,
    cache_mb: i32,
    cross_container: bool,
    wrap_around: bool,
    sort_mode: i32,
    viewport_width: i32,
    viewport_height: i32,
    bench_active: bool,
    start_fullscreen: bool,
    screenshot_path: QString,
    screenshot_ops: QString,
    inner: Option<Box<Inner>>,
}

impl Default for ViewerRust {
    fn default() -> Self {
        Self {
            frame_id: 0,
            preload_frame_id: 0,
            tile_frame_id: 0,
            index: 0,
            count: 0,
            file_name: QString::default(),
            file_path: QString::default(),
            container_name: QString::default(),
            container_path: QString::default(),
            is_archive: false,
            loading: false,
            error_text: QString::default(),
            image_width: 0,
            image_height: 0,
            decode_ms: 0.0,
            prefetch_ahead: 3,
            prefetch_behind: 1,
            cache_mb: 768,
            cross_container: true,
            wrap_around: false,
            sort_mode: 0,
            viewport_width: 0,
            viewport_height: 0,
            bench_active: false,
            start_fullscreen: false,
            screenshot_path: QString::default(),
            screenshot_ops: QString::default(),
            inner: None,
        }
    }
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

/// Accept plain paths and file:// URLs (percent-encoded).
pub fn decode_url(s: &str) -> PathBuf {
    let s = s.strip_prefix("file://").unwrap_or(s);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

fn worker_threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 6) - 1
}

impl cxx_qt::Initialize for qobject::Viewer {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        let deliver = Box::new(move |key: Key, res: Result<Arc<Frame>, String>, ms: f64| {
            let _ = thread.queue(move |v| v.on_decoded(key, res, ms));
        });
        let st = startup::take();
        let fs = startup::START_FULLSCREEN.load(std::sync::atomic::Ordering::Relaxed);
        self.as_mut().set_start_fullscreen(fs);
        let cfg = crate::config::load();
        let target = (cfg.screen_width.max(640) as u32, cfg.screen_height.max(480) as u32);
        let loader = Loader::new(worker_threads(), (cfg.cache_mb.max(64) as usize) << 20, target, deliver);
        self.as_mut().rust_mut().get_mut().inner = Some(Box::new(Inner {
            loader,
            source: None,
            source_id: 0,
            current: 0,
            direction: 1,
            want_full: false,
            shown: None,
            startup_file: None,
            startup_frame: None,
            startup_pending: None,
            switching: false,
            preloaded: None,
            anim: None,
            anim_token: 0,
            open_token: 0,
            installed_token: 0,
            provisional: None,
            nav_t0: Instant::now(),
            target_pending: false,
            bench_left: 0,
            bench_first_done: false,
        }));

        self.as_mut()
            .on_cache_mb_changed(|v| {
                let mb = v.cache_mb.max(64) as usize;
                v.inner().loader.set_budget(mb << 20);
            })
            .release();
        self.as_mut().on_viewport_width_changed(|v| v.schedule_target()).release();
        self.as_mut().on_viewport_height_changed(|v| v.schedule_target()).release();
        self.as_mut()
            .on_sort_mode_changed(|v| {
                if !v.is_archive {
                    v.reload();
                }
            })
            .release();

        if let Some(st) = st {
            self.as_mut().begin(st);
        }
    }
}

impl qobject::Viewer {
    fn inner(&self) -> &Inner {
        self.rust().inner.as_deref().expect("viewer initialised")
    }

    fn inner_mut(self: Pin<&mut Self>) -> &mut Inner {
        self.rust_mut().get_mut().inner.as_deref_mut().expect("viewer initialised")
    }

    fn schedule_target(mut self: Pin<&mut Self>) {
        if std::mem::replace(&mut self.as_mut().inner_mut().target_pending, true) {
            return;
        }
        let _ = self.qt_thread().queue(|mut v| {
            v.as_mut().inner_mut().target_pending = false;
            v.update_target();
        });
    }

    fn update_target(self: Pin<&mut Self>) {
        let (w, h) = (self.viewport_width, self.viewport_height);
        if w > 0 && h > 0 {
            self.inner().loader.set_target((w as u32, h as u32));
            self.request_window();
        }
    }

    fn begin(mut self: Pin<&mut Self>, st: startup::Startup) {
        if let Some(n) = st.bench {
            self.as_mut().set_bench_active(true);
            self.as_mut().inner_mut().bench_left = n;
        }
        if let Some((p, ops)) = &st.screenshot {
            self.as_mut().set_screenshot_ops(qs(ops));
            self.as_mut().set_screenshot_path(qs(p));
        }
        let sort = SortKey::from_index(st.sort_mode);
        match st.target {
            Target::File(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.as_mut().set_file_name(qs(&name));
                self.as_mut().set_file_path(qs(&path.to_string_lossy()));
                self.as_mut().set_count(1);
                self.as_mut().set_loading(true);
                self.as_mut().inner_mut().startup_file = Some(path.clone());
                if let Some(rx) = st.early {
                    let thread = self.qt_thread();
                    std::thread::spawn(move || {
                        if let Ok((res, ms)) = rx.recv() {
                            let _ = thread.queue(move |v| v.on_startup_frame(res, ms));
                        }
                    });
                }
                self.list_dir_of(path, sort);
            }
            Target::Container(path) => self.open_container_async(path, false),
        }
    }

    fn list_dir_of(&self, file: PathBuf, sort: SortKey) {
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let dir = file.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
            let src = FsSource::list(&dir, sort).unwrap_or_else(|_| FsSource::single(&file));
            let src = if src.index_of(&file).is_some() { src } else { FsSource::single(&file) };
            let idx = src.index_of(&file).unwrap_or(0);
            let src: Arc<dyn Source> = Arc::new(src);
            let _ = thread.queue(move |v| v.install_source(src, idx as i64));
        });
    }

    /// New container open: invalidates provisional frames of earlier ones.
    fn next_open_token(self: Pin<&mut Self>) -> u64 {
        let inner = self.inner_mut();
        inner.open_token += 1;
        inner.provisional = None;
        inner.open_token
    }

    /// Callback for `open_container_with`: decode the first image of an
    /// archive on its own thread while the listing goes on.
    fn first_image_hook(&self, token: u64) -> impl FnMut(&str, &[u8]) + Send + 'static {
        let thread = self.qt_thread();
        let target = self.inner().loader.target();
        move |name: &str, data: &[u8]| {
            let (name, data, thread) = (name.to_owned(), data.to_vec(), thread.clone());
            std::thread::spawn(move || {
                let t0 = Instant::now();
                if let Ok(f) = crate::decode::decode(&data, &name, Some(target)) {
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    let _ = thread.queue(move |v| v.on_provisional(token, name, Arc::new(f), ms));
                }
            });
        }
    }

    fn on_provisional(mut self: Pin<&mut Self>, token: u64, name: String, f: Arc<Frame>, ms: f64) {
        if token == self.inner().installed_token {
            // The listing won the race: file the frame under its real index.
            let (sid, j) = {
                let inner = self.inner();
                let Some(src) = &inner.source else { return };
                let Some(j) = (0..src.len()).find(|&j| src.name(j) == name) else { return };
                (inner.source_id, j)
            };
            self.inner().loader.insert(Key { source: sid, index: j, full: f.is_full_res() }, f.clone());
            if j == self.inner().current && self.inner().shown.as_ref().is_none_or(|s| s.0 != sid || s.1 != j) {
                self.as_mut().set_decode_ms(ms);
                self.display(sid, j, f, true);
            }
            return;
        }
        if token != self.inner().open_token {
            return;
        }
        self.as_mut().inner_mut().provisional = Some((token, name.clone(), f.clone()));
        self.as_mut().set_file_name(qs(&name));
        self.as_mut().set_file_path(QString::default());
        self.as_mut().set_index(0);
        self.as_mut().set_count(0);
        self.as_mut().set_decode_ms(ms);
        // Not part of any installed source yet.
        self.display(u64::MAX, 0, f, true);
    }

    /// `from_end`: start at the last entry (when stepping backwards into it).
    fn open_container_async(mut self: Pin<&mut Self>, path: PathBuf, from_end: bool) {
        let token = self.as_mut().next_open_token();
        let mut hook = (!from_end).then(|| self.first_image_hook(token));
        let thread = self.qt_thread();
        let sort = SortKey::from_index(self.sort_mode);
        std::thread::spawn(move || {
            match source::open_container_with(&path, sort, hook.as_mut().map(|h| h as &mut dyn FnMut(&str, &[u8]))) {
                Ok(src) => {
                    let idx = if from_end { src.len() as i64 - 1 } else { 0 };
                    let _ = thread.queue(move |mut v| {
                        v.as_mut().inner_mut().installed_token = token;
                        v.install_source(src, idx)
                    });
                }
                Err(e) => {
                    let msg = format!("{}: {e}", path.display());
                    let _ = thread.queue(move |mut v| {
                        v.as_mut().inner_mut().switching = false;
                        v.as_mut().set_loading(false);
                        v.as_mut().set_error_text(qs(&msg));
                    });
                }
            }
        });
    }

    fn install_source(mut self: Pin<&mut Self>, src: Arc<dyn Source>, idx: i64) {
        let len = src.len();
        let idx = idx.clamp(0, len.saturating_sub(1) as i64) as usize;
        let container = src.container().to_path_buf();
        let is_archive = src.is_archive();
        {
            let inner = self.as_mut().inner_mut();
            inner.switching = false;
            inner.source_id += 1;
            let sid = inner.source_id;
            inner.loader.set_source(sid, src.clone());
            // Hand the early-decoded startup frame over to the cache, or
            // remember that it is still being decoded.
            inner.startup_pending = None;
            if let Some(file) = inner.startup_file.take() {
                if src.file_path(idx).as_deref() == Some(file.as_path()) {
                    match inner.startup_frame.take() {
                        Some(f) => {
                            inner.loader.insert(Key { source: sid, index: idx, full: f.is_full_res() }, f.clone());
                            inner.shown = Some((sid, idx, f));
                        }
                        None => inner.startup_pending = Some(idx),
                    }
                }
            }
            inner.startup_frame = None;
            // A provisionally shown first image of this archive: file it under
            // its index, and keep it on screen if that is where we start.
            if let Some((tok, name, f)) = inner.provisional.take() {
                if tok == inner.installed_token {
                    if let Some(j) = (0..len).find(|&j| src.name(j) == name) {
                        inner.loader.insert(Key { source: sid, index: j, full: f.is_full_res() }, f.clone());
                        if j == idx {
                            inner.shown = Some((sid, j, f));
                        }
                    }
                }
            }
            inner.source = Some(src);
            inner.current = idx;
            inner.want_full = false;
        }
        let cname = container.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.as_mut().set_container_name(qs(&cname));
        self.as_mut().set_container_path(qs(&container.to_string_lossy()));
        self.as_mut().set_is_archive(is_archive);
        self.as_mut().set_count(len as i32);
        if len == 0 {
            self.as_mut().set_frame_id(0);
            self.as_mut().set_tile_frame_id(0);
            self.as_mut().set_index(0);
            self.as_mut().set_loading(false);
            self.as_mut().set_file_name(QString::default());
            self.as_mut().set_error_text(qs("No images here"));
            return;
        }
        self.show_current();
    }

    fn on_startup_frame(mut self: Pin<&mut Self>, res: Result<Arc<Frame>, String>, ms: f64) {
        let pending = self.inner().startup_pending;
        let has_source = self.inner().source.is_some();
        let f = match res {
            Ok(f) => f,
            Err(e) => {
                // Let the regular loader try again (with Qt fully up).
                if e != crate::startup::DEFERRED {
                    eprintln!("vaimage: early decode failed: {e}");
                }
                let inner = self.as_mut().inner_mut();
                inner.startup_file = None;
                inner.startup_pending = None;
                if has_source {
                    self.show_current();
                }
                return;
            }
        };
        self.as_mut().set_decode_ms(ms);
        if has_source {
            // Listing finished first: put the frame where it belongs.
            let Some(idx) = pending else { return };
            let (sid, cur) = {
                let inner = self.as_mut().inner_mut();
                inner.startup_pending = None;
                inner.loader.insert(Key { source: inner.source_id, index: idx, full: f.is_full_res() }, f.clone());
                (inner.source_id, inner.current)
            };
            if idx == cur {
                self.as_mut().display(sid, idx, f, true);
            }
            self.request_window();
        } else {
            self.as_mut().inner_mut().startup_frame = Some(f.clone());
            self.display(0, 0, f, true);
        }
    }

    fn on_decoded(mut self: Pin<&mut Self>, key: Key, res: Result<Arc<Frame>, String>, ms: f64) {
        if res.is_ok() && !key.full && key.source == self.inner().source_id && key.index != self.inner().current {
            self.as_mut().update_preload();
        }
        let (relevant, showing_this, better_shown, name) = {
            let inner = self.inner();
            let relevant = key.source == inner.source_id && key.index == inner.current;
            let showing = match &inner.shown {
                Some((s, i, old)) if *s == key.source && *i == key.index => Some(old.clone()),
                _ => None,
            };
            let better = match (&showing, &res) {
                (Some(old), Ok(f)) => old.is_full_res() || (!f.is_full_res() && old.width >= f.width),
                _ => false,
            };
            let name = inner.source.as_ref().map(|s| s.name(key.index)).unwrap_or_default();
            (relevant, showing.is_some(), better, name)
        };
        if !relevant {
            return;
        }
        match res {
            Ok(_) if better_shown => {}
            Ok(f) => {
                self.as_mut().set_decode_ms(ms);
                self.display(key.source, key.index, f, false);
            }
            Err(_) if showing_this => {}
            Err(e) => {
                self.as_mut().set_frame_id(0);
                self.as_mut().set_tile_frame_id(0);
                self.as_mut().set_loading(false);
                self.as_mut().set_error_text(qs(&format!("Cannot open {name}\n{e}")));
                self.as_mut().inner_mut().shown = None;
                self.as_mut().ensure_anim();
            }
        }
    }

    fn display(mut self: Pin<&mut Self>, sid: u64, idx: usize, f: Arc<Frame>, force_new: bool) {
        let new_image = force_new || !matches!(&self.inner().shown, Some((s, i, _)) if *s == sid && *i == idx);
        let (w, h) =
            if (5..=8).contains(&f.orientation) { (f.src_height, f.src_width) } else { (f.src_width, f.src_height) };
        self.as_mut().inner_mut().shown = Some((sid, idx, f.clone()));
        let tiles = if f.levels.is_empty() { 0 } else { frame::publish(f.clone()) };
        let id = frame::publish(f.display_frame());
        // Tiles first: the canvas sizes its view from the main frame.
        self.as_mut().set_tile_frame_id(tiles);
        self.as_mut().set_image_width(w as i32);
        self.as_mut().set_image_height(h as i32);
        self.as_mut().set_error_text(QString::default());
        self.as_mut().set_loading(false);
        if new_image {
            self.as_mut().image_changed();
        }
        self.as_mut().set_frame_id(id);
        self.ensure_anim();
    }

    /// Start or stop animation playback to match the image on screen.
    fn ensure_anim(mut self: Pin<&mut Self>) {
        let (want, src) = {
            let inner = self.inner();
            match &inner.shown {
                Some((s, i, f)) if *s == inner.source_id && *i == inner.current && f.animated && !self.bench_active => {
                    (Some((*s, *i)), inner.source.clone())
                }
                _ => (None, None),
            }
        };
        let playing = self.inner().anim.as_ref().map(|(s, i, _)| (*s, *i));
        if playing == want {
            return;
        }
        self.as_mut().inner_mut().anim = None;
        let (Some((sid, idx)), Some(src)) = (want, src) else { return };
        let token = {
            let inner = self.as_mut().inner_mut();
            inner.anim_token += 1;
            inner.anim_token
        };
        let thread = self.qt_thread();
        let name = src.name(idx);
        let player = anim::play(
            name,
            move || src.read(idx).ok(),
            move |f| thread.queue(move |v| v.on_anim_frame(token, f)).is_ok(),
        );
        self.as_mut().inner_mut().anim = Some((sid, idx, player));
    }

    fn on_anim_frame(self: Pin<&mut Self>, token: u64, f: Arc<Frame>) {
        let ok = {
            let inner = self.inner();
            inner.anim_token == token
                && matches!(&inner.anim, Some((s, i, _)) if *s == inner.source_id && *i == inner.current)
        };
        if !ok {
            return;
        }
        let id = frame::publish(f);
        self.set_frame_id(id);
    }

    fn show_current(mut self: Pin<&mut Self>) {
        let (src, sid, idx) = {
            let inner = self.inner();
            let Some(src) = inner.source.clone() else { return };
            (src, inner.source_id, inner.current)
        };
        if src.len() == 0 {
            return;
        }
        self.as_mut().set_index(idx as i32);
        self.as_mut().set_file_name(qs(&src.name(idx)));
        let fp = src.file_path(idx).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        self.as_mut().set_file_path(qs(&fp));

        let cached = self.inner().loader.best_cached(sid, idx);
        let already = matches!(&self.inner().shown, Some((s, i, _)) if *s == sid && *i == idx);
        match cached {
            Some(f) if !already => self.as_mut().display(sid, idx, f, false),
            None if !already => self.as_mut().set_loading(true),
            _ => {}
        }
        self.as_mut().request_window();
        self.as_mut().update_preload();
        self.ensure_anim();
    }

    /// Index we expect to show next (direction of travel, no container hop).
    fn next_index(&self) -> Option<usize> {
        let inner = self.inner();
        let len = inner.source.as_ref()?.len() as i64;
        let i = inner.current as i64 + if inner.direction < 0 { -1 } else { 1 };
        if (0..len).contains(&i) {
            Some(i as usize)
        } else if self.wrap_around && len > 1 {
            Some(i.rem_euclid(len) as usize)
        } else {
            None
        }
    }

    /// Hand the next image to the canvas so its texture is uploaded while idle.
    fn update_preload(mut self: Pin<&mut Self>) {
        let sid = self.inner().source_id;
        let want = self.next_index().and_then(|i| self.inner().loader.best_cached(sid, i));
        let same = match (&want, &self.inner().preloaded) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let id = want.as_ref().map_or(0, |f| frame::publish(f.display_frame()));
        self.as_mut().inner_mut().preloaded = want;
        self.set_preload_frame_id(id);
    }

    /// Tell the loader what we want: current entry first, then neighbours in
    /// the direction of travel, then behind.
    fn request_window(&self) {
        let inner = self.inner();
        let Some(src) = &inner.source else { return };
        let len = src.len() as i64;
        let sid = inner.source_id;
        let cur = inner.current as i64;
        let d: i64 = if inner.direction < 0 { -1 } else { 1 };
        let wrap = self.wrap_around;
        let at = |off: i64| -> Option<usize> {
            let i = cur + off;
            if (0..len).contains(&i) {
                Some(i as usize)
            } else if wrap && len > 0 {
                Some(i.rem_euclid(len) as usize)
            } else {
                None
            }
        };
        let mut keys = Vec::new();
        if inner.want_full {
            keys.push(Key { source: sid, index: inner.current, full: true });
        }
        keys.push(Key { source: sid, index: inner.current, full: false });
        let ahead = self.prefetch_ahead.max(0) as i64;
        let behind = self.prefetch_behind.max(0) as i64;
        for step in 1..=ahead.max(behind) {
            if step <= ahead {
                if let Some(i) = at(d * step) {
                    keys.push(Key { source: sid, index: i, full: false });
                }
            }
            if step <= behind {
                if let Some(i) = at(-d * step) {
                    keys.push(Key { source: sid, index: i, full: false });
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(*k));
        if let Some(p) = inner.startup_pending {
            keys.retain(|k| k.index != p || k.full);
        }
        inner.loader.request(&keys);
    }

    fn step(mut self: Pin<&mut Self>, delta: i64) {
        let (len, cur, switching) = {
            let inner = self.inner();
            let Some(src) = &inner.source else { return };
            (src.len() as i64, inner.current as i64, inner.switching)
        };
        if switching {
            return;
        }
        let mut target = cur + delta;
        if len == 0 || !(0..len).contains(&target) {
            if self.cross_container {
                self.switch_container(delta > 0);
                return;
            } else if self.wrap_around && len > 0 {
                target = target.rem_euclid(len);
            } else {
                target = target.clamp(0, (len - 1).max(0));
            }
        }
        if target == cur || len == 0 {
            return;
        }
        let inner = self.as_mut().inner_mut();
        inner.current = target as usize;
        inner.direction = if delta >= 0 { 1 } else { -1 };
        inner.want_full = false;
        inner.nav_t0 = Instant::now();
        self.show_current();
    }

    fn next(self: Pin<&mut Self>) {
        self.step(1);
    }

    fn prev(self: Pin<&mut Self>) {
        self.step(-1);
    }

    fn first(self: Pin<&mut Self>) {
        self.go_to(0);
    }

    fn last(self: Pin<&mut Self>) {
        let len = self.inner().source.as_ref().map_or(0, |s| s.len());
        if len > 0 {
            self.go_to(len as i32 - 1);
        }
    }

    fn go_to(mut self: Pin<&mut Self>, index: i32) {
        let len = self.inner().source.as_ref().map_or(0, |s| s.len());
        if index >= 0 && (index as usize) < len && index as usize != self.inner().current {
            let inner = self.as_mut().inner_mut();
            inner.direction = if index as usize >= inner.current { 1 } else { -1 };
            inner.current = index as usize;
            inner.want_full = false;
            inner.nav_t0 = Instant::now();
            self.show_current();
        }
    }

    fn switch_container(mut self: Pin<&mut Self>, forward: bool) {
        let Some(container) = self.inner().source.as_ref().map(|s| s.container().to_path_buf()) else { return };
        if self.inner().switching {
            return;
        }
        self.as_mut().inner_mut().switching = true;
        self.as_mut().set_loading(true);
        let token = self.as_mut().next_open_token();
        let mut hook = forward.then(|| self.first_image_hook(token));
        let thread = self.qt_thread();
        let sort = SortKey::from_index(self.sort_mode);
        std::thread::spawn(move || {
            let mut cur = container;
            // Skip siblings that contain no images.
            for _ in 0..64 {
                let Some(next) = source::sibling_container(&cur, forward) else { break };
                let first = hook.as_mut().map(|h| h as &mut dyn FnMut(&str, &[u8]));
                if let Ok(src) = source::open_container_with(&next, sort, first) {
                    if src.len() > 0 {
                        let idx = if forward { 0 } else { src.len() as i64 - 1 };
                        let _ = thread.queue(move |mut v| {
                            v.as_mut().inner_mut().installed_token = token;
                            v.install_source(src, idx)
                        });
                        return;
                    }
                }
                cur = next;
            }
            let _ = thread.queue(|mut v| {
                v.as_mut().inner_mut().switching = false;
                v.as_mut().set_loading(false);
            });
        });
    }

    fn next_container(self: Pin<&mut Self>) {
        self.switch_container(true);
    }

    fn prev_container(self: Pin<&mut Self>) {
        self.switch_container(false);
    }

    fn open(mut self: Pin<&mut Self>, path: &QString) {
        let p = decode_url(&path.to_string());
        let p = std::fs::canonicalize(&p).unwrap_or(p);
        if !p.exists() {
            self.as_mut().set_error_text(qs(&format!("Not found: {}", p.display())));
            return;
        }
        self.as_mut().set_loading(true);
        if p.is_dir() || source::is_archive_path(&p) {
            self.open_container_async(p, false);
        } else {
            let sort = SortKey::from_index(self.sort_mode);
            self.list_dir_of(p, sort);
        }
    }

    fn reload(mut self: Pin<&mut Self>) {
        let Some(src) = self.inner().source.clone() else { return };
        let idx = self.inner().current;
        let sort = SortKey::from_index(self.sort_mode);
        self.as_mut().inner_mut().shown = None;
        if src.is_archive() {
            let p = src.container().to_path_buf();
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                if let Ok(s) = source::open_container(&p, sort) {
                    let _ = thread.queue(move |v| v.install_source(s, idx as i64));
                }
            });
        } else if let Some(fp) = src.file_path(idx) {
            self.list_dir_of(fp, sort);
        }
    }

    fn request_full_resolution(mut self: Pin<&mut Self>) {
        let needs = match &self.inner().shown {
            Some((s, i, f)) => *s == self.inner().source_id && *i == self.inner().current && !f.is_full_res(),
            None => false,
        };
        if needs && !self.inner().want_full {
            self.as_mut().inner_mut().want_full = true;
            self.request_window();
        }
    }

    fn copy_image(&self) {
        if let Some((_, _, f)) = &self.inner().shown {
            ffi::copy_image_to_clipboard(f.bytes(), f.width, f.height, f.stride, f.has_alpha);
        }
    }

    fn copy_path(&self) {
        let fp = self.file_path.to_string();
        let text = if fp.is_empty() { format!("{}/{}", self.container_path, self.file_name) } else { fp };
        ffi::copy_text_to_clipboard(&text);
    }

    fn presented(mut self: Pin<&mut Self>) {
        if !self.bench_active || self.frame_id == 0 {
            return;
        }
        let name = self.file_name.to_string();
        let (t, first_done) = {
            let inner = self.inner();
            (inner.nav_t0.elapsed().as_secs_f64() * 1000.0, inner.bench_first_done)
        };
        // Wall-clock stamp so external tools can line frames up with their own clocks.
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        if !first_done {
            println!(
                "bench: first frame {:.1} ms after exec (decode {:.1} ms) [{name}] @{unix:.6}",
                startup::elapsed_ms(),
                self.decode_ms
            );
            self.as_mut().inner_mut().bench_first_done = true;
        } else {
            println!("bench: next -> presented {:.1} ms (decode {:.1} ms) [{name}] @{unix:.6}", t, self.decode_ms);
        }
        self.bench_step();
    }

    fn quit(&self) {
        ffi::app_quit();
    }

    fn bench_step(self: Pin<&mut Self>) {
        if self.inner().source.is_none() {
            // Navigate once the directory listing has arrived.
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(2));
                let _ = thread.queue(|v| v.bench_step());
            });
            return;
        }
        let interval = startup::BENCH_INTERVAL_MS.load(std::sync::atomic::Ordering::Relaxed);
        if interval > 0 {
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(interval));
                let _ = thread.queue(|v| v.bench_advance());
            });
        } else {
            self.bench_advance();
        }
    }

    fn bench_advance(mut self: Pin<&mut Self>) {
        let left = self.inner().bench_left;
        if left == 0 || self.index + 1 >= self.count {
            println!("bench: total {:.1} ms", startup::elapsed_ms());
            self.as_mut().set_bench_active(false);
            ffi::app_quit();
            return;
        }
        self.as_mut().inner_mut().bench_left = left - 1;
        self.next();
    }
}

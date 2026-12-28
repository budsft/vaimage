//! Persistent settings (~/.config/vaimage/config.toml).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub fit_mode: i32,
    pub keep_zoom: bool,
    pub background: String,
    pub background_opacity: f64,
    pub corner_radius: f64,
    /// Colour of the light around the quit button: "red", "amber" or "plum".
    pub quit_glow: String,
    pub checkerboard: bool,
    pub pixelated_zoom: bool,
    /// What the plain mouse wheel does: 0 scroll the image, 1 change image,
    /// 2 zoom. Ctrl+wheel always zooms. (Replaces the old `wheel_navigates`,
    /// so configs saved before scrolling became the default pick it up.)
    pub wheel_action: i32,
    /// What a sideways mouse wheel (or wheel tilt) does: 0 scroll across,
    /// 1 change image, 2 zoom with right = in, 3 zoom with left = in.
    pub side_wheel_action: i32,
    pub click_navigation: bool,
    pub double_click_fullscreen: bool,
    pub prefetch_ahead: i32,
    pub prefetch_behind: i32,
    pub cache_mb: i32,
    pub cross_container: bool,
    pub wrap_around: bool,
    pub sort_mode: i32,
    pub slideshow_seconds: f64,
    pub resize_window_to_image: bool,
    pub pane_always_visible: bool,
    pub screen_width: i32,
    pub screen_height: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub recent: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fit_mode: 0,
            keep_zoom: false,
            background: "#141414".into(),
            background_opacity: 1.0,
            corner_radius: 14.0,
            quit_glow: "amber".into(),
            checkerboard: true,
            pixelated_zoom: true,
            wheel_action: 0,
            side_wheel_action: 0,
            click_navigation: true,
            double_click_fullscreen: true,
            prefetch_ahead: 3,
            prefetch_behind: 1,
            cache_mb: 768,
            cross_container: true,
            wrap_around: false,
            sort_mode: 0,
            slideshow_seconds: 4.0,
            resize_window_to_image: false,
            pane_always_visible: false,
            screen_width: 3840,
            screen_height: 2160,
            window_width: 1280,
            window_height: 800,
            recent: Vec::new(),
        }
    }
}

pub fn path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("vaimage").join("config.toml")
}

pub fn load() -> Config {
    std::fs::read_to_string(path()).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(cfg: &Config) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = toml::to_string_pretty(cfg) {
        let tmp = p.with_extension("toml.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
}

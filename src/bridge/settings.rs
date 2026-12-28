//! `Settings` QML singleton mirroring [`crate::config::Config`].

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, fit_mode)]
        #[qproperty(bool, keep_zoom)]
        #[qproperty(QString, background)]
        #[qproperty(f64, background_opacity)]
        #[qproperty(f64, corner_radius)]
        #[qproperty(QString, quit_glow)]
        #[qproperty(bool, checkerboard)]
        #[qproperty(bool, pixelated_zoom)]
        #[qproperty(i32, wheel_action)]
        #[qproperty(i32, side_wheel_action)]
        #[qproperty(bool, click_navigation)]
        #[qproperty(bool, double_click_fullscreen)]
        #[qproperty(i32, prefetch_ahead)]
        #[qproperty(i32, prefetch_behind)]
        #[qproperty(i32, cache_mb)]
        #[qproperty(bool, cross_container)]
        #[qproperty(bool, wrap_around)]
        #[qproperty(i32, sort_mode)]
        #[qproperty(f64, slideshow_seconds)]
        #[qproperty(bool, resize_window_to_image)]
        #[qproperty(bool, pane_always_visible)]
        #[qproperty(i32, screen_width)]
        #[qproperty(i32, screen_height)]
        #[qproperty(i32, window_width)]
        #[qproperty(i32, window_height)]
        #[qproperty(QStringList, recent)]
        type Settings = super::SettingsRust;

        /// Write the current values to disk.
        #[qinvokable]
        fn save(self: &Settings);

        /// Restore defaults (keeps window/screen geometry and recents).
        #[qinvokable]
        fn reset(self: Pin<&mut Settings>);

        #[qinvokable]
        fn add_recent(self: Pin<&mut Settings>, path: &QString);

        #[qinvokable]
        fn config_path(self: &Settings) -> QString;
    }
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};

use crate::config::{self, Config};

pub struct SettingsRust {
    fit_mode: i32,
    keep_zoom: bool,
    background: QString,
    background_opacity: f64,
    corner_radius: f64,
    quit_glow: QString,
    checkerboard: bool,
    pixelated_zoom: bool,
    wheel_action: i32,
    side_wheel_action: i32,
    click_navigation: bool,
    double_click_fullscreen: bool,
    prefetch_ahead: i32,
    prefetch_behind: i32,
    cache_mb: i32,
    cross_container: bool,
    wrap_around: bool,
    sort_mode: i32,
    slideshow_seconds: f64,
    resize_window_to_image: bool,
    pane_always_visible: bool,
    screen_width: i32,
    screen_height: i32,
    window_width: i32,
    window_height: i32,
    recent: QStringList,
}

impl From<&Config> for SettingsRust {
    fn from(c: &Config) -> Self {
        let mut recent = QStringList::default();
        for r in &c.recent {
            recent.append(QString::from(r.as_str()));
        }
        Self {
            fit_mode: c.fit_mode,
            keep_zoom: c.keep_zoom,
            background: QString::from(c.background.as_str()),
            background_opacity: c.background_opacity,
            corner_radius: c.corner_radius,
            quit_glow: QString::from(c.quit_glow.as_str()),
            checkerboard: c.checkerboard,
            pixelated_zoom: c.pixelated_zoom,
            wheel_action: c.wheel_action,
            side_wheel_action: c.side_wheel_action,
            click_navigation: c.click_navigation,
            double_click_fullscreen: c.double_click_fullscreen,
            prefetch_ahead: c.prefetch_ahead,
            prefetch_behind: c.prefetch_behind,
            cache_mb: c.cache_mb,
            cross_container: c.cross_container,
            wrap_around: c.wrap_around,
            sort_mode: c.sort_mode,
            slideshow_seconds: c.slideshow_seconds,
            resize_window_to_image: c.resize_window_to_image,
            pane_always_visible: c.pane_always_visible,
            screen_width: c.screen_width,
            screen_height: c.screen_height,
            window_width: c.window_width,
            window_height: c.window_height,
            recent,
        }
    }
}

impl SettingsRust {
    fn to_config(&self) -> Config {
        Config {
            fit_mode: self.fit_mode,
            keep_zoom: self.keep_zoom,
            background: self.background.to_string(),
            background_opacity: self.background_opacity,
            corner_radius: self.corner_radius,
            quit_glow: self.quit_glow.to_string(),
            checkerboard: self.checkerboard,
            pixelated_zoom: self.pixelated_zoom,
            wheel_action: self.wheel_action,
            side_wheel_action: self.side_wheel_action,
            click_navigation: self.click_navigation,
            double_click_fullscreen: self.double_click_fullscreen,
            prefetch_ahead: self.prefetch_ahead,
            prefetch_behind: self.prefetch_behind,
            cache_mb: self.cache_mb,
            cross_container: self.cross_container,
            wrap_around: self.wrap_around,
            sort_mode: self.sort_mode,
            slideshow_seconds: self.slideshow_seconds,
            resize_window_to_image: self.resize_window_to_image,
            pane_always_visible: self.pane_always_visible,
            screen_width: self.screen_width,
            screen_height: self.screen_height,
            window_width: self.window_width,
            window_height: self.window_height,
            recent: self.recent.iter().map(|s| s.to_string()).collect(),
        }
    }
}

impl Default for SettingsRust {
    fn default() -> Self {
        Self::from(&config::load())
    }
}

impl qobject::Settings {
    fn save(&self) {
        config::save(&self.rust().to_config());
    }

    fn reset(mut self: Pin<&mut Self>) {
        let keep = self.rust().to_config();
        let d = Config {
            screen_width: keep.screen_width,
            screen_height: keep.screen_height,
            window_width: keep.window_width,
            window_height: keep.window_height,
            recent: keep.recent,
            ..Config::default()
        };
        let r = SettingsRust::from(&d);
        self.as_mut().set_fit_mode(r.fit_mode);
        self.as_mut().set_keep_zoom(r.keep_zoom);
        self.as_mut().set_background(r.background);
        self.as_mut().set_background_opacity(r.background_opacity);
        self.as_mut().set_corner_radius(r.corner_radius);
        self.as_mut().set_quit_glow(r.quit_glow);
        self.as_mut().set_checkerboard(r.checkerboard);
        self.as_mut().set_pixelated_zoom(r.pixelated_zoom);
        self.as_mut().set_wheel_action(r.wheel_action);
        self.as_mut().set_side_wheel_action(r.side_wheel_action);
        self.as_mut().set_click_navigation(r.click_navigation);
        self.as_mut().set_double_click_fullscreen(r.double_click_fullscreen);
        self.as_mut().set_prefetch_ahead(r.prefetch_ahead);
        self.as_mut().set_prefetch_behind(r.prefetch_behind);
        self.as_mut().set_cache_mb(r.cache_mb);
        self.as_mut().set_cross_container(r.cross_container);
        self.as_mut().set_wrap_around(r.wrap_around);
        self.as_mut().set_sort_mode(r.sort_mode);
        self.as_mut().set_slideshow_seconds(r.slideshow_seconds);
        self.as_mut().set_resize_window_to_image(r.resize_window_to_image);
        self.as_mut().set_pane_always_visible(r.pane_always_visible);
        self.save();
    }

    fn add_recent(mut self: Pin<&mut Self>, path: &QString) {
        let p = path.to_string();
        if p.is_empty() {
            return;
        }
        let mut list: Vec<String> = self.rust().recent.iter().map(|s| s.to_string()).filter(|s| *s != p).collect();
        list.insert(0, p);
        list.truncate(12);
        let mut q = QStringList::default();
        for s in &list {
            q.append(QString::from(s.as_str()));
        }
        self.as_mut().set_recent(q);
    }

    fn config_path(&self) -> QString {
        QString::from(config::path().to_string_lossy().as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_glow_survives_a_round_trip_and_old_configs_get_amber() {
        let old: Config = toml::from_str("corner_radius = 8.0").unwrap();
        assert_eq!(old.quit_glow, "amber");
        let cfg = Config { quit_glow: "plum".into(), ..old };
        let back = SettingsRust::from(&cfg).to_config();
        assert_eq!(toml::to_string(&back).unwrap(), toml::to_string(&cfg).unwrap());
    }

    #[test]
    fn side_wheel_survives_a_round_trip_and_old_configs_keep_scrolling() {
        let old: Config = toml::from_str("wheel_action = 2").unwrap();
        assert_eq!((old.wheel_action, old.side_wheel_action), (2, 0));
        let cfg = Config { side_wheel_action: 3, ..old };
        let back = SettingsRust::from(&cfg).to_config();
        assert_eq!((back.wheel_action, back.side_wheel_action), (2, 3));
    }
}

# vaimage

A fast, minimal image viewer for Linux (KDE Plasma / Arch first), written in Rust with a Qt Quick UI.
It can also browse archives (zip/cbz, rar/cbr, 7z, tar…) the way HoneyView does.

The window is just the image. When windowed it is frameless with rounded corners. In fullscreen it is the image edge to edge.
A small control pane fades in when the pointer moves near the bottom, and **M** opens the menu.

## Why it's fast

- **Decoding starts before Qt does.** The first image is decoded on a worker thread while the QML engine starts up.
- **Screen-sized JPEG previews.** Big JPEGs are decoded with libjpeg-turbo DCT scaling at the size the screen needs. Full resolution loads only when you zoom past it.
- **GPU does the work.** Each image is decoded and uploaded once as a mipmapped texture. Zoom, pan, rotate and flip only change shader uniforms. One shader pass draws the background, the checkerboard, the image and the rounded-corner mask.
- **Prefetch and cache.** A worker pool prefetches the next/previous images in the direction you're moving, and a byte-budgeted LRU cache keeps them. A cached image appears on the next vsync.
- **Lazy UI.** Startup loads only `QtQuick`. Kirigami/QQC2 (pane icons, menu) load after the first frame or when first used.
- **Archives.** Zip is random access. Other formats go through libarchive with a forward cursor. Small solid archives (7z, tar.xz) are decompressed once.

Formats: JPEG via libjpeg-turbo. PNG/GIF/WebP/BMP/TIFF/ICO/QOI/TGA/PNM/HDR via the `image` crate. Anything else goes through
Qt's `QImageReader`, which picks up kimageformats: JXL, AVIF/HEIF (if plugins are installed), RAW, PSD, KRA, EXR, SVG, …

## Build & run

```sh
# deps (Arch): rust qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-imageformats kirigami
#              qqc2-desktop-style kimageformats libjpeg-turbo libarchive
cargo build --release
./target/release/vaimage ~/Pictures/photo.jpg      # or a folder, or a .cbz/.rar/.7z
```

Package: `cd packaging && makepkg -si` (installs the binary and `.desktop` file).

## Controls

| Input | Action |
|---|---|
| Click left / right half | Previous / next |
| → ← PgDn PgUp, mouse wheel | Next / previous (a pannable image scrolls first) |
| Space / Shift+Space | Scroll a page, then next / previous |
| Home / End | First / last |
| `]` `[`, Ctrl+→ ← | Next / previous folder or archive |
| F, F11, Enter, middle click | Toggle fullscreen |
| M, right click | Menu / settings |
| Z | Cycle fit mode (fit-shrink, fit, fill, fit width, fit height, 1:1) |
| 0 / W | Back to fit mode |
| 1 / 2 | 100% / 200% |
| + / −, Ctrl+wheel | Zoom (around the cursor) |
| Drag | Pan when zoomed, otherwise move the window. Window edges resize. |
| R / Shift+R / L, H / V | Rotate, flip |
| Ctrl+O / Ctrl+Shift+O | Open file / folder |
| Ctrl+C / Ctrl+Shift+C | Copy image / path |
| Del | Move to trash |
| S, I, F5 | Slideshow, info overlay, reload |
| Esc, Q | Close menu / leave fullscreen, quit |

Settings are stored in `~/.config/vaimage/config.toml`.

## Development

- `cargo test`: natural sort, format sniffing, decoder round trip, out-of-order archive reads.
- `vaimage --bench N <path>`: prints time to first frame and the latency of N navigations.
- `vaimage --screenshot out.png fit3,r,menu <path>`: applies the listed ops, saves the window and exits.
- `cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- /tmp/vaimage-data`: generates a synthetic benchmark set.
- Qt logs go to the journal unless `QT_FORCE_STDERR_LOGGING=1` is set.

## Layout

```
src/main.rs            startup, early decode, Qt bootstrap
src/bridge/            cxx-qt QObjects: Viewer, Settings (QML singleton), plain FFI
src/decode.rs          format sniffing + decoders
src/loader.rs          worker pool, priority queue, LRU frame cache
src/source/            directory, zip, libarchive sources
cpp/imagecanvas.*      QQuickItem + scene-graph material (the only real C++)
shaders/               canvas shader (baked with qsb at build time)
qml/                   Main, FloatingPane, SettingsOverlay (Kirigami), OpenDialog
```

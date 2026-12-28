<img src="packaging/icons/vaimage.svg" width="96" align="right" alt="">

# vaimage

A fast, minimal image viewer for Linux (KDE Plasma / Arch first), written in Rust with a Qt Quick UI.
It can also browse archives (zip/cbz, rar/cbr, 7z, tar…).

The window is just the image. When windowed it is frameless with rounded corners. In fullscreen it is the image edge to edge.
A small control pane fades in when the pointer moves near the bottom, and **M** opens the menu.

![vaimage showing an aurora over a mountain lake, with the drag handle, close button and control pane visible](docs/screenshot.png)

vaimage is read-only: it never modifies, moves or deletes your files. It writes only its own settings
(`~/.config/vaimage/config.toml`).

## Why it's fast

- **Decoding starts before Qt does.** The first image is decoded on a worker thread while the QML engine starts up.
- **Screen-sized JPEG previews.** Big JPEGs are decoded with libjpeg-turbo DCT scaling at the size the screen needs. Full resolution loads only when you zoom past it.
- **GPU does the work.** Each image is decoded and uploaded once as a mipmapped texture. Zoom, pan, rotate and flip only change shader uniforms. One shader pass draws the background, the checkerboard, the image and the rounded-corner mask.
- **Prefetch and cache.** A worker pool prefetches the next/previous images in the direction you're moving, and a byte-budgeted LRU cache keeps them. A cached image appears on the next vsync.
- **Lazy UI.** Startup loads only `QtQuick`. Kirigami/QQC2 (pane icons, menu) are loaded by URL after the first frame or when first used, so their imports aren't resolved at startup.
- **No idle redraws.** Nothing animates unless something is changing on screen.
- **Lean EGL on NVIDIA-only systems.** If every GPU uses the NVIDIA driver and you haven't configured libglvnd yourself, vaimage tells glvnd to load only NVIDIA's EGL vendor. That skips Mesa/LLVM, about 80 MB and 20–35 ms. Set `VAIMAGE_KEEP_EGL_VENDORS=1` to turn this off.
- **Archives.** Zip is random access. 7z, rar and plain tar are listed without decompressing, so the first page opens right away while a background thread decompresses the rest in order (archives up to 256 MB). Compressed tar streams (tar.xz/gz/zst) have to be decompressed to be listed. If their first entries are in page order, page 1 is shown during that pass instead of after it.

Formats: JPEG via libjpeg-turbo. PNG/GIF/WebP/BMP/TIFF/ICO/QOI/TGA/PNM/HDR via the `image` crate.
Images larger than one GPU texture (over 16384 px) are shown at full detail through a tiled pyramid, up to 256 MP per
decode. Bigger images are decoded at a reduced size.
Animated GIF, APNG and WebP play. Frames are streamed by a player thread and kept in memory for looping, up to 128 MB. Anything else goes through
Qt's `QImageReader`, which picks up kimageformats: JXL, AVIF/HEIF (if plugins are installed), RAW, PSD, KRA, EXR, SVG, …

## Performance

Measured against feh 3.13.1 and Gwenview 26.08.3 on Arch/Plasma Wayland (Ryzen 5 5600X, GTX 1060 3GB, NVIDIA 580). Each app
ran fullscreen on the same 1920×1080 output with fresh settings and the files already in the page cache. Times are medians.
Reproduce with [`tools/bench/compare.py`](tools/bench/README.md).

| | vaimage | Gwenview | feh |
|---|---|---|---|
| Open a 24 MP JPEG (exec → first image frame) | **131 ms** | 409 ms (fade done 662 ms) | 304 ms |
| Open a 1600×2400 JPEG | 134 ms | 213 ms | **52 ms** |
| Next image, 24 MP, one step per second | **5.7 ms** | 123 ms | 288 ms |
| Next image, 1600×2400 | **2.9 ms** | 112 ms | 37 ms |
| Private RAM (USS) after opening a 24 MP JPEG | 108 MB | 259 MB | **96 MB** |
| USS after paging through 10 × 24 MP | 232 MB | 694 MB | **102 MB** |
| USS after paging through 16 × 1600×2400 | 136 MB | 166 MB | **18 MB** |
| VRAM | 60–90 MB | — | — |
| CPU time, 10 × 24 MP session | 1.1 s | 6.2 s | 2.8 s |

What the numbers mean:
- **feh** has the smallest footprint and opens small files fastest, because it has no GUI toolkit to start. It has no prefetching and decodes every JPEG at full size, so each 24 MP step costs a full decode.
- **vaimage** spends about 110 ms starting Qt Quick and EGL, the same for any image. In exchange, each next/prev image is already decoded and appears on the next frame.
- **vaimage's RAM grows with its cache** of already-decoded images. The default budget is 768 MB, adjustable in the menu's Performance tab.
- **feh's 24 MP figures are slightly pessimistic.** XWayland gives it a 4800×2700 canvas on this mixed-DPI desktop. On a 3840×2160 output its 24 MP step drops to about 245 ms.

## Install

Packages are on the [releases page](https://github.com/budsft/vaimage/releases/latest), with a `SHA256SUMS` file:

- **Arch:** `sudo pacman -U vaimage-X.Y.Z-1-x86_64.pkg.tar.zst`
- **Debian 13 and Ubuntu 26.04 LTS:** the `.deb` for your release, e.g. `sudo apt install ./vaimage_X.Y.Z-1.debian13_amd64.deb`.
  Each one only installs on the release it was built for, because the QML is compiled against that release's exact Qt.
  Ubuntu 24.04 is too old (no KDE Frameworks 6).

vaimage is not on the AUR yet. To build and install the latest `main` as a pacman package (`vaimage-git`):

```sh
git clone https://github.com/budsft/vaimage.git
cd vaimage/packaging && makepkg -si
```

On Debian/Ubuntu, [`packaging/deb/build.sh`](packaging/deb/build.sh) builds a `.deb`; its header lists the build dependencies.

## Build & run

```sh
# deps (Arch): rust mold qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-imageformats kirigami
#              qqc2-desktop-style kimageformats libjpeg-turbo libarchive
cargo build --release
./target/release/vaimage ~/Pictures/photo.jpg      # or a folder, or a .cbz/.rar/.7z
./target/release/vaimage -f ~/Pictures/            # start fullscreen
```

## Controls

| Input | Action |
|---|---|
| Click left / right half | Previous / next |
| → ← PgDn PgUp | Next / previous |
| Mouse wheel, Shift+wheel | Scroll the image up / down, left / right (menu: can change image or zoom instead) |
| Side wheel, wheel tilt | Scroll the image left / right (menu, Navigation: can change image or zoom instead) |
| Space / Shift+Space | Scroll a page, then next / previous |
| Home / End | First / last |
| `]` `[`, Ctrl+→ ← | Next / previous folder or archive |
| F, F11, Enter, middle click, double click | Toggle fullscreen |
| M, right click | Menu / settings |
| Z | Cycle fit mode (fit-shrink, fit, fill, fit width, fit height, 1:1) |
| 0 / W | Back to fit mode |
| 1 / 2 | 100% / 200% |
| Ctrl+wheel up / down, + / − | Zoom in / out (the wheel zooms around the cursor) |
| Drag | Pan the image when it is larger than the window. Window edges resize. |
| Top middle handle | Drag to move the window; double click toggles fullscreen |
| Top right × | Quit (its glow can be red, amber or plum: menu, View) |
| R / Shift+R / L, H / V | Rotate, flip |
| Ctrl+O / Ctrl+Shift+O | Open file / folder |
| Ctrl+C / Ctrl+Shift+C | Copy image / path |
| S, I, F5 | Slideshow, info overlay, reload |
| Esc, Q | Close menu / leave fullscreen, quit |

Settings are stored in `~/.config/vaimage/config.toml`.

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers the checks, debugging tools, source layout
and release process.

## License

[MIT](LICENSE)

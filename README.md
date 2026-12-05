<img src="packaging/icons/vaimage.svg" width="96" align="right" alt="">

# vaimage

A fast, minimal image viewer for Linux (KDE Plasma / Arch first), written in Rust with a Qt Quick UI.
It can also browse archives (zip/cbz, rar/cbr, 7z, tar…).

The window is just the image. When windowed it is frameless with rounded corners. In fullscreen it is the image edge to edge.
A small control pane fades in when the pointer moves near the bottom, and **M** opens the menu.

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

## Build & run

```sh
# deps (Arch): rust qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-imageformats kirigami
#              qqc2-desktop-style kimageformats libjpeg-turbo libarchive
cargo build --release
./target/release/vaimage ~/Pictures/photo.jpg      # or a folder, or a .cbz/.rar/.7z
./target/release/vaimage -f ~/Pictures/            # start fullscreen
```

Package: `cd packaging && makepkg -si` builds `vaimage-git` from your checkout, uncommitted changes included, versioned from git
like `0.1.0.r5.g414644a` (installs the binary, the `.desktop` file and the app icon).

Packages:
- AUR `vaimage`: tagged releases ([`packaging/aur`](packaging/aur/PKGBUILD)).
- AUR `vaimage-git`: latest `main` ([`packaging/aur-git`](packaging/aur-git/PKGBUILD)).
- The `.pkg.tar.zst` on each GitHub release, prebuilt from the `vaimage` PKGBUILD: `sudo pacman -U vaimage-X.Y.Z-1-x86_64.pkg.tar.zst`.
- Debian 13 and Ubuntu 26.04 LTS: the `.deb` for your release on each GitHub release, e.g.
  `sudo apt install ./vaimage_X.Y.Z-1.debian13_amd64.deb`. Each one only installs on the release it was built for, because the
  QML is compiled against that release's exact Qt. Ubuntu 24.04 is too old (no KDE Frameworks 6).
  Build one yourself on Debian/Ubuntu with [`packaging/deb/build.sh`](packaging/deb/build.sh).

## Controls

| Input | Action |
|---|---|
| Click left / right half | Previous / next |
| → ← PgDn PgUp | Next / previous |
| Mouse wheel, Shift+wheel | Scroll the image up / down, left / right (menu: can change image or zoom instead) |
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
| Top right × | Quit |
| R / Shift+R / L, H / V | Rotate, flip |
| Ctrl+O / Ctrl+Shift+O | Open file / folder |
| Ctrl+C / Ctrl+Shift+C | Copy image / path |
| S, I, F5 | Slideshow, info overlay, reload |
| Esc, Q | Close menu / leave fullscreen, quit |

Settings are stored in `~/.config/vaimage/config.toml`.

## Development

- `cargo test`: natural sort, format sniffing, decoder round trip, out-of-order archive reads.
- `vaimage --bench N [--bench-interval MS] <path>`: prints time to first frame and the latency of N navigations, optionally paced MS apart. Lines carry a wall-clock stamp (`@unix-time`) for lining up with external traces.
- `vaimage --screenshot out.png fit3,r,menu <path>`: applies the listed ops, saves the window and exits.
- `cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- /tmp/vaimage-data`: generates a synthetic benchmark set.
- `tools/bench/compare.py all --data /tmp/vaimage-data`: compares startup, navigation, RAM and VRAM against feh and Gwenview. See [tools/bench/README.md](tools/bench/README.md).
- Qt logs go to the journal unless `QT_FORCE_STDERR_LOGGING=1` is set.
- CI (`.github/workflows/ci.yml`) runs `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` (with the unoptimised `ci` profile)
  in an Arch container on every PR and push to `main`, and checks that the AUR `.SRCINFO` files match their PKGBUILDs.
- Releasing: bump `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, merge, then `git tag vX.Y.Z && git push origin vX.Y.Z`.
  `release.yml` fails if the tag doesn't match `Cargo.toml` and reruns the checks. Then, in parallel:
  - Arch: points `packaging/aur/PKGBUILD` at the tag's source archive (`packaging/aur/update.sh`) and builds it with `makepkg`.
  - Debian 13 and Ubuntu 26.04: `packaging/deb/build.sh` in each distro's container, checked with lintian, then installed into a
    clean container and opened under Xvfb (`packaging/deb/smoke-test.sh`).

  When all of them pass, it publishes the GitHub release with the packages, `vaimage-X.Y.Z-aur.tar.gz` (PKGBUILDs + .SRCINFOs) and
  `SHA256SUMS`. If the `AUR_SSH_PRIVATE_KEY` secret is set, it also pushes `vaimage` to the AUR, and `vaimage-git` too when its
  PKGBUILD changed. Finally it opens a PR that copies the released PKGBUILD into `packaging/aur`, so the repo copy builds the latest
  release. GitHub holds CI on PRs opened by Actions: click "Approve and run workflows" on the PR, then merge it once CI passes.
  A `vX.Y.Z-rc.N` tag makes a pre-release, and gets neither the AUR push nor that PR.
- AUR setup (once): create an AUR account with an SSH key,
  add the private key as the `AUR_SSH_PRIVATE_KEY` Actions secret, and optionally the `AUR_GIT_NAME` / `AUR_GIT_EMAIL` Actions variables
  for the AUR commit author. Then re-run the latest release workflow, or push by hand:
  `git clone ssh://aur@aur.archlinux.org/vaimage.git` and copy in `packaging/aur/PKGBUILD` and `.SRCINFO` (same for `vaimage-git` from `packaging/aur-git`).
  After editing `packaging/aur-git/PKGBUILD`, regenerate its `.SRCINFO`: `cd packaging/aur-git && makepkg --printsrcinfo > .SRCINFO`.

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

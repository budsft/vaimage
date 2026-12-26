# Contributing

## Bug reports

Please include the output of `vaimage --version`, your distro, desktop (Wayland or X11) and GPU/driver, and the log from running
with `QT_FORCE_STDERR_LOGGING=1`. If one file triggers the problem, attach it if you can share it.

## Pull requests

CI (`.github/workflows/ci.yml`) runs these in an Arch container on every PR and push to `main`. Run them locally first:

```sh
cargo fmt --all --check
cargo clippy --locked --profile ci --all-targets -- -D warnings
QT_QPA_PLATFORM=offscreen cargo test --locked --profile ci
```

The `ci` profile is unoptimised, so it builds faster. CI also checks that the AUR `.SRCINFO` files match their PKGBUILDs. After
editing one, regenerate it in the same directory: `makepkg --printsrcinfo > .SRCINFO`.

## Development tools

- `cargo test`: natural sort, format sniffing, decoder round trip, out-of-order archive reads.
- `vaimage --bench N [--bench-interval MS] <path>`: prints time to first frame and the latency of N navigations, optionally paced MS apart. Lines carry a wall-clock stamp (`@unix-time`) for lining up with external traces.
- `vaimage --screenshot out.png fit3,r,menu <path>`: applies the listed ops, saves the window and exits.
- `cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- /tmp/vaimage-data`: generates a synthetic benchmark set.
- `tools/bench/compare.py all --data /tmp/vaimage-data`: compares startup, navigation, RAM and VRAM against feh and Gwenview. See [tools/bench/README.md](tools/bench/README.md).
- Qt logs go to the journal unless `QT_FORCE_STDERR_LOGGING=1` is set.

## Source layout

```
src/main.rs            startup, early decode, Qt bootstrap
src/bridge/            cxx-qt QObjects: Viewer, Settings (QML singleton), plain FFI
src/decode.rs          format sniffing + decoders
src/loader.rs          worker pool, priority queue, LRU frame cache
src/source/            directory, zip, libarchive sources
cpp/imagecanvas.*      QQuickItem + scene-graph material (the only real C++)
shaders/               canvas and quit button shaders (baked with qsb at build time)
qml/                   Main, FloatingPane, SettingsOverlay (Kirigami), OpenDialog
```

## Releasing (maintainer)

Bump `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, merge, then `git tag vX.Y.Z && git push origin vX.Y.Z`.
`release.yml` fails if the tag doesn't match `Cargo.toml` and reruns the checks. Then, in parallel:

- Arch: points `packaging/aur/PKGBUILD` at the tag's source archive (`packaging/aur/update.sh`) and builds it with `makepkg`.
- Debian 13 and Ubuntu 26.04: `packaging/deb/build.sh` in each distro's container, checked with lintian, then installed into a
  clean container and opened under Xvfb (`packaging/deb/smoke-test.sh`).

When all of them pass, it publishes the GitHub release with the packages, `vaimage-X.Y.Z-aur.tar.gz` (PKGBUILDs + .SRCINFOs) and
`SHA256SUMS`. If the `AUR_SSH_PRIVATE_KEY` secret is set, it also pushes `vaimage` to the AUR, and `vaimage-git` too when its
PKGBUILD changed. A `vX.Y.Z-rc.N` tag makes a pre-release, and isn't pushed to the AUR.
The version in `packaging/aur/PKGBUILD` isn't kept current, so to build it by hand run `packaging/aur/update.sh vX.Y.Z` first.

### AUR setup (once)

The packages are not on the AUR yet. Create an AUR account with an SSH key,
add the private key as the `AUR_SSH_PRIVATE_KEY` Actions secret, and optionally the `AUR_GIT_NAME` / `AUR_GIT_EMAIL` Actions variables
for the AUR commit author. Then re-run the latest release workflow, or push by hand:
`git clone ssh://aur@aur.archlinux.org/vaimage.git` and copy in `packaging/aur/PKGBUILD` and `.SRCINFO` (same for `vaimage-git` from `packaging/aur-git`).

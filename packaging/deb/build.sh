#!/usr/bin/env bash
# Build a .deb for the Debian/Ubuntu release this runs on:
#
#   packaging/deb/build.sh [out-dir]        (default: target/deb)
#
# The package only works on that same release: cxx-qt compiles the QML ahead of time against
# Qt's private API, so dpkg-shlibdeps pins it to the exact Qt version
# (qt6-declarative-private-abi (= 6.x.y)). Build once per target release.
#
# Build deps (Debian 13 / Ubuntu 26.04), plus Rust from rustup (the distro rustc is too old):
#   build-essential pkg-config dpkg-dev librsvg2-bin cmake nasm mold qt6-base-dev qt6-base-dev-tools
#   qt6-declarative-dev qt6-declarative-dev-tools qt6-shader-baker libturbojpeg0-dev libarchive-dev
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(realpath -m "${1:-$root/target/deb}")"
cd "$root"

# shellcheck source=/dev/null
. /etc/os-release
distro="${ID}${VERSION_ID}" # debian13, ubuntu26.04
arch="$(dpkg --print-architecture)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
# Debian sorts '~' before anything, so 1.2.0~rc.1 < 1.2.0; the distro suffix keeps builds apart.
debver="${version//-/\~}-1~${distro}"
maintainer="${DEB_MAINTAINER:-budsft <budsft@users.noreply.github.com>}"

# The turbojpeg crate needs libjpeg-turbo >= 3.0; Debian 13 and Ubuntu 26.04 ship 2.1, so build
# the bundled 3.x statically there (needs cmake + nasm).
features=()
if ! pkg-config --atleast-version=3.0 libturbojpeg; then
  features=(--features vendored-turbojpeg)
  export TURBOJPEG_STATIC=1
fi
cargo build --release --locked "${features[@]}"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
pkg="$stage/vaimage"

install -Dm755 target/release/vaimage "$pkg/usr/bin/vaimage"
install -Dm644 packaging/vaimage.desktop "$pkg/usr/share/applications/vaimage.desktop"
install -d "$pkg/usr/share/man/man1"
gzip -9n <packaging/vaimage.1 >"$pkg/usr/share/man/man1/vaimage.1.gz"
install -Dm644 packaging/icons/vaimage.svg "$pkg/usr/share/icons/hicolor/scalable/apps/vaimage.svg"
for size in 16 22 24 32 48 64 128 256 512; do
  src=packaging/icons/vaimage.svg
  ((size <= 32)) && src=packaging/icons/vaimage-small.svg
  dir="$pkg/usr/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$dir"
  rsvg-convert -w "$size" -h "$size" "$src" -o "$dir/vaimage.png"
done

doc="$pkg/usr/share/doc/vaimage"
install -d "$doc"
{
  echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
  echo "Upstream-Name: vaimage"
  echo "Source: https://github.com/budsft/vaimage"
  echo "Comment: The binary statically links Rust crates (MIT/Apache-2.0) and may statically link"
  echo " libjpeg-turbo (IJG, BSD-3-Clause, Zlib); see the crates' and libjpeg-turbo's own licenses."
  echo
  echo "Files: *"
  echo "Copyright: $(sed -n 's/^Copyright (c) //p' LICENSE | head -n1)"
  echo "License: MIT"
  echo
  echo "License: MIT"
  sed -n '/^Permission is hereby granted/,$p' LICENSE | sed 's/^$/./; s/^/ /'
} >"$doc/copyright"
printf 'vaimage (%s) unstable; urgency=medium\n\n  * Release %s: https://github.com/budsft/vaimage/releases/tag/v%s\n\n -- %s  %s\n' \
  "$debver" "$version" "$version" "$maintainer" "$(date -R -d "@$(git log -1 --format=%ct 2>/dev/null || date +%s)")" \
  | gzip -9n >"$doc/changelog.Debian.gz"

# Shared-library dependencies (incl. the exact-Qt private ABI), from the binary's symbols.
mkdir -p "$stage/shlibs/debian"
printf 'Source: vaimage\n\nPackage: vaimage\nArchitecture: any\n' >"$stage/shlibs/debian/control"
shlibs="$(cd "$stage/shlibs" && dpkg-shlibdeps -O -e"$pkg/usr/bin/vaimage" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')"
[[ -n "$shlibs" ]] || { echo "dpkg-shlibdeps found no dependencies" >&2; exit 1; }
# qmlcachegen's ahead-of-time compiled QML calls QQmlPrivate::AOTCompiledContext, which only works
# with the Qt it was built against. Qt 6.8+ exports those under the public Qt_6 version node, so
# dpkg-shlibdeps can't tell; pin the exact Qt the way Debian does for private-API users.
if [[ "$shlibs" != *qt6-declarative-private-abi* ]] && objdump -T "$pkg/usr/bin/vaimage" | grep QQmlPrivate >/dev/null; then # not -q: SIGPIPE + pipefail
  abi="$(dpkg-query -W -f='${Provides}\n' 'libqt6qml6*' | grep -o 'qt6-declarative-private-abi (= [^)]*)' | head -n1)"
  [[ -n "$abi" ]] || { echo "binary uses QQmlPrivate but no qt6-declarative-private-abi found" >&2; exit 1; }
  shlibs="$shlibs, $abi"
fi
# Loaded at runtime (QML imports, image and style plugins), so not visible to dpkg-shlibdeps.
runtime="qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-dialogs"
runtime+=", qml6-module-qtquick-layouts, qml6-module-qtquick-window, qml6-module-qtqml-workerscript"
runtime+=", qml6-module-org-kde-kirigami, qml6-module-org-kde-desktop"
runtime+=", qt6-svg-plugins, qt6-image-formats-plugins, kimageformat6-plugins, hicolor-icon-theme"

if [[ ${#features[@]} -gt 0 ]]; then
  mkdir -p "$pkg/usr/share/lintian/overrides"
  {
    echo "# libjpeg-turbo 3.x is linked statically on purpose: the distro ships 2.x, the turbojpeg crate needs 3.x."
    echo "vaimage: embedded-library libjpeg [usr/bin/vaimage]"
  } >"$pkg/usr/share/lintian/overrides/vaimage"
fi

install -d "$pkg/DEBIAN"
cat >"$pkg/DEBIAN/control" <<EOF
Package: vaimage
Version: $debver
Architecture: $arch
Maintainer: $maintainer
Installed-Size: $(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
Depends: $shlibs, $runtime
Recommends: qt6-wayland
Section: graphics
Priority: optional
Homepage: https://github.com/budsft/vaimage
Description: fast, minimal image and archive viewer
 Image viewer written in Rust with a Qt Quick UI. Decodes ahead in the
 direction you browse and renders on the GPU, so the next image appears on
 the next frame. Also browses archives (zip/cbz, rar/cbr, 7z, tar).
EOF

mkdir -p "$out"
deb="$out/vaimage_${debver}_${arch}.deb"
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$deb" >/dev/null
echo "$deb"

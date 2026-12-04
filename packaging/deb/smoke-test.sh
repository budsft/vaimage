#!/usr/bin/env bash
# Install a vaimage .deb with apt (so its Depends are resolved from the distro) and open it with
# the settings menu showing, under Xvfb + Mesa. Fails if a library, QML module or plugin is missing.
# Meant for a clean, disposable container of the release the .deb was built for (runs as root).
#
#   packaging/deb/smoke-test.sh vaimage_X.Y.Z-1~debian13_amd64.deb [screenshot.png]
set -euo pipefail

deb="$(realpath "$1")"
shot="$(realpath -m "${2:-shot.png}")"
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
apt-get install -y -qq --no-install-recommends "$deb" xvfb xauth libgl1-mesa-dri libegl-mesa0 >/dev/null

vaimage --version
if ldd /usr/bin/vaimage | grep 'not found'; then exit 1; fi

# "menu" opens the settings overlay, which loads Kirigami and the org.kde.desktop style.
log="$(mktemp)"
rm -f "$shot"
QT_FORCE_STDERR_LOGGING=1 timeout 60 xvfb-run -a -s '-screen 0 1280x800x24' \
  vaimage --screenshot "$shot" menu /usr/share/icons/hicolor/256x256/apps/vaimage.png >"$log" 2>&1 || {
  cat "$log"
  echo "vaimage exited with an error" >&2
  exit 1
}
cat "$log"
if grep -Ei 'is not installed|module .* not found|Cannot load library|could not load|failed to load' "$log"; then
  echo "missing runtime dependency (see above)" >&2
  exit 1
fi
[[ -s "$shot" ]] || { echo "no screenshot written" >&2; exit 1; }
echo "OK: $shot"

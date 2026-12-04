#!/usr/bin/env bash
# Point packaging/aur/PKGBUILD at a release tag: set pkgver/_tag/pkgrel and sha256sums,
# then regenerate .SRCINFO. Leaves the source archive next to the PKGBUILD, so a following
# `makepkg` uses it instead of downloading again.
#
#   packaging/aur/update.sh v1.2.0 [archive.tar.gz]
#
# Without an archive it downloads GitHub's tag archive; set GH_TOKEN to fetch it while the
# repo is private. Run as a normal user (makepkg refuses root).
set -euo pipefail

tag="${1:?usage: $0 vX.Y.Z [archive.tar.gz]}"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || { echo "not a vX.Y.Z tag: $tag" >&2; exit 1; }
version="${tag#v}"
pkgver="${version//-/}" # pacman versions can't contain '-': 1.2.0-rc.1 -> 1.2.0rc.1 (sorts before 1.2.0)

given="${2:+$(realpath "$2")}"
cd "$(dirname "$0")"
archive="vaimage-$pkgver.tar.gz" # matches the PKGBUILD's source=() file name
if [[ -n "$given" ]]; then
  [[ "$given" == "$(realpath -m "$archive")" ]] || cp "$given" "$archive"
else
  repo_url="$(sed -n 's/^url="\(.*\)"/\1/p' PKGBUILD)"
  curl -fsSL ${GH_TOKEN:+-H "Authorization: Bearer $GH_TOKEN"} -o "$archive" "$repo_url/archive/refs/tags/$tag.tar.gz"
fi
sum="$(sha256sum "$archive" | cut -d' ' -f1)"

# shellcheck disable=SC2016 # literal $pkgver goes into the PKGBUILD
if [[ "$version" == "$pkgver" ]]; then tag_line='_tag="v$pkgver"'; else tag_line="_tag=\"$tag\""; fi
sed -i \
  -e "s/^pkgver=.*/pkgver=$pkgver/" \
  -e "s/^pkgrel=.*/pkgrel=1/" \
  -e "s/^_tag=[^ ]*/$tag_line/" \
  -e "s/^sha256sums=.*/sha256sums=('$sum')/" \
  PKGBUILD
makepkg --printsrcinfo > .SRCINFO
echo "PKGBUILD -> $tag (pkgver $pkgver, sha256 $sum)"

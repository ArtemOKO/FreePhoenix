#!/bin/sh
# Builds the Arch package from the current commit into dist/.
# makepkg refuses to run as root. Extra arguments go to makepkg.
set -eu
cd "$(dirname "$0")"
root=$(git rev-parse --show-toplevel)
version=$("$root/scripts/version.sh")
if ! grep -qx "pkgver=$version" PKGBUILD; then
    echo "pkgver in PKGBUILD differs from the workspace version $version" >&2
    exit 1
fi
mkdir -p "$root/dist"
git -C "$root" archive --format=tar.gz --prefix="freephoenix-$version/" \
    --output="$PWD/freephoenix-$version.tar.gz" HEAD
PKGDEST="$root/dist" PKGEXT=.pkg.tar.zst makepkg --force --cleanbuild "$@"

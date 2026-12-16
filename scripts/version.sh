#!/bin/sh
# Prints the version from the workspace manifest, the only place it is set by
# hand apart from pkgver in packaging/arch/PKGBUILD.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
# Arch forbids hyphens in pkgver, so pre-release versions are not supported.
case $version in
    "" | *[!0-9.]*) echo "unsupported version: '$version'" >&2; exit 1 ;;
esac
echo "$version"

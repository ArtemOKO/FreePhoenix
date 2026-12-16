#!/bin/sh
# Regenerates THIRD-PARTY-LICENSES.txt. Run after every dependency change.
# Needs: cargo install cargo-about --version 0.9.3 --locked --features cli
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
cargo about generate --locked --fail --manifest-path crates/app/Cargo.toml \
    --output-file target/licenses.txt about.hbs
{
    cat target/licenses.txt
    echo "================================================================================"
    echo "Lucide icons, part of gpui-kit-assets"
    echo
    cat assets/licenses/lucide-icons.txt
} | tr -d '\r' >THIRD-PARTY-LICENSES.txt

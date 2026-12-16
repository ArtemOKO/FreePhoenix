#!/bin/sh
# Packs target/release/freephoenix into an AppImage in dist/.
# Build the binary on Ubuntu 22.04 (glibc 2.35), or it will not start on older
# systems.
set -eu
cd "$(dirname "$0")/../.."
version=$(scripts/version.sh)
id=io.github.artemoko.FreePhoenix
work=packaging/appimage/build
app=$work/AppDir
output=dist/FreePhoenix-$version-x86_64.AppImage

fetch() { # url sha256 file
    curl -fsSL --retry 3 "$1" -o "$3"
    echo "$2  $3" | sha256sum --check --quiet
}

rm -rf "$work"
mkdir -p "$app/usr/bin" "$app/usr/lib/fallback" "$app/usr/share/applications" \
    "$app/usr/share/metainfo" "$app/usr/share/icons/hicolor/256x256/apps" \
    "$app/usr/share/licenses/freephoenix" dist

install -m755 target/release/freephoenix "$app/usr/bin/"
: >"$app/usr/bin/portable"
install -m755 packaging/appimage/AppRun "$app/"
install -m644 "packaging/linux/$id.desktop" "$app/"
install -m644 "packaging/linux/$id.desktop" "$app/usr/share/applications/"
install -m644 "packaging/linux/$id.metainfo.xml" "$app/usr/share/metainfo/"
install -m644 assets/icon/freephoenix-256.png "$app/$id.png"
install -m644 assets/icon/freephoenix-256.png "$app/usr/share/icons/hicolor/256x256/apps/$id.png"
ln -s "$id.png" "$app/.DirIcon"
install -m644 LICENSE-MIT LICENSE-APACHE THIRD-PARTY-LICENSES.txt \
    "$app/usr/share/licenses/freephoenix/"

# Never bundle libxcb, Wayland, the Vulkan loader or drivers: they must match
# the graphics driver of the system.
for name in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    path=$(ldd target/release/freephoenix | awk -v name="$name" '$1 == name { print $3 }')
    install -m644 "$path" "$app/usr/lib/fallback/$name"
done
for package in libxkbcommon0 libxcb-xkb1; do
    install -m644 "/usr/share/doc/$package/copyright" \
        "$app/usr/share/licenses/freephoenix/$package.txt"
done

fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$work/appimagetool"
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$work/runtime"
chmod +x "$work/appimagetool"
ARCH=x86_64 "$work/appimagetool" --appimage-extract-and-run --no-appstream \
    --runtime-file "$work/runtime" "$app" "$output"
echo "$output"

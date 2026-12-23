#!/usr/bin/env bash
# Package a built binary as an AppImage. Usage: appimage.sh <rustkey binary> <version>
set -euo pipefail

binary=$(realpath "$1")
version=$2
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() { # url sha256 destination
    curl -sSfL --retry 3 -o "$3" "$1"
    echo "$2  $3" | sha256sum --check --quiet
}
releases=https://github.com/AppImage
fetch "$releases/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage" \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$work/appimagetool"
# This runtime is static, so users do not need to install FUSE 2.
fetch "$releases/type2-runtime/releases/download/20251108/runtime-x86_64" \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$work/runtime"
chmod +x "$work/appimagetool"

app=$work/AppDir
install -Dm755 "$binary" "$app/usr/bin/rustkey"
install -Dm644 "$root/packaging/linux/rustkey.desktop" "$app/rustkey.desktop"
install -Dm644 "$root/assets/rustkey.png" "$app/rustkey.png"
install -Dm644 "$root/LICENSE" "$app/usr/share/doc/rustkey/LICENSE"
install -Dm644 "$root/assets/Inter-LICENSE.txt" "$app/usr/share/doc/rustkey/Inter-LICENSE.txt"
ln -s usr/bin/rustkey "$app/AppRun"
ln -s rustkey.png "$app/.DirIcon"

mkdir -p "$root/dist"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream \
    --runtime-file "$work/runtime" "$app" "$root/dist/RustKey-$version-x86_64.AppImage"

#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

id=dev.edfloreshz.naviwave
arch=$(uname -m)
tag=1-alpha-20251107-1
case $arch in
    x86_64) sha256=c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d ;;
    aarch64) sha256=620095110d693282b8ebeb244a95b5e911cf8f65f76c88b4b47d16ae6346fcff ;;
    *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac

cargo build --release --locked
target=$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')
version=$(cargo pkgid | sed 's/.*[#@]//')

out=$PWD/target/appimage
tool=$out/linuxdeploy-$tag-$arch.AppImage
mkdir -p "$out"
if [[ ! -x $tool ]]; then
    curl -fsSL -o "$tool" "https://github.com/linuxdeploy/linuxdeploy/releases/download/$tag/linuxdeploy-$arch.AppImage"
    echo "$sha256  $tool" | sha256sum -c -
    chmod +x "$tool"
fi

rm -rf "$out/AppDir"
install -Dm644 packaging/linux/$id.metainfo.xml "$out/AppDir/usr/share/metainfo/$id.appdata.xml"

cd "$out"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$arch LINUXDEPLOY_OUTPUT_VERSION=$version "$tool" \
    --appdir AppDir \
    --executable "$target/release/Naviwave" \
    --desktop-file "$OLDPWD/packaging/linux/$id.desktop" \
    --icon-file "$OLDPWD/packaging/linux/$id.svg" \
    --output appimage

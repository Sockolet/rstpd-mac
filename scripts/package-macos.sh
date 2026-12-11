#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

if [ "$(uname -s)" != "Darwin" ]; then
    printf '%s\n' 'package-macos.sh requires a macOS host.' >&2
    exit 1
fi
for tool in lipo tiffutil sips iconutil codesign ditto shasum otool; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'Missing macOS packaging dependency: %s\n' "$tool" >&2
        exit 1
    fi
done

./scripts/bootstrap.sh
export MACOSX_DEPLOYMENT_TARGET=12.0

cargo build --locked --release --target aarch64-apple-darwin
cargo build --locked --release --target x86_64-apple-darwin

version="$(
    cargo metadata --locked --no-deps --format-version 1 |
        grep -o '"version":"[^"]*"' |
        head -n 1 |
        cut -d'"' -f4
)"
if [ -z "$version" ]; then
    printf '%s\n' 'Could not read the package version from cargo metadata.' >&2
    exit 1
fi
name="rstpd-${version}-macos-universal"
bundle="dist/${name}/rstpd.app"
rm -rf "dist/${name}"
mkdir -p "${bundle}/Contents/MacOS" "${bundle}/Contents/Resources"

lipo -create \
    target/aarch64-apple-darwin/release/rstpd \
    target/x86_64-apple-darwin/release/rstpd \
    -output "${bundle}/Contents/MacOS/rstpd"
architectures="$(lipo -info "${bundle}/Contents/MacOS/rstpd")"
case "$architectures" in
    *x86_64*) ;;
    *) printf 'Universal binary is missing x86_64: %s\n' "$architectures" >&2; exit 1 ;;
esac
case "$architectures" in
    *arm64*) ;;
    *) printf 'Universal binary is missing arm64: %s\n' "$architectures" >&2; exit 1 ;;
esac

sed "s/__VERSION__/${version}/g" assets/macos/Info.plist > "${bundle}/Contents/Info.plist"

tiffutil -cathidpicheck \
    vendor/scintilla/cocoa/res/mac_cursor_busy.png \
    vendor/scintilla/cocoa/res/mac_cursor_busy@2x.png \
    -out "${bundle}/Contents/Resources/mac_cursor_busy.tiff"
tiffutil -cathidpicheck \
    vendor/scintilla/cocoa/res/mac_cursor_flipped.png \
    vendor/scintilla/cocoa/res/mac_cursor_flipped@2x.png \
    -out "${bundle}/Contents/Resources/mac_cursor_flipped.tiff"

iconset="dist/${name}/rstpd.iconset"
rm -rf "$iconset"
mkdir -p "$iconset"
source_icon=""
if [ -f assets/macos/icon_1024.png ]; then
    source_icon="assets/macos/icon_1024.png"
elif [ -f assets/rstpd.ico ]; then
    source_icon="dist/${name}/icon-source.png"
    if ! sips -s format png assets/rstpd.ico --out "$source_icon" >/dev/null 2>&1; then
        printf '%s\n' 'Existing rstpd.ico could not be converted; packaging continues without an icon.' >&2
        source_icon=""
    fi
fi
if [ -n "$source_icon" ]; then
    if (
        for size in 16 32 128 256 512; do
            sips -z "$size" "$size" "$source_icon" \
                --out "${iconset}/icon_${size}x${size}.png" >/dev/null || exit 1
            double=$((size * 2))
            sips -z "$double" "$double" "$source_icon" \
                --out "${iconset}/icon_${size}x${size}@2x.png" >/dev/null || exit 1
        done
        iconutil -c icns "$iconset" -o "${bundle}/Contents/Resources/rstpd.icns"
    ); then
        :
    else
        printf '%s\n' 'Icon rendering failed; packaging continues without an icon.' >&2
        rm -f "${bundle}/Contents/Resources/rstpd.icns"
    fi
fi
rm -rf "$iconset" "dist/${name}/icon-source.png"

cp README.md LICENSE THIRD_PARTY_NOTICES.txt "dist/${name}/"
cp vendor/scintilla/License.txt "dist/${name}/Scintilla-License.txt"

codesign --force --deep --sign - "dist/${name}/rstpd.app"
codesign --verify --deep --strict "dist/${name}/rstpd.app"

dependencies="$(otool -L "${bundle}/Contents/MacOS/rstpd" | grep '^[[:space:]]' | awk '{print $1}')"
if printf '%s\n' "$dependencies" | grep -Ev '^(/System/Library/|/usr/lib/)' >/dev/null 2>&1; then
    printf '%s\n' 'Non-system dynamic libraries are linked:' >&2
    printf '%s\n' "$dependencies" | grep -Ev '^(/System/Library/|/usr/lib/)' >&2
    exit 1
fi

ditto -c -k --sequesterRsrc --keepParent "dist/${name}" "dist/${name}.zip"
(
    cd dist
    shasum -a 256 "${name}.zip" > "${name}.zip.sha256"
)

printf 'Packaged %s and %s.zip.sha256\n' "dist/${name}.zip" "$name"

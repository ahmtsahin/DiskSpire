#!/bin/bash
# On macOS, install both Rust targets first:
# rustup target add aarch64-apple-darwin x86_64-apple-darwin
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    echo "Packaging requires macOS and the Xcode command line tools." >&2
    exit 1
fi

cd "$(dirname "$0")/.."
repo="$(pwd -P)"
python3 scripts/notices.py --check
export MACOSX_DEPLOYMENT_TARGET=11.0
version="$(awk -F '"' '
    /^\[/ { package = ($0 ~ /^\[package\]/) }
    package && /^version[[:space:]]*=/ { print $2; exit }
' Cargo.toml)"
if [[ ! "$version" =~ ^[0-9]+[.][0-9]+[.][0-9]+$ ]]; then
    echo "Expected a numeric major.minor.patch version in Cargo.toml." >&2
    exit 1
fi

build_root="${CARGO_TARGET_DIR:-$repo/target}"
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --locked --release --target "$target" --target-dir "$build_root" --bin DiskSpire
done

mkdir -p "$repo/dist"
stage="$(mktemp -d "$repo/dist/.diskspire-macos.XXXXXXXX")"
[[ "$stage" == "$repo/dist/.diskspire-macos."* && -d "$stage" ]]
trap 'rm -rf -- "$stage"' EXIT
app="$stage/DiskSpire.app"
executable="$app/Contents/MacOS/DiskSpire"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources" "$stage/DiskSpire.iconset"

lipo -create "$build_root/aarch64-apple-darwin/release/DiskSpire" \
    "$build_root/x86_64-apple-darwin/release/DiskSpire" -output "$executable"
chmod 755 "$executable"
lipo "$executable" -verify_arch arm64 x86_64

plist="$app/Contents/Info.plist"
cp packaging/macos/Info.plist "$plist"
cp LICENSE "$resources/LICENSE"
cp THIRD_PARTY_NOTICES.txt "$resources/THIRD_PARTY_NOTICES.txt"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
plutil -replace LSMinimumSystemVersion -string "$MACOSX_DEPLOYMENT_TARGET" "$plist"
plutil -lint "$plist"
xcrun swift packaging/macos/icon.swift "$stage/DiskSpire.iconset"
iconutil -c icns -o "$resources/DiskSpire.icns" "$stage/DiskSpire.iconset"

# Ad hoc signing for local builds. This does not notarize the application.
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --all-architectures --verbose=2 "$app"
archive="DiskSpire-$version-macOS-universal.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/$archive"
mv -f "$stage/$archive" "$repo/dist/$archive"
echo "Created dist/$archive"

#!/bin/sh
# Builds "Thermal Studio.app" for this Mac's architecture, ad-hoc signs it and zips it for a release.
#
#   apps/thermal-studio/macos/bundle.sh [OUT_DIR]      # default: target/dist
#
# Ad-hoc signing needs no Apple Developer ID, but the app isn't notarized: the first time it's opened,
# macOS blocks it until it's allowed under System Settings → Privacy & Security → Open Anyway.
# AppIcon.icns is made from ../assets/icon.svg; to remake it, run this script with --icon.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)

if [ "${1:-}" = "--icon" ]; then
	set=$(mktemp -d)/AppIcon.iconset
	mkdir -p "$set"
	for size in 16 32 128 256 512; do
		rsvg-convert -w "$size" -h "$size" "$root/apps/thermal-studio/assets/icon.svg" -o "$set/icon_${size}x${size}.png"
		rsvg-convert -w $((size * 2)) -h $((size * 2)) "$root/apps/thermal-studio/assets/icon.svg" -o "$set/icon_${size}x${size}@2x.png"
	done
	iconutil -c icns "$set" -o "$here/AppIcon.icns"
	echo "$here/AppIcon.icns"
	exit 0
fi

out=${1:-$root/target/dist}
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
arch=$(uname -m)

export MACOSX_DEPLOYMENT_TARGET=11.0 # keep in step with LSMinimumSystemVersion in Info.plist
cargo build --release --locked -p thermal-studio --manifest-path "$root/Cargo.toml"

app="$out/Thermal Studio.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/release/thermal-studio" "$app/Contents/MacOS/"
cp "$here/AppIcon.icns" "$app/Contents/Resources/"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"

codesign --force --sign - "$app"
codesign --verify --strict "$app"

zip="$out/thermal-studio-$version-macos-$arch.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip" # ditto keeps the signature intact; plain zip can break it
echo "$zip"

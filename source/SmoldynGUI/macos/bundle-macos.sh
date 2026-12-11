#!/bin/bash
# Builds Smoldyn.app, a macOS application for the Smoldyn GUI, in
# target/release. It holds the program, an icon, and a copy of Smoldyn's
# examples (without the test categories and files over 2 MB), which the
# Examples dialog finds in the app's Resources folder.
#
# Usage: macos/bundle-macos.sh   (from source/SmoldynGUI, or anywhere)
# Then, to install: cp -R target/release/Smoldyn.app /Applications/

set -euo pipefail

gui="$(cd "$(dirname "$0")/.." && pwd)"
root="$(cd "$gui/../.." && pwd)"
cd "$gui"

cargo build --release
target="${CARGO_TARGET_DIR:-$gui/target}/release"
app="$target/Smoldyn.app"
version="$("$target/smoldyn-gui" --version | sed -n 's/.*(Smoldyn \(.*\))/\1/p')"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/smoldyn-gui" "$app/Contents/MacOS/smoldyn-gui"

# icon: every size macOS asks for, from the 1024-pixel drawing
iconset="$target/Smoldyn.iconset"
rm -rf "$iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
	sips -z $size $size macos/icon.png --out "$iconset/icon_${size}x${size}.png" > /dev/null
	sips -z $((size * 2)) $((size * 2)) macos/icon.png --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Smoldyn.icns"
rm -rf "$iconset"

# the examples, without the test categories or files over 2 MB; in a git
# checkout, only the files git tracks, not output left by earlier runs
skip='^(S94_archive|S95_regression|S96_bugs|S97_libsmoldyn|S98_utilityprograms)/|^CMakeLists.txt$|^template'
if git -C "$root" rev-parse --is-inside-work-tree > /dev/null 2>&1; then
	files="$(git -C "$root/examples" ls-files)"
else
	files="$(cd "$root/examples" && find . -type f | sed 's|^\./||')"
fi
grep -Ev "$skip" <<< "$files" | rsync -a --files-from=- --max-size=2m "$root/examples/" "$app/Contents/Resources/examples/"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>Smoldyn</string>
	<key>CFBundleDisplayName</key><string>Smoldyn</string>
	<key>CFBundleIdentifier</key><string>org.smoldyn.gui</string>
	<key>CFBundleExecutable</key><string>smoldyn-gui</string>
	<key>CFBundleIconFile</key><string>Smoldyn</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>LSMinimumSystemVersion</key><string>11.0</string>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSHumanReadableCopyright</key><string>Smoldyn is distributed under the GNU Lesser General Public License.</string>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$app" # ad hoc, so it runs on Apple silicon
echo "Built $app (Smoldyn $version)"

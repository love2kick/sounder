#!/usr/bin/env bash
# Make Sounder.app in a package folder: the program and its folders (demo,
# plugins, presets, impulses) move into the bundle. The bundle has no signature.
#
# Usage: scripts/macos-app.sh PACKAGE_DIR VERSION
#
# scripts/package.sh calls it on macOS. It uses no tools of macOS.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
stage="$1"
version="$2"

contents="$stage/Sounder.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
mv "$stage/sounder" "$contents/MacOS/"
for folder in demo plugins presets impulses; do
    mv "$stage/$folder" "$contents/Resources/"
done
cp "$root/assets/icon/sounder.icns" "$contents/Resources/"
sed "s/@VERSION@/$version/" "$root/assets/macos/Info.plist" >"$contents/Info.plist"

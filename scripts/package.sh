#!/usr/bin/env bash
# Build the release package of Sounder: the program, the synth plugins, the
# factory presets, the demo project and the docs.
#
# Usage: scripts/package.sh [OUTPUT_DIR]
#
# The result is target/package/sounder-<version>-<os>-<arch>.tar.gz (or OUTPUT_DIR).
# Extract it and start ./sounder in the extracted folder: the program finds
# the demo, plugins and presets folders next to itself. On macOS the package
# has Sounder.app with these folders inside, on Linux also a script for the
# application menu (scripts/install-desktop.sh).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/target/package}"
cd "$root"
# The tar of macOS: no extra "._" files for the file attributes.
export COPYFILE_DISABLE=1

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
case "$(uname -s)" in
    Linux*) os=linux ;;
    Darwin*) os=macos ;;
    MINGW* | MSYS* | CYGWIN*) os=windows ;;
    *) os="$(uname -s | tr '[:upper:]' '[:lower:]')" ;;
esac
arch="$(uname -m)"
exe=""
[ "$os" = windows ] && exe=".exe"

cargo build --locked --profile dist --bin sounder
scripts/build-plugins.sh dist

name="sounder-$version-$os-$arch"
stage="$out/$name"
rm -rf "$stage"
mkdir -p "$stage/docs"
cp "target/dist/sounder$exe" "$stage/"
cp -R target/dist/plugins "$stage/plugins"
cp -R presets "$stage/presets"
# Only the demo files in git: the local demo songs stay out of the package.
git ls-files -z demo | tar --null -T - -cf - | tar -C "$stage" -xf -
cp -R impulses "$stage/impulses"
mkdir "$stage/assets"
cp -R assets/icon "$stage/assets/icon"
cp README.md LICENSE.md "$stage/"
# Only the documents in git: the local documents stay out of the package.
git ls-files -z 'docs/*.md' | tar --null -T - -cf - | tar -C "$stage" -xf -
# The pictures of the documents and of README.md.
cp -R docs/images "$stage/docs/images"
case "$os" in
    linux)
        # The menu entry for the desktop: the user starts the script.
        cp -R assets/linux "$stage/assets/linux"
        mkdir "$stage/scripts"
        cp scripts/install-desktop.sh "$stage/scripts/"
        ;;
    macos) scripts/macos-app.sh "$stage" "$version" ;;
esac

tar -C "$out" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"

#!/usr/bin/env bash
# Build the release package of Sounder: the program, the demo project and the docs.
#
# Usage: scripts/package.sh [OUTPUT_DIR]
#
# The result is target/package/sounder-<version>-<os>-<arch>.tar.gz (or OUTPUT_DIR).
# Extract it and start ./sounder in the extracted folder: the program finds
# the demo folder next to itself.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/target/package}"
cd "$root"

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

name="sounder-$version-$os-$arch"
stage="$out/$name"
rm -rf "$stage"
mkdir -p "$stage/docs"
cp "target/dist/sounder$exe" "$stage/"
cp -R demo "$stage/demo"
cp README.md "$stage/"
cp docs/user-guide.md "$stage/docs/"

tar -C "$out" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"

#!/usr/bin/env bash
# Build the release package of Sounder: the program, the synth plugins, the
# factory presets, the demo project, the docs and the licenses.
#
# Usage: scripts/package.sh [OUTPUT_DIR]
#
# The result is target/package/sounder-<version>-<os>-<arch>.tar.gz (or OUTPUT_DIR),
# on Windows a .zip file.
# Extract it and start ./sounder in the extracted folder: the program finds
# the demo, plugins and presets folders next to itself. On macOS the package
# has Sounder.app with these folders inside, on Linux also the installation
# script (scripts/install-desktop.sh).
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

# Keep the folders of this computer out of the program: `SOUNDER_PACKAGE` leaves
# out the path of the source tree, and the compiler gives other names to the folders in panic
# messages. The last folder that matches counts. `--config` adds the flags to
# those of .cargo/config.toml, but `RUSTFLAGS` would replace them.
export SOUNDER_PACKAGE=1
home="$HOME" cargo_home="${CARGO_HOME:-$HOME/.cargo}" sysroot="$(rustc --print sysroot)" tree="$root"
if [ "$os" = windows ]; then
    home="$(cygpath -w "$home")" cargo_home="$(cygpath -w "$cargo_home")" tree="$(cygpath -w "$tree")"
fi
flags=""
for pair in "$home=home" "$cargo_home=cargo" "$sysroot=rust" "$tree=sounder"; do
    flags+="'--remap-path-prefix=$pair', "
done
paths=(--config "target.'cfg(all())'.rustflags=[$flags]")
cargo build --locked --profile dist --bin sounder "${paths[@]}"
scripts/build-plugins.sh dist "${paths[@]}"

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
# On Windows, `python3` can be a link to the store that is not a program.
python=python3
"$python" -c "" 2>/dev/null || python=python
"$python" scripts/third-party-licenses.py "$stage"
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
        # The parts that install-desktop.sh copies: not the files that a user puts there.
        printf 'sounder %s\npackage.txt\n' "$version" >"$out/package.txt"
        ls "$stage" >>"$out/package.txt"
        mv "$out/package.txt" "$stage/"
        ;;
    macos) scripts/macos-app.sh "$stage" "$version" ;;
esac

scripts/archive.sh "$stage" "$os"

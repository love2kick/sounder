#!/usr/bin/env bash
# Build the CLAP plugin files of the Sounder synths for other hosts and put
# them into the `plugins` folder next to the Sounder program of the same
# profile. Sounder itself does not need them: it has the synths built in.
#
# Usage: scripts/build-plugins.sh [PROFILE [CARGO_OPTIONS...]]
#
# PROFILE is a Cargo profile: dev, release (the default) or dist. The package
# (`scripts/package.sh`) has the files and the Workstation samples in its
# `plugins` folder.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${1:-release}"
options=("${@:2}")
cd "$root"

# Each entry: the crate of the CLAP file and the plugin file name.
plugins=("sounder-sketch-clap:Sketch" "sounder-mono-clap:Mono" "sounder-mdrc-clap:MDRC" "sounder-supernova-clap:Supernova" "sounder-fm6-clap:FM6" "sounder-workstation-clap:Workstation")

case "$profile" in
    dev) folder=debug ;;
    *) folder="$profile" ;;
esac
case "$(uname -s)" in
    Darwin*) prefix=lib suffix=dylib ;;
    MINGW* | MSYS* | CYGWIN*) prefix="" suffix=dll ;;
    *) prefix=lib suffix=so ;;
esac

packages=()
for plugin in "${plugins[@]}"; do
    packages+=(-p "${plugin%%:*}")
done
cargo build --locked --profile "$profile" --lib "${packages[@]}" ${options[@]+"${options[@]}"}

out="target/$folder/plugins"
mkdir -p "$out"
for plugin in "${plugins[@]}"; do
    crate="${plugin%%:*}"
    name="${plugin##*:}"
    cp "target/$folder/$prefix${crate//-/_}.$suffix" "$out/$name.clap"
    echo "$out/$name.clap"
done

# Workstation reads its samples from the folder next to its plugin file.
rm -rf "$out/Workstation.samples"
cp -R crates/sounder-workstation/samples "$out/Workstation.samples"

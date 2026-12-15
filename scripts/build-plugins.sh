#!/usr/bin/env bash
# Build the synth plugins of Sounder and put them as .clap files into the
# `plugins` folder next to the Sounder program of the same profile.
#
# Usage: scripts/build-plugins.sh [PROFILE]
#
# PROFILE is a Cargo profile: dev, release (the default) or dist. Sounder
# scans `target/<profile folder>/plugins` when it starts from that folder.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${1:-release}"
cd "$root"

# Each entry: the crate and the plugin file name.
plugins=("sounder-sketch:Sketch" "sounder-mono:Mono" "sounder-supernova:Supernova" "sounder-fm6:FM6" "sounder-workstation:Workstation")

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
cargo build --locked --profile "$profile" --lib "${packages[@]}"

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

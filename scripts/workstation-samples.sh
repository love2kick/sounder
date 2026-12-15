#!/usr/bin/env bash
# Make the sample set of the Workstation synth plugin again.
#
# Usage: scripts/workstation-samples.sh [DOWNLOAD_DIR]
#
# The script downloads the source files of the VSCO 2 Community Edition
# (CC0, https://github.com/sgossner/VSCO-2-CE) into DOWNLOAD_DIR (default:
# target/workstation-sources), then makes the files and the sample map in
# crates/sounder-workstation/samples. See SOURCES.md in that folder.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
downloads="${1:-$root/target/workstation-sources}"
base="https://raw.githubusercontent.com/sgossner/VSCO-2-CE/master"
cd "$root"

tool=(cargo run --quiet --release -p sounder-workstation --example make_samples --)
"${tool[@]}" --list | while IFS= read -r file; do
    target="$downloads/$file"
    if [ ! -s "$target" ]; then
        mkdir -p "$(dirname "$target")"
        curl --fail --silent --show-error --location -o "$target" "$base/$(printf '%s' "$file" | sed 's/ /%20/g; s/#/%23/g')"
    fi
done

out=crates/sounder-workstation/samples
find "$out" -name '*.wav' -delete
"${tool[@]}" "$downloads" demo/audio/drums "$out"

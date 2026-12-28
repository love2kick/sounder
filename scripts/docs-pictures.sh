#!/usr/bin/env bash
# Make the pictures of the documentation (docs/images) again.
#
# Usage: scripts/docs-pictures.sh [NAMES]
#
# NAMES are parts of picture names with commas, for example "mixer,mcp". Without
# them the script makes all pictures. The definitions are in
# src/gui/window_tests/pictures. No window opens and no sound plays: the script
# needs Linux with ALSA and a Vulkan driver (the software driver of Mesa is
# enough). SOUNDER_PICTURES_DIR=<folder> writes into another folder.
#
# scripts/docs-pictures.sh --rest FOLDER [NAMES] makes the pictures of the device
# panels and the synth pages at rest in FOLDER. Two runs of the same code give the same files: use
# them to compare two versions (diff -rq FOLDER1 FOLDER2).
set -euo pipefail

test=docs_pictures
if [ "${1:-}" = --rest ]; then
  test=rest_pictures
  mkdir -p "$2"
  SOUNDER_PICTURES_DIR="$(realpath "$2")"
  export SOUNDER_PICTURES_DIR
  shift 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# The programs of Rust stay in the home folder of the user. All other data goes
# into a home folder of its own: the pictures must not show data of the user.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
home="$root/target/docs-pictures"
mkdir -p "$home/run"
chmod 700 "$home/run"
export HOME="$home"
export XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config"
export XDG_CACHE_HOME="$home/cache" XDG_STATE_HOME="$home/state" XDG_RUNTIME_DIR="$home/run"
export PULSE_SERVER="$home/none" PIPEWIRE_REMOTE="$home/none"

SOUNDER_PICTURES="${1:-all}" cargo test --bin sounder "$test" -- --ignored --nocapture

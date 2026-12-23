#!/usr/bin/env bash
# Put Sounder into the application menu of the current user (Linux), with its
# icon and the file type .sounder. It needs no root rights.
#
# Usage: scripts/install-desktop.sh [PROGRAM]
#        scripts/install-desktop.sh --remove
#
# PROGRAM is the Sounder program file. The default is the program of the
# package, then target/release/sounder. The menu entry keeps the full path: run
# the script again after you move the program.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/sounder.desktop"
mime="$data/mime/packages/sounder.xml"
icons="$data/icons/hicolor"

# Tell the desktop about the change. Without these tools it sees it later.
refresh() {
    if [ -d "$data/applications" ] && command -v update-desktop-database >/dev/null; then
        update-desktop-database "$data/applications" || true
    fi
    if [ -d "$data/mime/packages" ] && command -v update-mime-database >/dev/null; then
        update-mime-database "$data/mime" || true
    fi
    # A new time of the folder makes an old icon cache invalid.
    if [ -d "$icons" ]; then touch "$icons"; fi
}

case "${1:-}" in
    --remove)
        rm -f "$entry" "$mime" "$icons"/*/apps/sounder.png "$icons/scalable/apps/sounder.svg"
        refresh
        echo "Removed Sounder from the application menu."
        exit
        ;;
    -*)
        echo "Usage: $0 [PROGRAM | --remove]" >&2
        exit 2
        ;;
    "")
        program="$root/sounder"
        [ -e "$program" ] || program="$root/target/release/sounder"
        ;;
    *) program="$1" ;;
esac
if [ ! -f "$program" ] || [ ! -x "$program" ]; then
    echo "No Sounder program at $program" >&2
    exit 1
fi
program="$(realpath -- "$program")"

# The quotes of the Exec key: first the rule for arguments, then the rule for texts.
exec_path="$(printf '%s' "$program" | sed -e 's/[\\"$`]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')"

mkdir -p "${entry%/*}" "${mime%/*}" "$icons/scalable/apps"
while IFS= read -r line; do
    case "$line" in
        Exec=*) printf 'Exec="%s" %%f\n' "$exec_path" ;;
        *) printf '%s\n' "$line" ;;
    esac
done <"$root/assets/linux/sounder.desktop" >"$entry"
cp "$root/assets/linux/sounder.xml" "$mime"
for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$icons/${size}x$size/apps"
    cp "$root/assets/icon/sounder-$size.png" "$icons/${size}x$size/apps/sounder.png"
done
cp "$root/assets/icon/sounder.svg" "$icons/scalable/apps/"
refresh
echo "Sounder is in the application menu: $program"

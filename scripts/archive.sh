#!/usr/bin/env bash
# Pack a package folder: a .zip file for Windows, a .tar.gz file for the other systems.
#
# Usage: scripts/archive.sh PACKAGE_DIR OS
#
# The archive is next to the folder. The last line of the output is its path.
# scripts/package.sh calls it.
set -euo pipefail

out="$(cd "$(dirname "$1")" && pwd)"
name="$(basename "$1")"
case "$2" in
    windows)
        # The Git Bash of Windows has no `zip`. The GitHub computers have 7-Zip in the
        # PATH. It is faster than Compress-Archive, and it also runs on Linux for a test.
        archive="$name.zip"
        # 7-Zip adds to a file that exists.
        rm -f "$out/$archive"
        (cd "$out" && 7z a -tzip -bso0 -bsp0 "$archive" "$name")
        ;;
    *)
        archive="$name.tar.gz"
        # Keep the user name of the build computer out of the archive.
        # The tar of macOS has other names for these options.
        owner=(--uid 0 --gid 0 --uname root --gname root)
        [[ "$(tar --version)" == *"GNU tar"* ]] && owner=(--owner=root:0 --group=root:0)
        tar -C "$out" "${owner[@]}" -czf "$out/$archive" "$name"
        ;;
esac
echo "$out/$archive"

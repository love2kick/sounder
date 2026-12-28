#!/usr/bin/env bash
# Install Sounder for the current user (Linux): a full copy of the package in the data folder
# of the user, the entry in the application menu, the icon and the file type .sounder.
# It needs no root rights. After it, the download and the extracted folder can go away.
#
# Usage: scripts/install-desktop.sh
#        scripts/install-desktop.sh --link [PROGRAM]
#        scripts/install-desktop.sh --remove
#
# Without an argument, the script copies the package to $XDG_DATA_HOME/sounder/app
# (~/.local/share/sounder/app). Run the script of a new package to update.
# --link copies nothing: the menu entry starts PROGRAM at its place. The default is the program
# of the package, then target/release/sounder. This is for developers.
# --remove removes the copy and the menu entry. The projects and the settings stay.
#
# The installation folder has one folder for each version and the link `current` to the version
# in use. A new version is complete before the link changes, in one step. A version that still
# runs stays until the next update.
set -euo pipefail

fail() {
    echo "$1" >&2
    exit 1
}

usage() {
    echo "Usage: $0 [--link [PROGRAM] | --remove]" >&2
    exit 2
}

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
data="${XDG_DATA_HOME:-${HOME:?}/.local/share}"
[[ "$data" == /?* ]] || fail "The data folder has no full path: $data"
entry="$data/applications/sounder.desktop"
mime="$data/mime/packages/sounder.xml"
icons="$data/icons/hicolor"
app="$data/sounder/app"
# The program knows an installation by this name too (src/program_folder.rs).
mark="$app/INSTALLED_BY_SOUNDER.txt"
# The list of the parts of a package (scripts/package.sh): the first line is "sounder <version>".
list=package.txt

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

# Write the menu entry for the program $1, the icons and the file type.
write_entry() {
    local exec_path line size
    # The quotes of the Exec key: first the rule for arguments, then the rule for texts.
    exec_path="$(printf '%s' "$1" | sed -e 's/[\\"$`]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')"
    mkdir -p "${entry%/*}" "${mime%/*}" "$icons/scalable/apps"
    while IFS= read -r line; do
        case "$line" in
            Exec=*) printf 'Exec="%s" %%f\n' "$exec_path" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done <"$root/assets/linux/sounder.desktop" >"$entry.new"
    mv -f "$entry.new" "$entry"
    cp "$root/assets/linux/sounder.xml" "$mime"
    for size in 16 24 32 48 64 128 256 512; do
        mkdir -p "$icons/${size}x$size/apps"
        cp "$root/assets/icon/sounder-$size.png" "$icons/${size}x$size/apps/sounder.png"
    done
    cp "$root/assets/icon/sounder.svg" "$icons/scalable/apps/"
    refresh
    echo "Sounder is in the application menu: $1"
}

# Stop if the installation folder is there but this script did not make it.
check_app() {
    if [ -L "$app" ] || { [ -e "$app" ] && [ ! -f "$mark" ]; }; then
        # An empty folder is left if the script stopped before the first file.
        rmdir "$app" 2>/dev/null ||
            fail "$app is not an installation of Sounder. The script does not change it."
    fi
}

# Two scripts must not change the installation at the same time.
lock_app() {
    exec 9>"$app/.lock"
    if command -v flock >/dev/null && ! flock -n 9; then
        fail "Another installation of Sounder runs now."
    fi
}

# Tell if a program in the folder $1 runs.
runs() {
    local programs
    # Not `readlink`: some versions stop at the first process of another user.
    programs="$(find /proc/[0-9]*/exe -maxdepth 0 -printf '%l\n' 2>/dev/null || true)"
    [[ "$programs" == *"$(realpath -- "$1")/"* ]]
}

# Delete the folder $1 of a version. It gets the name `partial` first: after a stop in the
# middle, the next run deletes the rest.
delete_version() {
    local folder="${1:?}"
    [ "${folder%/*}" = "$app" ] || fail "$folder is not a version of Sounder."
    case "${folder##*/}" in
        partial.*) ;;
        *)
            mv -T "$folder" "$app/partial.old.$$"
            folder="$app/partial.old.$$"
            ;;
    esac
    # The folders of a version are read only.
    find "$folder" -type d -exec chmod u+w {} +
    rm -rf "${folder:?}"
}

# Print the folders of the versions, also those that are not complete, each with a zero byte.
versions() {
    local folder
    for folder in "$app"/*; do
        if [ -L "$folder" ] || [ ! -d "$folder" ]; then continue; fi
        case "${folder##*/}" in
            partial.*) printf '%s\0' "$folder" ;;
            *) if [ -f "$folder/$list" ]; then printf '%s\0' "$folder"; fi ;;
        esac
    done
}

# Delete all versions but the one in use and those that run.
clean_versions() {
    local folder current
    current="$(realpath -- "$app/current" 2>/dev/null || true)"
    while IFS= read -r -d '' folder; do
        if [ "$(realpath -- "$folder")" = "$current" ]; then continue; fi
        if runs "$folder"; then
            echo "The old Sounder still runs. Its files stay until the next update: $folder"
        else
            delete_version "$folder"
        fi
    done < <(versions)
}

# The folder of a copy that is not complete.
partial=""

# Delete a copy that is not complete, for example without room on the disk.
drop_partial() {
    if [ -n "$partial" ]; then delete_version "$partial"; fi
}

# Copy the package into the installation folder and make it the version in use.
install_copy() {
    local first version name number item
    local -a items
    [ -f "$root/$list" ] ||
        fail "$root is not a package of Sounder. For a program from the source code, use --link."
    { read -r first && mapfile -t items; } <"$root/$list"
    version="${first#sounder }"
    [[ "$version" =~ ^[0-9][0-9A-Za-z.+-]*$ ]] || fail "$root/$list has no version."
    for item in sounder demo presets impulses plugins "${items[@]}"; do
        [ -e "$root/$item" ] ||
            fail "The package is not complete: $root/$item is missing. Extract it again."
    done

    check_app
    mkdir -p "$app"
    cat >"$mark" <<'END'
This folder has the program Sounder. scripts/install-desktop.sh made it.
Do not keep your files here: an update deletes the old files.
To remove Sounder, run: current/scripts/install-desktop.sh --remove
END
    lock_app
    trap drop_partial EXIT
    partial="$(mktemp -d "$app/partial.XXXXXX")"
    echo "Copying Sounder $version to $app ..."
    for item in "${items[@]}"; do
        cp -R "$root/$item" "$partial/"
    done
    # The files are on the disk before the link leads to them.
    sync -f "$partial" 2>/dev/null || true
    # Read only folders: a project of the user cannot get lost here with the next update.
    find "$partial" -mindepth 1 -type d -exec chmod a-w {} +
    name="$version" number=1
    while [ -e "$app/$name" ]; do
        number=$((number + 1))
        name="$version-$number"
    done
    mv -T "$partial" "$app/$name"
    partial=""
    chmod 555 "$app/$name"
    ln -sfn "$name" "$app/current.new"
    mv -fT "$app/current.new" "$app/current"
    write_entry "$app/current/sounder"
    clean_versions
    echo "You can delete the download and the extracted folder."
}

# Remove the installation. Files that the script did not make stay.
remove_copy() {
    local folder
    [ -e "$app" ] || [ -L "$app" ] || return 0
    check_app
    [ -e "$app" ] || return 0
    lock_app
    while IFS= read -r -d '' folder; do
        if runs "$folder"; then fail "Sounder runs. Close it, then run the script again."; fi
    done < <(versions)
    rm -f "${app:?}/current" "${app:?}/current.new"
    while IFS= read -r -d '' folder; do delete_version "$folder"; done < <(versions)
    rm -f "${app:?}/.lock"
    if [ -z "$(find "$app" -mindepth 1 ! -path "$mark" -print -quit)" ]; then
        rm -f "${mark:?}"
        rmdir "$app"
    else
        echo "Other files stay in $app"
    fi
}

case "${1:-}" in
    --remove)
        [ $# = 1 ] || usage
        remove_copy
        rm -f "${entry:?}" "${mime:?}" "${icons:?}"/*/apps/sounder.png \
            "${icons:?}/scalable/apps/sounder.svg"
        refresh
        echo "Removed Sounder. Your projects and settings stay."
        ;;
    --link)
        [ $# -le 2 ] || usage
        program="${2:-$root/sounder}"
        [ $# = 2 ] || [ -e "$program" ] || program="$root/target/release/sounder"
        if [ ! -f "$program" ] || [ ! -x "$program" ]; then
            fail "No Sounder program at $program"
        fi
        write_entry "$(realpath -- "$program")"
        ;;
    "")
        if [ -f "$mark" ] && [[ "$root" == "$(realpath -- "$app")"/* ]]; then
            # The script of the installed copy: only the menu entry can be missing.
            write_entry "$app/current/sounder"
        else
            install_copy
        fi
        ;;
    *) usage ;;
esac

#!/usr/bin/env bash
# The steps of the release workflow (.github/workflows/release.yml).
#
# Usage: scripts/release.sh check [TAG]      Check TAG and the release notes.
#        scripts/release.sh glibc DIR        Print the glibc version that the Linux package folder
#                                            in DIR needs.
#        scripts/release.sh sums DIR         Write DIR/SHA256SUMS.txt for the packages in DIR.
#        scripts/release.sh draft TAG DIR    Put the packages in DIR into a draft release.
#
# `draft` needs the program `gh` with the right to write releases. It never
# changes a published release, and it never publishes: a person does that.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)"
notes="$root/docs/release-notes/$version.md"

# Print a message and stop.
fail() {
    echo "release.sh: $1" >&2
    exit 1
}

# Stop if the tag is not the version of Cargo.toml or the version has no notes.
check() {
    local tag="$1"
    if [ -n "$tag" ] && [ "$tag" != "v$version" ]; then
        fail "the tag $tag is not v$version, the version in Cargo.toml"
    fi
    [ -s "$notes" ] || fail "no release notes: docs/release-notes/$version.md"
    echo "Version $version with release notes."
}

# Print the newest glibc symbol version of the program and the plugin files.
glibc() {
    local stages symbols needed
    stages=("$1/sounder-$version-linux-"*/)
    symbols="$(objdump -T "${stages[0]}sounder" "${stages[0]}"plugins/*.clap)"
    needed="$(grep -o 'GLIBC_[0-9.]*' <<<"$symbols" | sort -Vu | tail -n 1)"
    echo "The package needs ${needed/_/ } or later."
}

# Write the checksums. Stop if the package of a system is missing.
sums() {
    cd "$1"
    local os files=()
    for os in linux macos windows; do
        local found=("sounder-$version-$os-"*)
        [ -f "${found[0]}" ] || fail "no package for $os in $1"
        files+=("${found[@]}")
    done
    sha256sum -- "${files[@]}" >SHA256SUMS.txt
    cat SHA256SUMS.txt
}

# Make the draft release, or upload the files again to a draft that exists.
draft() {
    local tag="$1" dir="$2" state errors
    check "$tag"
    (cd "$dir" && sha256sum --check --strict SHA256SUMS.txt)
    local files=("$dir/sounder-$version-"* "$dir/SHA256SUMS.txt")
    # Not mixed with the answer: `gh` also writes notices to the standard error.
    errors="$(mktemp)"
    # shellcheck disable=SC2064 # The path of now: the variable is local.
    trap "rm -f '$errors'" EXIT
    if state="$(gh release view "$tag" --json isDraft --jq .isDraft 2>"$errors")"; then
        [ "$state" = true ] || fail "the release $tag is published: it does not change"
        # The notes stay: a person can have changed them in the draft.
        gh release upload "$tag" --clobber "${files[@]}"
    elif grep -q "release not found" "$errors"; then
        gh release create "$tag" --draft --verify-tag --title "Sounder $version" \
            --notes-file "$notes" "${files[@]}"
    else
        fail "gh cannot read the release $tag: $(cat "$errors")"
    fi
}

case "${1:-}:$#" in
    check:1) check "" ;;
    check:2) [ -n "$2" ] || fail "the tag is empty"; check "$2" ;;
    glibc:2) glibc "$2" ;;
    sums:2) sums "$2" ;;
    draft:3) draft "$2" "$3" ;;
    *) fail "usage: check [TAG] | glibc DIR | sums DIR | draft TAG DIR" ;;
esac

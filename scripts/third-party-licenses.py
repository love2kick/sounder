#!/usr/bin/env python3
"""Write the licenses of the other works in a package of Sounder.

Usage: scripts/third-party-licenses.py FOLDER [--target TRIPLE]

FOLDER gets two files:

- THIRD_PARTY_LICENSES.txt: each crate that `cargo tree` links into the
  program and the `.clap` files, with its license, its source and the license
  texts, and the origin of the fonts, sounds and icons.
- THIRD_PARTY_LICENSES_RUST.html: the licenses of the Rust standard library, from
  the Rust toolchain.

The list is for the target system TRIPLE (the default is this computer). The
script reads the sources that Cargo already downloaded. It fails if a crate has no
license data. It needs only Python 3 and the Rust toolchain.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STANDARD = ROOT / "scripts" / "licenses"
CARGO = os.environ.get("CARGO", "cargo")
# The crates of the package: the program and the plugin files (scripts/build-plugins.sh).
PACKAGED = ["sounder"] + [
    f"sounder-{synth}-clap" for synth in ("sketch", "mono", "mdrc", "supernova", "fm6", "workstation")
]
LICENSE_FILE = re.compile(r"(un)?licen[sc]e|copying|copyright|notice", re.IGNORECASE)
# License files that have another name: the default fonts of egui.
MORE_FILES = {"epaint_default_fonts": "fonts/*.txt"}
# These folders do not go into the program.
NOT_LINKED = {"tests", "examples", "benches", "docs", ".github"}
LINE = "=" * 78

OTHER_PARTS = """\
FONTS

The window uses the default fonts of egui (crate epaint_default_fonts, see
below): Ubuntu Light (Ubuntu font license), Hack (MIT and Bitstream Vera
license), Noto Emoji (SIL Open Font License 1.1) and emoji-icon-font (MIT). The
license texts are at the end of this file.

SounderSymbols.ttf in the program has the symbols of the buttons. The script
scripts/make-symbol-font.py of the Sounder repository takes their shapes from the Noto
fonts (Copyright 2013-2018 Google Inc., SIL Open Font License 1.1).

SOUNDS

The origin and the license of the sounds are in these files of the package:

- demo/SOURCES.md (the demo songs and the drum kits)
- impulses/SOURCES.md (the reverb impulses)
- plugins/Workstation.samples/SOURCES.md (the samples of Workstation)

On macOS, the folders are in Sounder.app/Contents/Resources.

ICONS

The script scripts/make-icon.py of the Sounder repository makes the program icon
from a list of shapes.

THE RUST STANDARD LIBRARY

The program and the plugin files contain the Rust standard library (MIT OR
Apache-2.0). THIRD_PARTY_LICENSES_RUST.html has its license texts and
those of the libraries in it.
"""


def output(*command: str) -> str:
    """Give the standard output of a command. A failed command stops the script."""
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout.decode()


def linked_crates(target: str) -> list[dict]:
    """Give the metadata of the crates of other authors that the package links."""
    tree = ["tree", "--locked", "--format", "{p}", "--target", target, "--prefix", "none"]
    packages = [option for name in PACKAGED for option in ("-p", name)]
    lines = output(CARGO, *tree, "--edges", "normal,no-proc-macro", *packages).splitlines()
    linked = {tuple(line.split()[:2]) for line in lines if line.strip()}
    metadata = ["metadata", "--locked", "--format-version", "1", "--filter-platform", target]
    crates = [
        crate
        for crate in json.loads(output(CARGO, *metadata))["packages"]
        if crate["source"] and (crate["name"], f"v{crate['version']}") in linked
    ]
    if not crates:
        sys.exit("cargo gave no crates")
    return sorted(crates, key=lambda crate: (crate["name"], crate["version"]))


def license_files(crate: dict) -> list[Path]:
    """Give the license files in the source folder of a crate."""
    folder = Path(crate["manifest_path"]).parent
    files = set()
    for path, folders, names in os.walk(folder):
        folders[:] = [name for name in folders if name not in NOT_LINKED]
        for name in names:
            if LICENSE_FILE.search(name) and not name.endswith((".rs", ".toml", ".py")):
                files.add(Path(path) / name)
    if crate["license_file"]:
        files.add(folder / crate["license_file"])
    return sorted(files)


def license_texts(crate: dict) -> tuple[list[str], bool]:
    """Give the license texts of a crate, and if they are the standard texts.

    A crate without a license file gets the standard texts of the licenses that
    its Cargo.toml names.
    """
    name = f"{crate['name']} {crate['version']}"
    files = license_files(crate)
    more = []
    if pattern := MORE_FILES.get(crate["name"]):
        more = sorted(Path(crate["manifest_path"]).parent.glob(pattern))
        if not more:
            sys.exit(f"{name}: no files {pattern}")
        files = [file for file in files if file not in more]
    texts = [file.read_text(encoding="utf-8", errors="replace") for file in files + more]
    if files:
        return texts, False
    if not crate["license"]:
        sys.exit(f"{name} has no license data")
    for license_id in re.split(r"\s+(?:OR|AND|WITH)\s+|[/()\s]+", crate["license"]):
        standard = STANDARD / f"{license_id}.txt"
        if standard.is_file():
            texts.append(standard.read_text(encoding="utf-8"))
        elif license_id and not more:
            sys.exit(f"{name} has no license file, and scripts/licenses has no {license_id}.txt")
    return texts, True


def report(crates: list[dict], target: str) -> str:
    """Give the text of THIRD_PARTY_LICENSES.txt."""
    numbers: dict[str, int] = {}
    texts: list[str] = []
    entries = []
    for crate in crates:
        found, standard = license_texts(crate)
        used = []
        for text in found:
            key = " ".join(text.split())
            if key not in numbers:
                texts.append("\n".join(line.rstrip() for line in text.strip().splitlines()))
                numbers[key] = len(texts)
            if numbers[key] not in used:
                used.append(numbers[key])
        entry = [f"{crate['name']} {crate['version']}"]
        entry.append(f"  License: {crate['license'] or 'see the text'}")
        if crate["authors"]:
            entry.append(f"  Authors: {', '.join(crate['authors'])}")
        entry.append(f"  Source: https://crates.io/crates/{crate['name']}/{crate['version']}")
        if crate["repository"]:
            entry.append(f"  Repository: {crate['repository']}")
        note = " (standard text: the crate has no license file)" if standard else ""
        entry.append(f"  Texts: {', '.join(f'[{number}]' for number in used)}{note}")
        entries.append("\n".join(entry))
    count = Counter(crate["license"] or "Other" for crate in crates)
    summary = "\n".join(f"{n:5}  {name}" for name, n in sorted(count.items(), key=lambda i: (-i[1], i[0])))
    notice = (ROOT / "crates/sounder-fm6/NOTICE").read_text(encoding="utf-8")
    parts = [
        "THIRD-PARTY LICENSES OF SOUNDER\n\n"
        "Sounder has its own license: see LICENSE.md. The program and the plugin files\n"
        "contain the works in this file. Each work keeps its own license.\n\n"
        f"Target system: {target}\n",
        OTHER_PARTS,
        notice,
        f"CRATES\n\n{len(crates)} Rust crates. \"Source\" has the source code of the exact version.\n"
        "The numbers in \"Texts\" name the license texts after the list.\n\n"
        f"{summary}\n\n" + "\n\n".join(entries) + "\n",
        "LICENSE TEXTS\n",
    ]
    parts += [f"[{number}]\n\n{text}\n" for number, text in enumerate(texts, 1)]
    return f"{LINE}\n".join(parts)


def main() -> None:
    """Read the arguments and write the two files."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=Path)
    parser.add_argument("--target")
    arguments = parser.parse_args()
    target = arguments.target
    if not target:
        target = re.search(r"^host: (\S+)", output("rustc", "-vV"), re.MULTILINE)[1]
    text = report(linked_crates(target), target)
    # The same line ends on each system.
    with open(arguments.folder / "THIRD_PARTY_LICENSES.txt", "w", encoding="utf-8", newline="\n") as file:
        file.write(text)
    library = Path(output("rustc", "--print", "sysroot").strip()) / "share/doc/rust/COPYRIGHT-library.html"
    if not library.is_file():
        sys.exit(f"The Rust toolchain has no file {library}")
    shutil.copyfile(library, arguments.folder / "THIRD_PARTY_LICENSES_RUST.html")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Make all files of the program icon in assets/icon from one shape list.

Usage: scripts/make-icon.py [--check]

The picture is the letter S from five clips on a dark rounded square. The
script writes the SVG file, the PNG files, the Windows .ico and the macOS
.icns. It needs only the Python standard library, and the same version of
Python writes the same bytes each time. --check writes nothing: it fails if a
file differs from the shape list.
"""

import math
import struct
import sys
import zlib
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent / "assets" / "icon"

# The canvas of the shapes in units.
CANVAS = 512
BACKGROUND = (16, 16, 480, 480, 108, "#1B2230")
CLIP_HEIGHT = 54
CLIP_RADIUS = 20
# The clips from top to bottom: left edge, right edge, top edge, color.
CLIPS = [
    (150, 402, 92, "#F08A3C"),
    (110, 206, 161, "#E8C547"),
    (150, 362, 230, "#5DBB63"),
    (306, 402, 299, "#3FB8AF"),
    (110, 362, 368, "#4A95E0"),
]

PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
# Explorer reads small pictures as bitmaps, large pictures as PNG.
ICO_BITMAPS = [16, 24, 32, 48]
ICO_PNGS = [64, 256]
# The picture types of macOS: 128, 256, 512 and the "@2x" pictures of 16, 32, 128, 256.
ICNS_TYPES = [("ic11", 32), ("ic12", 64), ("ic07", 128), ("ic13", 256), ("ic08", 256), ("ic14", 512), ("ic09", 512)]

# Small pictures with all clip edges on full pixels:
# size: (background margin and radius, clip height and radius, clip tops, pixel of each clip edge).
SMALL = {
    16: ((0, 3.5), (2, 0), [1, 4, 7, 10, 13], {110: 3, 150: 5, 206: 6, 306: 10, 362: 11, 402: 13}),
    24: ((0, 5), (3, 1), [2, 6, 10, 14, 18], {110: 5, 150: 7, 206: 10, 306: 14, 362: 17, 402: 19}),
    32: ((1, 6.5), (4, 1.3), [4, 9, 14, 19, 24], {110: 7, 150: 9, 206: 13, 306: 19, 362: 23, 402: 25}),
}

# The lines in each pixel row that measure the coverage at a rounded corner.
LINES = 16


def shapes(size):
    """Give the shapes in pixels for a picture size: x, y, width, height, radius, color."""
    if size not in SMALL:
        k = size / CANVAS
        clips = [(x, top, right - x, CLIP_HEIGHT, CLIP_RADIUS, color) for x, right, top, color in CLIPS]
        return [tuple(v * k for v in shape[:5]) + shape[5:] for shape in [BACKGROUND, *clips]]
    (margin, corner), (height, radius), tops, edges = SMALL[size]
    side = size - 2 * margin
    clips = [
        (edges[x], top, edges[right] - edges[x], height, radius, color)
        for (x, right, _, color), top in zip(CLIPS, tops)
    ]
    return [(margin, margin, side, side, corner, BACKGROUND[5]), *clips]


def coverage(shape, size, row):
    """Give the covered part (0 to 1) of each pixel in a row for one rounded rectangle."""
    x, y, width, height, radius, _ = shape
    cover = [0.0] * size
    for line in range(LINES):
        at = row + (line + 0.5) / LINES
        if not y <= at < y + height:
            continue
        inside = max(y + radius - at, at - (y + height - radius), 0.0)
        cut = radius - math.sqrt(max(radius * radius - inside * inside, 0.0))
        left, right = x + cut, x + width - cut
        for column in range(max(math.floor(left), 0), min(math.ceil(right), size)):
            cover[column] += max(min(right, column + 1) - max(left, column), 0.0) / LINES
    return cover


def render(size):
    """Draw the picture. Give the RGBA rows from top to bottom."""
    layers = [(shape, bytes.fromhex(shape[5][1:])) for shape in shapes(size)]
    rows = []
    for row in range(size):
        pixels = [(0.0, 0.0, 0.0, 0.0)] * size
        for shape, color in layers:
            for column, part in enumerate(coverage(shape, size, row)):
                if part > 0.0:
                    r, g, b, a = pixels[column]
                    alpha = part + a * (1 - part)
                    mix = [(c * part + old * a * (1 - part)) / alpha for c, old in zip(color, (r, g, b))]
                    pixels[column] = (*mix, alpha)
        rows.append(b"".join(bytes((round(r), round(g), round(b), round(a * 255))) for r, g, b, a in pixels))
    return rows


def png(rows):
    """Make a PNG file from RGBA rows."""

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", len(rows), len(rows), 8, 6, 0, 0, 0)
    data = zlib.compress(b"".join(b"\0" + row for row in rows), 9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", data) + chunk(b"IEND", b"")


def bitmap(rows):
    """Make the bitmap of an .ico entry: BGRA rows from bottom to top and an empty mask."""
    size = len(rows)
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = b"".join(
        bytes((row[i + 2], row[i + 1], row[i], row[i + 3])) for row in reversed(rows) for i in range(0, size * 4, 4)
    )
    return header + pixels + bytes((size + 31) // 32 * 4 * size)


def ico(entries):
    """Make an .ico file from pairs of a size and its data."""
    head, body = struct.pack("<HHH", 0, 1, len(entries)), b""
    start = len(head) + 16 * len(entries)
    for size, data in entries:
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), start + len(body))
        body += data
    return head + body


def icns(entries):
    """Make an .icns file from pairs of a type and its PNG data."""
    body = b"".join(kind.encode() + struct.pack(">I", len(data) + 8) + data for kind, data in entries)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def svg():
    """Make the SVG file."""
    lines = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {CANVAS} {CANVAS}">']
    for x, y, width, height, radius, color in shapes(CANVAS):
        lines.append(f'<rect x="{x:g}" y="{y:g}" width="{width:g}" height="{height:g}" rx="{radius:g}" fill="{color}"/>')
    return "\n".join([*lines, "</svg>\n"]).encode()


def main():
    """Write the files, or compare them with --check."""
    rows = {size: render(size) for size in PNG_SIZES}
    pngs = {size: png(rows[size]) for size in PNG_SIZES}
    files = {f"sounder-{size}.png": data for size, data in pngs.items()}
    files["sounder.svg"] = svg()
    files["sounder.ico"] = ico([(s, bitmap(rows[s])) for s in ICO_BITMAPS] + [(s, pngs[s]) for s in ICO_PNGS])
    files["sounder.icns"] = icns([(kind, pngs[size]) for kind, size in ICNS_TYPES])
    if sys.argv[1:] == ["--check"]:
        old = [n for n, data in files.items() if not (FOLDER / n).is_file() or (FOLDER / n).read_bytes() != data]
        sys.exit(f"not up to date: {', '.join(old)}" if old else 0)
    if sys.argv[1:]:
        sys.exit(__doc__)
    FOLDER.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (FOLDER / name).write_bytes(data)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Make assets/fonts/SounderSymbols.ttf: the symbols of the buttons and the lists.

Usage: scripts/make-symbol-font.py NOTO_FOLDER EMOJI_FILE

The fonts of egui do not have these symbols, and the fonts of a system can miss them too.
The script takes only the shapes in GLYPHS from these fonts (SIL Open Font License 1.1):

- NOTO_FOLDER: NotoSansSymbols2, NotoSansSymbols and NotoSansMath (Debian package
  fonts-noto-core, /usr/share/fonts/truetype/noto)
- EMOJI_FILE: NotoEmoji-Regular.ttf of the crate epaint_default_fonts

It needs the Python package fonttools. To add a symbol, put it into GLYPHS and run the
script. The test `each_symbol_of_the_window_has_a_glyph` finds a symbol without a shape.
"""

import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

SYMBOLS_2 = "NotoSansSymbols2-Regular.ttf"
SYMBOLS = "NotoSansSymbols-Regular.ttf"
MATH = "NotoSansMath-Regular.ttf"
EMOJI = "emoji"

# The symbols from each font.
GLYPHS = {
    SYMBOLS_2: "⏮⏵⏶⏷⏻■▣▶▷▸▼▾◀◂◆◇○◌●★☆☰⚠✎✏✓✔✕⠿⬇🗑",
    SYMBOLS: "⚙ⓘ",
    MATH: "←↑→↓↕↶↷↻⇄≡⟳",
    EMOJI: "🎲",
}
UNITS = 1000
# The line height of NotoSansSymbols2. egui takes the height of a line from its first font.
ASCENT, DESCENT = 1069, -293
OUTPUT = Path(__file__).resolve().parent.parent / "assets/fonts/SounderSymbols.ttf"


def main() -> None:
    """Read the shapes and write the font."""
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    folder, emoji = Path(sys.argv[1]), Path(sys.argv[2])
    empty = TTGlyphPen(None).glyph()
    glyphs, widths, names = {".notdef": empty}, {".notdef": (600, 0)}, {}
    for source, symbols in GLYPHS.items():
        font = TTFont(emoji if source == EMOJI else folder / source)
        shapes, known = font.getGlyphSet(), font.getBestCmap()
        scale = UNITS / font["head"].unitsPerEm
        for symbol in symbols:
            shape = shapes[known[ord(symbol)]]
            lines = DecomposingRecordingPen(shapes)
            shape.draw(lines)
            pen = TTGlyphPen(None)
            lines.replay(TransformPen(pen, (scale, 0, 0, scale, 0, 0)))
            name = f"u{ord(symbol):04X}"
            glyphs[name] = pen.glyph()
            widths[name] = (round(shape.width * scale), 0)
            names[ord(symbol)] = name
    build = FontBuilder(UNITS, isTTF=True)
    build.setupGlyphOrder(list(glyphs))
    build.setupCharacterMap(names)
    build.setupGlyf(glyphs)
    table = build.font["glyf"]
    build.setupHorizontalMetrics(
        {name: (width, getattr(table[name], "xMin", 0)) for name, (width, _) in widths.items()}
    )
    build.setupHorizontalHeader(ascent=ASCENT, descent=DESCENT)
    build.setupNameTable(
        {
            "copyright": "Copyright 2013-2018 Google Inc. All Rights Reserved. "
            "Shapes of the Noto fonts, collected for Sounder.",
            "familyName": "Sounder Symbols",
            "styleName": "Regular",
            "uniqueFontIdentifier": "SounderSymbols-Regular",
            "fullName": "Sounder Symbols",
            "psName": "SounderSymbols-Regular",
            "version": "Version 1.0",
            "licenseDescription": "This Font Software is licensed under the SIL Open Font "
            "License, Version 1.1.",
            "licenseInfoURL": "https://openfontlicense.org",
        }
    )
    build.setupOS2(sTypoAscender=ASCENT, sTypoDescender=DESCENT, usWinAscent=ASCENT, usWinDescent=-DESCENT)
    build.setupPost()
    # The same time in each run gives the same file.
    build.font["head"].created = build.font["head"].modified = 0
    build.font.recalcTimestamp = False
    build.save(OUTPUT)
    print(f"{OUTPUT}: {len(names)} symbols, {OUTPUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()

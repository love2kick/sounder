"""The drum patterns. Pad numbers are the notes of the drum machines in `sounds.py`."""
from score import note

KICK, KICK_DEEP, SNARE, SNARE_TOP, CLAP = 36, 37, 38, 40, 39
HAT, OPEN, SHAKER, RIDE = 42, 46, 50, 51
TOM_LOW, TOM_MID, TOM_HIGH = 41, 45, 48
CRASH, REVERSE, IMPACT = 49, 50, 36


def at(pad, beats, velocity, bar=0, length=0.2):
    return [note(pad, bar * 4 + b, length, velocity) for b in beats]


def kick(bars, beats=(0, 2), extra=None, velocity=118, rest=()):
    """Two layers: a punch, and a deep tone on the main beats. `extra` has more beats for a bar of a
    group of four, for example {3: [3.5]}. The beats in `rest` (from the start of the clip) stay
    empty: a fill plays there."""
    out = []
    for bar in range(bars):
        out += at(KICK, beats, velocity, bar) + at(KICK_DEEP, beats, velocity, bar)
        out += at(KICK, (extra or {}).get(bar % 4, []), velocity - 16, bar)
    return [n for n in out if not any(a <= n["start"] < b for a, b in rest)]


def snare(bars, ghosts=True, velocity=116, top=True, rest=()):
    """The big snare on 2 and 4. Soft notes before some of them keep the groove alive."""
    out = []
    for bar in range(bars):
        for beat in (1, 3):
            out += at(SNARE, [beat], velocity, bar)
            if top:
                out += at(CLAP, [beat + 0.012], velocity - 22, bar)
        if ghosts and bar % 2 == 1:
            out += at(SNARE_TOP, [2.75], 40, bar)
        if ghosts and bar % 4 == 3:
            out += at(SNARE_TOP, [3.75], 54, bar)
    return [n for n in out if not any(a <= n["start"] < b for a, b in rest)]


def hats(bars, style, rest=()):
    """`eighths`, `sixteenths` or `drive` (open hat between the beats, closed sixteenths)."""
    out = []
    for bar in range(bars):
        if style == "eighths":
            out += [note(HAT, bar * 4 + s * 0.5, 0.1, 84 if s % 2 else 54) for s in range(8)]
        elif style == "sixteenths":
            force = [84, 46, 66, 52]
            out += [note(HAT, bar * 4 + s * 0.25, 0.1, force[s % 4] + (6 if s == 10 else 0)) for s in range(16)]
        else:
            out += at(OPEN, [0.5, 1.5, 2.5, 3.5], 88, bar, 0.3)
            out += [note(HAT, bar * 4 + s * 0.25, 0.1, 62 if s % 4 == 0 else 46) for s in range(16) if s % 4 != 2]
        if style != "drive" and bar % 4 == 3:
            out += at(OPEN, [3.5], 76, bar, 0.3)
    return [n for n in out if not any(a <= n["start"] < b for a, b in rest)]


def tom_fill(size):
    """A fill that ends at the end of the bar. The times are from the start of its bar."""
    if size == "small":
        return [note(TOM_HIGH, 3, 0.2, 100), note(TOM_MID, 3.25, 0.2, 92), note(TOM_LOW, 3.5, 0.3, 112)]
    if size == "medium":
        return [note(p, 2 + i * 0.25, 0.2, v) for i, (p, v) in enumerate(
            [(TOM_HIGH, 112), (TOM_HIGH, 88), (TOM_MID, 108), (TOM_MID, 88), (TOM_LOW, 114)])] + [
            note(TOM_LOW, 3.5, 0.3, 120)]
    pads = [TOM_HIGH, TOM_HIGH, TOM_HIGH, TOM_MID, TOM_MID, TOM_MID, TOM_LOW, TOM_LOW]
    return [note(p, 2 + i * 0.25, 0.2, 100 + 3 * i - (12 if i % 2 else 0)) for i, p in enumerate(pads)]


def roll(bars, start=52, end=112, last=3.0):
    """A snare roll: quarters, then eighths, then sixteenths. It stops at the beat `last` of the last bar."""
    out, total = [], bars * 4
    beat = 0.0
    while beat < total - 4 + last:
        part = beat / total
        out.append(note(SNARE_TOP, beat, 0.1, start + (end - start) * part - (8 if beat % 0.5 else 0)))
        beat += 1.0 if part < 0.25 else (0.5 if part < 0.5 else 0.25)
    return out

"""The form and the notes of v3. The hook, the Amen and the grooves come from the clips of the project
v2 (`Material`). This module has only the notes that are new."""

# The first bar of each part.
INTRO, AMEN_IN, BUILD1, DROP_A, ANSWER, CHIP, DROP_A2, CHOIR = 1, 9, 17, 25, 33, 41, 49, 57
PIANO, HALF_AMEN, BUILD2, DROP_B, CHOPS, HALF_TIME = 65, 73, 81, 89, 97, 105
FINAL, FINAL2, OUTRO, LAST, END = 113, 121, 129, 137, 147
SECTIONS = [(INTRO, "Intro"), (BUILD1, "Build"), (DROP_A, "Drop A"), (CHIP, "Cartridge"), (DROP_A2, "Drop A2"),
            (PIANO, "Breakdown"), (BUILD2, "Build 2"), (DROP_B, "Drop B"), (HALF_TIME, "Half-time"), (FINAL, "Final"),
            (OUTRO, "Outro")]
# The last part is one tone higher: from A major to B major.
LIFT = 2

# D E C#m F#m: the chords of the hook, one bar each. The voicing of the pad and of the piano.
CHORDS = [[62, 66, 69], [64, 68, 71], [61, 64, 68], [61, 66, 69]]
ROOTS = [38, 40, 37, 42]
# The chords of the half-time part, two bars each. F# major is the dominant of the new key.
HALF_CHORDS = [[62, 66, 69], [64, 68, 71], [61, 64, 68], [61, 66, 71]]
F_SHARP = [61, 66, 70]

# Drum pads: gabber and hardcore kick, tight snare, clap, gated snare, the snare and the kick of the Amen.
GABBER, HARDCORE = 36, 37
TIGHT, CLAP, GATED = 38, 39, 40
AMEN_KICK, AMEN_SNARE = 36, 38


def note(pitch, start, length, velocity=100):
    return {"pitch": pitch, "start": round(start, 4), "length": round(length, 4), "velocity": max(1, min(127, int(velocity)))}


def move(notes, beats=0, semitones=0, gain=1.0):
    return [dict(n, start=round(n["start"] + beats, 4), pitch=n["pitch"] + semitones,
                 velocity=max(1, min(127, int(n["velocity"] * gain)))) for n in notes]


def cut(notes, first, last):
    """Remove the notes that start from beat `first` to beat `last`, and end the notes before them there."""
    return [dict(n, length=min(n["length"], first - n["start"])) if n["start"] < first < n["start"] + n["length"] else n
            for n in notes if not first <= n["start"] < last]


def stretch(notes, factor=2):
    return [dict(n, start=n["start"] * factor, length=n["length"] * factor) for n in notes]


class Material:
    """The clips of the project v2 by name."""

    def __init__(self, clips):
        self.clips = clips

    def take(self, name, first=1, bars=8, semitones=0, gain=1.0):
        """Bars of a clip, moved to the start."""
        start, end = (first - 1) * 4, (first - 1 + bars) * 4
        part = [n for n in self.clips[name] if start - 1e-6 <= n["start"] < end - 1e-6]
        return move(part, -start, semitones, gain)


# --- Piano ---

def slow_hook(material, semitones=0, gain=0.8, bars=8):
    """The first four bars of the hook at half speed: a melody of eight bars."""
    melody = stretch(material.take("hook A", 1, 4, 12 + semitones, gain))
    return [n for n in melody if n["start"] < bars * 4]


def left_hand(bars, semitones=0, velocity=58, rich=False):
    """Broken chords under the slow hook, two bars for each chord."""
    out = []
    for bar in range(bars):
        chord, root = CHORDS[(bar // 2) % 4], ROOTS[(bar // 2) % 4]
        low = root + 12 if root < 40 else root
        shape = [low, low + 7, chord[0], chord[1], chord[2], chord[1], chord[0], low + 7]
        for i, pitch in enumerate(shape):
            if rich or i % 2 == 0:
                out.append(note(pitch + semitones, bar * 4 + i * 0.5, 0.9 if rich else 1.4,
                                velocity + (8 if i == 0 else -2 * (i % 3))))
    return out


def held(chords, beats, semitones=0, velocity=90):
    return [note(p + semitones, i * beats, beats - 0.02, velocity) for i, chord in enumerate(chords) for p in chord]


# --- Low end of the half-time part ---

def half_kick():
    out = []
    for bar in range(7):
        hits = [0, 1.5] if bar % 2 == 0 else [0, 0.75, 1.5, 3.5]
        out += [note(GABBER, bar * 4 + b, 0.4, 124 if b == 0 else 108) for b in hits]
    return out


def half_bass():
    """Long notes that the wavetable moves. The last two bars climb to the dominant."""
    out = []
    for bar in range(8):
        root = [38, 40, 37, 42][bar // 2]
        out += [note(root, bar * 4 + 0.25, 1.2, 118), note(root, bar * 4 + 2, 1.2, 114),
                note(root + 12, bar * 4 + 3.25, 0.4, 104)]
        if bar % 2:
            out.append(note(root + 7, bar * 4 + 3.75, 0.2, 100))
    return cut(out, 31, 32)


def half_reese():
    return cut([note(p, i * 8 + 0.25, 7.4, 108) for i, p in enumerate([54, 56, 52, 54])], 31, 32)


# --- The chip ---

RUNS = {3: [81, 78, 74, 78], 7: [73, 76, 81, 85]}


def chip_drums(bars):
    """Kick, snare and hat of the chip: the kick in quarters, the snare on 2 and 4."""
    kick, snare, hat = [], [], []
    for bar in range(bars):
        at, turn = bar * 4, bar % 4 == 3
        kick += [note(36, at + b, 0.2, 116) for b in ((0, 1, 2, 3) if not turn else (0, 1, 1.75, 2.5))]
        snare += [note(60, at + b, 0.2, 114) for b in (1, 3)]
        if turn:
            snare += [note(60, at + 3 + i * 0.25, 0.12, 90 + 8 * i) for i in range(1, 4)]
        hat += [note(60, at + s * 0.25, 0.1, 92 if s % 4 == 2 else 60) for s in range(16) if s % 4]
    return kick, snare, hat


def chip_chords(bars, semitones=0, velocity=94, gate=((0, 1.4), (1.5, 1.4), (3, 0.95))):
    """Held chords for the pitch table: the chip plays one key in each frame."""
    out = []
    for bar in range(bars):
        chord = CHORDS[bar % 4]
        out += [note(p + semitones, bar * 4 + at, length, velocity) for at, length in gate for p in chord + [chord[0] + 12]]
    return out


def chip_bass(bars):
    out = []
    for bar in range(bars):
        root = ROOTS[bar % 4]
        for step, jump in ((0, 0), (2, 12), (3, 0), (6, 12), (8, 0), (10, 12), (11, 0), (14, 12), (15, 7)):
            out.append(note(root + jump, bar * 4 + step * 0.25, 0.2, 110 if step % 4 == 0 else 98))
    return out


def answers(material, semitones=0, octave=0):
    """The chip answers the hook: bars 3, 4, 7 and 8 of the phrase, with the ornaments of the FM chip."""
    return [n for n in material.take("chip B", 1, 8, semitones + 12 * octave) if n["start"] % 16 >= 8]


def calls(notes, landing):
    """The bars 1, 2, 5 and 6 of a phrase: the part that asks. It lands on the first beat of the answer.

    `landing` is the length of the last note in beats. Without this note the lead stops in the middle of its line."""
    return [n for n in notes if n["start"] % 16 < 8] + [dict(n, length=landing) for n in notes if n["start"] % 16 == 8]


# --- The robot ---

# The pads of the words and the vowels (positions in the table "Vowels AEIOU").
CHECK, WORD, UP, LETS_GO = 36, 37, 38, 39
VOWEL = {"a": 3, "e": 33, "i": 64, "o": 95, "u": 124}
# The chords of the choir. The top voice is a new melody over the hook.
CHOIR_CHORDS = [[54, 57, 62, 69], [56, 59, 64, 71], [56, 61, 64, 68], [54, 61, 66, 69],
                [57, 62, 66, 74], [59, 64, 68, 76], [56, 61, 64, 73], [57, 61, 66, 73]]


def choir(bars=8, semitones=0):
    """Give the carrier chords and the vowels. A vowel has a low tone: its many overtones open all bands."""
    carrier = held(CHOIR_CHORDS[:bars], 4, semitones)
    vowels = []
    for bar in range(bars):
        text = "aoe" if bar % 2 == 0 else "oai"
        for letter, at, length in zip(text, (0, 1.5, 2.5), (1.4, 0.9, 1.4)):
            vowels.append(note(ROOTS[bar % 4] + semitones, bar * 4 + at, length, VOWEL[letter]))
    return carrier, vowels


def chops(bars=8):
    """The words "word up" cut into sixteenths, in the second bar of each pair."""
    out = []
    for bar in range(0, bars, 2):
        figure = [(4.5, WORD), (5.25, WORD), (6, UP), (6.75, WORD), (7.25, UP)]
        if bar % 4 == 2:
            figure = [(4.5, WORD), (4.75, WORD), (5, WORD), (5.5, UP), (6.25, WORD), (6.5, UP), (7, UP), (7.25, UP), (7.5, UP)]
        out += [note(pad, bar * 4 + at, 0.24, 118) for at, pad in figure]
    return out

"""The composition of version 4: the form, the harmony, the riff and the patterns. No sound here.

All music is in F minor. A note is a dict of `notes_write`, all times are in beats from the start of
the clip. The riff, the rolling bass and the metal line come from version 3.
"""
TEMPO = 140
BARS = 104

# The first bar of each part.
INTRO, PULSE, BUILD, DROP_A, DROP_A2, MACHINE, BREAK, RISE, DROP_B, DROP_B2, PEAK, STRIP, END = (
    1, 9, 17, 25, 33, 41, 49, 57, 65, 73, 81, 89, 97)
SECTIONS = [(INTRO, "Intro"), (PULSE, "Pulse"), (BUILD, "Build"), (DROP_A, "Drop A1"), (DROP_A2, "Drop A2"),
            (MACHINE, "Machine"), (BREAK, "Break"), (RISE, "Rise"), (DROP_B, "Drop B1"), (DROP_B2, "Drop B2"),
            (PEAK, "Peak"), (STRIP, "Strip"), (END, "End")]

# Each chord: the bass note and three voices.
CHORDS = {"Fm": (41, [65, 68, 72]), "Db": (37, [61, 65, 68]), "Eb": (39, [63, 67, 70]),
          "Bbm": (34, [65, 70, 73]), "C": (36, [64, 67, 72])}
# A is the harmony of version 3. B goes down to Bbm, and the E of the C chord pulls back to F.
A = ["Fm", "Fm", "Db", "Eb"]
B = ["Fm", "Db", "Bbm", "C"]


def note(pitch, start, length, velocity=100):
    return {"pitch": pitch, "start": round(start, 4), "length": round(length, 4), "velocity": max(1, min(127, round(velocity)))}


def later(notes, bars):
    """Move notes by a number of bars."""
    return [dict(n, start=round(n["start"] + bars * 4, 4)) for n in notes]


def without(notes, start, end):
    """Take out the notes that start in a range of beats: a hole."""
    return [n for n in notes if not start <= n["start"] < end]


# --- The signal: the title in Morse code ---

MORSE = {"A": ".-", "D": "-..", "E": ".", "G": "--.", "I": "..", "L": ".-..", "N": "-.", "S": "..."}


def morse(word, pitch, velocity=100, step=0.25):
    """A word in Morse code. A dot is a sixteenth, a dash is three. "DEAD" fills 2 bars, "SIGNAL" 4."""
    out, at = [], 0
    for letter in word:
        for mark in MORSE[letter]:
            length = 3 if mark == "-" else 1
            out.append(note(pitch, at * step, length * step * 0.92, velocity))
            at += length + 1
        at += 2
    return out


def dead_signal(pitch, velocity=100):
    """8 bars: DEAD, DEAD, SIGNAL."""
    return morse("DEAD", pitch, velocity) + later(morse("DEAD", pitch, velocity), 2) + later(
        morse("SIGNAL", pitch, velocity), 4)


# --- The riff ---

RIFF_A = [
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (72, 2, .75), (70, 3, .5), (68, 3.5, .5)],
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (75, 2, .75), (72, 3, .5), (68, 3.5, .5)],
    [(73, 0, .5), (73, .75, .25), (72, 1.5, .5), (68, 2, .75), (65, 3, .5), (68, 3.5, .5)],
    [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (72, 2, 1.0), (67, 3.25, .25), (68, 3.5, .5)],
]
# The end of a phrase leaves room for an answer, or climbs in sixteenths.
REST_END = [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (70, 2, .5)]
CLIMB_END = [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (67, 2, .22), (70, 2.25, .22), (72, 2.5, .22), (75, 2.75, .22),
             (70, 3, .22), (75, 3.25, .22), (79, 3.5, .45)]
# The same rhythm on the harmony B: it starts high and falls, then the C chord climbs.
RIFF_B = [
    [(77, 0, .5), (77, .75, .25), (75, 1.5, .5), (72, 2, .75), (68, 3, .5), (72, 3.5, .5)],
    [(73, 0, .5), (73, .75, .25), (72, 1.5, .5), (68, 2, .75), (65, 3, .5), (68, 3.5, .5)],
    [(70, 0, .5), (70, .75, .25), (73, 1.5, .5), (77, 2, .75), (75, 3, .5), (73, 3.5, .5)],
    [(72, 0, .5), (72, .75, .25), (76, 1.5, .5), (79, 2, 1.0), (76, 3.25, .25), (72, 3.5, .5)],
]
B_END = [(72, 0, .5), (72, .75, .25), (76, 1.5, .5), (79, 2, .22), (76, 2.25, .22), (72, 2.5, .22), (76, 2.75, .22),
         (79, 3, .22), (82, 3.25, .22), (84, 3.5, .45)]


def line(bars, octave=0, velocity=112):
    """A list of bars as notes. The first note of a bar is the strongest."""
    return [note(p + 12 * octave, b * 4 + at, length, velocity if at == 0 else velocity - (14 if length < 0.3 else 6))
            for b, bar in enumerate(bars) for p, at, length in bar]


def slow(bars, velocity=96):
    """The riff in half time: the lonely version of the break. One bar becomes two."""
    return [note(p, b * 8 + at * 2, length * 1.9, velocity) for b, bar in enumerate(bars) for p, at, length in bar]


def long_line():
    """A counter melody of long notes over the riff A, for the peak."""
    steps = [(84, 0, 4), (80, 4, 2), (82, 6, 2), (80, 8, 4), (79, 12, 2), (82, 14, 2),
             (84, 16, 3), (87, 19, 1), (84, 20, 4), (85, 24, 2), (84, 26, 2), (82, 28, 2), (87, 30, 2)]
    return [note(p, at, length * 0.97, 104) for p, at, length in steps]


# --- Chords ---

def pad(chords, bars_each=1, velocity=85):
    return [note(p - 12, i * 4 * bars_each, 4 * bars_each, velocity) for i, c in enumerate(chords) for p in CHORDS[c][1]]


def carrier(chords, bars_each=1):
    """The chord that the robot sings: a power chord and the third."""
    out = []
    for i, name in enumerate(chords):
        root, tones = CHORDS[name]
        out += [note(p, i * 4 * bars_each, 4 * bars_each - 0.02, 100) for p in [root + 12, root + 19] + tones]
    return out


def bells(chords, bars_each=1):
    return [note(CHORDS[c][1][(i + k) % 3] + 12, (i * bars_each + k) * 4 + at, 1.5, v)
            for i, c in enumerate(chords) for k in range(bars_each) for at, v in ((0, 92), (2.5, 74))]


def stabs(chords, busy=False):
    """FM metal: the third and the fifth between the notes of the riff."""
    out = []
    for i, name in enumerate(chords):
        _, third, fifth = CHORDS[name][1]
        out += [note(third + 12, i * 4 + 1.25, 0.2, 108), note(fifth + 12, i * 4 + 2.75, 0.2, 92)]
        if busy and i % 2:
            out += [note(third + 12, i * 4 + 3.25, 0.12, 84), note(fifth + 12, i * 4 + 3.75, 0.12, 100)]
    return out


def answer(chords):
    """Metal keys: they answer in the rest at the end of each fourth bar."""
    out = []
    for i, name in enumerate(chords):
        if i % 4 == 3:
            tones = CHORDS[name][1]
            out += [note(p, i * 4 + at, 0.3, v) for at, v in ((2.75, 100), (3.0, 84), (3.5, 112)) for p in tones]
    return out


def offbeats(chords):
    return [note(p, i * 4 + at + 0.5, 0.3, 104 if at % 2 else 88) for i, c in enumerate(chords) for at in range(4)
            for p in CHORDS[c][1]]


# --- Basses ---

def roll(chords, run=True):
    """The bass of version 3: root, octave, root in the sixteenths after each kick. A run ends each fourth bar."""
    out = []
    for i, name in enumerate(chords):
        root = CHORDS[name][0]
        for q in range(4):
            t = i * 4 + q
            out += [note(root, t + .25, .2, 95), note(root + 12, t + .5, .2, 118), note(root, t + .75, .2, 100)]
        if run and i % 4 == 3:
            tail = (7, 9, 12) if name == "Eb" else (4, 7, 12)
            out[-3:] = [note(root + p, i * 4 + 3.25 + k * .25, .2, 110 + 5 * k) for k, p in enumerate(tail)]
    return out


def call(chords):
    """Two bars play, two bars leave the room to the robot."""
    out = []
    for i, name in enumerate(chords):
        root = CHORDS[name][0]
        if i % 2 == 0:
            for q in range(4):
                out += [note(root, i * 4 + q + .5, .2, 110), note(root, i * 4 + q + .75, .2, 92)]
        else:
            out += [note(root + 12, i * 4 + .5, .2, 112), note(root + 12, i * 4 + .75, .2, 90), note(root, i * 4 + 2.5, 1.2, 104)]
    return out


def lurch(chords):
    """The bass of the broken beat: long notes that lean on the kick, and jumps."""
    out = []
    for i, name in enumerate(chords):
        root = CHORDS[name][0]
        out += [note(root, i * 4 + .2, .5, 118), note(root + 12, i * 4 + 1.0, .4, 104), note(root, i * 4 + 1.7, .75, 116)]
        if i % 2 == 0:
            out += [note(root, i * 4 + 2.7, .5, 108), note(root + 12, i * 4 + 3.5, .4, 112)]
        else:
            fifth = 7
            out += [note(root + 12, i * 4 + 2.75, .2, 104), note(root + fifth, i * 4 + 3.0, .2, 108),
                    note(root + 12, i * 4 + 3.5, .2, 114), note(root, i * 4 + 3.75, .2, 100)]
    return out


def half_roll(chords):
    """The first half of the bar for bass 1: the reese answers in the second half."""
    return [n for n in roll(chords, run=False) if n["start"] % 4 < 2.5]


def reese(chords):
    out = []
    for i, name in enumerate(chords):
        root, tones = CHORDS[name]
        root += 12
        third = tones[1] - tones[0] if name in ("Fm", "Db", "Eb", "C") else 3
        t = i * 4
        if i % 2 == 0:
            out += [note(root, t + 2.5, .45, 115), note(root + third, t + 3, .25, 105), note(root, t + 3.5, .45, 110)]
        else:
            out += [note(root + 7, t + 2.5, .25, 110), note(root + 7, t + 2.75, .2, 96), note(root + third, t + 3, .45, 110),
                    note(root, t + 3.5, .45, 115)]
    return out


def growl(chords):
    """The reese as the voice of the broken beat: two long calls and a stutter."""
    out = []
    for i, name in enumerate(chords):
        root = CHORDS[name][0] + 12
        t = i * 4
        if i % 2 == 0:
            out += [note(root, t + .25, 1.2, 116), note(root + 7, t + 2.75, .22, 100), note(root + 12, t + 3, .7, 112)]
        else:
            out += [note(root + 12, t + .25, .22, 108), note(root + 7, t + .5, .22, 100), note(root, t + 1, .4, 112)]
            out += [note(root, t + 2.5 + k * .25, .14, 90 + 5 * k) for k in range(5)]
    return out


def held(roots, velocity=100):
    """One held key for each bar: the sequencer of the acid line plays its steps on it."""
    return [note(root, i * 4, 3.95, velocity) for i, root in enumerate(roots)]

"""The composition: the form, the chords, the melodies and the patterns. No sound here.

All music is written in D minor. The part after the chiptune is one tone higher (E minor):
`UP` moves it. A note is a dict of `notes_write`, all times are in beats.
"""
import random

TEMPO = 108
BARS = 96
UP = 2  # The key change of the last part, in semitones.

# The first bar of each part.
INTRO, THEME, LIFT, HOOK, BREAK, CHIP, RETURN, OUTRO = 1, 9, 25, 33, 49, 57, 73, 89
SECTIONS = [(INTRO, "Intro"), (THEME, "Theme"), (LIFT, "Lift"), (HOOK, "Hook"), (BREAK, "Break"),
            (CHIP, "Cartridge"), (RETURN, "Return"), (OUTRO, "Outro")]

# Each chord: the bass note and four voices for pads and keys. The voices move by small steps.
CHORDS = {
    "Dm9": (38, [53, 60, 64, 69]), "Bbmaj7": (34, [53, 58, 62, 69]), "Gm9": (31, [55, 58, 65, 69]),
    "Cadd9": (36, [55, 60, 62, 67]), "C/E": (40, [55, 60, 64, 67]),
    "Gm7": (31, [58, 62, 65, 67]), "Am7": (33, [57, 60, 64, 67]),
    "C": (36, [60, 64, 67, 72]), "Dm7": (38, [60, 65, 69, 74]), "Em7b5": (40, [62, 67, 70, 76]),
    "Asus4": (33, [62, 64, 69, 74]), "A7": (33, [61, 64, 67, 73]),
    "Dm": (38, [57, 62, 65, 69]), "F/C": (36, [57, 60, 65, 69]), "Bb": (34, [58, 62, 65, 69]),
    "Cg": (36, [55, 60, 64, 67]), "Gm7h": (31, [58, 62, 65, 67]), "Dm/F": (29, [57, 62, 65, 69]),
    "Asus": (33, [57, 62, 64, 69]), "A": (33, [57, 61, 64, 67]),
    "Bsus": (35, [59, 64, 66, 71]), "B7": (35, [57, 63, 66, 71]),
}

# One entry is (chord, beats).
THEME_CHORDS = [("Dm9", 8), ("Bbmaj7", 8), ("Gm9", 8), ("Cadd9", 4), ("C/E", 4)]
# The bass climbs the scale from G to E, then the dominant.
LIFT_CHORDS = [("Gm7", 4), ("Am7", 4), ("Bb", 4), ("C", 4), ("Dm7", 4), ("Em7b5", 4), ("Asus4", 4), ("A7", 4)]
HOOK_CHORDS = [("Dm", 4), ("F/C", 4), ("Bb", 4), ("Cg", 4), ("Gm7h", 4), ("Dm/F", 4), ("Bb", 4), ("Asus", 2), ("A", 2)]
BREAK_CHORDS = [("Dm9", 8), ("Bbmaj7", 8), ("Gm9", 8), ("Asus4", 8)]
# The second half of the chiptune turns to B7, the dominant of the new key.
CHIP_TURN = HOOK_CHORDS[:4] + [("Gm7h", 4), ("Am7", 4), ("Bsus", 4), ("B7", 4)]
OUTRO_CHORDS = [("Dm9", 8), ("Bbmaj7", 8), ("Gm9", 8), ("Dm9", 8)]

# --- Melodies: a list of bars, a note is (beat in the bar, pitch, beats). ---

# The hook: a leap of an octave over the chord, then steps down. Bars 3 and 5 repeat the idea
# on other chords, bar 5 is the top, bar 8 has the leading tone C#.
HOOK_LINE = [
    [(0, 69, .5), (.5, 74, .5), (1, 81, 1.5), (2.5, 79, .5), (3, 77, 1)],
    [(0, 79, 1.5), (1.5, 77, .5), (2, 72, 1.75)],
    [(0, 65, .5), (.5, 70, .5), (1, 77, 1.5), (2.5, 76, .5), (3, 74, 1)],
    [(0, 76, 1.5), (1.5, 74, .5), (2, 67, 1.75)],
    [(0, 70, .5), (.5, 74, .5), (1, 82, 1.5), (2.5, 81, .5), (3, 79, 1)],
    [(0, 81, 1.5), (1.5, 79, .5), (2, 77, 1), (3, 74, 1)],
    [(0, 74, .5), (.5, 77, .5), (1, 81, 1), (2, 79, .5), (2.5, 77, .5), (3, 76, .5), (3.5, 74, .5)],
    [(0, 76, 1.5), (1.5, 74, .5), (2, 73, 1.75)],
]
# The second time ends higher.
HOOK_END = [
    [(0, 77, .5), (.5, 79, .5), (1, 81, 1), (2, 82, 1), (3, 81, .5), (3.5, 79, .5)],
    [(0, 76, 1), (1, 74, 1), (2, 73, .5), (2.5, 76, .5), (3, 81, .9)],
]
# A second voice under the hook: thirds and sixths, chord tones on the long notes.
HARMONY_LINE = [
    [(1, 77, 1.5), (2.5, 76, .5), (3, 74, 1)],
    [(0, 72, 1.5), (1.5, 72, .5), (2, 69, 1.75)],
    [(1, 74, 1.5), (2.5, 72, .5), (3, 70, 1)],
    [(0, 72, 1.5), (1.5, 67, .5), (2, 64, 1.75)],
    [(1, 79, 1.5), (2.5, 77, .5), (3, 74, 1)],
    [(0, 77, 1.5), (1.5, 74, .5), (2, 74, 1), (3, 69, 1)],
    [(1, 77, 1), (2, 74, .5), (2.5, 74, .5), (3, 72, .5), (3.5, 70, .5)],
    [(0, 74, 2), (2, 69, 1.75)],
]
# The theme: the same falling steps, slow and low, each two bars a third lower.
THEME_LINE = [
    [(0, 76, 1.5), (1.5, 74, 1.5), (3, 69, 1)], [(0, 69, 1.5), (2, 72, 1), (3, 74, 1)],
    [(0, 74, 1.5), (1.5, 72, 1.5), (3, 65, 1)], [(0, 65, 1.5), (2, 69, 1), (3, 72, 1)],
    [(0, 70, 1.5), (1.5, 69, 1.5), (3, 62, 1)], [(0, 62, 1.5), (2, 65, 1), (3, 69, 1)],
    [(0, 67, 1.5), (1.5, 72, 1.5), (3, 74, 1)], [(0, 76, 2.5), (3, 74, 1)],
]
LIFT_LINE = [
    [(0, 74, 3), (3, 77, 1)], [(0, 76, 3), (3, 79, 1)], [(0, 77, 2), (2, 74, 2)], [(0, 76, 2), (2, 79, 2)],
    [(0, 81, 1.5), (1.5, 79, .5), (2, 77, 2)], [(0, 82, 1.5), (1.5, 81, .5), (2, 79, 2)],
    [(0, 81, 3), (3, 74, 1)], [(0, 76, 1.5), (1.5, 73, .5), (2, 69, 1.5)],
]


def beat_at(bar):
    """The beat of the song at the start of a bar. Bars start at 1 and can have a fraction."""
    return (bar - 1) * 4.0


def note(pitch, start, length, velocity=96):
    return {"pitch": int(pitch), "start": round(max(0.0, start), 4), "length": round(length, 4),
            "velocity": max(1, min(127, int(round(velocity))))}


def move(notes, beats=0.0, semitones=0, gain=1.0):
    """A copy of the notes, later, higher or softer."""
    return [note(n["pitch"] + semitones, n["start"] + beats, n["length"], n["velocity"] * gain) for n in notes]


def cut(notes, first, last):
    """The notes that start in the beats from `first` to `last`, with times from `first`."""
    return [note(n["pitch"], n["start"] - first, n["length"], n["velocity"])
            for n in notes if first <= n["start"] < last]


def human(notes, seed, beats=0.014, velocity=5, late=0.0):
    """Small differences of time and force, as a player makes them. The seed keeps them the same."""
    rng = random.Random(seed)
    return [note(n["pitch"], n["start"] + late + rng.uniform(-beats, beats), n["length"],
                 n["velocity"] + rng.uniform(-velocity, velocity)) for n in notes]


def line(bars, velocity=100, legato=0.0):
    """The notes of a melody. The first note of each bar and long notes are louder. `legato` makes
    a note longer than the start of the next one: a synth with glide then slides."""
    out = []
    for number, bar in enumerate(bars):
        for beat, pitch, length in bar:
            force = velocity + (6 if length >= 1.5 else 0) - (8 if beat % 1 else 0)
            out.append(note(pitch, number * 4 + beat, length + legato, force))
    return out


def spans(chords):
    """(name, start, beats) for each chord."""
    start = 0.0
    for name, beats in chords:
        yield name, start, beats
        start += beats


def chord_at(chords, beat):
    """The bass note and the voices of the chord that sounds at a beat. The list repeats."""
    beat %= sum(b for _, b in chords)
    for name, start, beats in spans(chords):
        if start <= beat < start + beats:
            return CHORDS[name]
    raise ValueError(beat)


def held(chords, velocity=84, voices=None, gap=0.05, octave=0):
    """Long chords for pads. `voices` picks some of the four voices."""
    out = []
    for name, start, beats in spans(chords):
        tones = CHORDS[name][1]
        out += [note(tones[v] + 12 * octave, start, beats - gap, velocity) for v in voices or range(4)]
    return out


def stabs(chords, beats, bars, velocity=100, length=0.3):
    """Short chords. `beats` has one list of times for each bar and repeats."""
    out = []
    for bar in range(bars):
        for beat in beats[bar % len(beats)]:
            tones = chord_at(chords, bar * 4 + beat)[1]
            out += [note(p, bar * 4 + beat, length, velocity + (6 if beat % 1 == 0 else 0)) for p in tones]
    return out


def broken_keys(chords, bars, velocity=78):
    """An electric piano: the chord on beat 1, soft answers later in the bar."""
    out = []
    for bar in range(bars):
        tones = chord_at(chords, bar * 4)[1]
        if bar % 2 == 0:
            out += [note(p, bar * 4 + i * 0.012, 2.4, velocity - 3 * i) for i, p in enumerate(tones)]
            out += [note(p, bar * 4 + 2.5, 1.2, velocity - 14) for p in tones[1:]]
        else:
            out += [note(p, bar * 4 + 0.5 + i * 0.01, 1.4, velocity - 10) for i, p in enumerate(tones[1:])]
            out.append(note(tones[3] + 12, bar * 4 + 3, 0.8, velocity - 6))
    return out


# --- Bass ---

def bass_eighths(chords, bars, velocity=104, octave_on=(7,)):
    """Eighth notes on the root. Some steps go up an octave."""
    out = []
    for step in range(bars * 8):
        beat = step * 0.5
        jump = 12 if step % 8 in octave_on else 0
        accent = 0 if step % 2 == 0 else 8
        out.append(note(chord_at(chords, beat)[0] + jump, beat, 0.4 if step % 2 else 0.3, velocity + accent - 8))
    return out


def bass_rolling(chords, bars, velocity=104, fills=True):
    """The rolling bass: three sixteenths after each beat, the kick has the beat. The last one jumps an
    octave in some places. Each eighth bar ends with a run into the next chord."""
    out = []
    for bar in range(bars):
        for step in range(16):
            beat = bar * 4 + step * 0.25
            if step % 4 == 0 and step != 0:
                continue
            root = chord_at(chords, beat)[0]
            jump = 12 if step in (6, 11, 14) else 0
            force = velocity + {0: 6, 2: 4}.get(step % 4, -8)
            out.append(note(root + jump, beat, 0.21, force))
        if fills and bar % 8 == 7:
            out = [n for n in out if n["start"] < bar * 4 + 3]
            root, target = chord_at(chords, bar * 4 + 3)[0], chord_at(chords, (bar + 1) * 4)[0]
            run = [root + 12, root + 7, target + 12, target + 11]
            out += [note(p, bar * 4 + 3 + i * 0.25, 0.22, velocity + 4) for i, p in enumerate(run)]
    return out

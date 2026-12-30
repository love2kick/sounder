"""The beats of version 4. The times are in beats from the start of the clip."""
from v4_score import note, without

# The kick drums: distorted (drop B), folded (drop A) and industrial (the parts before the drops).
GABBER, FOLD, RAW = 36, 37, 38
RIM, SNARE, CLAP, NOISE, TOM_RAW, TOM_LOW, TOM_MID = 37, 38, 39, 40, 41, 43, 48
CLOSED, PEDAL, METAL, OPEN, BURST, SHAKER, RIDE = 42, 44, 45, 46, 47, 50, 51
GONG, IMPACT, DOWNER, CHINA, RISE, CRASH, REVERSE = 36, 37, 40, 41, 48, 49, 50


# --- Kick ---

def four(bars, pitch, velocity=127):
    return [note(pitch, b * 4 + q, .4, velocity) for b in range(bars) for q in range(4)]


def drive(bars, pitch, gallop=False):
    """Four on the floor with a pickup before each fourth bar. The last bar stops after two beats."""
    out = four(bars, pitch)
    for b in range(bars):
        if b % 4 == 3:
            out.append(note(pitch, b * 4 + 3.75, .2, 100))
        if gallop and b % 2 == 1:
            out += [note(pitch, b * 4 + 1.75, .2, 98), note(pitch, b * 4 + 2.75, .2, 92)]
    return without(out, bars * 4 - 2, bars * 4)


BROKEN = [[(0, 127), (.75, 108), (1.5, 120), (2.5, 112)], [(0, 127), (.75, 108), (1.5, 120), (2.25, 104), (3.25, 114)]]


def broken(bars, pitch):
    """The broken beat of drop B1: the snare is on the third beat only."""
    out = [note(pitch, b * 4 + at, .3, v) for b in range(bars) for at, v in BROKEN[b % 2]]
    return without(out, bars * 4 - 2, bars * 4)


def heartbeat(bars, pitch):
    """Far hits before the beat starts: one, then two, then four in a bar."""
    out = []
    for b in range(bars):
        beats = (0,) if b < bars // 2 else (0, 2)
        out += [note(pitch, b * 4 + at, .4, 100) for at in beats]
    return out


def speed_up(bars, pitch):
    """Quarters, then eighths, then sixteenths. The last half bar is empty."""
    out = four(bars - 2, pitch, 112)
    start = (bars - 2) * 4
    out += [note(pitch, start + i * .5, .3, 98 + i * 3) for i in range(8)]
    out += [note(pitch, start + 4 + i * .25, .2, 88 + i * 4) for i in range(8)]
    return out


# --- Snare ---

def backbeat(bars, ghosts=0, noise=True):
    out = []
    for b in range(bars):
        t = b * 4
        for at in (1, 3):
            out += [note(SNARE, t + at, .3, 122), note(CLAP, t + at, .3, 104)]
        out += [note(RIM, t + 1.75, .1, 58), note(RIM, t + 3.25, .1, 50)]
        if ghosts > 0:
            out += [note(RIM, t + .75, .1, 48), note(RIM, t + 2.5, .1, 62)]
        if ghosts > 1:
            out += [note(SNARE, t + 2.25, .1, 44), note(RIM, t + 3.75, .1, 66)]
        if noise and b % 2:
            out.append(note(NOISE, t + 3.5, .2, 88))
    return out


def half_time(bars):
    """One heavy snare in each bar, with small hits around it."""
    out = []
    for b in range(bars):
        t = b * 4
        out += [note(SNARE, t + 2, .4, 127), note(CLAP, t + 2, .4, 118), note(NOISE, t + 2, .3, 96)]
        out += [note(RIM, t + 1.25, .1, 60), note(RIM, t + 2.75, .1, 54), note(RIM, t + 3.5, .1, 70)]
        if b % 2:
            out += [note(SNARE, t + 3.75, .1, 72), note(TOM_RAW, t + 3.0, .3, 92)]
        if b % 4 == 3:
            out += [note(TOM_LOW, t + 3.25, .2, 96)]
    return out


def roll(bars):
    """Eighths, sixteenths, then thirty-seconds that get louder. The last half bar is empty."""
    out, end = [], bars * 4 - 2
    at = 0.0
    while at < end - 1e-6:
        done = at / end
        out.append(note(SNARE, at, .08, 34 + 78 * done))
        at += .5 if done < .4 else .25 if done < .8 else .125
    return out


def fill(kind):
    """One bar for the end of 8 bars. It takes the place of the normal bar."""
    head = [note(SNARE, 1, .3, 122), note(CLAP, 1, .3, 104)]
    if kind == "toms":
        pitches = [TOM_MID, TOM_MID, TOM_LOW, TOM_LOW, TOM_RAW, TOM_RAW, TOM_RAW, TOM_RAW]
        return head + [note(p, 2 + i * .25, .2, 88 + i * 5) for i, p in enumerate(pitches)]
    if kind == "rush":
        return head + [note(SNARE, 2 + i * .25, .1, 74 + i * 7) for i in range(4)] + [
            note(SNARE, 3 + i * .125, .06, 80 + i * 6) for i in range(8)]
    # "gap": one hit, then room for the robot or the signal.
    return head + [note(SNARE, 2, .3, 124), note(NOISE, 2, .4, 110)]


# --- Hats and metal ---

ACCENT = [58, 40, 100, 52, 62, 38, 104, 60, 56, 44, 98, 50, 64, 40, 106, 70]
METAL_LINE = [(.75, 92), (1.75, 72), (2.5, 100), (3.75, 82), (4.75, 92), (5.5, 76), (6.25, 62), (7.5, 104)]


def ticks(bars):
    """A pedal hat on the beat and a quiet one between: the clock of the intro."""
    return [n for b in range(bars) for q in range(4) for n in (
        note(PEDAL, b * 4 + q, .1, 84 if q == 0 else 66), note(CLOSED, b * 4 + q + .5, .1, 58 + 6 * (q % 2)))]


def hats(bars, opened=False, ride=False, metal=True, shaker=False):
    out = []
    for b in range(bars):
        for s in range(16):
            at, strong = b * 4 + s * .25, s % 4 == 2
            if opened and strong:
                out.append(note(OPEN, at, .2, 104 if s % 8 == 6 else 94))
            elif s % 4 != 0 or not ride:
                out.append(note(CLOSED, at, .06, ACCENT[s]))
            if shaker and s % 2:
                out.append(note(SHAKER, at, .1, 60 + (s % 3) * 14))
        if ride:
            out += [note(RIDE, b * 4 + q, .2, 82 if q % 2 else 104) for q in range(4)]
        if metal:
            out += [note(METAL, b * 4 + at - b % 2 * 4, .1, v) for at, v in METAL_LINE if b % 2 * 4 <= at < b % 2 * 4 + 4]
        if b % 4 == 3:
            out.append(note(BURST, b * 4 + 3.5, .2, 96))
    return out


def machine_hats(bars):
    """Metal in groups of three sixteenths against the four of the kick."""
    out = []
    for b in range(bars):
        for s in range(16):
            step = b * 16 + s
            if step % 3 == 0:
                out.append(note(METAL, step * .25, .1, 100 if step % 6 == 0 else 70))
            if s % 4 == 2:
                out.append(note(CLOSED, step * .25, .1, 96))
            elif s % 2:
                out.append(note(CLOSED, step * .25, .05, 48))
    return out

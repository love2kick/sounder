"""The chiptune: the sounds of MDRC and the music of the part "Cartridge".

The part sounds as if one chip with three voices plays it: a bass, a fast arpeggio and a lead. The
drums take their moments from the bass and the arpeggio. All sounds are dry and mono.
"""
from score import CHORDS, HOOK_CHORDS, HOOK_LINE, chord_at, line, move, note, spans

MDRC = "plugin:org.sounder.chip"
PRESET = "org.sounder.chip/"
KICK, SNARE, HAT = 36, 60, 60


def make_all(st, t):
    # Arpeggio: a held chord. The pitch table plays one key in each frame (50 in one second).
    t["Chip arp"] = st.track("Chip arp", MDRC)
    st.patch(t["Chip arp"], params={
        "Voice mode": "Mono", "Osc 1 wave": "Pulse", "Osc 1 to filter": "On", "Osc 1 attack": "2 ms", "Osc 1 decay": "750 ms",
        "Osc 1 sustain": "9", "Osc 1 release": "72 ms", "Cutoff": "72 %", "Resonance": "25 %"},
        frame_tables={"pitch": {"steps": ["k1", "k2", "k3", "k4"], "speed": 1, "loop": 1, "oscillators": [1]},
                      "pulse": {"steps": ["=900", "+22*70", "-22*70"], "speed": 1, "loop": 2, "oscillators": [1]}})
    st.eq(t["Chip arp"], (1, "Low cut 24", "150 Hz", 0))
    # Bass: one frame of noise, then a pulse with a filter that shuts.
    t["Chip bass"] = st.track("Chip bass", MDRC, PRESET + "Brick Stomp")
    # Lead: a pulse that gets wide and thin, the first frame is an octave higher, a late vibrato.
    t["Chip lead"] = st.track("Chip lead", MDRC)
    st.patch(t["Chip lead"], params={
        "Voice mode": "Mono", "Osc 1 wave": "Pulse", "Osc 1 to filter": "Off", "Osc 1 attack": "2 ms", "Osc 1 decay": "750 ms",
        "Osc 1 sustain": "11", "Osc 1 release": "114 ms", "Vibrato depth": "24.0 ct", "Vibrato rate": "6.20 Hz",
        "Vibrato delay": "260 ms"},
        frame_tables={"pitch": {"steps": ["+12", "+0"], "speed": 1, "oscillators": [1]},
                      "pulse": {"steps": ["=700", "+30*45", "-30*45"], "speed": 1, "loop": 2, "oscillators": [1]}})
    # The chip thumps at each note start: the bass and the kick have the low end alone.
    st.eq(t["Chip lead"], (1, "Low cut 24", "240 Hz", 0))
    t["Chip kick"] = st.track("Chip kick", MDRC, PRESET + "Cellar Kick")
    t["Chip snare"] = st.track("Chip snare", MDRC, PRESET + "Gated Shed")
    t["Chip hat"] = st.track("Chip hat", MDRC, PRESET + "Sand Hat")
    # The coin: the sound that starts and ends the game.
    t["Coin"] = st.track("Coin", MDRC, PRESET + "Small Reward")


# --- Music (D minor, times from the start of the part) ---

def drums(bars, start=0, busy=False):
    """Kick on 1 and 3, snare on 2 and 4, a hat in the gaps. Gives the notes of the three sounds."""
    kick, snare, hat = [], [], []
    for bar in range(bars):
        at = (start + bar) * 4
        last = (bar % 4) == 3
        kicks = [0, 1.5, 2] if bar % 2 == 0 else [0, 2, 2.75]
        kick += [note(KICK, at + b, 0.2, 118 if b in (0, 2) else 100) for b in kicks]
        snare += [note(SNARE, at + b, 0.2, 112) for b in (1, 3)]
        if last:
            snare += [note(SNARE, at + 3.5, 0.12, 92), note(SNARE, at + 3.75, 0.12, 106)]
        steps = range(16) if busy else range(0, 16, 2)
        taken = {b * 4 for b in kicks} | {4, 12} | ({14, 15} if last else set())
        hat += [note(HAT, at + s * 0.25, 0.1, 92 if s % 4 == 2 else 64) for s in steps if s not in taken]
    return kick, snare, hat


def arp(chords, bars, start=0, rest_on_snare=True, velocity=92):
    """Held chords for the table of keys. They stop for the snare: it takes the voice."""
    out = []
    for name, at, beats in spans(chords):
        if at >= bars * 4:
            break
        parts, beat = [], 0.0
        while beat < beats:
            length = min(2.0, beats - beat)
            if rest_on_snare and length == 2.0:
                parts += [(beat, 0.95), (beat + 1.25, 0.7)]
            else:
                parts.append((beat, length - 0.05))
            beat += 2.0
        for offset, length in parts:
            out += [note(p, start * 4 + at + offset, length, velocity) for p in CHORDS[name][1]]
    return out


def bass(chords, bars, start=0, busy=False):
    """Eighths between the drums, with octaves. `busy` adds sixteenths."""
    out = []
    for bar in range(bars):
        steps = [(0, 0), (2, 12), (3, 0), (6, 12), (7, 0), (8, 0), (10, 12), (11, 0), (14, 12)]
        if busy:
            steps = [(0, 0), (1, 0), (2, 12), (3, 0), (5, 0), (6, 12), (7, 0), (8, 0), (9, 0), (10, 12), (11, 0), (13, 0),
                     (14, 12), (15, 7)]
        for step, jump in steps:
            beat = bar * 4 + step * 0.25
            out.append(note(chord_at(chords, beat)[0] + 12 + jump, start * 4 + beat, 0.2, 108 if step % 4 == 0 else 96))
    return out


# Runs that fill the rests of the hook: (bar, beat, pitches), one sixteenth each.
RUNS = [(1, 3, [72, 74, 76, 77]), (3, 3, [67, 72, 76, 72]), (7, 3, [73, 76, 79, 81])]


def lead(start=0):
    """The hook for one voice, with runs in the rests."""
    notes = line(HOOK_LINE, 104)
    notes = [n for n in notes if not any(b * 4 + at <= n["start"] < b * 4 + 4 for b, at, _ in RUNS)]
    for bar, at, pitches in RUNS:
        for n in notes:
            if bar * 4 <= n["start"] < bar * 4 + at < n["start"] + n["length"]:
                n["length"] = bar * 4 + at - n["start"]
        notes += [note(p, bar * 4 + at + i * 0.25, 0.22, 92) for i, p in enumerate(pitches)]
    return move(notes, start * 4)


def lead_solo(start=0):
    """The second time: the hook in sixteenths. Long notes break into chord tones, then climb to B7."""
    out = []
    for bar in range(4):
        tones = sorted({p + o for p in chord_at(HOOK_CHORDS, bar * 4)[1] for o in (0, 12, 24)})
        for beat, pitch, length in HOOK_LINE[bar]:
            count = max(1, round(length * 4))
            above = [p for p in tones if p > pitch][:2]
            shape = [pitch, pitch, above[0], pitch, above[1], above[0], pitch, above[0]]
            if count <= 2:
                shape = [pitch, pitch + 12]
            for i in range(count):
                out.append(note(shape[i % len(shape)], (start + bar) * 4 + beat + i * 0.25, 0.22, 108 if i == 0 else 88))
    climb = [("Gm7h", [82, 77, 74, 70]), ("Am7", [84, 79, 76, 72]), ("Bsus", [83, 78, 76, 71]), ("B7", [87, 83, 78, 75])]
    for number, (_, tones) in enumerate(climb):
        at = (start + 4 + number) * 4
        if number < 3:
            order = [0, 1, 2, 1] * 4 if number % 2 == 0 else [0, 1, 2, 3] * 4
            out += [note(tones[k], at + i * 0.25, 0.22, 106 if i % 4 == 0 else 90) for i, k in enumerate(order)]
        else:
            run = [71, 75, 78, 83, 75, 78, 83, 87]
            out += [note(p, at + i * 0.25, 0.22, 92 + 3 * i) for i, p in enumerate(run)]
    return out


def answer(bars, start=0):
    """The chip in the last part: it answers the long notes of the hook with quick runs."""
    out = []
    for bar in range(bars):
        tones = chord_at(HOOK_CHORDS, bar * 4 + 2)[1]
        up = [tones[1], tones[2], tones[3], tones[1] + 12, tones[2] + 12, tones[3] + 12]
        if bar % 2 == 1:
            out += [note(p + 12, (start + bar) * 4 + 2.5 + i * 0.25, 0.22, 88 + 3 * i) for i, p in enumerate(up)]
    return out


def ornament(bars_of_melody, start=0, octave=1, velocity=96):
    """The hook an octave higher in sixteenths: each second note is the octave below."""
    out = []
    for number, bar in enumerate(bars_of_melody):
        for beat, pitch, length in bar:
            for i in range(max(1, round(length * 4))):
                jump = 12 * octave - (12 if i % 2 else 0)
                at = (start + number) * 4 + beat + i * 0.25
                out.append(note(pitch + jump, at, 0.22, velocity - (14 if i % 2 else 0)))
    return out

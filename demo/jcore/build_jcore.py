"""Build "Neon Sakura Overdrive" (J-Core, 180 BPM, A major) from scratch through MCP.

Run: python3 demo/jcore/build_jcore.py
The project goes to demo/jcore/neon_sakura_overdrive.sounder.

Structure (bars, 1-based):
  1-16    Intro      filtered Amen (opens), pad, piano from bar 9, vocal chop 13-16
  17-24   Build 1    kick in quarters, bass, chip teaser, Amen chops, snare roll, riser
  25-56   Drop A     beat A (hardcore kick, clap, offbeat hats), offbeat bass, supersaw
                     hook, piano stabs; arp and chops from 33; beat A2 (Amen top) 41-56
  57-72   Breakdown  piano, pad, half-time Amen, vocal chops, filtered hook 65-72
  73-80   Build 2    kick build (1/4, 1/8, 1/16), Amen rolls, snare roll, riser
  81-112  Drop B     beat B (kick + Amen without its kick), chip square + supersaw,
                     32nd arp 89-112, beat B2 (chopped Amen, gallop kick) 97-112
  113-128 Outro      Amen with its kick, piano, pad; filter closes, fade out
"""
import base64, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp import Sounder

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
HERE = f"{ROOT}/demo/jcore"
PROJECT = f"{HERE}/neon_sakura_overdrive.sounder"
PRESETS = f"{ROOT}/presets"
P = f"preset:{PRESETS}/builtin.synth2/"
KIT = f"kit:{ROOT}/demo/drums.sounderkit"
BPM = 180

# Mix values that the hearing tools tuned (see NOTES.md).
MIX = dict(kick=-5.5, beat=-7.0, amen=-4.5, bass=-3.0, hook=-5.0, saw=-9.0, piano=-5.0,
           chip=-10.0, arp=-15.0, vox=-15.0, pad=-8.0, riser=-16.0, whistle=-22.0, limiter_gain=3.0)
# Gain (dB) before the effects of each track: round 1 showed the synths 13-20 LU under the kick.
BOOST = dict(bass=14, hook=13, saw=14, piano=10, chip=13, arp=22, vox=15, pad=13, whistle=10)

s = Sounder()
s.call("project_new")
s.call("transport", tempo=BPM, signature="4/4", metronome=False)
s.call("scale_set", root="A", scale="major")
s.call("project_save", path=PROJECT)


def info():
    return json.loads(s.call("project_info", quiet=True))


def setp(n, **params):
    for k, v in params.items():
        s.call("param_set", quiet=True, track=n, param=k.replace("_", " "), value=v)


def track(name, preset, volume_db, **params):
    n = json.loads(s.call("track_add", quiet=True, kind="midi", name=name))["track"]
    s.call("device_add", quiet=True, key=P + preset + ".sounderpreset", track=n)
    setp(n, **params)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


def plugin_track(name, preset, volume_db, **params):
    """Add a plugin track and load a plugin preset by its parameter values.

    `device_add` with a plugin preset fails in `--no-audio` mode ("the plugin does not
    run"), so the state text of the preset is set one parameter at a time. A Legato
    voice mode makes Supernova silent after `param_set`, so it becomes Poly.
    """
    text = open(f"{PRESETS}/{preset}.sounderpreset").read()
    pid = re.search(r'plugin_id: "([^"]+)"', text).group(1)
    state = base64.b64decode(re.search(r'state: Some\("([^"]+)"\)', text).group(1)).decode()
    n = json.loads(s.call("track_add", quiet=True, kind="midi", name=name, instrument="plugin:" + pid))["track"]
    names = {i["param"]: i["name"] for i in json.loads(s.call("params_read", quiet=True, track=n))["items"]}
    for line in state.splitlines()[1:]:
        k, v = line.split()
        v = float(v)
        if names.get(int(k)) == "Voice mode" and v == 2:
            v = 0.0
        s.call("param_set", quiet=True, track=n, param=k, value=v)
    setp(n, **params)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


def drum_track(name, volume_db, **params):
    n = json.loads(s.call("track_add", quiet=True, kind="midi", name=name, instrument="drums"))["track"]
    s.call("device_add", quiet=True, key=KIT, track=n)
    setp(n, **params)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


def boost(n, db):
    """Put a utility with a gain at the start of the effect chain of a track."""
    out = json.loads(s.call("device_add", quiet=True, key="effect:utility", track=n, position=1))
    s.call("param_set", quiet=True, device=out["new_devices"][-1]["device"], param="Gain", value=db)


def fx(n, kind, **params):
    out = json.loads(s.call("device_add", quiet=True, key="effect:" + kind, track=n))
    dev = out["new_devices"][-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def chan_fx(channel, kind, **params):
    out = json.loads(s.call("device_add", quiet=True, key="effect:" + kind, channel=channel))
    dev = out["new_devices"][-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def clip(n, bar, bars, notes, name):
    cid = json.loads(s.call("clip_create", quiet=True, track=n, bar=bar, bars=bars, name=name))["clip"]
    for i in range(0, len(notes), 900):
        s.call("notes_write", quiet=True, track=n, clip=cid, notes=notes[i:i + 900],
               mode="replace" if i == 0 else "add")
    return cid


def N(pitch, start, length, vel=100):
    return {"pitch": pitch, "start": round(start, 4), "length": length, "velocity": max(1, min(127, int(vel)))}


def shift(notes, beats):
    return [dict(n, start=round(n["start"] + beats, 4)) for n in notes]


# --- Harmony ---------------------------------------------------------------
# Drops: D E C#m F#m (IV V iii vi, the "royal road"). Intro and breakdown: F#m D A E.
DROP = [[62, 66, 69], [64, 68, 71], [61, 64, 68], [61, 66, 69]]
DROP_ROOT = [38, 40, 37, 42]
CALM = [[61, 66, 69], [62, 66, 69], [61, 64, 69], [59, 64, 68]]
CALM_ROOT = [42, 38, 45, 40]


# --- Instruments -----------------------------------------------------------
# Drum pads of the kit: 36 kick, 37 rim, 38 snare, 39 clap, 42 closed hat,
# 46 open hat, 49 crash, 51 ride.
K, RIM, SN, CL, HC, HO, CR, RD = 36, 37, 38, 39, 42, 46, 49, 51

kick = track("Kick", "Kick", MIX["kick"], Amp_decay="150 ms", Amp_release="40 ms",
             Mod_env_decay="35 ms", Drive="On", Drive_amount="70 %")
fx(kick, "overdrive", Drive="20 dB", Low="35 Hz", High="7 kHz", Tone="2.5 kHz", Output="-10 dB")
fx(kick, "saturator", Drive="8 dB", Curve="Hard")
fx(kick, "eq", Low_freq="55 Hz", Low_gain="2 dB", Mid_1_freq="250 Hz", Mid_1_gain="-5 dB",
   Mid_2_freq="3 kHz", Mid_2_gain="5 dB")

beat = drum_track("Beat", MIX["beat"], **{"Pad 3 Drive": "6 dB", "Pad 4 Drive": "4 dB",
                                          "Pad 11 Decay": "120 ms", "Pad 7 Level": "-10 dB", "Pad 11 Level": "-4 dB",
                                          "Pad 3 Decay": "180 ms", "Pad 4 Decay": "220 ms",
                                          "Pad 14 Level": "-3 dB", "Pad 2 Level": "-6 dB"})
fx(beat, "eq", Low_freq="180 Hz", Low_gain="-10 dB", High_freq="9 kHz", High_gain="-3 dB")

amen = drum_track("Amen", MIX["amen"], **{"Pad 1 Drive": "8 dB", "Pad 3 Drive": "9 dB",
                                          "Pad 3 Tune": "+1 st", "Pad 16 Level": "-5 dB",
                                          "Pad 7 Level": "-4 dB", "Pad 14 Level": "-6 dB"})
amen_filter = fx(amen, "filter", Type="Low-pass", Cutoff="20 kHz", Resonance="0.3")
fx(amen, "eq", Low_freq="150 Hz", Low_gain="-9 dB")  # the hardcore kick owns the low end
fx(amen, "glue", Threshold="-16 dB", Ratio="4:1", Attack="10 ms", Makeup="4 dB")
fx(amen, "overdrive", Drive="10 dB", Low="60 Hz", High="10 kHz", Tone="5 kHz", Output="-7 dB", Mix="0.4")

bass = track("Bass", "FM bass", MIX["bass"], Voice_mode="Mono", Amp_decay="200 ms",
             Amp_sustain="40 %", Amp_release="30 ms")
fx(bass, "overdrive", Drive="10 dB", Low="60 Hz", High="6 kHz", Tone="2 kHz", Output="-7 dB", Mix="0.6")
bass_comp = fx(bass, "compressor", Threshold="-26 dB", Ratio="8", Attack="1 ms", Release="80 ms")

hook = plugin_track("Hook saw", "org.sounder.supernova/Rave Stack", MIX["hook"])
hook_comp = fx(hook, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

saw = track("Saw layer", "Supersaw lead", MIX["saw"], Amp_attack="1 ms", Reverb="Off")
saw_filter = fx(saw, "filter", Type="Low-pass", Cutoff="18 kHz", Resonance="0.2")
saw_comp = fx(saw, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

piano = plugin_track("Piano", "org.sounder.workstation/Bright Piano", MIX["piano"])
fx(piano, "eq", Low_freq="250 Hz", Low_gain="-8 dB", Mid_1_freq="600 Hz", Mid_1_gain="-4 dB", Mid_2_freq="2.5 kHz", Mid_2_gain="4 dB",
   High_freq="7 kHz", High_gain="6 dB")
piano_comp = fx(piano, "compressor", Threshold="-22 dB", Ratio="4", Attack="1 ms", Release="100 ms")

chip = track("Chip square", "Square lead", MIX["chip"])
fx(chip, "redux", Bits="6", Rate="22 kHz", Mix="0.7")
chip_comp = fx(chip, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

arp = track("Arp", "Arp pulse", MIX["arp"])
arp_comp = fx(arp, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="80 ms")

vox = track("Vox chop", "Vocal lead", MIX["vox"], Amp_release="60 ms")

pad = plugin_track("Pad", "org.sounder.supernova/Super Pad", MIX["pad"])
fx(pad, "eq", Low_freq="250 Hz", Low_gain="-12 dB")
pad_comp = fx(pad, "compressor", Threshold="-38 dB", Ratio="6", Attack="1 ms", Release="150 ms")

# Master v3: a vibrato whistle in drop B in place of the 32nd pluck arp.
whistle = plugin_track("Whistle", "org.sounder.supernova/Vibrato Whistle", MIX["whistle"])

riser = plugin_track("Riser", "org.sounder.supernova/Noise Sweep", MIX["riser"])
riser_filter = fx(riser, "filter", Type="High-pass", Cutoff="200 Hz", Resonance="0.4")

for name, n in [("bass", bass), ("hook", hook), ("saw", saw), ("piano", piano), ("chip", chip),
                ("arp", arp), ("vox", vox), ("pad", pad), ("whistle", whistle)]:
    boost(n, BOOST[name])

for dev in (bass_comp, hook_comp, saw_comp, piano_comp, chip_comp, arp_comp, pad_comp):
    s.call("console", quiet=True, line=f"sidechain d{dev} {kick}")

# --- Returns and master ----------------------------------------------------
s.call("console", quiet=True, line="addreturn Reverb")
s.call("console", quiet=True, line="addreturn Delay")
chan_fx("r1", "reverb", Size="0.75", Damping="0.4", Mix="1.0", **{"Pre-delay": "20 ms"})
chan_fx("r1", "eq", Low_freq="300 Hz", Low_gain="-12 dB")
chan_fx("r2", "delay", Sync="1/8 dotted", Feedback="0.4", Low_cut="400 Hz", High_cut="7 kHz",
        Mix="1.0", **{"Ping-pong": "On"})
for n, r1, r2 in [(beat, "-18db", None), (hook, "-16db", "-18db"), (saw, "-18db", None),
                  (piano, "-14db", "-20db"), (chip, "-18db", "-14db"), (arp, "-20db", "-12db"),
                  (vox, "-12db", "-10db"), (pad, "-10db", None), (riser, "-8db", None),
                  (amen, "-22db", None), (whistle, "-12db", "-14db")]:
    if r1:
        s.call("console", quiet=True, line=f"send {n} r1 {r1}")
    if r2:
        s.call("console", quiet=True, line=f"send {n} r2 {r2}")

chan_fx("master", "filter", Type="High-pass", Cutoff="25 Hz", Resonance="0.1")  # removes the DC offset
chan_fx("master", "eq", Low_freq="40 Hz", Low_gain="0 dB", Mid_1_freq="350 Hz", Mid_1_gain="-2 dB",
        High_freq="9 kHz", High_gain="2 dB")
chan_fx("master", "glue", Threshold="-12 dB", Ratio="2:1", Attack="10 ms", Makeup="1 dB")
# Master v2: a soft clip takes the kick peaks, so the limiter does not pump the mix on each kick.
chan_fx("master", "saturator", Drive="3 dB", Curve="Tape")
master_lim = chan_fx("master", "limiter", Gain=f"{MIX['limiter_gain']} dB", Ceiling="-1.2 dB",
                     True_peak="On", Release="150 ms")


# --- Drum patterns (16th steps, 0-based in the bar) ------------------------
def hits(steps, pitch, vel, bar=0, length=0.2):
    return [N(pitch, bar * 4 + st * 0.25, length, vel) for st in steps]


# The Amen: the classic 2-bar figure, then bar 3 and the famous bar 4.
# Each entry: (step, pad, velocity). Ghost notes have low velocities.
AMEN = [
    [(0, K, 120), (2, K, 110), (10, K, 112), (11, K, 105),
     (4, SN, 122), (7, SN, 62), (9, SN, 66), (12, SN, 118), (15, SN, 58)],
    [(0, K, 120), (2, K, 110), (10, K, 112), (11, K, 105),
     (4, SN, 122), (7, SN, 62), (9, SN, 66), (12, SN, 118), (15, SN, 58)],
    [(0, K, 120), (2, K, 110), (10, K, 112),
     (4, SN, 122), (7, SN, 62), (9, SN, 66), (14, SN, 116)],
    [(1, SN, 60), (2, K, 115), (10, K, 112),
     (4, SN, 122), (7, SN, 62), (9, SN, 66), (14, SN, 116)],
]


def amen_bar(i, kick=True, ride=True, vel=1.0):
    notes = []
    for st, pad, v in AMEN[i % 4]:
        if pad == K and not kick:
            continue
        notes.append(N(pad, st * 0.25, 0.2, v * vel))
    if ride:
        for st in range(0, 16, 2):
            if i % 4 == 3 and st == 10:
                notes.append(N(CR, st * 0.25, 1.0, 96 * vel))
            else:
                notes.append(N(RD, st * 0.25, 0.2, (92 if st % 4 == 0 else 72) * vel))
    return notes


def amen_bars(bars, start=0, kick=True, ride=True, vel=1.0):
    out = []
    for b in range(bars):
        out += shift(amen_bar(start + b, kick, ride, vel), b * 4)
    return out


def amen_half(bars, kick=True):
    """Half-time Amen: each 16th of the figure becomes an 8th (1 bar of it in 2 bars)."""
    out = []
    for b in range(0, bars, 2):
        for n in amen_bar(b // 2, kick=kick, ride=False):
            out.append(dict(n, start=round(b * 4 + n["start"] * 2, 4)))
        out += [N(RD, b * 4 + q, 0.3, 80 if q % 2 == 0 else 64) for q in range(8)]
    return out


def amen_slices():
    """The 16 beat slices of the 4-bar Amen, each a list of notes from 0."""
    full = amen_bars(4)
    return [[dict(n, start=round(n["start"] - i, 4)) for n in full if i <= n["start"] < i + 1]
            for i in range(16)]


SLICES = amen_slices()


def roll(pitch, beats, div, v0, v1):
    count = int(beats * div)
    return [N(pitch, i / div, 0.9 / div, v0 + (v1 - v0) * i / max(1, count - 1)) for i in range(count)]


def amen_chop(order, kick=True):
    """Build bars from beat slices. An entry is a slice number, `r16`/`r32` (a snare
    roll of one beat) or `s<N>` (the first 16th of slice N four times: a stutter)."""
    out = []
    for i, sl in enumerate(order):
        if sl == "r16":
            out += shift(roll(SN, 1, 4, 80, 115), i)
        elif sl == "r32":
            out += shift(roll(SN, 1, 8, 70, 124), i)
        elif isinstance(sl, str) and sl.startswith("s"):
            first = [n for n in SLICES[int(sl[1:])] if n["start"] < 0.25]
            for k in range(4):
                out += shift(first, i + k * 0.25)
        else:
            out += shift(SLICES[sl], i)
    if not kick:
        out = [n for n in out if n["pitch"] != K]
    return out


# Two re-ordered chop phrases of 4 bars (16 beats each).
CHOP_A = [0, 1, 2, 3, 4, 5, 0, 1, 8, 9, 10, 11, 12, "s12", "r16", "r32"]
CHOP_B = [0, 1, 4, 5, 12, 13, 6, 7, 0, 1, 2, 3, 14, "s4", "s12", "r32"]
CHOP_BUILD = [0, 1, 2, 3, 0, 1, 2, 3, 4, 5, 4, 5, "s4", "s4", "r16", "r32"]


def four(bars, pitch=33, vel=127, fill_every=8):
    out = []
    for b in range(bars):
        for q in range(4):
            out.append(N(pitch, b * 4 + q, 0.5, vel))
        if fill_every and (b + 1) % fill_every == 0:
            out.append(N(pitch, b * 4 + 3.5, 0.25, 118))
    return out


def gallop(bars, pitch=33):
    """Four on the floor with one 8th pickup at the end of each fourth bar. Master v2:
    the old 16th pickups of each second bar smeared the kick and pulled beat 4 early."""
    out = four(bars, pitch, fill_every=0)
    for b in range(3, bars, 4):
        out.append(N(pitch, b * 4 + 3.5, 0.2, 108))
    return out


def kick_build(pitch=33):
    """Bars 73-80: quarters for 4 bars, 8ths for 2, 16ths for 2, the last beat empty."""
    out = [N(pitch, q, 0.5, 120) for q in range(16)]
    out += [N(pitch, 16 + i * 0.5, 0.4, 110 + i) for i in range(16)]
    out += [N(pitch, 24 + i * 0.25, 0.2, 100 + i) for i in range(28)]
    return out


def beat_a(bars, amen_top=False):
    """Clap and snare on 2 and 4, open hat on the offbeat, soft closed 16ths."""
    out = []
    for b in range(bars):
        out += hits([4, 12], CL, 118, b) + hits([4, 12], SN, 100, b)
        out += hits([2, 6, 10, 14], HO, 100, b, 0.25)
        out += hits([1, 3, 5, 7, 9, 11, 13, 15], HC, 58, b, 0.1)
        if b % 4 == 3:
            out += hits([14, 15], SN, 90, b)
    if amen_top:
        out += [n for n in amen_bars(bars, kick=False, vel=0.8) if n["pitch"] != SN or n["velocity"] < 90]
    return out


def beat_b(bars):
    """Drop B on the Beat track: clap on 2 and 4 and the open hat (the Amen plays the rest)."""
    out = []
    for b in range(bars):
        out += hits([4, 12], CL, 120, b)
        out += hits([2, 6, 10, 14], HO, 72, b, 0.25)
    return out


def snare_roll(bars):
    """A snare roll that speeds up: 8ths (first half), 16ths, then 32nds to the last 16th."""
    q = bars * 4
    out = [N(SN, i * 0.5, 0.2, 60 + 30 * i / q) for i in range(q)]
    out += [N(SN, q / 2 + i * 0.25, 0.1, 90 + 15 * i / q) for i in range(q)]
    out += [N(SN, q * 0.75 + i * 0.125, 0.06, 105 + 20 * i / (2 * q)) for i in range(2 * q - 2)]
    return out


def crash(bar_offsets):
    return [N(CR, b * 4, 2.0, 124) for b in bar_offsets]


# --- Pitched patterns ------------------------------------------------------
def bass_off(bars, roots, rolling=False):
    out = []
    for b in range(bars):
        r = roots[b % 4]
        for q in range(4):
            out.append(N(r, b * 4 + q + 0.5, 0.4, 118))
            if rolling:
                out.append(N(r + 12, b * 4 + q + 0.75, 0.2, 96))
    return out


# Hook: 4 bars over D E C#m F#m. (step, pitch, steps). Bar 8 resolves up.
HOOK = [
    [(0, 66, 2), (2, 69, 2), (4, 66, 1), (6, 64, 2), (8, 66, 2), (10, 69, 2), (12, 71, 2), (14, 69, 2)],
    [(0, 68, 2), (2, 71, 2), (4, 68, 1), (6, 64, 2), (8, 68, 2), (10, 71, 2), (12, 73, 2), (14, 71, 2)],
    [(0, 68, 2), (2, 73, 2), (4, 71, 2), (6, 68, 2), (8, 64, 2), (10, 68, 2), (12, 71, 2), (14, 73, 2)],
    [(0, 73, 3), (3, 76, 3), (6, 73, 2), (8, 69, 4), (12, 66, 4)],
    [(0, 66, 2), (2, 69, 2), (4, 66, 1), (6, 64, 2), (8, 66, 2), (10, 69, 2), (12, 71, 2), (14, 69, 2)],
    [(0, 68, 2), (2, 71, 2), (4, 68, 1), (6, 64, 2), (8, 68, 2), (10, 71, 2), (12, 73, 2), (14, 71, 2)],
    [(0, 68, 2), (2, 73, 2), (4, 71, 2), (6, 68, 2), (8, 64, 2), (10, 68, 2), (12, 71, 2), (14, 73, 2)],
    [(0, 73, 3), (3, 76, 3), (6, 78, 2), (8, 76, 4), (12, 73, 2), (14, 71, 2)],
]


def bass_bounce(bars, roots):
    """Drop B2 bass: the offbeat root, the octave on the last 16th of each beat, and a
    fifth-octave-next root run at the end of each fourth bar."""
    out = []
    for b in range(bars):
        r = roots[b % 4]
        for q in range(4):
            out.append(N(r, b * 4 + q + 0.5, 0.22, 120))
            out.append(N(r + 12, b * 4 + q + 0.75, 0.18, 104))
        if b % 4 == 3:
            nxt = roots[(b + 1) % 4]
            out = [n for n in out if not (b * 4 + 3 <= n["start"] < b * 4 + 4)]
            out += [N(r, b * 4 + 3.0, 0.2, 116), N(r + 7, b * 4 + 3.25, 0.2, 110),
                    N(r + 12, b * 4 + 3.5, 0.2, 114), N(nxt + 12, b * 4 + 3.75, 0.2, 118)]
    return out


# Whistle counter melody over D E C#m F#m, two phrases of 4 bars: (beat, pitch, beats).
WHISTLE = [
    [(0, 93, 3), (3, 95, 1), (4, 95, 2), (6, 92, 2), (8, 92, 3), (11, 88, 1), (12, 90, 2), (14, 93, 1.5), (15.5, 95, 0.5)],
    [(0, 97, 2), (2, 98, 2), (4, 100, 3), (7, 98, 1), (8, 97, 2), (10, 95, 2), (12, 93, 4)],
]


def whistle_bars(bars):
    out = []
    for p in range(bars // 4):
        for beat, pitch, length in WHISTLE[p % 2]:
            out.append(N(pitch, p * 16 + beat, length * 0.95, 96))
    return out


def chord_up(p, chord):
    """The next tone of the chord above p (the ornament of the chip lead)."""
    q = p + 1
    while q % 12 not in [c % 12 for c in chord]:
        q += 1
    return q


def hook_bars(bars, octave=0, vel=118, ornament=False):
    out = []
    for b in range(bars):
        for st, p, ln in HOOK[b % 8]:
            p += 12 * octave
            if ornament and ln >= 2:
                out.append(N(p, b * 4 + st * 0.25, 0.22, vel))
                out.append(N(chord_up(p, DROP[b % 4]), b * 4 + (st + 1) * 0.25, 0.22, vel - 14))
                if ln >= 3:
                    out.append(N(p, b * 4 + (st + 2) * 0.25, (ln - 2) * 0.25 - 0.03, vel - 6))
            else:
                out.append(N(p, b * 4 + st * 0.25, ln * 0.25 - 0.03, vel))
    return out


STAB_A = [0, 3, 6, 8, 11, 14]
STAB_B = [2, 6, 10, 13, 14]


def piano_stabs(bars, chords, pattern_a=STAB_A, pattern_b=STAB_B):
    out = []
    for b in range(bars):
        chord = [p + 12 for p in chords[b % 4]] + [chords[b % 4][0] + 24]
        steps = pattern_a if b % 2 == 0 else pattern_b
        for st in steps:
            out += [N(p, b * 4 + st * 0.25, 0.35, 112 if st % 4 == 0 else 98) for p in chord]
    return out


def piano_broken(bars, chords, per_chord=1):
    """Breakdown piano: a held low chord and broken chord 8ths above it."""
    out = []
    for b in range(bars):
        ch = chords[(b // per_chord) % 4]
        out += [N(p - 12, b * 4, 3.8, 84) for p in ch]
        seq = [ch[0], ch[1], ch[2], ch[0] + 12, ch[2], ch[1] + 12, ch[2] + 12, ch[1] + 12]
        out += [N(p, b * 4 + i * 0.5, 0.45, 92 if i % 2 == 0 else 76) for i, p in enumerate(seq)]
    return out


def pad_bars(bars, chords, per_chord=1):
    return [N(p, b * 4, 4.0, 90) for b in range(bars) for p in chords[(b // per_chord) % 4]]


def arp_bars(bars, chords, div=4):
    out = []
    for b in range(bars):
        ch = chords[b % 4]
        tones = [ch[0] + 24, ch[1] + 24, ch[2] + 24, ch[0] + 36]
        seq = tones + tones[::-1][1:3] + [tones[1], tones[3]]
        n = 4 * div
        for i in range(n):
            out.append(N(seq[i % len(seq)], b * 4 + i / div, 0.8 / div, 118 if i % div == 0 else 86))
    return out


def vox_chop(bars, chords, every=2):
    """Short vocal hits on chord tones: "ah, ah-ah, ah" at the end of each phrase."""
    out = []
    for b in range(bars):
        if b % every != every - 1:
            continue
        ch = chords[b % 4]
        top = [ch[2] + 12, ch[1] + 12, ch[2] + 12, ch[0] + 24, ch[2] + 12]
        for st, p in zip([0, 3, 6, 8, 10], top):
            out.append(N(p, b * 4 + st * 0.25, 0.4, 110))
    return out


def chip_teaser(bars):
    """The first two bars of the hook an octave up, as a call in the build."""
    out = []
    for b in range(bars):
        if b % 2 == 0:
            out += shift([n for n in hook_bars(1, octave=1, vel=100)], b * 4)
    return out


# --- Arrangement -----------------------------------------------------------
# Intro 1-16
clip(amen, 1, 8, amen_bars(8), "amen intro")
clip(amen, 9, 8, amen_bars(6) + shift(amen_chop(CHOP_A[:8]), 24), "amen intro 2")
clip(pad, 1, 16, pad_bars(16, CALM, 2), "pad intro")
clip(piano, 9, 8, [dict(n, velocity=n["velocity"] - 24) for n in piano_broken(8, CALM, 2)], "piano intro")
clip(vox, 13, 4, vox_chop(4, CALM, 2), "vox intro")
clip(beat, 15, 2, shift(snare_roll(1), 4) + hits([0, 4, 8, 12], HO, 80, 0), "pickup")

# Build 1: 17-24
clip(kick, 17, 8, [N(33, q, 0.5, 118) for q in range(24)] + [N(33, 24 + i * 0.5, 0.4, 116) for i in range(8)], "kick build 1")
clip(amen, 17, 4, amen_chop(CHOP_BUILD), "amen chop build")
clip(bass, 17, 8, bass_off(8, DROP_ROOT), "bass build")
clip(chip, 17, 8, chip_teaser(8), "chip teaser")
clip(piano, 17, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 6, 12]), "piano build")
clip(pad, 17, 8, pad_bars(8, DROP), "pad build")
clip(beat, 21, 4, snare_roll(4), "roll 1")
clip(riser, 17, 8, [N(57, 0, 31.5, 110)], "riser 1")

# Drop A: 25-56
clip(kick, 25, 32, four(32), "kick A")
clip(beat, 25, 16, beat_a(16) + crash([0, 8]), "beat A")
clip(beat, 41, 16, beat_a(16, amen_top=True) + crash([0, 8]) + shift(roll(SN, 2, 4, 80, 120), 62), "beat A2")
clip(bass, 25, 16, bass_off(16, DROP_ROOT), "bass A")
clip(bass, 41, 16, bass_off(16, DROP_ROOT, rolling=True), "bass A rolling")
clip(hook, 25, 32, hook_bars(16) + shift(hook_bars(16, octave=1, vel=110), 64), "hook A")
clip(saw, 25, 32, hook_bars(32, octave=1, vel=104), "saw A")
clip(piano, 25, 32, piano_stabs(32, DROP), "piano A")
clip(arp, 33, 24, arp_bars(24, DROP), "arp A")
clip(vox, 33, 24, vox_chop(24, DROP, 4), "vox A")
clip(chip, 49, 8, hook_bars(8, octave=1, vel=96), "chip A")
clip(pad, 41, 16, pad_bars(16, DROP), "pad A")

# Breakdown: 57-72
clip(piano, 57, 16, piano_broken(16, CALM, 2), "piano break")
clip(pad, 57, 16, pad_bars(16, CALM, 2), "pad break")
clip(amen, 57, 16, amen_half(16), "amen half-time")
clip(vox, 61, 12, vox_chop(12, CALM, 2), "vox break")
clip(saw, 65, 8, hook_bars(8, vel=96), "saw break")
clip(beat, 57, 1, crash([0]), "crash break")

# Build 2: 73-80
clip(kick, 73, 8, kick_build(), "kick build 2")
clip(amen, 73, 4, amen_chop(CHOP_BUILD), "amen chop build 2")
clip(amen, 77, 4, amen_chop(["r16"] * 8 + ["r32"] * 7), "amen roll")
clip(beat, 77, 4, snare_roll(4), "roll 2")
clip(bass, 73, 8, bass_off(8, DROP_ROOT), "bass build 2")
clip(piano, 73, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 3, 6, 12]), "piano build 2")
clip(chip, 73, 8, chip_teaser(8), "chip build 2")
clip(pad, 73, 8, pad_bars(8, DROP), "pad build 2")
clip(riser, 73, 8, [N(57, 0, 31.5, 120)], "riser 2")
clip(vox, 79, 2, vox_chop(2, DROP, 1), "vox build 2")

# Drop B: 81-112
clip(kick, 81, 16, four(16), "kick B")
clip(kick, 97, 16, gallop(16), "kick B2")
clip(amen, 81, 16, amen_bars(16, kick=False), "amen over kick")
clip(amen, 97, 16, amen_chop(CHOP_A, kick=False) + shift(amen_chop(CHOP_B, kick=False), 16)
     + shift(amen_chop(CHOP_A, kick=False), 32) + shift(amen_chop(CHOP_B, kick=False), 48), "amen chopped")
clip(beat, 81, 32, beat_b(32) + crash([0, 8, 16, 24]), "beat B")
clip(bass, 81, 16, bass_off(16, DROP_ROOT, rolling=True), "bass B")
clip(bass, 97, 16, bass_bounce(16, DROP_ROOT), "bass B2 bounce")
clip(hook, 81, 32, hook_bars(24) + shift(hook_bars(8, octave=1, vel=112), 96), "hook B")
clip(chip, 81, 32, hook_bars(32, octave=1, ornament=True, vel=104), "chip B")
clip(piano, 81, 32, piano_stabs(32, DROP, STAB_B, STAB_A), "piano B")
clip(whistle, 89, 24, whistle_bars(24), "whistle B")
clip(vox, 97, 16, vox_chop(16, DROP, 2), "vox B")
clip(pad, 81, 32, pad_bars(32, DROP), "pad B")

# Outro: 113-128
clip(kick, 113, 8, four(8, fill_every=0), "kick outro")
clip(amen, 113, 16, amen_bars(16), "amen outro")
clip(beat, 113, 1, crash([0]), "crash outro")
clip(piano, 113, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 6, 12]), "piano outro")
clip(piano, 121, 8, piano_broken(8, CALM, 2), "piano end")
clip(pad, 113, 16, pad_bars(16, CALM, 2), "pad outro")

for bar, name in [(1, "Intro"), (17, "Build"), (25, "Drop A"), (57, "Breakdown"), (73, "Build 2"),
                  (81, "Drop B"), (113, "Outro")]:
    s.call("console", quiet=True, line=f"loc {bar} {name}")

# --- Drum bus ----------------------------------------------------------------
s.call("console", quiet=True, line=f"grouptracks {kick} {beat} {amen}")
group = next(t["track"] for t in info()["tracks"] if t.get("kind") == "group" or "group" in t["name"].lower())
s.call("track_set", quiet=True, track=group, name="Drum bus", volume_db=0.0)
fx(group, "glue", Threshold="-8 dB", Ratio="2:1", Attack="10 ms", Makeup="1 dB")


# --- Automation (beats from the song start) ----------------------------------
def beat_at(bar):
    return (bar - 1) * 4.0


s.call("automation_write", quiet=True, owner=str(amen), target=f"d{amen_filter}:2", replace=True, points=[
    {"beat": beat_at(1), "value": 350}, {"beat": beat_at(8), "value": 1500},
    {"beat": beat_at(14), "value": 6000}, {"beat": beat_at(16.9), "value": 20000},
    {"beat": beat_at(57), "value": 20000}, {"beat": beat_at(57.01), "value": 2500},
    {"beat": beat_at(72.9), "value": 2500}, {"beat": beat_at(73), "value": 20000},
    {"beat": beat_at(120), "value": 20000}, {"beat": beat_at(128.9), "value": 400}])
s.call("automation_write", quiet=True, owner=str(saw), target=f"d{saw_filter}:2", replace=True, points=[
    {"beat": beat_at(64.9), "value": 18000}, {"beat": beat_at(65), "value": 700},
    {"beat": beat_at(72.9), "value": 7000}, {"beat": beat_at(73), "value": 18000}])
s.call("automation_write", quiet=True, owner=str(riser), target=f"d{riser_filter}:2", replace=True, points=[
    {"beat": beat_at(17), "value": 200}, {"beat": beat_at(24.9), "value": 6000}, {"beat": beat_at(25), "value": 200},
    {"beat": beat_at(73), "value": 200}, {"beat": beat_at(80.9), "value": 6000}, {"beat": beat_at(81), "value": 200}])
# The limiter gain gives the sections their level: intro and breakdown 4 dB under the drops.
low, high = MIX["limiter_gain"] - 4, MIX["limiter_gain"]
s.call("automation_write", quiet=True, owner="master", target=f"d{master_lim}:1", replace=True, points=[
    {"beat": beat_at(1), "value": low}, {"beat": beat_at(16.9), "value": low - 1},
    {"beat": beat_at(17), "value": high - 2}, {"beat": beat_at(24.9), "value": high - 1},
    {"beat": beat_at(25), "value": high}, {"beat": beat_at(56.9), "value": high},
    {"beat": beat_at(57), "value": low}, {"beat": beat_at(72.9), "value": low},
    {"beat": beat_at(73), "value": high - 2}, {"beat": beat_at(80.9), "value": high - 1},
    {"beat": beat_at(81), "value": high}, {"beat": beat_at(112.9), "value": high},
    {"beat": beat_at(113), "value": high - 1}, {"beat": beat_at(121), "value": low}])
# Master v3: the bass is 1.5 dB louder in drop B, where the Amen and the leads are dense.
bass_db = MIX["bass"]
s.call("automation_write", quiet=True, owner=str(bass), target="volume", replace=True, points=[
    {"beat": beat_at(1), "value": f"{bass_db}db"}, {"beat": beat_at(80.99), "value": f"{bass_db}db"},
    {"beat": beat_at(81), "value": f"{bass_db + 1.5}db"}, {"beat": beat_at(112.99), "value": f"{bass_db + 1.5}db"},
    {"beat": beat_at(113), "value": f"{bass_db}db"}])
s.call("automation_write", quiet=True, owner="master", target="volume", replace=True, points=[
    {"beat": beat_at(125), "value": "0db"}, {"beat": beat_at(129), "value": "-40db"}])

s.call("project_save")
print(s.call("console", quiet=True, line="tracks"))
s.close()

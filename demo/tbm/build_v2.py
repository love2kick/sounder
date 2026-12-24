"""Build "Dead Signal" version 2: harder, more industrial, brighter.

Changes against version 1 (tbm/backup-v1), from the agent hearing tools:
- Bass: "Analog bass" sounded an octave low and dark (centroid 118 Hz). It is now
  a sub layer only, with a "Growl bass" layer on top (dirty, formant, 1.2 kHz)
  through a drive and a fold saturator.
- Lead: "Supersaw lead" had a 60 ms attack and a 0.9 s tail (soft riff). The riff
  is now "Sync lead" (hard attack, bright), with the supersaw as a dry width layer.
- Beat: the kick has a metal click layer, there is an industrial percussion line
  (metallic hits), tom fills, and a drum bus with glue and parallel drive.
- New acid arpeggio in the second half of drop A and in drop B.
- The drone moved up two octaves (it doubled the bass at F2 and masked the snare).
"""
import os
import json, sys
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from mcp import Sounder

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
PROJECT = f"{ROOT}/demo/tbm/tbm_v2.sounder"
P = f"preset:{ROOT}/presets/builtin.synth2/"
BPM = 140

s = Sounder()
s.call("project_new")
s.call("transport", tempo=BPM, signature="4/4", metronome=False)
s.call("scale_set", root="F", scale="minor")
s.call("project_save", path=PROJECT)


def info():
    return json.loads(s.call("project_info", quiet=True))


def track(name, preset, volume_db, **params):
    n = json.loads(s.call("track_add", quiet=True, kind="midi", name=name))["track"]
    s.call("device_add", quiet=True, key=P + preset + ".sounderpreset", track=n)
    for k, v in params.items():
        s.call("param_set", quiet=True, track=n, param=k.replace("_", " "), value=v)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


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
    return {"pitch": pitch, "start": round(start, 4), "length": length, "velocity": vel}


ROOTS = [41, 41, 37, 39]  # Fm Fm Db Eb, octave 2

# --- Drums -----------------------------------------------------------------
kick = track("Kick", "Kick", 0.0)
fx(kick, "overdrive", Drive="18 dB", Low="40 Hz", High="8 kHz", Tone="3 kHz", Output="-9 dB")
fx(kick, "saturator", Drive="6 dB", Curve="Hard")
fx(kick, "eq", Low_freq="60 Hz", Low_gain="3 dB", Mid_1_freq="300 Hz", Mid_1_gain="-4 dB")

click = track("Kick metal", "Zap perc", -12.0, Amp_decay="40 ms", Amp_release="20 ms")
fx(click, "redux", Bits="7", Rate="18 kHz", Mix="0.6")
fx(click, "eq", Low_freq="400 Hz", Low_gain="-18 dB")

clap = track("Clap", "Clap", -5.0)
fx(clap, "saturator", Drive="10 dB", Curve="Hard")
snare = track("Snare", "Snare", 2.0)
fx(snare, "overdrive", Drive="12 dB", High="12 kHz", Tone="6 kHz", Output="-7 dB")
fx(snare, "eq", Low_gain="-8 dB", Mid_2_freq="3 kHz", Mid_2_gain="5 dB")
hats = track("Hats", "Hi-hat", 2.0)
fx(hats, "redux", Bits="10", Rate="24 kHz", Mix="0.4")

perc = track("Metal", "Metallic hit", -10.0, Amp_decay="160 ms", Amp_sustain="0 %", Amp_release="80 ms")
fx(perc, "overdrive", Drive="12 dB", Low="300 Hz", High="10 kHz", Tone="5 kHz", Output="-8 dB")
fx(perc, "redux", Bits="8", Rate="20 kHz", Mix="0.5")
tom = track("Toms", "Tom", -4.0)
fx(tom, "overdrive", Drive="16 dB", Low="60 Hz", High="6 kHz", Tone="2 kHz", Output="-8 dB")

# --- Bass ------------------------------------------------------------------
sub = track("Bass sub", "Analog bass", 6.0,
            Voice_mode="Mono", Amp_decay="180 ms", Amp_sustain="0 %", Amp_release="40 ms",
            Filter_1_cutoff="600 Hz", Filter_1_env="1.0 oct")
sub_comp = fx(sub, "compressor", Threshold="-24 dB", Ratio="8", Attack="1 ms", Release="90 ms")

grit = track("Bass grit", "Growl bass", 0.0,
             Voice_mode="Mono", Amp_decay="160 ms", Amp_sustain="0 %", Amp_release="40 ms")
fx(grit, "overdrive", Drive="16 dB", Low="120 Hz", High="9 kHz", Tone="3.5 kHz", Output="-8 dB")
fx(grit, "saturator", Drive="6 dB", Curve="Fold", Mix="0.5")
fx(grit, "eq", Low_freq="180 Hz", Low_gain="-15 dB", Mid_1_freq="1.2 kHz", Mid_1_gain="3 dB")
grit_comp = fx(grit, "compressor", Threshold="-24 dB", Ratio="6", Attack="1 ms", Release="90 ms")

# --- Synths ----------------------------------------------------------------
lead = track("Lead sync", "Sync lead", -4.0)
fx(lead, "overdrive", Drive="8 dB", Low="250 Hz", High="12 kHz", Tone="7 kHz", Output="-6 dB")
lead_filter = fx(lead, "filter", Type="Low-pass", Cutoff="14 kHz", Resonance="0.25")
lead_comp = fx(lead, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

wide = track("Lead wide", "Supersaw lead", 1.0, Amp_attack="1 ms", Reverb="Off")
wide_comp = fx(wide, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

arp = track("Arp", "Arp acid", 4.0, Filter_1_cutoff="1.8 kHz", Filter_1_resonance="55 %", Filter_1_env="2.5 oct")
fx(arp, "overdrive", Drive="10 dB", Low="200 Hz", High="10 kHz", Tone="4 kHz", Output="-8 dB")
arp_comp = fx(arp, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="100 ms")

shout = track("Shout", "Vocal lead", -14.0)
fx(shout, "redux", Bits="6", Rate="16 kHz", Mix="0.7")
fx(shout, "overdrive", Drive="20 dB", Low="300 Hz", High="10 kHz", Tone="5 kHz", Output="-10 dB")

pad = track("Drone", "Dark drone", -15.0)
fx(pad, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
pad_comp = fx(pad, "compressor", Threshold="-30 dB", Ratio="6", Attack="1 ms", Release="160 ms")
riser = track("Riser", "Riser", -14.0)

for dev in (sub_comp, grit_comp, lead_comp, wide_comp, arp_comp, pad_comp):
    s.call("console", quiet=True, line=f"sidechain d{dev} {kick}")

# --- Returns and master ----------------------------------------------------
s.call("console", quiet=True, line="addreturn Reverb")
s.call("console", quiet=True, line="addreturn Delay")
chan_fx("r1", "reverb", Type="Classic", Size="0.7", Damping="0.5", Mix="1.0", **{"Pre-delay": "15 ms"})
chan_fx("r2", "delay", Sync="1/8 dotted", Feedback="0.45", Low_cut="400 Hz", **{"Ping-pong": "On"},
        High_cut="6 kHz", Mix="1.0")
for n, r1, r2 in [(clap, "-13db", None), (snare, "-16db", None), (perc, "-14db", "-12db"),
                  (lead, "-20db", "-14db"), (wide, "-22db", None), (arp, None, "-10db"),
                  (shout, "-16db", "-10db"), (riser, "-6db", None), (pad, "-12db", None),
                  (tom, "-12db", None)]:
    if r1:
        s.call("console", quiet=True, line=f"send {n} r1 {r1}")
    if r2:
        s.call("console", quiet=True, line=f"send {n} r2 {r2}")

chan_fx("master", "eq", Low_freq="90 Hz", Low_gain="-1 dB", Mid_1_freq="350 Hz", Mid_1_gain="-2.5 dB",
        Mid_2_freq="3 kHz", Mid_2_gain="2.5 dB", High_freq="8 kHz", High_gain="4 dB")
chan_fx("master", "glue", Threshold="-12 dB", Ratio="4:1", Attack="3 ms", Makeup="2 dB")
chan_fx("master", "saturator", Drive="3 dB", Curve="Tape")
master_lim = chan_fx("master", "limiter", Gain="10 dB", Ceiling="-1.0 dB", True_peak="On")


# --- Patterns --------------------------------------------------------------
def four(bars, pitch=36, vel=127, length=0.45):
    return [N(pitch, b * 4 + q, length, vel) for b in range(bars) for q in range(4)]


def bass_bars(bars, start_bar, octave_jump=True):
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4]
        for q in range(4):
            t = b * 4 + q
            top = r + 12 if octave_jump else r
            notes += [N(r, t + 0.25, 0.2, 95), N(top, t + 0.5, 0.2, 118), N(r, t + 0.75, 0.2, 100)]
    return notes


def backbeat(bars, vel=118):
    return [N(60, b * 4 + q, 0.3, vel) for b in range(bars) for q in (1, 3)]


def hat_bars(bars):
    notes = []
    for b in range(bars):
        for q in range(4):
            t = b * 4 + q
            notes += [N(60, t + 0.5, 0.15, 108), N(60, t + 0.25, 0.05, 55), N(60, t + 0.75, 0.05, 66)]
    return notes


# Industrial metal: a syncopated line of 2 bars.
METAL = [(0.75, 100), (1.75, 80), (2.5, 110), (3.75, 90), (4.75, 100), (5.5, 85), (6.25, 70), (7.5, 115)]


def metal_bars(bars):
    return [N(48, b2 * 8 + t, 0.1, v) for b2 in range(bars // 2) for t, v in METAL]


def tom_fill():
    # Last beat and a half of a bar: falling 16ths.
    pitches = [52, 52, 50, 50, 47, 47]
    return [N(p, 2.5 + i * 0.25, 0.2, 100 + i * 4) for i, p in enumerate(pitches)]


RIFF = [
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (72, 2, .75), (70, 3, .5), (68, 3.5, .5)],
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (75, 2, .75), (72, 3, .5), (68, 3.5, .5)],
    [(73, 0, .5), (73, .75, .25), (72, 1.5, .5), (68, 2, .75), (65, 3, .5), (68, 3.5, .5)],
    [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (72, 2, 1.0), (67, 3.25, .25), (68, 3.5, .5)],
]


def lead_bars(bars, start_bar, octave=0, vel=112):
    return [N(p + 12 * octave, b * 4 + t, l, vel)
            for b in range(bars) for p, t, l in RIFF[(start_bar + b) % 4]]


# Acid arp: chord tones of each bar, 16ths, up and down.
CHORD = {41: [65, 68, 72, 77], 37: [61, 65, 68, 73], 39: [63, 68, 70, 75]}


def arp_bars(bars, start_bar):
    notes = []
    for b in range(bars):
        tones = CHORD[ROOTS[(start_bar + b) % 4]]
        seq = tones + tones[::-1][1:3] + tones[1:3] + tones[::-1] + tones[1:3] + tones[:2]
        for i in range(16):
            notes.append(N(seq[i % len(seq)], b * 4 + i * 0.25, 0.18, 120 if i % 4 == 0 else 90))
    return notes


HOOK = [(65, 0, .4), (65, .5, .4), (65, 1, .4), (68, 1.5, .8), (63, 2.5, .4), (65, 3, .9)]


def hook_at(bar_offsets, first_bar):
    """Put the hook on these bars of a clip."""
    notes = []
    for b in bar_offsets:
        root = ROOTS[(first_bar - 1 + b) % 4]
        for p, t, l in HOOK:
            notes.append(N(68 if (p == 67 and root == 37) else p, b * 4 + t, l, 127))
    return notes


def pad_bars(bars, start_bar):
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4] + 24
        notes.append(N(r, b * 4, 4, 90))
    return notes


def snare_roll():
    notes = [N(60, i * 0.5, 0.1, 60 + i * 3) for i in range(8)]
    notes += [N(60, 4 + i * 0.25, 0.08, 85 + i * 2) for i in range(12)]
    notes += [N(60, 7 + i * 0.125, 0.05, 110 + i * 2) for i in range(8)]
    return notes


# --- Arrangement (bars are 1-based) ---------------------------------------
# Intro 1-8, build 9-16, drop A 17-32, break 33-40, drop B 41-56, outro 57-64.
clip(kick, 5, 28, four(28), "kick A")
clip(kick, 41, 24, four(24), "kick B")
clip(click, 17, 16, four(16, 60, 110, 0.1), "click A")
clip(click, 41, 16, four(16, 60, 110, 0.1), "click B")
clip(hats, 1, 32, hat_bars(32), "hats A")
clip(hats, 41, 20, hat_bars(20), "hats B")
clip(perc, 13, 4, metal_bars(4), "metal build")
clip(perc, 17, 16, metal_bars(16), "metal A")
clip(perc, 41, 16, metal_bars(16), "metal B")
for bar in (16, 24, 32, 48, 56):
    clip(tom, bar, 1, tom_fill(), f"fill {bar}")
clip(sub, 9, 24, bass_bars(24, 0, octave_jump=False), "sub A")
clip(sub, 41, 20, bass_bars(20, 0, octave_jump=False), "sub B")
clip(grit, 17, 16, bass_bars(16, 0), "grit A")
clip(grit, 41, 20, bass_bars(20, 0), "grit B")
clip(clap, 13, 20, backbeat(20), "clap A")
clip(clap, 41, 16, backbeat(16), "clap B")
clip(snare, 17, 16, backbeat(16), "snare A")
clip(snare, 39, 2, snare_roll(), "roll")
clip(snare, 41, 16, backbeat(16), "snare B")
clip(lead, 17, 16, lead_bars(16, 0), "riff A")
clip(lead, 33, 8, lead_bars(8, 0), "riff break")
clip(lead, 41, 16, lead_bars(16, 0) + lead_bars(16, 0, octave=1, vel=95), "riff B")
clip(wide, 17, 16, lead_bars(16, 0, vel=100), "wide A")
clip(wide, 41, 16, lead_bars(16, 0, vel=100), "wide B")
clip(arp, 25, 8, arp_bars(8, 0), "arp A")
clip(arp, 41, 16, arp_bars(16, 0), "arp B")
clip(shout, 13, 4, hook_at([2, 3], 13), "hook build")
clip(shout, 17, 16, hook_at([3, 7, 11, 15], 17), "hook A")
clip(shout, 33, 8, hook_at([3], 33), "hook break")
clip(shout, 41, 16, hook_at([1, 3, 5, 7, 9, 11, 13, 15], 41), "hook B")
clip(pad, 1, 64, pad_bars(64, 0), "drone")
clip(riser, 13, 4, [N(53, 0, 16, 90)], "riser build")
clip(riser, 37, 4, [N(53, 0, 16, 110)], "riser")

for bar, name in [(1, "Intro"), (9, "Build"), (17, "Drop A"), (33, "Break"), (41, "Drop B"), (57, "Outro")]:
    s.call("console", quiet=True, line=f"loc {bar} {name}")


# --- Drum bus: the drums go through one group with glue and drive ---------
out = s.call("console", quiet=True, line=f"grouptracks {kick} {click} {clap} {snare} {hats} {perc} {tom}")
print("group:", out[:300])
group = next(t["track"] for t in info()["tracks"] if t.get("kind") == "group" or "group" in t["name"].lower())
s.call("track_set", quiet=True, track=group, name="Drum bus")
s.call("track_set", quiet=True, track=group, volume_db=-1.5)
fx(group, "glue", Threshold="-14 dB", Ratio="4:1", Attack="3 ms", Makeup="3 dB")
fx(group, "overdrive", Drive="10 dB", Low="50 Hz", High="9 kHz", Tone="4 kHz", Output="-6 dB", Mix="0.35")


# --- Automation (beats from the song start) -------------------------------
def beat(bar):
    return (bar - 1) * 4.0


s.call("automation_write", quiet=True, owner=str(lead), target=f"d{lead_filter}:2", replace=True, points=[
    {"beat": beat(32.75), "value": 14000}, {"beat": beat(33), "value": 500},
    {"beat": beat(37), "value": 900}, {"beat": beat(41), "value": 14000}])
s.call("automation_write", quiet=True, owner=str(lead), target="volume", replace=True, points=[
    {"beat": beat(32.9), "value": "-4db"}, {"beat": beat(33), "value": "-11db"},
    {"beat": beat(37), "value": "-11db"}, {"beat": beat(41), "value": "-4db"}])
s.call("automation_write", quiet=True, owner="master", target="volume", replace=True, points=[
    {"beat": beat(61), "value": "0db"}, {"beat": beat(65), "value": "-40db"}])

s.call("project_save")
print(s.call("console", quiet=True, line="tracks"))
s.close()

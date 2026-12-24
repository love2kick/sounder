"""Build "Neon Sakura Overdrive" v2 (J-Core, 180 BPM, A major) from scratch through MCP.

Run from the repo root: python3 demo/jcore/build_jcore.py
The project goes to demo/jcore/neon_sakura_overdrive.sounder.

Structure (bars, 1-based):
  1-16    Intro      filtered Amen (opens), choir pad, granular vocal cloud, FM bells and
                     piano from 9, Mono arp teaser from 13
  17-24   Build 1    hardcore kick in quarters, bass, FM chip teaser, Amen chops, snare roll,
                     riser, "check this out"
  25-56   Drop A     kick, snare+clap backbeat, electro hats, wavetable offbeat bass,
                     Supernova hook, unison-16 saw layer, piano stabs; Mono arp from 33;
                     Amen top, rolling bass, FM chip from 41-56
  57-72   Breakdown  piano, pad, granular cloud, FM bells, half-time Amen with a half-time
                     snare+clap, filtered saw hook and Mono arp 65-72
  73-80   Build 2    kick build, Amen chops and rolls, snare roll, riser, count-in vocal
  81-112  Drop B     gabber kick, Amen without its kick + backbeat, rolling bass + reese,
                     hook + FM chip ornaments, whistle from 89; chopped Amen, gallop kick,
                     bounce bass and Mono arp 97-112
  113-128 Outro      Amen with its kick, piano, pad, cloud; the Amen filter closes, fade out

v2 (2026-12-21): see NOTES.md, section "v2". The snare of v1 was a thin noise sample
(75 % of its energy over 4 kHz) under an EQ that cut its body and, in the breakdown, a
2.5 kHz low-pass on the Amen. Now a separate "Snare" drum machine (hardcore kit) plays
the backbeat in all drops and in the breakdown, outside the Amen filter.
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp import Sounder  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
HERE = f"{ROOT}/demo/jcore"
PROJECT = f"{HERE}/neon_sakura_overdrive.sounder"
PRE = f"preset:{ROOT}/presets/"
KITS = f"{ROOT}/demo/kits/"
AUDIO = f"{ROOT}/demo/audio/"
DRUMS = f"{AUDIO}drums/"
BPM = 180

# Track volumes (dB) and the limiter gain. The hearing tools tuned them (see NOTES.md).
MIX = dict(kick=-4.0, snare=0.0, hats=-7.0, amen=-4.0, hits=-8.0, bass=-3.0, reese=-2.0,
           hook=-4.5, saw=-10.0, piano=-6.0, chip=-12.0, bells=-14.0, arp=-7.0, vox=0.0,
           cloud=2.0, pad=-13.0, whistle=-22.0, riser=-16.0, limiter_gain=2.5)
# Gain (dB) before the effects of the synth tracks (v1 round 1: the synths were 13-20 LU
# under the kick without it).
BOOST = dict(bass=6, reese=6, hook=10, saw=8, piano=10, chip=6, bells=4, arp=6, pad=10, whistle=10)

s = Sounder()
print("sounder pid", s.p.pid, flush=True)
s.call("project_new")
s.call("transport", tempo=BPM, signature="4/4", metronome=False)
s.call("scale_set", root="A", scale="major")
s.call("project_save", path=PROJECT)


def j(text):
    return json.loads(text)


def info():
    return j(s.call("project_info", quiet=True))


def new_track(name, volume_db, plugin=None, preset=None):
    n = j(s.call("track_add", quiet=True, kind="midi", name=name))["track"]
    if plugin:
        s.call("device_add", quiet=True, key=plugin, track=n)
    if preset:
        s.call("device_add", quiet=True, key=PRE + preset + ".sounderpreset", track=n)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


def patch(n, **parts):
    return s.call("synth_patch_write", quiet=True, track=n, patch=parts)


def mod(n, source, target, amount, **kw):
    return s.call("mod_route", quiet=True, track=n, source=source, target=target, amount=amount, **kw)


def setp(n, **params):
    for k, v in params.items():
        s.call("param_set", quiet=True, track=n, param=k.replace("_", " "), value=v)


def fx(n, kind, channel=None, position=None, **params):
    where = {"channel": channel} if channel else {"track": n}
    dev = j(s.call("device_add", quiet=True, key="effect:" + kind, position=position, **where))["new_devices"][-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def boost(n, db):
    """Put a utility with a gain at the start of the effect chain of a track."""
    fx(n, "utility", position=1, Gain=db)


def inst_param(n, name):
    items = j(s.call("params_read", quiet=True, track=n))["items"]
    return next(p["param"] for p in items if p["name"] == name)


def drum_track(name, volume_db, kit, pads=(), **params):
    n = new_track(name, volume_db, plugin="instrument:drums")
    s.call("console", quiet=True, line=f"kit {n} {KITS}{kit}.sounderkit")
    for pad, sample in pads:
        s.call("device_add", quiet=True, key=f"sample:{DRUMS}{sample}.wav", track=n, pad=pad)
    setp(n, **params)
    return n


def clip(n, bar, bars, notes, name):
    cid = j(s.call("clip_create", quiet=True, track=n, bar=bar, bars=bars, name=name))["clip"]
    for i in range(0, len(notes), 900):
        s.call("notes_write", quiet=True, track=n, clip=cid, notes=notes[i:i + 900],
               mode="replace" if i == 0 else "add")
    return cid


def N(pitch, start, length, vel=100):
    return {"pitch": pitch, "start": round(start, 4), "length": length, "velocity": max(1, min(127, int(vel)))}


def shift(notes, beats):
    return [dict(n, start=round(n["start"] + beats, 4)) for n in notes]


def beat_at(bar):
    return (bar - 1) * 4.0


# --- Harmony ---------------------------------------------------------------
# Drops: D E C#m F#m (IV V iii vi, the "royal road"). Intro and breakdown: F#m D A E.
DROP = [[62, 66, 69], [64, 68, 71], [61, 64, 68], [61, 66, 69]]
DROP_ROOT = [38, 40, 37, 42]
CALM = [[61, 66, 69], [62, 66, 69], [61, 64, 69], [59, 64, 68]]
CALM_ROOT = [42, 38, 45, 40]

# =============================================================================
# Drums: five drum machines with the kits of demo/kits
# =============================================================================
# Kick: hardcore kit. 36 gabber kick (drop B), 37 hardcore kick (the rest).
KG, KH = 36, 37
kick = drum_track("Kick", MIX["kick"], "hardcore", **{
    "Pad 1 Sustain": "0 %", "Pad 1 Decay": "300 ms", "Pad 2 Sustain": "0 %", "Pad 2 Decay": "300 ms"})
fx(kick, "eq", Low_freq="50 Hz", Low_gain="2 dB", Mid_1_freq="250 Hz", Mid_1_gain="-4 dB",
   Mid_2_freq="3 kHz", Mid_2_gain="3 dB")
fx(kick, "saturator", Drive="4 dB", Curve="Hard")

# Snare: hardcore kit. 38 gets the tight snare (crack and rolls), 39 big clap,
# 40 gated snare (the body of the backbeat). The clap tail is cut to 260 ms.
SN, CL, SG = 38, 39, 40
snare = drum_track("Snare", MIX["snare"], "hardcore", [(3, "snares/snare_tight")], **{
    "Pad 4 Sustain": "0 %", "Pad 4 Decay": "260 ms", "Pad 5 Drive": "4 dB"})
fx(snare, "eq", Low_freq="120 Hz", Low_gain="-5 dB", Mid_1_freq="400 Hz", Mid_1_gain="-2 dB",
   Mid_2_freq="2.2 kHz", Mid_2_gain="4 dB", High_freq="8 kHz", High_gain="2 dB")
fx(snare, "glue", Threshold="-14 dB", Ratio="4:1", Attack="3 ms", Makeup="2 dB")

# Hats: electro kit. 42 closed metal hat, 44 pedal hat, 45 clave, 46 open hat,
# 47 laser, 50 shaker, 51 ride bell.
HC, HP, CLV, HO, LZ, SH, RB = 42, 44, 45, 46, 47, 50, 51
hats = drum_track("Hats", MIX["hats"], "electro", **{"Pad 11 Decay": "140 ms", "Pad 11 Sustain": "0 %",
                                                    "Pad 15 Level": "-6 dB", "Pad 12 Level": "-8 dB"})
fx(hats, "eq", Low_freq="400 Hz", Low_gain="-12 dB", High_freq="10 kHz", High_gain="-2 dB")

# Amen: acoustic-ish kit (909 kick, crash dark, ride metal); pad 3 gets the industrial
# snare (v1: a noise snare with no body).
K, ASN, CR, RD = 36, 38, 49, 51
amen = drum_track("Amen", MIX["amen"], "acoustic-ish", [(3, "snares/snare_industrial")], **{
    "Pad 1 Drive": "6 dB", "Pad 3 Drive": "8 dB", "Pad 3 Tune": "+2 st", "Pad 16 Level": "-6 dB",
    # Round 2: the body of this snare rings at 220 Hz (A3, render_variants of pad 3: -9.5 dB
    # at 198 Hz without it). It is in the key; a short decay keeps it from a constant tone.
    "Pad 3 Sustain": "0 %", "Pad 3 Decay": "220 ms",
    "Pad 14 Level": "-4 dB",
    # The metal ride: a high-pass keeps it out of the low mids, a short decay.
    "Pad 16 Filter": "High pass", "Pad 16 Cutoff": "600 Hz", "Pad 16 Sustain": "0 %", "Pad 16 Decay": "400 ms"})
amen_filter = fx(amen, "filter", Type="Low-pass", Cutoff="20 kHz", Resonance="0.3")
fx(amen, "eq", Low_freq="120 Hz", Low_gain="-6 dB", Mid_2_freq="1.8 kHz", Mid_2_gain="3 dB")
fx(amen, "glue", Threshold="-16 dB", Ratio="4:1", Attack="10 ms", Makeup="4 dB")
fx(amen, "overdrive", Drive="10 dB", Low="60 Hz", High="10 kHz", Tone="5 kHz", Output="-7 dB", Mix="0.4")

# FX hits: hardcore kit. 36 impact, 37 downer, 47 zap, 48 riser hit, 49 crash bright,
# 50 reverse cymbal.
IMP, DWN, ZAP, RSH, CRB, REV = 36, 37, 47, 48, 49, 50
hits = drum_track("FX hits", MIX["hits"], "hardcore", [(1, "fx/impact"), (2, "fx/downer")])
fx(hits, "eq", Low_freq="200 Hz", Low_gain="-6 dB")

# =============================================================================
# Bass: Synth v2 wavetable bass with movement
# =============================================================================
bass = new_track("Bass", MIX["bass"], preset="builtin.synth2/Init")
s.call("wavetable_make", quiet=True, track=bass, osc=1, frames=64, name="Sakura growl",
       formula="sin(2*pi*x + (0.6 + 4*y)*sin(2*pi*x)) * (1 - 0.45*y) + 0.45*y*(2*x - 1)")
s.call("wavetable_make", quiet=True, track=bass, osc=2, factory="Sync Saw")
patch(bass, params={
    "Voice mode": "Mono", "Glide": "Legato", "Glide time": "25 ms",
    "Osc 1 level": "100 %", "Osc 1 warp 1": "Bend +", "Osc 1 depth 1": "15 %",
    "Osc 2 level": "40 %", "Osc 2 fine": "-6 ct", "Osc 2 warp 1": "Phase dist", "Osc 2 depth 1": "30 %",
    "Sub level": "75 %", "Sub wave": "Sine", "Sub octave": "-1",
    "Filter 1 type": "SVF morph", "Filter 1 cutoff": "900 Hz", "Filter 1 resonance": "30 %",
    "Filter 1 env": "2.5 oct", "Filter 1 key track": "40 %",
    "Filter env attack": "1 ms", "Filter env decay": "120 ms", "Filter env sustain": "10 %",
    "Amp attack": "1 ms", "Amp decay": "180 ms", "Amp sustain": "55 %", "Amp release": "30 ms",
    "FX 1 type": "Fold", "FX 1 amount": "25 %", "FX 2 type": "Hard drive", "FX 2 amount": "55 %",
    "Volume": "0.0 dB"})
# Voice route: the tones go through the filter, the fold and the drive; the sub goes
# around them to the output (a clean low end under the dirt).
patch(bass, route={"links": [
    {"from": "Osc 1", "to": "Filter 1", "level": 1}, {"from": "Osc 2", "to": "Filter 1", "level": 1},
    {"from": "Filter 1", "to": "FX 1", "level": 1}, {"from": "FX 1", "to": "FX 2", "level": 1},
    {"from": "FX 2", "to": "Out", "level": 1}, {"from": "Sub", "to": "Out", "level": 0.9}]})
# LFO 3: a drawn shape over one bar on the table position.
mod(bass, "LFO 3", "Osc 1 shape", 0.65, settings={
    "sync": 4.0, "mode": "free", "points": "0:0.1,0.25:0.8,0.375:0.3,0.5:1,0.75:0.2:step,0.875:0.6"})
# LFO 4: a triangle over two bars on the filter morph (low pass to band pass).
mod(bass, "LFO 4", "Filter 1 morph", 0.5, settings={"sync": 8.0, "mode": "free", "shape": "triangle"})
# Lane 1: 16th steps on the warp depth of oscillator 1.
mod(bass, "Lane 1", "Osc 1 depth 1", 0.45, settings={
    "steps": "0,0.7,0.2,1,0,0.8,0.3,0.6,0,1,0.1,0.7,0.2,0.9,0.4,1", "sync": 0.25})
# Macro 1: opens the bass section by section (cutoff and fold).
mod(bass, "Macro 1", "Filter 1 cutoff", 0.4)
mod(bass, "Macro 1", "FX 1 amount", 0.4)
bass_macro = inst_param(bass, "Macro 1")
fx(bass, "eq", Low_freq="30 Hz", Low_gain="-6 dB", Mid_1_freq="300 Hz", Mid_1_gain="-3 dB")
bass_sc = fx(bass, "compressor", Threshold="-26 dB", Ratio="8", Attack="1 ms", Release="80 ms")

# Reese: Synth v2 "Morph reese" for drop B, one octave over the bass, no sub.
reese = new_track("Reese", MIX["reese"], preset="builtin.synth2/Morph reese")
patch(reese, params={"Voice mode": "Mono", "Unison voices": "6", "Unison detune": "28 ct",
                     "Unison spread": "80 %", "Sub level": "0 %", "Amp attack": "5 ms",
                     "Amp release": "80 ms", "FX 1 type": "Tube drive", "FX 1 amount": "40 %"})
mod(reese, "LFO 3", "Osc 1 shape", 0.6, settings={"sync": 4.0, "mode": "free", "shape": "saw"})
mod(reese, "LFO 4", "Filter 1 cutoff", 0.3, settings={"sync": 2.0, "mode": "free", "shape": "sine"})
fx(reese, "eq", Low_freq="180 Hz", Low_gain="-18 dB", Mid_2_freq="1.5 kHz", Mid_2_gain="2 dB")
reese_sc = fx(reese, "compressor", Threshold="-28 dB", Ratio="8", Attack="1 ms", Release="90 ms")

# =============================================================================
# Leads
# =============================================================================
# Hook: Supernova wavetable (factory "Sync Saw") with table unison, two inserts and
# a kit envelope on the table position (a bright attack that closes).
hook = new_track("Hook", MIX["hook"], plugin="plugin:org.sounder.supernova",
                 preset="org.sounder.supernova/Hyper Table Saw")
s.call("wavetable_make", quiet=True, track=hook, osc=1, factory="Sync Saw")
patch(hook, params={"Voice mode": "Poly", "Table mix": "0.70", "Table unison": "8", "Table detune": "18.0 ct",
                    "Insert 1 type": "Hard drive", "Insert 1 amount": "0.30",
                    "Insert 2 type": "Formant", "Insert 2 amount": "0.25",
                    "Amp attack": "1 ms", "Amp release": "120 ms"})
mod(hook, "Env 4", "Table position", 0.6, settings={"attack": 0.001, "decay": 0.22, "sustain": 0.25})
fx(hook, "eq", Low_freq="220 Hz", Low_gain="-10 dB")
hook_sc = fx(hook, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

# Saw layer: Synth v2 "Hyper saw lead", unison 16 with Hyper, OTT and distortion.
saw = new_track("Saw layer", MIX["saw"], preset="builtin.synth2/Hyper saw lead")
patch(saw, params={"Unison voices": "16", "Unison detune": "22 ct", "Unison spread": "100 %",
                   "Amp attack": "1 ms", "Reverb": "Off", "Hyper": "On", "Hyper dimension": "80 %",
                   "Compressor": "On", "Compressor depth": "60 %", "Compressor up": "60 %",
                   "Drive": "On", "Drive mode": "Tube", "Drive amount": "20 %"})
saw_filter = fx(saw, "filter", Type="Low-pass", Cutoff="18 kHz", Resonance="0.2")
fx(saw, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
saw_sc = fx(saw, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

# Piano: Workstation "Bright Piano".
piano = new_track("Piano", MIX["piano"], plugin="plugin:org.sounder.workstation",
                  preset="org.sounder.workstation/Bright Piano")
fx(piano, "eq", Low_freq="250 Hz", Low_gain="-8 dB", Mid_1_freq="600 Hz", Mid_1_gain="-4 dB",
   Mid_2_freq="2.5 kHz", Mid_2_gain="4 dB", High_freq="7 kHz", High_gain="5 dB")
piano_sc = fx(piano, "compressor", Threshold="-22 dB", Ratio="4", Attack="1 ms", Release="100 ms")

# FM chip: FM6 matrix of 8 operators. Ops 1-2: a square-like chip voice (modulator at
# 2x with feedback). Ops 3-4: a short bell chime on the attack (ratio 3.5). Ops 5-6:
# an octave sine for weight. Op 7: noise-like feedback click.
chip = new_track("FM chip", MIX["chip"], plugin="plugin:org.sounder.fm6", preset="org.sounder.fm6/Matrix Bell 8")
patch(chip, params={
    "Op 1 coarse": "1.00", "Op 1 level 2": "96.00", "Op 1 level 3": "92.00", "Op 1 rate 4": "70.00",
    "Op 2 coarse": "2.00", "Op 2 output level": "80.00", "Op 2 level 2": "90.00", "Op 2 level 3": "80.00",
    "Op 3 coarse": "4.00", "Op 3 rate 2": "55.00", "Op 3 level 2": "0.00", "Op 3 level 3": "0.00",
    "Op 4 coarse": "3.00", "Op 4 fine": "50.00", "Op 4 rate 2": "60.00", "Op 4 level 2": "0.00",
    "Op 5 coarse": "0.50", "Op 5 output level": "85.00", "Op 5 level 3": "90.00", "Op 5 rate 4": "70.00",
    "Op 6 coarse": "1.00", "Op 6 output level": "60.00",
    "Op 7 coarse": "9.00", "Op 7 rate 2": "75.00", "Op 7 level 2": "0.00", "Op 7 level 3": "0.00"},
    fm_routing={"links": [{"from": 2, "to": 1, "level": 0.5}, {"from": 2, "to": 2, "level": 0.35},
                          {"from": 4, "to": 3, "level": 0.5}, {"from": 6, "to": 5, "level": 0.2},
                          {"from": 7, "to": 7, "level": 0.6}],
                "outputs": [{"op": 1, "level": 1.0}, {"op": 3, "level": 0.45},
                            {"op": 5, "level": 0.35}, {"op": 7, "level": 0.12}]})
fx(chip, "redux", Bits="8", Rate="24 kHz", Mix="0.5")
fx(chip, "eq", Low_freq="300 Hz", Low_gain="-10 dB")
chip_sc = fx(chip, "compressor", Threshold="-24 dB", Ratio="4", Attack="1 ms", Release="100 ms")

# FM bells: FM6 "Matrix Bell 8" (8 operators, 3 outputs) for the intro and the breakdown.
bells = new_track("FM bells", MIX["bells"], plugin="plugin:org.sounder.fm6", preset="org.sounder.fm6/Matrix Bell 8")
fx(bells, "eq", Low_freq="400 Hz", Low_gain="-12 dB")

# Arp: Mono with its note sequencer (16 steps of root, fifth, octave) on a held note
# per bar, filter 2 (SVF morph) in series, kit LFO 3 on the cutoff.
arp = new_track("Mono arp", MIX["arp"], plugin="plugin:org.sounder.mono")
ARP_STEPS = [0, 12, 7, 12, 19, 12, 7, 12, 0, 12, 7, 19, 24, 19, 12, 7]
patch(arp, params={
    "Saw": "0.30", "Pulse": "1.00", "Pulse width": "0.30", "Sub": "0.00",
    "Filter mode": "Low pass", "Cutoff": "2.50 kHz", "Resonance": "0.40", "Env amount": "1.50 oct",
    "Filter decay": "120 ms", "Filter sustain": "0.20", "Amp attack": "1 ms", "Amp release": "60 ms",
    "Filter 2 type": "SVF morph", "Filter 2 cutoff": "3.00 kHz", "Filter 2 resonance": "0.30",
    "Filter 2 morph": "0.50", "Filter routing": "Serial", "Volume": "-8.0 dB", "Sequencer": "On"},
    sequencer={"on": True, "steps": [{"note": n, "gate": 0.45, "velocity": 0.9 if i % 4 == 0 else 0.7,
                                      "accent": i % 4 == 0, "slide": False}
                                     for i, n in enumerate(ARP_STEPS)]})
mod(arp, "LFO 3", "Cutoff", 0.3, settings={"sync": 32.0, "mode": "free", "shape": "sine"})
arp_cut = inst_param(arp, "Cutoff")
fx(arp, "eq", Low_freq="300 Hz", Low_gain="-10 dB")
arp_sc = fx(arp, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="80 ms")

# Vox shots: Workstation zones of the demo vocal samples, played at their root (no pitch
# change). Round 1: the keys sit on tones of the scale (music_check counted the speech
# sample on C4 as a note out of the scale and as 150 clashes).
WORD_UP, CHECK, COUNT, ALIEN = 69, 73, 76, 81
vox = new_track("Vox shots", MIX["vox"], plugin="plugin:org.sounder.workstation")
patch(vox, zones=[{"file": AUDIO + "vocal_word_up.wav", "root": WORD_UP, "keys": [WORD_UP, WORD_UP]},
                  {"file": AUDIO + "vocal_check_this_out.wav", "root": CHECK, "keys": [CHECK, CHECK]},
                  {"file": AUDIO + "vocal_count_in.wav", "root": COUNT, "keys": [COUNT, COUNT]},
                  {"file": AUDIO + "fx_alien_shot.wav", "root": ALIEN, "keys": [ALIEN, ALIEN]}],
      params={"Amp release": "200 ms", "Amp sustain": "1.00", "Amp decay": "10.0 s", "Level": "0.0 dB"})
fx(vox, "eq", Low_freq="200 Hz", Low_gain="-8 dB", Mid_2_freq="3 kHz", Mid_2_gain="3 dB")

# Cloud: Sounder Patch instrument, factory patch "Granular cloud" on the "word up" sample.
cloud = new_track("Cloud", MIX["cloud"], plugin="instrument:patch")
s.call("console", quiet=True, line=f'patch {cloud} load "factory:Granular cloud"')
s.call("console", quiet=True, line=f"patch {cloud} sample 1 {AUDIO}vocal_word_up.wav")
# Round 1: the cloud was silent. The grain position (0.4 of the file and the drift) read
# the silence after the word. Knob 1 at 0 % moves the grains to the start of the file.
setp(cloud, **{"Knob 1": "0 %", "Knob 2": "40 %", "Knob 5": "100 %"})
fx(cloud, "eq", Low_freq="300 Hz", Low_gain="-12 dB")

# Pad: Supernova "Table Glass Pad" with the factory table "Choir Ooh Aah" and a drawn
# kit LFO over 4 bars on the table position.
pad = new_track("Pad", MIX["pad"], plugin="plugin:org.sounder.supernova",
                preset="org.sounder.supernova/Table Glass Pad")
s.call("wavetable_make", quiet=True, track=pad, osc=1, factory="Choir Ooh Aah")
patch(pad, params={"Voice mode": "Poly"})
mod(pad, "LFO 5", "Table position", 0.8, settings={
    "sync": 16.0, "mode": "free", "points": "0:0,0.3:1,0.55:0.4,0.8:0.9,1:0"})
fx(pad, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
pad_sc = fx(pad, "compressor", Threshold="-34 dB", Ratio="6", Attack="1 ms", Release="150 ms")

# Whistle (master v3): Supernova "Vibrato Whistle", a quiet counter melody in drop B.
whistle = new_track("Whistle", MIX["whistle"], plugin="plugin:org.sounder.supernova",
                    preset="org.sounder.supernova/Vibrato Whistle")
patch(whistle, params={"Voice mode": "Poly"})

riser = new_track("Riser", MIX["riser"], plugin="plugin:org.sounder.supernova",
                  preset="org.sounder.supernova/Noise Sweep")
patch(riser, params={"Voice mode": "Poly"})
riser_filter = fx(riser, "filter", Type="High-pass", Cutoff="200 Hz", Resonance="0.4")

for name, n in [("bass", bass), ("reese", reese), ("hook", hook), ("saw", saw), ("piano", piano),
                ("chip", chip), ("bells", bells), ("arp", arp), ("pad", pad), ("whistle", whistle)]:
    boost(n, BOOST[name])

for dev in (bass_sc, reese_sc, hook_sc, saw_sc, piano_sc, chip_sc, arp_sc, pad_sc):
    s.call("console", quiet=True, line=f"sidechain d{dev} {kick}")

# --- Returns and master ----------------------------------------------------
s.call("console", quiet=True, line="addreturn Reverb")
s.call("console", quiet=True, line="addreturn Delay")
fx(None, "reverb", channel="r1", Type="Classic", Size="0.75", Damping="0.4", Mix="1.0", **{"Pre-delay": "20 ms"})
fx(None, "eq", channel="r1", Low_freq="300 Hz", Low_gain="-12 dB")
fx(None, "delay", channel="r2", Sync="1/8 dotted", Feedback="0.4", Low_cut="400 Hz", High_cut="7 kHz",
   Mix="1.0", **{"Ping-pong": "On"})
for n, r1, r2 in [(snare, "-18db", None), (hits, "-12db", None), (hook, "-16db", "-18db"),
                  (saw, "-18db", None), (piano, "-14db", "-20db"), (chip, "-18db", "-14db"),
                  (bells, "-10db", "-12db"), (arp, "-20db", "-14db"), (vox, "-14db", "-12db"),
                  (cloud, "-10db", None), (pad, "-10db", None), (riser, "-8db", None),
                  (amen, "-22db", None), (whistle, "-12db", "-14db")]:
    if r1:
        s.call("console", quiet=True, line=f"send {n} r1 {r1}")
    if r2:
        s.call("console", quiet=True, line=f"send {n} r2 {r2}")

fx(None, "filter", channel="master", Type="High-pass", Cutoff="25 Hz", Resonance="0.1")  # DC
fx(None, "eq", channel="master", Low_freq="40 Hz", Low_gain="0 dB", Mid_1_freq="350 Hz", Mid_1_gain="-2 dB",
   High_freq="9 kHz", High_gain="1.5 dB")
fx(None, "glue", channel="master", Threshold="-12 dB", Ratio="2:1", Attack="10 ms", Makeup="1 dB")
# Master v2: a soft clip takes the kick peaks, so the limiter does not pump the mix.
fx(None, "saturator", channel="master", Drive="3 dB", Curve="Tape")
master_lim = fx(None, "limiter", channel="master", Gain=f"{MIX['limiter_gain']} dB", Ceiling="-1.2 dB",
                True_peak="On", Release="150 ms")


# --- Drum patterns (16th steps, 0-based in the bar) ------------------------
def hits_at(steps, pitch, vel, bar=0, length=0.2):
    return [N(pitch, bar * 4 + st * 0.25, length, vel) for st in steps]


# The Amen: the classic 2-bar figure, then bar 3 and the famous bar 4.
# Each entry: (step, pad, velocity). Ghost notes have low velocities.
AMEN = [
    [(0, K, 120), (2, K, 110), (10, K, 112), (11, K, 105),
     (4, ASN, 122), (7, ASN, 62), (9, ASN, 66), (12, ASN, 118), (15, ASN, 58)],
    [(0, K, 120), (2, K, 110), (10, K, 112), (11, K, 105),
     (4, ASN, 122), (7, ASN, 62), (9, ASN, 66), (12, ASN, 118), (15, ASN, 58)],
    [(0, K, 120), (2, K, 110), (10, K, 112),
     (4, ASN, 122), (7, ASN, 62), (9, ASN, 66), (14, ASN, 116)],
    [(1, ASN, 60), (2, K, 115), (10, K, 112),
     (4, ASN, 122), (7, ASN, 62), (9, ASN, 66), (14, ASN, 116)],
]


def amen_bar(i, kick=True, ride=True, vel=1.0):
    notes = []
    for st, pad_, v in AMEN[i % 4]:
        if pad_ == K and not kick:
            continue
        notes.append(N(pad_, st * 0.25, 0.2, v * vel))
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
            out += shift(roll(ASN, 1, 4, 80, 115), i)
        elif sl == "r32":
            out += shift(roll(ASN, 1, 8, 70, 124), i)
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


def four(bars, pitch=KH, vel=127, fill_every=8):
    out = []
    for b in range(bars):
        for q in range(4):
            out.append(N(pitch, b * 4 + q, 0.5, vel))
        if fill_every and (b + 1) % fill_every == 0:
            out.append(N(pitch, b * 4 + 3.5, 0.25, 118))
    return out


def gallop(bars, pitch=KG):
    """Four on the floor with one 8th pickup at the end of each fourth bar (master v2)."""
    out = four(bars, pitch, fill_every=0)
    for b in range(3, bars, 4):
        out.append(N(pitch, b * 4 + 3.5, 0.2, 108))
    return out


def kick_build(pitch=KH):
    """Bars 73-80: quarters for 4 bars, 8ths for 2, 16ths for 2, the last beat empty."""
    out = [N(pitch, q, 0.5, 120) for q in range(16)]
    out += [N(pitch, 16 + i * 0.5, 0.4, 110 + i) for i in range(16)]
    out += [N(pitch, 24 + i * 0.25, 0.2, 100 + i) for i in range(28)]
    return out


def backbeat(bars, fills=True, vel=1.0):
    """The snare track in the drops: gated snare + big clap + tight snare on 2 and 4.
    A 16th pickup at the end of each fourth bar, a short roll at the end of each eighth bar."""
    out = []
    for b in range(bars):
        for st in (4, 12):
            out += [N(SG, b * 4 + st * 0.25, 0.2, 118 * vel), N(CL, b * 4 + st * 0.25, 0.2, 110 * vel),
                    N(SN, b * 4 + st * 0.25, 0.2, 92 * vel)]
        if fills and b % 8 == 7:
            out += [N(SN, b * 4 + 3 + i * 0.125, 0.1, 80 + i * 5) for i in range(8)]
        elif fills and b % 4 == 3:
            out += hits_at([14, 15], SN, 86 * vel, b)
    return out


def backbeat_half(bars):
    """Breakdown: a half-time backbeat (snare and clap on beat 3), a ghost each second bar."""
    out = []
    for b in range(bars):
        out += [N(SG, b * 4 + 2, 0.2, 108), N(CL, b * 4 + 2, 0.2, 100), N(SN, b * 4 + 2, 0.2, 84)]
        if b % 2 == 1:
            out.append(N(SN, b * 4 + 3.5, 0.1, 60))
    return out


def snare_roll(bars):
    """A snare roll that speeds up: 8ths (first half), 16ths, then 32nds to the last 16th."""
    q = bars * 4
    out = [N(SN, i * 0.5, 0.2, 60 + 30 * i / q) for i in range(q)]
    out += [N(SN, q / 2 + i * 0.25, 0.1, 90 + 15 * i / q) for i in range(q)]
    out += [N(SN, q * 0.75 + i * 0.125, 0.06, 105 + 20 * i / (2 * q)) for i in range(2 * q - 2)]
    # The gated snare marks each bar of the roll.
    out += [N(SG, b * 4, 0.2, 90 + 6 * b) for b in range(bars)]
    return out


def hat_bars(bars, variant):
    """Electro hats: open hat on the offbeats, closed metal 16ths; shaker in A2/B; ride
    bell on the beat in B; clave and laser accents."""
    out = []
    for b in range(bars):
        t = b * 4
        if variant == "intro":
            out += [N(HP, t + q, 0.1, 70) for q in range(4)]
            out += [N(HC, t + q + 0.5, 0.1, 64) for q in range(4)]
            continue
        if variant == "break":
            out += [N(CLV, t + st * 0.25, 0.1, 90) for st in (0, 3, 6, 10, 12)]
            out += [N(SH, t + st * 0.25, 0.1, 50 if st % 2 else 70) for st in range(0, 16, 2)]
            continue
        out += [N(HO, t + q + 0.5, 0.25, 100) for q in range(4)]
        out += [N(HC, t + q + 0.25, 0.05, 52) for q in range(4)] + [N(HC, t + q + 0.75, 0.05, 60) for q in range(4)]
        if variant in ("A2", "B", "B2"):
            out += [N(SH, t + st * 0.25, 0.1, 44 if st % 2 else 62) for st in range(16)]
        if variant in ("B", "B2"):
            out += [N(RB, t + q, 0.2, 70) for q in range(4)]
        if b % 4 == 3:
            out += [N(LZ, t + 3.5, 0.2, 90)]
        if b % 2 == 1:
            out += [N(CLV, t + 2.75, 0.1, 84)]
    return out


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


def bass_bounce(bars, roots):
    """Drop B2 bass (master v3): the offbeat root, the octave on the last 16th of each
    beat, and a root-fifth-octave-next root run at the end of each fourth bar."""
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


# Reese tones over D E C#m F#m: a chord tone over the bass (round 1: the root one octave
# up made 1400 unisons with the octave notes of the bass), and the next chord tone up.
REESE_LOW = [54, 56, 52, 57]
REESE_HIGH = [57, 59, 56, 61]


def reese_line(bars):
    """Reese in drop B: a held chord tone from the offbeat of beat 1, then the next chord
    tone up and back on the last two 8ths of the bar."""
    out = []
    for b in range(bars):
        lo, hi = REESE_LOW[b % 4], REESE_HIGH[b % 4]
        out += [N(lo, b * 4 + 0.5, 2.4, 110), N(hi, b * 4 + 3.0, 0.45, 100), N(lo, b * 4 + 3.5, 0.45, 104)]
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


def bell_bars(bars, chords, per_chord=2):
    """FM bells: chord tones two octaves up on beat 1 and the 8th before beat 3."""
    out = []
    for b in range(bars):
        ch = chords[(b // per_chord) % 4]
        out += [N(ch[b % 3] + 12, b * 4, 1.5, 90), N(ch[(b + 1) % 3] + 12, b * 4 + 2.5, 1.5, 80)]
    return out


def arp_bars(bars, roots, octave=2):
    """The Mono sequencer plays its 16 steps over one held root per bar."""
    return [N(roots[b % 4] + 12 * octave, b * 4, 3.95, 100) for b in range(bars)]


def chip_teaser(bars):
    """The first two bars of the hook an octave up, as a call in the build."""
    out = []
    for b in range(bars):
        if b % 2 == 0:
            out += shift(hook_bars(1, octave=1, vel=100), b * 4)
    return out


# =============================================================================
# Arrangement
# =============================================================================
# Intro 1-16
clip(amen, 1, 8, amen_bars(8), "amen intro")
clip(amen, 9, 8, amen_bars(6) + shift(amen_chop(CHOP_A[:8]), 24), "amen intro 2")
clip(pad, 1, 16, pad_bars(16, CALM, 2), "pad intro")
clip(cloud, 1, 16, pad_bars(16, [[c[0] + 12] for c in CALM], 2), "cloud intro")
clip(piano, 9, 8, [dict(n, velocity=n["velocity"] - 24) for n in piano_broken(8, CALM, 2)], "piano intro")
clip(bells, 9, 8, bell_bars(8, CALM), "bells intro")
# The teaser follows the piano chords of bars 13-16 (A, A, E, E; round 3: minor ninths).
clip(arp, 13, 4, arp_bars(4, [45, 45, 40, 40]), "arp teaser")
clip(hats, 9, 8, hat_bars(8, "intro"), "hats intro")
clip(snare, 15, 2, shift(snare_roll(1), 4), "pickup")

# Build 1: 17-24
clip(kick, 17, 8, [N(KH, q, 0.5, 118) for q in range(24)] + [N(KH, 24 + i * 0.5, 0.4, 116) for i in range(8)], "kick build 1")
clip(amen, 17, 4, amen_chop(CHOP_BUILD), "amen chop build")
clip(bass, 17, 8, bass_off(8, DROP_ROOT), "bass build")
clip(chip, 17, 8, chip_teaser(8), "chip teaser")
clip(piano, 17, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 6, 12]), "piano build")
clip(pad, 17, 8, pad_bars(8, DROP), "pad build")
clip(hats, 17, 4, hat_bars(4, "A"), "hats build")
clip(snare, 21, 4, snare_roll(4), "roll 1")
clip(riser, 17, 8, [N(57, 0, 31.5, 110)], "riser 1")
clip(vox, 23, 1, [N(CHECK, 0, 3.6, 110)], "check this out")

# Drop A: 25-56
clip(kick, 25, 32, four(32), "kick A")
clip(snare, 25, 32, backbeat(32), "backbeat A")
clip(hats, 25, 16, hat_bars(16, "A"), "hats A")
clip(hats, 41, 16, hat_bars(16, "A2"), "hats A2")
clip(amen, 41, 16, [n for n in amen_bars(16, kick=False, vel=0.8) if n["pitch"] != ASN or n["velocity"] < 90], "amen top A2")
clip(bass, 25, 16, bass_off(16, DROP_ROOT), "bass A")
clip(bass, 41, 16, bass_off(16, DROP_ROOT, rolling=True), "bass A rolling")
clip(hook, 25, 32, hook_bars(16) + shift(hook_bars(16, octave=1, vel=110), 64), "hook A")
clip(saw, 25, 32, hook_bars(32, octave=1, vel=104), "saw A")
clip(piano, 25, 32, piano_stabs(32, DROP), "piano A")
clip(arp, 33, 24, arp_bars(24, DROP_ROOT), "arp A")
clip(chip, 49, 8, hook_bars(8, octave=1, vel=96), "chip A")
clip(pad, 41, 16, pad_bars(16, DROP), "pad A")

# Breakdown: 57-72
# Round 2: bars 65-72 change to the chords of the drops (D E C#m F#m) under the filtered
# hook (music_check: G#4 of the hook against A4 of the piano and the tritone over D).
clip(piano, 57, 8, piano_broken(8, CALM, 2), "piano break")
clip(piano, 65, 8, piano_broken(8, DROP, 1), "piano break 2")
clip(pad, 57, 8, pad_bars(8, CALM, 2), "pad break")
clip(pad, 65, 8, pad_bars(8, DROP), "pad break 2")
clip(cloud, 57, 8, pad_bars(8, [[c[0] + 12, c[2]] for c in CALM], 2), "cloud break")
clip(cloud, 65, 8, pad_bars(8, [[c[0] + 12, c[2]] for c in DROP]), "cloud break 2")
clip(bells, 61, 4, bell_bars(4, CALM), "bells break")
clip(bells, 65, 8, bell_bars(8, DROP, 1), "bells break 2")
clip(amen, 57, 16, amen_half(16), "amen half-time")
clip(snare, 57, 16, backbeat_half(16), "backbeat half")
clip(hats, 61, 12, hat_bars(12, "break"), "hats break")
clip(saw, 65, 8, hook_bars(8, vel=96), "saw break")
clip(arp, 65, 8, arp_bars(8, DROP_ROOT), "arp break")

# Build 2: 73-80
clip(kick, 73, 8, kick_build(), "kick build 2")
clip(amen, 73, 4, amen_chop(CHOP_BUILD), "amen chop build 2")
clip(amen, 77, 4, amen_chop(["r16"] * 8 + ["r32"] * 7), "amen roll")
clip(snare, 77, 4, snare_roll(4), "roll 2")
clip(bass, 73, 8, bass_off(8, DROP_ROOT), "bass build 2")
clip(piano, 73, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 3, 6, 12]), "piano build 2")
clip(chip, 73, 8, chip_teaser(8), "chip build 2")
clip(pad, 73, 8, pad_bars(8, DROP), "pad build 2")
clip(hats, 73, 8, hat_bars(8, "A"), "hats build 2")
clip(riser, 73, 8, [N(57, 0, 31.5, 120)], "riser 2")
clip(vox, 78, 3, [N(COUNT, 3.2, 8.6, 112)], "count in")

# Drop B: 81-112
clip(kick, 81, 16, four(16, KG), "kick B")
clip(kick, 97, 16, gallop(16), "kick B2")
clip(amen, 81, 16, amen_bars(16, kick=False), "amen over kick")
clip(amen, 97, 16, amen_chop(CHOP_A, kick=False) + shift(amen_chop(CHOP_B, kick=False), 16)
     + shift(amen_chop(CHOP_A, kick=False), 32) + shift(amen_chop(CHOP_B, kick=False), 48), "amen chopped")
clip(snare, 81, 32, backbeat(32, vel=0.92), "backbeat B")
clip(hats, 81, 16, hat_bars(16, "B"), "hats B")
clip(hats, 97, 16, hat_bars(16, "B2"), "hats B2")
clip(bass, 81, 16, bass_off(16, DROP_ROOT, rolling=True), "bass B")
clip(bass, 97, 16, bass_bounce(16, DROP_ROOT), "bass B2 bounce")
clip(reese, 81, 32, reese_line(32), "reese B")
clip(hook, 81, 32, hook_bars(24) + shift(hook_bars(8, octave=1, vel=112), 96), "hook B")
clip(chip, 81, 32, hook_bars(32, octave=1, ornament=True, vel=104), "chip B")
clip(piano, 81, 32, piano_stabs(32, DROP, STAB_B, STAB_A), "piano B")
clip(whistle, 89, 24, whistle_bars(24), "whistle B")
clip(arp, 97, 16, arp_bars(16, DROP_ROOT), "arp B2")
clip(vox, 104, 1, [N(WORD_UP, 2.0, 5.8, 110)], "word up")
clip(pad, 81, 32, pad_bars(32, DROP), "pad B")

# Outro: 113-128
clip(kick, 113, 8, four(8, fill_every=0), "kick outro")
clip(amen, 113, 16, amen_bars(16), "amen outro")
clip(snare, 113, 8, backbeat(8, fills=False, vel=0.85), "backbeat outro")
clip(piano, 113, 8, piano_stabs(8, DROP, [0, 6, 12], [0, 6, 12]), "piano outro")
clip(piano, 121, 8, piano_broken(8, CALM, 2), "piano end")
clip(pad, 113, 16, pad_bars(16, CALM, 2), "pad outro")
clip(cloud, 113, 16, pad_bars(16, [[c[0] + 12] for c in CALM], 2), "cloud outro")
clip(bells, 121, 8, bell_bars(8, CALM), "bells outro")

# FX hits: crash and impact into the drops, reverse cymbal before them, downer into
# the breakdown, riser hit and zaps in the builds.
fxn = []
for bar in (25, 33, 41, 49, 57, 81, 89, 97, 105, 113):
    fxn.append(N(CRB, beat_at(bar), 2.0, 122))
for bar in (25, 81):
    fxn.append(N(IMP, beat_at(bar), 2.0, 127))
for bar in (25, 57, 81, 113):
    fxn.append(N(REV, beat_at(bar) - 3.9, 3.9, 110))
fxn.append(N(DWN, beat_at(57), 4.0, 115))
for bar in (24, 80):
    fxn += [N(RSH, beat_at(bar), 3.5, 105)]
for bar in (20, 22, 76, 78):
    fxn += [N(ZAP, beat_at(bar) + 3.5, 0.25, 96), N(ZAP, beat_at(bar) + 3.75, 0.25, 104)]
clip(hits, 1, 128, fxn, "fx hits")

for bar, name in [(1, "Intro"), (17, "Build"), (25, "Drop A"), (57, "Breakdown"), (73, "Build 2"),
                  (81, "Drop B"), (113, "Outro")]:
    s.call("console", quiet=True, line=f"loc {bar} {name}")

# --- Drum bus ----------------------------------------------------------------
before = {t["track"] for t in info()["tracks"]}
s.call("console", quiet=True, line=f"grouptracks {kick} {snare} {hats} {amen} {hits}")
tracks = info()["tracks"]
group = next(t["track"] for t in tracks
             if t.get("kind") == "group" or "group" in t["name"].lower() or t["track"] not in before)
s.call("track_set", quiet=True, track=group, name="Drum bus", volume_db=0.0)
fx(group, "glue", Threshold="-8 dB", Ratio="2:1", Attack="10 ms", Makeup="1 dB")

# --- Automation (beats from the song start) ----------------------------------
s.call("automation_write", quiet=True, owner=str(amen), target=f"d{amen_filter}:2", replace=True, points=[
    {"beat": beat_at(1), "value": 350}, {"beat": beat_at(8), "value": 1500},
    {"beat": beat_at(14), "value": 6000}, {"beat": beat_at(16.9), "value": 20000},
    {"beat": beat_at(57), "value": 20000}, {"beat": beat_at(57.01), "value": 4500},
    {"beat": beat_at(72.9), "value": 4500}, {"beat": beat_at(73), "value": 20000},
    {"beat": beat_at(120), "value": 20000}, {"beat": beat_at(128.9), "value": 400}])
s.call("automation_write", quiet=True, owner=str(saw), target=f"d{saw_filter}:2", replace=True, points=[
    {"beat": beat_at(64.9), "value": 18000}, {"beat": beat_at(65), "value": 700},
    {"beat": beat_at(72.9), "value": 7000}, {"beat": beat_at(73), "value": 18000}])
s.call("automation_write", quiet=True, owner=str(riser), target=f"d{riser_filter}:2", replace=True, points=[
    {"beat": beat_at(17), "value": 200}, {"beat": beat_at(24.9), "value": 6000}, {"beat": beat_at(25), "value": 200},
    {"beat": beat_at(73), "value": 200}, {"beat": beat_at(80.9), "value": 6000}, {"beat": beat_at(81), "value": 200}])
# Bass Macro 1: closed in the builds, opens over each drop, wide open in drop B2.
s.call("automation_write", quiet=True, owner=str(bass), target=f"inst:{bass_macro}", replace=True, points=[
    {"beat": beat_at(17), "value": 0.05}, {"beat": beat_at(24.9), "value": 0.3},
    {"beat": beat_at(25), "value": 0.25}, {"beat": beat_at(40.9), "value": 0.55},
    {"beat": beat_at(41), "value": 0.45}, {"beat": beat_at(56.9), "value": 0.75},
    {"beat": beat_at(73), "value": 0.1}, {"beat": beat_at(80.9), "value": 0.4},
    {"beat": beat_at(81), "value": 0.5}, {"beat": beat_at(96.9), "value": 0.75},
    {"beat": beat_at(97), "value": 0.7}, {"beat": beat_at(112.9), "value": 1.0}])
# Mono arp cutoff: dark teaser in the intro, opens in the breakdown 65-72.
s.call("automation_write", quiet=True, owner=str(arp), target=f"inst:{arp_cut}", replace=True, points=[
    {"beat": beat_at(13), "value": 500}, {"beat": beat_at(16.9), "value": 1500},
    {"beat": beat_at(33), "value": 2500}, {"beat": beat_at(56.9), "value": 3500},
    {"beat": beat_at(65), "value": 400}, {"beat": beat_at(72.9), "value": 3000},
    {"beat": beat_at(97), "value": 2500}, {"beat": beat_at(112.9), "value": 4000}])
# The limiter gain gives the sections their level: intro and breakdown 4 dB under the drops.
low, high = MIX["limiter_gain"] - 4, MIX["limiter_gain"]
s.call("automation_write", quiet=True, owner="master", target=f"d{master_lim}:1", replace=True, points=[
    {"beat": beat_at(1), "value": low}, {"beat": beat_at(16.9), "value": low - 1},
    {"beat": beat_at(17), "value": high - 2}, {"beat": beat_at(24.9), "value": high - 1},
    {"beat": beat_at(25), "value": high}, {"beat": beat_at(56.9), "value": high},
    {"beat": beat_at(57), "value": low}, {"beat": beat_at(72.9), "value": low},
    {"beat": beat_at(73), "value": high - 2}, {"beat": beat_at(80.9), "value": high - 1},
    # Rounds 1-2: drop B was 0.7-0.9 LU louder than drop A at the same gain.
    {"beat": beat_at(81), "value": high - 2.5}, {"beat": beat_at(112.9), "value": high - 2.5},
    {"beat": beat_at(113), "value": high - 1}, {"beat": beat_at(121), "value": low}])
# Master v3: the bass is 1.5 dB louder in drop B, where the Amen and the leads are dense.
bass_db = MIX["bass"]
s.call("automation_write", quiet=True, owner=str(bass), target="volume", replace=True, points=[
    {"beat": beat_at(1), "value": f"{bass_db}db"}, {"beat": beat_at(80.99), "value": f"{bass_db}db"},
    {"beat": beat_at(81), "value": f"{bass_db + 1.5}db"}, {"beat": beat_at(112.99), "value": f"{bass_db + 1.5}db"},
    {"beat": beat_at(113), "value": f"{bass_db}db"}])
# Round 3: the Amen was "not heard" (13 %) in drop B: 3 dB more there.
amen_db = MIX["amen"]
s.call("automation_write", quiet=True, owner=str(amen), target="volume", replace=True, points=[
    {"beat": beat_at(1), "value": f"{amen_db}db"}, {"beat": beat_at(80.99), "value": f"{amen_db}db"},
    {"beat": beat_at(81), "value": f"{amen_db + 3}db"}, {"beat": beat_at(112.99), "value": f"{amen_db + 3}db"},
    {"beat": beat_at(113), "value": f"{amen_db}db"}])
# Round 2: the pad was "not heard" (13 %) under the FM chip in drop B: 4 dB more there.
pad_db = MIX["pad"]
s.call("automation_write", quiet=True, owner=str(pad), target="volume", replace=True, points=[
    {"beat": beat_at(1), "value": f"{pad_db}db"}, {"beat": beat_at(80.99), "value": f"{pad_db}db"},
    {"beat": beat_at(81), "value": f"{pad_db + 4}db"}, {"beat": beat_at(112.99), "value": f"{pad_db + 4}db"},
    {"beat": beat_at(113), "value": f"{pad_db}db"}])
s.call("automation_write", quiet=True, owner="master", target="volume", replace=True, points=[
    {"beat": beat_at(125), "value": "0db"}, {"beat": beat_at(129), "value": "-40db"}])

s.call("project_save")
print(s.call("console", quiet=True, line="tracks"))
s.close()
print("closed", s.p.returncode)

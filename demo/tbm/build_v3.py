"""Build "Dead Signal" version 3 through MCP: new kits, new synths, moving bass.

Changes against version 2 (see NOTES_v3.md):
- Beat: four drum machines with the synthesized kits of `demo/kits/`
  (hardcore and industrial): three kicks for three parts of the song,
  industrial snare, dirty clap, rim ghosts, tom fills, metal and noise hits,
  crash, reverse cymbal, impact and gong.
- Bass 1 "Bass table" (Synth v2): a formula wavetable with a drawn LFO on the
  position, a fold and a hard drive insert in the voice route (the sub goes
  around them), an SVF morph filter with an LFO on the morph, a step lane on
  the warp depth and Macro 1 (cutoff and fold) automated per section.
- Bass 2 "Bass reese" (Supernova, drop B): a harmonic wavetable with a
  spectral morph, table unison, comb and drive inserts. It answers bass 1 in
  the second half of each bar.
- Acid line (Mono): the note sequencer with filter 2 (SVF morph) on a pedal F.
- Leads: Supernova wavetable lead with inserts, and Synth v2 unison 16 with
  Hyper, OTT and distortion for the octave layer.
- FM6 with an 8-operator matrix (metal stabs and bells), Workstation zones of
  the new metal samples, a Synth v2 vowel pad with unison 16, and a return
  with the factory Sounder Patch "Spectral smear".
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp import Sounder  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
PROJECT = f"{ROOT}/demo/tbm/tbm_v3.sounder"
PRE = f"preset:{ROOT}/presets/"
KITS = f"{ROOT}/demo/kits/"
DRUMS = f"{ROOT}/demo/audio/drums/"
BPM = 140

s = Sounder()
print("sounder pid", s.p.pid)
s.call("project_new")
s.call("transport", tempo=BPM, signature="4/4", metronome=False)
s.call("scale_set", root="F", scale="minor")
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


def fx(n, kind, channel=None, **params):
    where = {"channel": channel} if channel else {"track": n}
    dev = j(s.call("device_add", quiet=True, key="effect:" + kind, **where))["new_devices"][-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def inst_param(n, name):
    items = j(s.call("params_read", quiet=True, track=n))["items"]
    return next(p["param"] for p in items if p["name"] == name)


def drum_track(name, volume_db, kit, pads=()):
    n = new_track(name, volume_db, plugin="instrument:drums")
    s.call("console", quiet=True, line=f"kit {n} {KITS}{kit}.sounderkit")
    for pad, sample in pads:
        s.call("device_add", quiet=True, key=f"sample:{DRUMS}{sample}.wav", track=n, pad=pad)
    return n


def clip(n, bar, bars, notes, name):
    cid = j(s.call("clip_create", quiet=True, track=n, bar=bar, bars=bars, name=name))["clip"]
    for i in range(0, len(notes), 900):
        s.call("notes_write", quiet=True, track=n, clip=cid, notes=notes[i:i + 900],
               mode="replace" if i == 0 else "add")
    return cid


def N(pitch, start, length, vel=100):
    return {"pitch": pitch, "start": round(start, 4), "length": length, "velocity": vel}


def beat(bar):
    return (bar - 1) * 4.0


ROOTS = [41, 41, 37, 39]  # Fm Fm Db Eb (octave 2)

# =============================================================================
# Drums: four drum machines with the synthesized kits
# =============================================================================
# Kick: hardcore kit. Pad 1 (36) gabber kick, pad 2 (37) fold kick, pad 3 (38)
# gets the industrial kick for the build.
kick = drum_track("Kick", 0.0, "hardcore", [(3, "kicks/kick_industrial")])
# Short kick tails (round 1: the tails of the gabber and fold kick made a
# constant tone at 55-65 Hz over the bass, and the kick had 79 % of the energy).
for p in (1, 2):
    s.call("param_set", quiet=True, track=kick, param=f"Pad {p} Sustain", value="0 %")
    s.call("param_set", quiet=True, track=kick, param=f"Pad {p} Decay", value="320 ms")
fx(kick, "eq", Low_freq="50 Hz", Low_gain="2 dB", Mid_1_freq="250 Hz", Mid_1_gain="-4 dB")
fx(kick, "saturator", Drive="3 dB", Curve="Tape")

# Snares and toms: industrial kit (37 rim, 38 industrial snare, 39 dirty clap,
# 40 noise snare, 41 industrial tom, 43 low tom, 48 mid tom).
snare = drum_track("Snare", -2.0, "industrial")
fx(snare, "eq", Low_freq="150 Hz", Low_gain="-6 dB", Mid_2_freq="2.5 kHz", Mid_2_gain="3 dB")

# Hats and metal: industrial kit (42 closed, 44 pedal, 46 open metal,
# 45 metal hit, 47 noise burst, 51 ride).
hats = drum_track("Hats", -6.0, "industrial")
fx(hats, "eq", Low_freq="400 Hz", Low_gain="-12 dB")

# FX hits: hardcore kit (49 crash, 50 reverse cymbal, 48 riser hit), pad 1 gets
# the gong and pad 2 the impact.
hits = drum_track("FX hits", -10.0, "hardcore", [(1, "fx/gong"), (2, "fx/impact")])

# =============================================================================
# Bass 1: Synth v2 wavetable bass with movement
# =============================================================================
bass = new_track("Bass table", -2.0, preset="builtin.synth2/Init")
s.call("wavetable_make", quiet=True, track=bass, osc=1, frames=64, name="Dead growl",
       formula="sin(2*pi*x + (1 + 5*y)*sin(4*pi*x)*0.8) * (1 - 0.3*y) + 0.3*y*(2*x - 1)")
s.call("wavetable_make", quiet=True, track=bass, osc=2, factory="Wavefold")
patch(bass, params={
    "Voice mode": "Mono", "Glide": "Legato", "Glide time": "30 ms",
    "Osc 1 octave": "0", "Osc 1 level": "100 %", "Osc 1 warp 1": "Bend +", "Osc 1 depth 1": "20 %",
    "Osc 2 octave": "0", "Osc 2 level": "45 %", "Osc 2 warp 1": "Phase dist", "Osc 2 depth 1": "40 %",
    "Osc 2 fine": "-7 ct",
    "Sub level": "70 %", "Sub wave": "Sine", "Sub octave": "-1",
    "Unison voices": "2", "Unison detune": "10 ct", "Unison spread": "25 %",
    "Filter 1 type": "SVF morph", "Filter 1 cutoff": "700 Hz", "Filter 1 resonance": "35 %",
    "Filter 1 env": "2.5 oct", "Filter 1 key track": "30 %",
    "Filter env attack": "1 ms", "Filter env decay": "160 ms", "Filter env sustain": "15 %",
    "Amp attack": "1 ms", "Amp decay": "200 ms", "Amp sustain": "60 %", "Amp release": "40 ms",
    "FX 1 type": "Fold", "FX 1 amount": "30 %", "FX 2 type": "Hard drive", "FX 2 amount": "65 %",
    "Compressor": "On", "Compressor depth": "35 %", "Volume": "2.0 dB"})
# Voice route: the tones go through the filter, the fold and the drive; the sub
# goes around them to the output (a clean low end under the dirt).
patch(bass, route={"links": [
    {"from": "Osc 1", "to": "Filter 1", "level": 1}, {"from": "Osc 2", "to": "Filter 1", "level": 1},
    {"from": "Filter 1", "to": "FX 1", "level": 1}, {"from": "FX 1", "to": "FX 2", "level": 1},
    {"from": "FX 2", "to": "Out", "level": 1}, {"from": "Sub", "to": "Out", "level": 0.9}]})
# LFO 3: a drawn shape over one bar on the table position.
mod(bass, "LFO 3", "Osc 1 shape", 0.7, settings={
    "sync": 4.0, "mode": "free", "points": "0:0,0.25:0.9,0.375:0.3,0.5:1,0.75:0.2:step,0.875:0.6"})
# LFO 4: a triangle over two beats on the filter morph (low pass to band pass).
mod(bass, "LFO 4", "Filter 1 morph", 0.5, settings={"sync": 2.0, "mode": "free", "shape": "triangle"})
# Lane 1: 16th steps on the warp depth of oscillator 1.
mod(bass, "Lane 1", "Osc 1 depth 1", 0.5, settings={
    "steps": "0,0.6,0.2,1,0,0.8,0.3,0.5,0,1,0.1,0.7,0.2,0.9,0.4,1", "sync": 0.25})
# Macro 1: the "open" control of the sections: cutoff and fold amount.
mod(bass, "Macro 1", "Filter 1 cutoff", 0.45)
mod(bass, "Macro 1", "FX 1 amount", 0.4)
bass_macro = inst_param(bass, "Macro 1")
bass_sc = fx(bass, "compressor", Threshold="-26 dB", Ratio="8", Attack="1 ms", Release="80 ms")
fx(bass, "eq", Low_freq="30 Hz", Low_gain="-6 dB", Mid_1_freq="280 Hz", Mid_1_gain="-3 dB")

# =============================================================================
# Bass 2: Supernova reese for the drops B (answers bass 1)
# =============================================================================
reese = new_track("Bass reese", -3.0, plugin="plugin:org.sounder.supernova",
                  preset="org.sounder.supernova/Fold Table Bass")
s.call("wavetable_make", quiet=True, track=reese, osc=1, frames=32, morph="spectral", name="Reese keys",
       harmonics=[[1, 0.5, 0.33, 0.25, 0.2, 0.16, 0.14, 0.12, 0.11, 0.1],
                  [1, 0, 0.6, 0, 0.5, 0, 0.4, 0, 0.3, 0, 0.2],
                  [0.3, 1, 0.2, 0.8, 0.1, 0.6, 0, 0.5, 0, 0.4, 0, 0.3]])
patch(reese, params={
    "Table mix": "1.00", "Table unison": "6", "Table detune": "28.0 ct", "Table blend": "0.60",
    "Cutoff": "1.40 kHz", "Resonance": "0.25", "Filter env": "1.50 oct",
    "Amp attack": "2 ms", "Amp release": "60 ms",
    "Insert 1 type": "Comb", "Insert 1 amount": "0.35", "Insert 1 feedback": "0.40",
    "Insert 2 type": "Hard drive", "Insert 2 amount": "0.50"})
mod(reese, "LFO 3", "Table position", 0.6, settings={"sync": 1.0, "mode": "free", "shape": "saw"})
reese_sc = fx(reese, "compressor", Threshold="-26 dB", Ratio="8", Attack="1 ms", Release="80 ms")
fx(reese, "eq", Low_freq="160 Hz", Low_gain="-18 dB", Mid_2_freq="2 kHz", Mid_2_gain="2 dB")

# =============================================================================
# Acid line: Mono with the note sequencer and filter 2
# =============================================================================
acid = new_track("Acid seq", -2.0, plugin="plugin:org.sounder.mono", preset="org.sounder.mono/Seq Acid Line")
patch(acid, params={"Filter 2 type": "SVF morph", "Filter 2 cutoff": "1.80 kHz", "Filter 2 resonance": "0.35",
                    "Filter 2 morph": "0.40", "Filter routing": "Serial", "Metalizer": "0.20",
                    "Resonance": "0.70", "Volume": "-10.0 dB"})
mod(acid, "LFO 3", "Cutoff", 0.35, settings={"sync": 8.0, "mode": "free", "shape": "sine"})
acid_cut = inst_param(acid, "Cutoff")
fx(acid, "overdrive", Drive="14 dB", Low="150 Hz", High="10 kHz", Tone="4 kHz", Output="-8 dB")
acid_sc = fx(acid, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="100 ms")

# =============================================================================
# Leads
# =============================================================================
lead = new_track("Lead table", -3.0, plugin="plugin:org.sounder.supernova",
                 preset="org.sounder.supernova/Sync Lead")
s.call("wavetable_make", quiet=True, track=lead, osc=1, factory="Sync Saw")
patch(lead, params={"Table mix": "0.60", "Table unison": "4", "Table detune": "15.0 ct",
                    "Insert 1 type": "Hard drive", "Insert 1 amount": "0.40",
                    "Insert 2 type": "Formant", "Insert 2 amount": "0.30", "Amp attack": "1 ms"})
mod(lead, "Env 4", "Table position", 0.7, settings={"attack": 0.001, "decay": 0.25, "sustain": 0.2})
lead_filter = fx(lead, "filter", Type="Low-pass", Cutoff="14 kHz", Resonance="0.2")
lead_sc = fx(lead, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

wide = new_track("Lead wide", -2.0, preset="builtin.synth2/Hyper saw lead")
patch(wide, params={"Unison voices": "16", "Unison detune": "22 ct", "Unison spread": "100 %",
                    "Amp attack": "1 ms", "Reverb": "Off", "Hyper": "On", "Hyper dimension": "80 %",
                    "Compressor": "On", "Compressor depth": "60 %", "Compressor up": "60 %",
                    "Drive": "On", "Drive mode": "Tube", "Drive amount": "25 %",
                    "FX 1 type": "Comb", "FX 1 amount": "20 %"})
fx(wide, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
wide_sc = fx(wide, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

# =============================================================================
# FM6: an 8-operator matrix for metal stabs and bells
# =============================================================================
metal = new_track("Metal FM", -9.0, plugin="plugin:org.sounder.fm6", preset="org.sounder.fm6/Matrix Bell 8")
patch(metal, params={"Op 2 coarse": "3.00", "Op 2 fine": "53.00", "Op 4 coarse": "7.00", "Op 4 fine": "13.00",
                     "Op 5 coarse": "1.00", "Op 5 output level": "90.00", "Op 6 coarse": "5.00",
                     "Op 6 fine": "19.00", "Op 6 output level": "80.00",
                     "Op 1 rate 2": "45.00", "Op 3 rate 2": "45.00", "Op 5 rate 2": "50.00",
                     "Op 5 level 2": "0.00", "Op 6 rate 2": "60.00", "Op 6 level 2": "0.00"},
      fm_routing={"links": [{"from": 2, "to": 1, "level": 0.55}, {"from": 8, "to": 2, "level": 0.3},
                            {"from": 4, "to": 3, "level": 0.45}, {"from": 6, "to": 5, "level": 0.6},
                            {"from": 7, "to": 7, "level": 0.2}, {"from": 3, "to": 5, "level": 0.2}],
                  "outputs": [{"op": 1, "level": 1.0}, {"op": 3, "level": 0.5},
                              {"op": 5, "level": 0.6}, {"op": 7, "level": 0.25}]})
fx(metal, "eq", Low_freq="250 Hz", Low_gain="-12 dB", Mid_1_freq="700 Hz", Mid_1_gain="-4 dB")
fx(metal, "redux", Bits="9", Rate="22 kHz", Mix="0.35")

# =============================================================================
# Workstation: zones from the new metal samples
# =============================================================================
keys = new_track("Metal keys", -7.0, plugin="plugin:org.sounder.workstation")
patch(keys, zones=[{"file": DRUMS + "perc/fm_bell.wav", "root": 72, "keys": [66, 108]},
                   {"file": DRUMS + "perc/steel_hit.wav", "root": 60, "keys": [54, 65]},
                   {"file": DRUMS + "perc/metal_hit.wav", "root": 48, "keys": [24, 53]}],
      params={"Amp release": "300 ms", "FX 1 type": "Room", "FX 1 mix": "0.20"})
fx(keys, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
keys_sc = fx(keys, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

# =============================================================================
# Pad: Synth v2 vowel table, unison 16, formant insert
# =============================================================================
pad = new_track("Pad vowel", -13.0, preset="builtin.synth2/Glass hyper pad")
s.call("wavetable_make", quiet=True, track=pad, osc=1, factory="Vowels AEIOU")
patch(pad, params={"Unison voices": "16", "Unison detune": "25 ct", "Unison spread": "100 %",
                   "FX 1 type": "Formant", "FX 1 amount": "40 %", "Reverb mix": "30 %",
                   "Amp attack": "300 ms", "Amp release": "1.50 s"})
mod(pad, "LFO 5", "Osc 1 shape", 0.8, settings={
    "sync": 16.0, "mode": "free", "points": "0:0,0.3:1,0.55:0.4,0.8:0.9,1:0"})
fx(pad, "eq", Low_freq="300 Hz", Low_gain="-12 dB")
pad_sc = fx(pad, "compressor", Threshold="-30 dB", Ratio="6", Attack="1 ms", Release="160 ms")

for dev in (bass_sc, reese_sc, acid_sc, lead_sc, wide_sc, keys_sc, pad_sc):
    s.call("console", quiet=True, line=f"sidechain d{dev} {kick}")

# =============================================================================
# Returns and master
# =============================================================================
s.call("console", quiet=True, line="addreturn Reverb")
s.call("console", quiet=True, line="addreturn Delay")
s.call("console", quiet=True, line="addreturn Smear")
fx(None, "reverb", channel="r1", Type="Classic", Size="0.7", Damping="0.5", Mix="1.0", **{"Pre-delay": "15 ms"})
fx(None, "delay", channel="r2", Sync="1/8 dotted", Feedback="0.45", Low_cut="400 Hz",
   High_cut="6 kHz", Mix="1.0", **{"Ping-pong": "On"})
out = s.call("console", quiet=True, line="addfx r3 patchfx")
smear = int(out.split("Device d")[1].split(":")[0])
s.call("console", quiet=True, line=f'patch d{smear} load "factory:Spectral smear"')
# Knob 1 blur, 2 shift (50 % is no shift), 4 whisper, 5 mix.
for knob, value in (("Knob 1", "70 %"), ("Knob 2", "50 %"), ("Knob 4", "30 %"), ("Knob 5", "100 %")):
    s.call("param_set", quiet=True, device=smear, param=knob, value=value)
fx(None, "eq", channel="r3", Low_freq="300 Hz", Low_gain="-12 dB")

for n, r1, r2, r3 in [(snare, "-16db", None, None), (hats, None, "-20db", None),
                      (hits, "-10db", None, None), (lead, "-20db", "-16db", None),
                      (wide, "-22db", None, None), (acid, None, "-14db", None),
                      (metal, "-14db", "-14db", "-8db"), (keys, "-14db", None, "-8db"),
                      (pad, "-12db", None, "-6db")]:
    for ret, gain in (("r1", r1), ("r2", r2), ("r3", r3)):
        if gain:
            s.call("console", quiet=True, line=f"send {n} {ret} {gain}")

fx(None, "eq", channel="master", Low_freq="90 Hz", Low_gain="-1 dB", Mid_1_freq="350 Hz",
   Mid_1_gain="-2 dB", Mid_2_freq="3 kHz", Mid_2_gain="1.5 dB", High_freq="8 kHz", High_gain="2.5 dB")
fx(None, "glue", channel="master", Threshold="-10 dB", Ratio="2:1", Attack="10 ms", Makeup="1 dB")
fx(None, "saturator", channel="master", Drive="3 dB", Curve="Tape")
master_lim = fx(None, "limiter", channel="master", Gain="4.5 dB", Ceiling="-1.0 dB", True_peak="On")


# =============================================================================
# Patterns
# =============================================================================
def four(bars, pitch, vel=127):
    return [N(pitch, b * 4 + q, 0.4, vel) for b in range(bars) for q in range(4)]


def kick_drop(bars, pitch):
    """Four on the floor; each fourth bar has a 16th pickup before the next bar."""
    notes = four(bars, pitch)
    notes += [N(pitch, b * 4 + 3.75, 0.2, 100) for b in range(3, bars, 4)]
    return notes


def kick_build():
    notes = four(6, 38, 115)
    notes += [N(38, 24 + i * 0.5, 0.3, 100 + i * 3) for i in range(8)]
    notes += [N(38, 28 + i * 0.25, 0.2, 90 + i * 2) for i in range(16)]
    return notes


def snare_bars(bars, variant):
    notes = []
    for b in range(bars):
        t = b * 4
        if variant == "B1" and b % 2 == 0:
            # A half-time bar: snare on 3, the clap stays on 2 and 4.
            notes += [N(38, t + 2, 0.3, 120)]
        else:
            notes += [N(38, t + 1, 0.3, 120), N(38, t + 3, 0.3, 120)]
        notes += [N(39, t + 1, 0.3, 105), N(39, t + 3, 0.3, 105)]
        notes += [N(37, t + 1.75, 0.1, 58), N(37, t + 3.25, 0.1, 52)]
        if variant in ("A2", "B2"):
            notes += [N(37, t + 0.75, 0.1, 50), N(37, t + 2.5, 0.1, 62)]
        if b % 2 == 1:
            notes.append(N(40, t + 3.5, 0.2, 90))
        if variant == "B1":
            notes.append(N(40, t + 3.75, 0.2, 80))
    return notes


def tom_fill(bar_offset):
    pitches = [48, 48, 43, 43, 41, 41]
    return [N(p, bar_offset * 4 + 2.5 + i * 0.25, 0.2, 100 + i * 4) for i, p in enumerate(pitches)]


def snare_roll(bars=2):
    notes = [N(38, i * 0.5, 0.1, 60 + i * 3) for i in range(8)]
    notes += [N(38, 4 + i * 0.25, 0.08, 80 + i * 2) for i in range(12)]
    notes += [N(38, 7 + i * 0.125, 0.05, 105 + i * 2) for i in range(8)]
    return notes


METAL = [(0.75, 100), (1.75, 80), (2.5, 110), (3.75, 90), (4.75, 100), (5.5, 85), (6.25, 70), (7.5, 115)]


def hat_bars(bars, variant):
    notes = []
    for b in range(bars):
        t = b * 4
        for q in range(4):
            if variant == "intro":
                notes.append(N(44, t + q, 0.1, 80))
                notes.append(N(42, t + q + 0.5, 0.1, 70))
                continue
            notes += [N(42, t + q + 0.25, 0.05, 55), N(42, t + q + 0.75, 0.05, 66)]
            if variant in ("A2", "B1", "B2"):
                notes.append(N(46, t + q + 0.5, 0.2, 100))
            else:
                notes.append(N(42, t + q + 0.5, 0.1, 105))
            if variant in ("B1", "B2"):
                notes.append(N(51, t + q, 0.2, 85 if q % 2 else 105))
        if variant != "intro":
            for off, vel in METAL:
                if (b % 2) * 4 <= off < (b % 2) * 4 + 4:
                    notes.append(N(45, t + off - (b % 2) * 4, 0.1, vel - 10))
            if b % 4 == 3:
                notes.append(N(47, t + 3.5, 0.2, 100))
    return notes


def bass_rolling(bars, start_bar, variant="A"):
    """Offbeat 16ths: root, octave, root (the TBM roll of v2) with a run each 4th bar."""
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4]
        beats = range(4) if variant != "B" else range(2)
        for q in beats:
            t = b * 4 + q
            notes += [N(r, t + 0.25, 0.2, 95), N(r + 12, t + 0.5, 0.2, 118), N(r, t + 0.75, 0.2, 100)]
        if variant == "B":
            notes += [N(r, b * 4 + 2.25, 0.2, 90)]
        if b % 4 == 3 and variant != "B":
            # The run over Eb: Bb, C, Eb (round 4: C# made a tritone with G).
            notes[-3:] = [N(r + 7, b * 4 + 3.25, 0.2, 110), N(r + 9, b * 4 + 3.5, 0.2, 115),
                          N(r + 12, b * 4 + 3.75, 0.2, 120)]
    return notes


def reese_answer(bars, start_bar):
    """Bass 2 plays the second half of each bar (call and answer with bass 1)."""
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4] + 12
        third = 3 if r == 53 else 4  # F minor; Db and Eb major (round 4: E and F# were out of the scale)
        t = b * 4
        if b % 2 == 0:
            notes += [N(r, t + 2.5, 0.45, 115), N(r + third, t + 3.0, 0.25, 105), N(r, t + 3.5, 0.45, 110)]
        else:
            notes += [N(r + 7, t + 2.5, 0.25, 110), N(r + 5, t + 2.75, 0.25, 100),
                      N(r + third, t + 3.0, 0.45, 110), N(r, t + 3.5, 0.45, 115)]
    return notes


def acid_bars(bars):
    """The Mono sequencer plays its steps on a held F (pedal)."""
    return [N(53, b * 4, 3.95, 100) for b in range(bars)]


RIFF = [
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (72, 2, .75), (70, 3, .5), (68, 3.5, .5)],
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (75, 2, .75), (72, 3, .5), (68, 3.5, .5)],
    [(73, 0, .5), (73, .75, .25), (72, 1.5, .5), (68, 2, .75), (65, 3, .5), (68, 3.5, .5)],
    [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (72, 2, 1.0), (67, 3.25, .25), (68, 3.5, .5)],
]


def lead_bars(bars, start_bar, octave=0, vel=112):
    return [N(p + 12 * octave, b * 4 + t, l, vel)
            for b in range(bars) for p, t, l in RIFF[(start_bar + b) % 4]]


CHORD = {41: [65, 68, 72], 37: [61, 65, 68], 39: [63, 67, 70]}


def metal_stabs(bars, start_bar):
    """FM metal: chord tones on the offbeat of beat 2 and the 16th before beat 4."""
    notes = []
    for b in range(bars):
        tones = CHORD[ROOTS[(start_bar + b) % 4]]
        # The third, not the root (round 5: C#5 over the C5 of the riff in the Db bars).
        notes += [N(tones[1] + 12, b * 4 + 1.5, 0.2, 110), N(tones[2] + 12, b * 4 + 3.25, 0.2, 95)]
    return notes


def bells(bars, start_bar):
    return [N(CHORD[ROOTS[(start_bar + b) % 4]][b % 3] + 12, b * 4 + t, 1.5, 90)
            for b in range(bars) for t in (0, 2.5)]


def keys_chords(bars, start_bar, offbeat=False):
    notes = []
    for b in range(bars):
        tones = CHORD[ROOTS[(start_bar + b) % 4]]
        times = (0.5, 1.5, 2.5, 3.5) if offbeat else (0,)
        for t in times:
            notes += [N(p, b * 4 + t, 0.4 if offbeat else 3.5, 100) for p in tones]
    return notes


def pad_bars(bars, start_bar):
    notes = []
    for b in range(bars):
        tones = CHORD[ROOTS[(start_bar + b) % 4]]
        notes += [N(p - 12, b * 4, 4, 85) for p in tones]
    return notes


# =============================================================================
# Arrangement (bars are 1-based)
# Intro 1-8, build 9-16, drop A1 17-24, drop A2 25-32, break 33-40,
# drop B1 41-48, drop B2 49-56, outro 57-64.
# =============================================================================
clip(kick, 9, 8, kick_build(), "kick build")
clip(kick, 17, 16, kick_drop(16, 37), "kick A")
clip(kick, 39, 2, [N(38, i * 0.5, 0.3, 100 + i) for i in range(16)], "kick 8ths")
clip(kick, 41, 16, kick_drop(16, 36), "kick B")
clip(kick, 57, 4, four(4, 37, 115), "kick outro")

clip(snare, 13, 2, snare_bars(2, "A1"), "snare build")
clip(snare, 15, 2, snare_roll(), "roll 1")
clip(snare, 17, 8, snare_bars(8, "A1"), "snare A1")
clip(snare, 25, 8, snare_bars(8, "A2"), "snare A2")
clip(snare, 39, 2, snare_roll(), "roll 2")
clip(snare, 41, 8, snare_bars(8, "B1"), "snare B1")
clip(snare, 49, 8, snare_bars(8, "B2"), "snare B2")
clip(snare, 57, 4, snare_bars(4, "A1"), "snare outro")
for bar in (24, 32, 48, 56):
    clip(snare, bar, 1, tom_fill(0), f"toms {bar}")

clip(hats, 1, 8, hat_bars(8, "intro"), "hats intro")
clip(hats, 9, 8, hat_bars(8, "A1"), "hats build")
clip(hats, 17, 8, hat_bars(8, "A1"), "hats A1")
clip(hats, 25, 8, hat_bars(8, "A2"), "hats A2")
clip(hats, 33, 8, hat_bars(8, "intro"), "hats break")
clip(hats, 41, 8, hat_bars(8, "B1"), "hats B1")
clip(hats, 49, 8, hat_bars(8, "B2"), "hats B2")
clip(hats, 57, 8, hat_bars(8, "intro"), "hats outro")

# FX hits: crash (49), reverse cymbal (50) into the drops, impact (37), gong (36), riser (48).
hit_notes = []
for bar in (17, 25, 41, 49):
    hit_notes.append(N(49, beat(bar), 1, 120))
for bar in (17, 41):
    hit_notes += [N(37, beat(bar), 2, 127), N(50, beat(bar) - 3.9, 3.9, 110), N(48, beat(bar) - 4.67, 4.6, 100)]
hit_notes += [N(36, beat(33), 4, 120), N(36, beat(57), 4, 110), N(36, beat(1), 4, 100)]
hit_notes.append(N(50, beat(33) - 3.9, 3.9, 100))
clip(hits, 1, 64, hit_notes, "hits")

clip(bass, 13, 4, bass_rolling(4, 0), "bass build")
clip(bass, 17, 16, bass_rolling(16, 0), "bass A")
# Drop B: bass 1 plays the first half of each bar, bass 2 answers in the second
# half (round 4: in the full roll both played F3 at the same time).
clip(bass, 41, 16, bass_rolling(16, 0, "B"), "bass B")
clip(bass, 57, 4, bass_rolling(4, 0), "bass outro")
clip(reese, 41, 16, reese_answer(16, 0), "reese B")

clip(acid, 5, 12, acid_bars(12), "acid intro")
clip(acid, 25, 8, acid_bars(8), "acid A2")
clip(acid, 37, 4, acid_bars(4), "acid break")
clip(acid, 49, 8, acid_bars(8), "acid B2")

clip(lead, 17, 16, lead_bars(16, 0), "riff A")
clip(lead, 33, 8, lead_bars(8, 0, vel=90), "riff break")
clip(lead, 41, 16, lead_bars(16, 0), "riff B")
clip(wide, 25, 8, lead_bars(8, 0, octave=1, vel=100), "wide A2")
clip(wide, 49, 8, lead_bars(8, 0, octave=1, vel=100), "wide B2")

clip(metal, 1, 8, bells(8, 0), "bells intro")
clip(metal, 17, 16, metal_stabs(16, 0), "metal A")
clip(metal, 33, 8, bells(8, 0), "bells break")
clip(metal, 41, 16, metal_stabs(16, 0), "metal B")
clip(metal, 57, 8, bells(8, 0), "bells outro")

clip(keys, 33, 8, keys_chords(8, 0), "keys break")
clip(keys, 41, 16, keys_chords(16, 0, offbeat=True), "keys B")

clip(pad, 1, 16, pad_bars(16, 0), "pad intro")
clip(pad, 33, 8, pad_bars(8, 0), "pad break")
clip(pad, 57, 8, pad_bars(8, 0), "pad outro")

for bar, name in [(1, "Intro"), (9, "Build"), (17, "Drop A1"), (25, "Drop A2"), (33, "Break"),
                  (41, "Drop B1"), (49, "Drop B2"), (57, "Outro")]:
    s.call("console", quiet=True, line=f"loc {bar} {name}")

# --- Drum bus ------------------------------------------------------------------
before = {t["track"] for t in info()["tracks"]}
print(s.call("console", quiet=True, line=f"grouptracks {kick} {snare} {hats} {hits}"))
tracks = info()["tracks"]
print([(t["track"], t["name"], t.get("kind")) for t in tracks])
group = next(t["track"] for t in tracks
             if t.get("kind") == "group" or "group" in t["name"].lower() or t["track"] not in before)
s.call("track_set", quiet=True, track=group, name="Drum bus", volume_db=-1.0)
fx(group, "glue", Threshold="-10 dB", Ratio="2:1", Attack="10 ms", Makeup="2 dB")
fx(group, "overdrive", Drive="10 dB", Low="50 Hz", High="9 kHz", Tone="4 kHz", Output="-6 dB", Mix="0.3")

# --- Automation (beats from the song start) ----------------------------------
# Bass Macro 1: closed in the build, opens over drop A, back down, wide open in B2.
s.call("automation_write", quiet=True, owner=str(bass), target=f"inst:{bass_macro}", replace=True, points=[
    {"beat": beat(13), "value": 0.0}, {"beat": beat(17), "value": 0.25}, {"beat": beat(32.9), "value": 0.6},
    {"beat": beat(41), "value": 0.35}, {"beat": beat(48.9), "value": 0.55}, {"beat": beat(49), "value": 0.7},
    {"beat": beat(56.9), "value": 0.95}, {"beat": beat(57), "value": 0.2}])
# Acid cutoff: opens over the intro and the build, closes in the break.
s.call("automation_write", quiet=True, owner=str(acid), target=f"inst:{acid_cut}", replace=True, points=[
    {"beat": beat(5), "value": 200}, {"beat": beat(16.9), "value": 900},
    {"beat": beat(25), "value": 500}, {"beat": beat(32.9), "value": 1200},
    {"beat": beat(33), "value": 250}, {"beat": beat(40.9), "value": 700},
    {"beat": beat(49), "value": 600}, {"beat": beat(56.9), "value": 1600}])
# Lead low-pass in the break.
s.call("automation_write", quiet=True, owner=str(lead), target=f"d{lead_filter}:2", replace=True, points=[
    {"beat": beat(32.9), "value": 14000}, {"beat": beat(33), "value": 600},
    {"beat": beat(37), "value": 1200}, {"beat": beat(41), "value": 14000}])
# Limiter gain: the break is 3 dB lower than the drops (round 3: the break was as
# loud as the drops in the loudness picture).
s.call("automation_write", quiet=True, owner="master", target=f"d{master_lim}:1", replace=True, points=[
    {"beat": beat(1), "value": 4.5}, {"beat": beat(32.9), "value": 4.5}, {"beat": beat(33), "value": 1.5},
    {"beat": beat(38), "value": 1.5}, {"beat": beat(40.9), "value": 4.5}])
s.call("automation_write", quiet=True, owner="master", target="volume", replace=True, points=[
    {"beat": beat(61), "value": "0db"}, {"beat": beat(65), "value": "-40db"}])

s.call("project_save")
print(s.call("console", quiet=True, line="tracks"))
s.close()

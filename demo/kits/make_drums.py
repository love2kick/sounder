"""Make the synthesized drum samples and the kit files of `demo/kits/`.

Sounder makes each hit: one note of a synth (Synth v2, Supernova, Mono or FM6
preset with changed parameters and effects) renders alone through MCP
(`render` with `track`). Then this script trims the hit, removes the DC,
adds a short fade-out, sets the peak to -1 dBFS and writes a 24-bit 48 kHz
WAV to `demo/audio/drums/<group>/<name>.wav`. At the end it writes the kits.

Run from anywhere: python3 demo/kits/make_drums.py
"""
import array
import json
import math
import os
import shutil
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../.."))
sys.path.insert(0, os.path.join(ROOT, "demo/tbm"))
from mcp import Sounder  # noqa: E402

OUT = os.path.join(ROOT, "demo/audio/drums")
PRESETS = f"preset:{ROOT}/presets/"
RATE = 48000

# Clap: four bursts 11 ms apart (beats at 120 BPM).
BURSTS = [(0.0, 0.02), (0.022, 0.02), (0.044, 0.02), (0.07, 0.8)]
PITCH_ENV = {"Mod 4 source": "Mod env", "Mod 4 target": "Transpose"}


def hit(name, group, preset, note, params=None, fx=(), length=1.0, bars=1,
        notes=None, max_s=1.0, fade_s=0.01, reverse=False, plugin=None):
    return dict(name=name, group=group, preset=preset, note=note, params=params or {},
                fx=fx, length=length, bars=bars, notes=notes, max_s=max_s,
                fade_s=fade_s, reverse=reverse, plugin=plugin)


S2 = "builtin.synth2/"
DRIVE = ("overdrive", {"Drive": "18 dB", "Low": "40 Hz", "High": "8 kHz",
                       "Tone": "3 kHz", "Output": "-8 dB"})
SOUNDS = [
    # --- Kicks ---------------------------------------------------------------
    hit("kick_909", "kicks", S2 + "Kick", 33,
        {"Noise level": "12 %", "Amp decay": "380 ms", "Filter 1 cutoff": "6 kHz"},
        [("saturator", {"Drive": "4 dB", "Curve": "Tape"})], max_s=0.8),
    hit("kick_808_long", "kicks", S2 + "Kick", 31,
        {"Amp decay": "1.6 s", "Amp release": "400 ms", "Mod env decay": "25 ms",
         "Mod 4 amount": "35 %"}, bars=2, length=3, max_s=2.2, fade_s=0.15),
    hit("kick_808_short", "kicks", S2 + "Kick", 31,
        {"Amp decay": "450 ms", "Mod env decay": "25 ms", "Mod 4 amount": "35 %"},
        max_s=0.7, fade_s=0.04),
    hit("kick_gabber", "kicks", S2 + "Kick", 36,
        {"Amp decay": "500 ms", "Mod env decay": "60 ms", "Mod 4 amount": "70 %",
         "Drive": "On", "Drive mode": "Hard", "Drive amount": "95 %"},
        [("overdrive", {"Drive": "24 dB", "Low": "40 Hz", "High": "7 kHz", "Tone": "2.5 kHz",
                        "Output": "-6 dB"})], max_s=0.8, fade_s=0.05),
    hit("kick_hardcore", "kicks", S2 + "Fold kick", 34,
        {"Osc 1 depth 1": "55 %", "Amp decay": "420 ms", "Drive": "On", "Drive mode": "Fold",
         "Drive amount": "50 %"},
        [("saturator", {"Drive": "8 dB", "Curve": "Hard"})], max_s=0.7, fade_s=0.04),
    hit("kick_industrial", "kicks", S2 + "Kick", 33,
        {"Noise level": "35 %", "Noise type": "Metal", "FX 1 type": "Crush", "FX 1 amount": "60 %",
         "Amp decay": "300 ms"},
        [("redux", {"Bits": "6", "Rate": "16 kHz", "Mix": "0.5"}),
         ("overdrive", {"Drive": "14 dB", "Low": "40 Hz", "High": "9 kHz", "Tone": "3 kHz",
                        "Output": "-6 dB"})], max_s=0.6, fade_s=0.03),
    hit("kick_tight", "kicks", S2 + "Kick", 38,
        {"Amp decay": "160 ms", "Mod env decay": "18 ms", "Mod 4 amount": "70 %"}, max_s=0.35),
    hit("kick_boom", "kicks", S2 + "Kick", 29,
        {"Amp decay": "900 ms", "Reverb": "On", "Reverb size": "60 %", "Reverb mix": "20 %",
         "Drive": "On", "Drive mode": "Tube", "Drive amount": "40 %"},
        bars=2, length=2, max_s=1.6, fade_s=0.15),
    # --- Snares --------------------------------------------------------------
    hit("snare_tight", "snares", S2 + "Snare", 55,
        {"Amp decay": "110 ms", "Filter 1 cutoff": "600 Hz"}, max_s=0.35),
    hit("snare_fat", "snares", S2 + "Snare", 52,
        dict(PITCH_ENV, **{"Mod 4 amount": "30 %", "Mod env decay": "30 ms",
                           "Amp decay": "320 ms", "Osc 1 level": "80 %",
                           "Filter 1 cutoff": "150 Hz", "Reverb": "On", "Reverb size": "35 %",
                           "Reverb mix": "18 %"}),
        [("overdrive", {"Drive": "8 dB", "Low": "80 Hz", "High": "10 kHz", "Tone": "4 kHz",
                        "Output": "-5 dB"})], max_s=0.8, fade_s=0.06),
    hit("snare_noise", "snares", S2 + "Snare", 60,
        {"Osc 1 level": "0 %", "Noise level": "100 %", "Noise type": "Pink", "Amp decay": "260 ms",
         "Filter 1 type": "Band 12", "Filter 1 cutoff": "2.5 kHz", "Filter 1 resonance": "20 %"},
        max_s=0.6, fade_s=0.05),
    hit("snare_industrial", "snares", S2 + "Snare", 55,
        {"Noise type": "Metal", "FX 1 type": "Ring", "FX 1 amount": "40 %", "FX 1 freq": "800 Hz",
         "Amp decay": "220 ms"},
        [("overdrive", {"Drive": "18 dB", "Low": "120 Hz", "High": "10 kHz", "Tone": "5 kHz",
                        "Output": "-8 dB"}),
         ("redux", {"Bits": "7", "Rate": "20 kHz", "Mix": "0.6"})], max_s=0.6, fade_s=0.05),
    hit("snare_rim", "snares", S2 + "Snare", 76,
        {"Amp decay": "55 ms", "Osc 1 level": "100 %", "Noise level": "30 %",
         "Filter 1 cutoff": "1.2 kHz"}, max_s=0.2),
    hit("snare_808", "snares", S2 + "Snare", 57,
        {"Osc 1 wave": "Sine", "Osc 2 wave": "Sine", "Osc 2 level": "40 %", "Osc 2 semi": "+7 st",
         "Noise level": "50 %", "Amp decay": "200 ms", "Filter 1 cutoff": "250 Hz"},
        max_s=0.5, fade_s=0.04),
    hit("snare_gated", "snares", S2 + "Snare", 53,
        {"Amp decay": "300 ms", "Reverb": "On", "Reverb size": "80 %", "Reverb mix": "45 %"},
        [DRIVE], max_s=0.33, fade_s=0.04),
    # --- Claps ---------------------------------------------------------------
    hit("clap_808", "claps", S2 + "Clap", 60, notes=BURSTS, max_s=0.8, fade_s=0.06),
    hit("clap_tight", "claps", S2 + "Clap", 60, {"Reverb": "Off", "Amp decay": "110 ms"},
        notes=BURSTS, max_s=0.35),
    hit("clap_big", "claps", S2 + "Clap", 60,
        {"Reverb size": "75 %", "Reverb mix": "40 %", "Amp decay": "260 ms"},
        notes=BURSTS, max_s=1.4, fade_s=0.15),
    hit("clap_dirty", "claps", S2 + "Clap", 60, {"Filter 1 cutoff": "1.6 kHz"},
        [("overdrive", {"Drive": "16 dB", "Low": "200 Hz", "High": "9 kHz", "Tone": "4 kHz",
                        "Output": "-8 dB"}),
         ("redux", {"Bits": "8", "Rate": "18 kHz", "Mix": "0.6"})],
        notes=BURSTS, max_s=0.8, fade_s=0.06),
    # --- Hats ----------------------------------------------------------------
    hit("hat_closed_tight", "hats", S2 + "Hi-hat", 60,
        {"Amp decay": "35 ms", "Filter 1 cutoff": "8 kHz"}, length=0.3, max_s=0.15),
    hit("hat_closed_metal", "hats", S2 + "Metal hat", 60, {"Amp decay": "55 ms"},
        length=0.3, max_s=0.2),
    hit("hat_closed_dirty", "hats", S2 + "Hi-hat", 60, {"Amp decay": "50 ms"},
        [("redux", {"Bits": "6", "Rate": "14 kHz", "Mix": "0.7"})], length=0.3, max_s=0.2),
    hit("hat_pedal", "hats", S2 + "Hi-hat", 60,
        {"Amp attack": "4 ms", "Amp decay": "90 ms", "Filter 1 cutoff": "9 kHz",
         "Noise type": "Metal"}, length=0.3, max_s=0.25),
    hit("hat_open", "hats", S2 + "Hi-hat", 60, {"Amp decay": "420 ms", "Amp release": "200 ms"},
        max_s=0.9, fade_s=0.08),
    hit("hat_open_metal", "hats", S2 + "Metal hat", 60,
        {"Amp decay": "650 ms", "Filter 1 cutoff": "6 kHz"}, max_s=1.2, fade_s=0.1),
    hit("hat_open_trash", "hats", S2 + "Metal hat", 60,
        {"Amp decay": "300 ms", "Drive": "On", "Drive mode": "Hard", "Drive amount": "70 %"},
        max_s=0.7, fade_s=0.06),
    # --- Rides and crashes ---------------------------------------------------
    hit("ride_metal", "cymbals", S2 + "Metal hat", 60,
        {"Filter 1 type": "Band 24", "Filter 1 cutoff": "5 kHz", "Amp decay": "1.6 s",
         "Amp release": "600 ms", "Osc 1 level": "15 %", "Osc 1 wave": "Sine"},
        bars=2, length=3, max_s=2.0, fade_s=0.3),
    hit("ride_bell", "cymbals", "org.sounder.fm6/Matrix Bell 8", 96, length=2,
        bars=2, max_s=1.8, fade_s=0.4, plugin="plugin:org.sounder.fm6"),
    hit("crash_bright", "cymbals", S2 + "Metal hat", 60,
        {"Amp decay": "2.2 s", "Amp release": "1 s", "Filter 1 cutoff": "4 kHz", "Hyper": "On"},
        bars=2, length=3, max_s=3.0, fade_s=0.4),
    hit("crash_dark", "cymbals", S2 + "Hi-hat", 60,
        {"Noise type": "Pink", "Filter 1 type": "Band 12", "Filter 1 cutoff": "5 kHz",
         "Amp decay": "2.5 s", "Amp release": "1 s", "Reverb": "On", "Reverb size": "60 %",
         "Reverb mix": "25 %"}, bars=2, length=3, max_s=3.2, fade_s=0.4),
    hit("china", "cymbals", S2 + "Metal hat", 60,
        {"FX 1 type": "Ring", "FX 1 amount": "60 %", "FX 1 freq": "1.5 kHz", "Drive": "On",
         "Drive mode": "Hard", "Drive amount": "50 %", "Amp decay": "1.3 s",
         "Filter 1 cutoff": "3 kHz"}, bars=2, length=3, max_s=2.0, fade_s=0.3),
    # --- Toms ----------------------------------------------------------------
    hit("tom_low", "toms", S2 + "Tom", 43, max_s=0.9, fade_s=0.06),
    hit("tom_mid", "toms", S2 + "Tom", 48, max_s=0.8, fade_s=0.06),
    hit("tom_high", "toms", S2 + "Tom", 53, max_s=0.7, fade_s=0.05),
    hit("tom_industrial", "toms", S2 + "Tom", 45,
        {"Noise level": "30 %", "Noise type": "Metal", "FX 1 type": "Crush", "FX 1 amount": "50 %"},
        [DRIVE], max_s=0.8, fade_s=0.06),
    # --- Percussion ----------------------------------------------------------
    hit("cowbell", "perc", S2 + "Init", 73,
        {"Osc 1 wave": "Pulse", "Osc 2 wave": "Pulse", "Osc 2 semi": "+7 st", "Osc 2 fine": "-20 ct",
         "Osc 2 level": "100 %", "Filter 1 type": "Band 12", "Filter 1 cutoff": "800 Hz",
         "Filter 1 resonance": "40 %", "Filter 1 env": "0 oct", "Filter 1 key track": "0 %",
         "Amp attack": "1 ms", "Amp decay": "260 ms", "Amp sustain": "0 %", "Amp release": "80 ms"},
        max_s=0.5, fade_s=0.05),
    hit("shaker", "perc", S2 + "Init", 60,
        {"Osc 1 level": "0 %", "Osc 2 level": "0 %", "Noise level": "100 %",
         "Filter 1 type": "High 24", "Filter 1 cutoff": "5 kHz", "Filter 1 env": "0 oct",
         "Amp attack": "18 ms", "Amp decay": "90 ms", "Amp sustain": "0 %", "Amp release": "30 ms"},
        length=0.3, max_s=0.25),
    hit("clave", "perc", S2 + "Init", 99,
        {"Osc 1 wave": "Sine", "Osc 2 level": "0 %", "Filter 1 cutoff": "20 kHz",
         "Filter 1 env": "0 oct", "Amp attack": "1 ms", "Amp decay": "45 ms", "Amp sustain": "0 %",
         "Amp release": "20 ms"}, length=0.3, max_s=0.15),
    hit("zap", "perc", S2 + "Zap perc", 60, max_s=0.5, fade_s=0.04),
    hit("metal_hit", "perc", S2 + "Metallic hit", 60, max_s=0.9, fade_s=0.1),
    hit("noise_burst", "perc", "org.sounder.supernova/Init", 60,
        {"Osc 1 wave": "Noise", "Balance": "-1.00", "Cutoff": "9 kHz", "Filter env": "0.00 oct",
         "Amp attack": "1 ms", "Amp decay": "140 ms", "Amp sustain": "0.00", "Amp release": "40 ms",
         "Insert 1 type": "Fold", "Insert 1 amount": "0.60"},
        length=0.5, max_s=0.35, fade_s=0.03, plugin="plugin:org.sounder.supernova"),
    hit("fm_bell", "perc", "org.sounder.fm6/Tube Bell", 84, length=2, bars=2,
        max_s=1.5, fade_s=0.4, plugin="plugin:org.sounder.fm6"),
    hit("steel_hit", "perc", "org.sounder.fm6/Steel Drum", 72, length=0.3, max_s=0.8,
        fade_s=0.15, plugin="plugin:org.sounder.fm6"),
    hit("laser", "perc", "org.sounder.mono/Laser Zap", 72, max_s=0.6, fade_s=0.06,
        plugin="plugin:org.sounder.mono"),
    # --- FX ------------------------------------------------------------------
    hit("reverse_cymbal", "fx", S2 + "Metal hat", 60,
        {"Amp decay": "2.2 s", "Amp release": "1 s", "Filter 1 cutoff": "4 kHz", "Hyper": "On"},
        bars=2, length=3, max_s=2.5, fade_s=0.005, reverse=True),
    hit("riser_hit", "fx", S2 + "Noise riser", 60, length=4, bars=1, max_s=2.0, fade_s=0.02),
    hit("impact", "fx", S2 + "Kick", 24,
        {"Amp decay": "2 s", "Amp release": "600 ms", "Mod 4 amount": "80 %",
         "Mod env decay": "120 ms", "Noise level": "40 %", "Noise type": "Brown", "Reverb": "On",
         "Reverb size": "90 %", "Reverb mix": "35 %", "Drive": "On", "Drive mode": "Tube",
         "Drive amount": "60 %"}, bars=2, length=3, max_s=3.0, fade_s=0.4),
    hit("downer", "fx", S2 + "Downer", 60, length=2, bars=1, max_s=1.8, fade_s=0.2),
    hit("gong", "fx", "org.sounder.fm6/Gong", 48, length=2, bars=2, max_s=3.5, fade_s=0.6,
        plugin="plugin:org.sounder.fm6"),
]

MONO_GROUPS = {"kicks", "snares", "claps", "toms"}


# --- WAV input and output --------------------------------------------------
def read_wav(path):
    """Give (rate, channels as lists of floats) of a PCM or float WAV."""
    data = open(path, "rb").read()
    pos, fmt, raw = 12, None, None
    while pos < len(data):
        cid, size = data[pos:pos + 4], struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = data[pos + 8:pos + 8 + size]
        if cid == b"fmt ":
            tag, ch, rate, _, _, bits = struct.unpack("<HHIIHH", body[:16])
            if tag == 0xFFFE:
                tag = struct.unpack("<H", body[24:26])[0]
            fmt = (tag, ch, rate, bits)
        elif cid == b"data":
            raw = body
        pos += 8 + size + (size & 1)
    tag, ch, rate, bits = fmt
    if tag == 3:
        vals = array.array("f" if bits == 32 else "d")
        vals.frombytes(raw)
    elif bits == 16:
        vals = [v / 32768 for v in array.array("h", raw)]
    elif bits == 24:
        vals = [int.from_bytes(raw[i:i + 3], "little", signed=True) / 8388608
                for i in range(0, len(raw), 3)]
    else:
        vals = [v / 2147483648 for v in array.array("i", raw)]
    return rate, [list(vals[c::ch]) for c in range(ch)]


def write_wav24(path, rate, chans):
    frames = len(chans[0])
    out = bytearray()
    for i in range(frames):
        for c in chans:
            v = max(-8388607, min(8388607, int(round(c[i] * 8388607))))
            out += v.to_bytes(3, "little", signed=True)
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 36 + len(out)) + b"WAVE")
        f.write(b"fmt " + struct.pack("<IHHIIHH", 16, 1, len(chans), rate,
                                       rate * 3 * len(chans), 3 * len(chans), 24))
        f.write(b"data" + struct.pack("<I", len(out)) + out)


def true_peak(chans, peak, taps=16, over=4):
    """Estimate the true peak: 4x sinc interpolation near the loud samples."""
    best = peak
    kernel = {}
    for k in range(1, over):
        frac = k / over
        kernel[k] = [math.sin(math.pi * (j - frac)) / (math.pi * (j - frac))
                     * (0.5 + 0.5 * math.cos(math.pi * (j - frac) / taps))
                     for j in range(-taps + 1, taps + 1)]
    for c in chans:
        n = len(c)
        for i in range(n - 1):
            if abs(c[i]) < 0.5 * peak and abs(c[i + 1]) < 0.5 * peak:
                continue
            for w in kernel.values():
                v = sum(w[j + taps - 1] * c[i + j] for j in range(-taps + 1, taps + 1)
                        if 0 <= i + j < n)
                best = max(best, abs(v))
    return best


def process(src, dst, spec):
    rate, chans = read_wav(src)
    assert rate == RATE, rate
    mid = [(a + b) / 2 for a, b in zip(*chans)] if len(chans) == 2 else chans[0]
    side = sum(((a - b) / 2) ** 2 for a, b in zip(*chans)) if len(chans) == 2 else 0.0
    mono = spec["group"] in MONO_GROUPS or side < 0.01 * sum(v * v for v in mid)
    chans = [mid] if mono else chans
    if spec["reverse"]:
        # The reverse cymbal: cut the tail first, then play backwards.
        chans = [c[:int(spec["max_s"] * rate)][::-1] for c in chans]
    # Remove DC: a high-pass of 10 Hz (one pole), then the mean.
    a = math.exp(-2 * math.pi * 10 / rate)
    for c in chans:
        x1 = y1 = 0.0
        for i, x in enumerate(c):
            y1 = a * (y1 + x - x1)
            x1 = x
            c[i] = y1
        m = sum(c) / len(c)
        for i in range(len(c)):
            c[i] -= m
    env = [max(abs(c[i]) for c in chans) for i in range(len(chans[0]))]
    peak = max(env)
    if peak < 1e-6:
        raise RuntimeError(f"{spec['name']}: silent render")
    start = next(i for i, v in enumerate(env) if v > peak * 0.003)
    start = max(0, start - 8)
    end = len(env) - next(i for i, v in enumerate(reversed(env)) if v > peak * 0.001)
    end = min(end, start + int(spec["max_s"] * rate))
    chans = [c[start:end] for c in chans]
    n = len(chans[0])
    fade = min(int(spec["fade_s"] * rate), n // 2)
    # The peak between the samples (true peak) is often higher than the
    # sample peak for bright hits: set the higher one to -1 dB.
    gain = 10 ** (-1 / 20) / max(peak, true_peak(chans, peak))
    for c in chans:
        for i in range(n):
            g = gain
            if i >= n - fade:
                g *= (n - i) / fade
            if spec["reverse"] and i < int(0.05 * rate):
                g *= i / (0.05 * rate)
            c[i] *= g
    write_wav24(dst, rate, chans)
    return n / rate, len(chans)


# --- Render through Sounder -------------------------------------------------
def render_all(only=None):
    s = Sounder()
    print("sounder pid", s.p.pid)
    s.call("project_new", quiet=True)
    s.call("transport", quiet=True, tempo=120, signature="4/4", metronome=False)
    made = []
    try:
        for spec in SOUNDS:
            if only and spec["name"] not in only:
                continue
            n = json.loads(s.call("track_add", quiet=True, kind="midi", name=spec["name"]))["track"]
            if spec["plugin"]:
                s.call("device_add", quiet=True, key=spec["plugin"], track=n)
            s.call("device_add", quiet=True, key=PRESETS + spec["preset"] + ".sounderpreset", track=n)
            if spec["params"]:
                s.call("synth_patch_write", quiet=True, track=n, patch={"params": spec["params"]})
            for kind, params in spec["fx"]:
                dev = json.loads(s.call("device_add", quiet=True, key="effect:" + kind,
                                        track=n))["new_devices"][-1]["device"]
                for k, v in params.items():
                    s.call("param_set", quiet=True, device=dev, param=k, value=v)
            clip = json.loads(s.call("clip_create", quiet=True, track=n, bar=1,
                                     bars=spec["bars"]))["clip"]
            notes = spec["notes"] or [(0.0, spec["length"])]
            s.call("notes_write", quiet=True, track=n, clip=clip, notes=[
                {"pitch": spec["note"], "start": t, "length": l, "velocity": 127} for t, l in notes])
            out = json.loads(s.call("render", quiet=True, track=n, range=f"1-{spec['bars']}",
                                    tail_seconds=0))
            folder = os.path.join(OUT, spec["group"])
            os.makedirs(folder, exist_ok=True)
            dst = os.path.join(folder, spec["name"] + ".wav")
            src = out["files"][0]["file"]
            secs, ch = process(src, dst, spec)
            os.remove(src)
            made.append((spec["group"], spec["name"], secs, ch))
            print(f"{spec['group']:8} {spec['name']:18} {secs:5.2f} s  ch {ch}")
            s.call("track_set", quiet=True, track=n, mute=True)
    finally:
        s.close()
    return made


# --- Kits -------------------------------------------------------------------
def pad(note, sample_level=0.0, choke=0):
    """The 23 parameters of a sample pad (see crates/sounder-dsp/src/drums.rs)."""
    return [float(note), 0.0, 0.0, 0.0, 0.0005, 0.5, 1.0, 0.05, 0.5, 0.0, 8000.0, 0.1, 0.0,
            sample_level, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, float(choke), 0.0]


# Pads 1-16 play notes 36-51 (GM drum names).
KITS = {
    "industrial": ["kicks/kick_industrial", "snares/snare_rim", "snares/snare_industrial",
                   "claps/clap_dirty", "snares/snare_noise", "toms/tom_industrial",
                   "hats/hat_closed_dirty", "toms/tom_low", "hats/hat_pedal", "perc/metal_hit",
                   "hats/hat_open_metal", "perc/noise_burst", "toms/tom_mid", "cymbals/china",
                   "fx/impact", "cymbals/ride_metal"],
    "hardcore": ["kicks/kick_gabber", "kicks/kick_hardcore", "snares/snare_fat", "claps/clap_big",
                 "snares/snare_gated", "toms/tom_low", "hats/hat_closed_tight", "toms/tom_mid",
                 "hats/hat_pedal", "toms/tom_high", "hats/hat_open_trash", "perc/zap",
                 "fx/riser_hit", "cymbals/crash_bright", "fx/reverse_cymbal", "cymbals/ride_bell"],
    "electro": ["kicks/kick_808_short", "kicks/kick_808_long", "snares/snare_808", "claps/clap_808",
                "snares/snare_tight", "toms/tom_low", "hats/hat_closed_metal", "perc/cowbell",
                "hats/hat_pedal", "perc/clave", "hats/hat_open", "perc/laser", "toms/tom_high",
                "cymbals/crash_dark", "perc/shaker", "cymbals/ride_bell"],
    "acoustic-ish": ["kicks/kick_909", "snares/snare_rim", "snares/snare_fat", "claps/clap_tight",
                     "snares/snare_noise", "toms/tom_low", "hats/hat_closed_tight", "toms/tom_mid",
                     "hats/hat_pedal", "toms/tom_high", "hats/hat_open", "perc/shaker",
                     "perc/steel_hit", "cymbals/crash_dark", "perc/fm_bell", "cymbals/ride_metal"],
}
HAT_PADS = {6, 8, 10}  # notes 42, 44, 46: choke group 1


def write_kits():
    for name, samples in KITS.items():
        params = []
        for i in range(16):
            params += pad(36 + i, -3.0 if i in HAT_PADS else 0.0, 1 if i in HAT_PADS else 0)
        params.append(-6.0)
        lines = ["(", '    format: "sounder-kit",', "    version: 1,", "    params: ["]
        lines += [f"        {v!r}," for v in params]
        lines += ["    ],", "    samples: ["]
        for smp in samples:
            assert os.path.isfile(os.path.join(OUT, smp + ".wav")), smp
            lines.append(f'        Some("../audio/drums/{smp}.wav"),')
        lines += ["    ],", ")"]
        with open(os.path.join(HERE, f"{name}.sounderkit"), "w") as f:
            f.write("\n".join(lines) + "\n")
        print("kit", name)


if __name__ == "__main__":
    only = set(sys.argv[1:]) - {"--kits"}
    if "--kits" not in sys.argv:
        render_all(only)
    if not only or "--kits" in sys.argv:
        write_kits()

"""Build a TBM / aggrotech track in Sounder through its MCP server.

Reference: Combichrist, "This Shit Will Fuck You Up" (140 BPM area, minor,
distorted four-on-the-floor kick, galloping EBM bass, hard clap, supersaw
riff, shouted hook). The project goes to tbm/tbm.sounder.
"""
import os
import json, sys
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from mcp import Sounder

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
PROJECT = f"{ROOT}/demo/tbm/tbm.sounder"
P = f"preset:{ROOT}/presets/builtin.synth2/"
BPM = 140

s = Sounder()
s.call("project_new")
s.call("transport", tempo=BPM, signature="4/4", metronome=False)
s.call("scale_set", root="F", scale="minor")
s.call("project_save", path=PROJECT)


def track(name, preset, volume_db, **params):
    out = s.call("track_add", quiet=True, kind="midi", name=name)
    n = json.loads(out)["track"] if out.strip().startswith("{") else int(out.split()[-1])
    s.call("device_add", quiet=True, key=P + preset + ".sounderpreset", track=n)
    for k, v in params.items():
        s.call("param_set", quiet=True, track=n, param=k.replace("_", " "), value=v)
    s.call("track_set", quiet=True, track=n, volume_db=volume_db, arm=False)
    return n


def fx(n, kind, **params):
    s.call("device_add", quiet=True, key="effect:" + kind, track=n)
    dev = json.loads(s.call("project_info", quiet=True))["tracks"][n - 1]["devices"][-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def chan_fx(channel, kind, **params):
    s.call("device_add", quiet=True, key="effect:" + kind, channel=channel)
    info = json.loads(s.call("project_info", quiet=True))
    devs = info["master_devices"] if channel == "master" else info["returns"][int(channel[1:]) - 1]["devices"]
    dev = devs[-1]["device"]
    for k, v in params.items():
        s.call("param_set", quiet=True, device=dev, param=k.replace("_", " "), value=v)
    return dev


def clip(n, bar, bars, notes, name):
    out = s.call("clip_create", quiet=True, track=n, bar=bar, bars=bars, name=name)
    cid = json.loads(out).get("clip") if out.strip().startswith("{") else None
    for i in range(0, len(notes), 900):
        s.call("notes_write", quiet=True, track=n, clip=cid, notes=notes[i:i + 900],
               mode="replace" if i == 0 else "add")
    return cid


def N(pitch, start, length, vel=100):
    return {"pitch": pitch, "start": round(start, 4), "length": length, "velocity": vel}


# Progression of 4 bars: Fm Fm Db Eb. Roots in octave 2.
ROOTS = [41, 41, 37, 39]

# --- Instruments -----------------------------------------------------------
kick = track("Kick", "Kick", -1.0)
fx(kick, "overdrive", Drive="14 dB", Low="40 Hz", High="7 kHz", Tone="3 kHz", Output="-7 dB")
fx(kick, "saturator", Drive="5 dB", Curve="Hard")

bass = track("Bass", "Analog bass", -1.0,
             Voice_mode="Mono", Amp_decay="140 ms", Amp_sustain="0 %", Amp_release="40 ms",
             Filter_1_cutoff="800 Hz", Filter_1_resonance="35 %", Filter_1_env="3.0 oct",
             Filter_env_decay="120 ms", Filter_env_sustain="0 %", Drive="On", Drive_amount="60 %")
bass_comp = fx(bass, "compressor", Threshold="-24 dB", Ratio="8", Attack="1 ms", Release="90 ms")
fx(bass, "overdrive", Drive="10 dB", Low="60 Hz", High="10 kHz", Tone="4 kHz", Output="-4 dB")

clap = track("Clap", "Clap", -5.0)
fx(clap, "saturator", Drive="8 dB", Curve="Hard")
snare = track("Snare", "Snare", 3.0)
fx(snare, "overdrive", Drive="10 dB", High="12 kHz", Tone="6 kHz", Output="-6 dB")
fx(snare, "eq", Low_gain="-8 dB", Mid_2_freq="3 kHz", Mid_2_gain="6 dB")
hats = track("Hats", "Hi-hat", 3.0)

lead = track("Lead", "Supersaw lead", -4.0, Voice_mode="Poly")
fx(lead, "overdrive", Drive="9 dB", Low="200 Hz", High="12 kHz", Tone="7 kHz", Output="-6 dB")
lead_filter = fx(lead, "filter", Type="Low-pass", Cutoff="12 kHz", Resonance="0.25")
lead_comp = fx(lead, "compressor", Threshold="-26 dB", Ratio="4", Attack="1 ms", Release="120 ms")

shout = track("Shout", "Vocal lead", -15.0)
fx(shout, "redux", Bits="6", Rate="16 kHz", Mix="0.7")
fx(shout, "overdrive", Drive="20 dB", Low="300 Hz", High="10 kHz", Tone="5 kHz", Output="-10 dB")

pad = track("Drone", "Dark drone", -20.0)
fx(pad, "eq", Low_freq="150 Hz", Low_gain="-12 dB")
pad_comp = fx(pad, "compressor", Threshold="-30 dB", Ratio="6", Attack="1 ms", Release="160 ms")
riser = track("Riser", "Riser", -14.0)

# Side-chains from the kick: the bass, the lead and the drone duck.
for dev in (bass_comp, lead_comp, pad_comp):
    s.call("console", quiet=True, line=f"sidechain d{dev} {kick}")

# --- Returns and master ----------------------------------------------------
s.call("console", quiet=True, line="addreturn Reverb")
s.call("console", quiet=True, line="addreturn Delay")
chan_fx("r1", "reverb", Type="Classic", Size="0.8", Damping="0.6", Mix="1.0", **{"Pre-delay": "20 ms"})
chan_fx("r2", "delay", Sync="1/8 dotted", Feedback="0.4", Low_cut="300 Hz", High_cut="5 kHz", Mix="1.0")
for n, r1, r2 in [(clap, "-9db", None), (snare, "-12db", None), (lead, "-12db", "-14db"),
                  (shout, "-10db", "-8db"), (riser, "-6db", None), (pad, "-12db", None)]:
    s.call("console", quiet=True, line=f"send {n} r1 {r1}")
    if r2:
        s.call("console", quiet=True, line=f"send {n} r2 {r2}")

chan_fx("master", "eq", Low_freq="90 Hz", Low_gain="-2 dB", Mid_1_freq="350 Hz", Mid_1_gain="-2 dB", Mid_2_freq="3 kHz", Mid_2_gain="3 dB", High_freq="7 kHz", High_gain="4 dB")
chan_fx("master", "glue", Threshold="-12 dB", Ratio="4:1", Attack="3 ms", Makeup="2 dB")
chan_fx("master", "saturator", Drive="2 dB", Curve="Tape")
master_lim = chan_fx("master", "limiter", Gain="9.5 dB", Ceiling="-3.5 dB")

# --- Patterns --------------------------------------------------------------
def kick_bars(bars):
    return [N(36, b * 4 + q, 0.45, 127) for b in range(bars) for q in range(4)]


def bass_bars(bars, start_bar):
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4]
        for q in range(4):
            t = b * 4 + q
            notes += [N(r, t + 0.25, 0.2, 92), N(r + 12, t + 0.5, 0.2, 115), N(r, t + 0.75, 0.2, 98)]
    return notes


def clap_bars(bars):
    return [N(60, b * 4 + q, 0.3, 118) for b in range(bars) for q in (1, 3)]


def hat_bars(bars, sixteenths=True):
    notes = []
    for b in range(bars):
        for q in range(4):
            t = b * 4 + q
            notes.append(N(60, t + 0.5, 0.15, 105))
            if sixteenths:
                notes += [N(60, t + 0.25, 0.05, 55), N(60, t + 0.75, 0.05, 62)]
    return notes


RIFF = [  # 4 bars over Fm Fm Db Eb
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (72, 2, .75), (70, 3, .5), (68, 3.5, .5)],
    [(65, 0, .5), (65, .75, .25), (68, 1.5, .5), (75, 2, .75), (73, 3, .5), (72, 3.5, .5)],
    [(73, 0, .5), (73, .75, .25), (72, 1.5, .5), (68, 2, .75), (65, 3, .5), (68, 3.5, .5)],
    [(75, 0, .5), (75, .75, .25), (73, 1.5, .5), (72, 2, 1.0), (67, 3.25, .25), (68, 3.5, .5)],
]


def lead_bars(bars, start_bar, octave=0):
    notes = []
    for b in range(bars):
        for p, t, l in RIFF[(start_bar + b) % 4]:
            notes.append(N(p + 12 * octave, b * 4 + t, l, 112))
    return notes


# "This shit will fuck you up": six shouted hits.
HOOK = [(65, 0, .4), (65, .5, .4), (65, 1, .4), (68, 1.5, .8), (67, 2.5, .4), (65, 3, .9)]


def hook_at(bar_offsets):
    return [N(p, b * 4 + t, l, 127) for b in bar_offsets for p, t, l in HOOK]


def pad_bars(bars, start_bar):
    notes = []
    for b in range(bars):
        r = ROOTS[(start_bar + b) % 4]
        for p in (r, r + 7, r + 12):
            notes.append(N(p, b * 4, 4, 90))
    return notes


def snare_roll():
    notes = []
    for i in range(8):  # bar 1 of the roll: 8ths
        notes.append(N(60, i * 0.5, 0.1, 60 + i * 3))
    for i in range(12):  # bar 2, beats 1 to 3: 16ths
        notes.append(N(60, 4 + i * 0.25, 0.08, 85 + i * 2))
    for i in range(8):  # last beat: 32nds
        notes.append(N(60, 7 + i * 0.125, 0.05, 110 + i * 2))
    return notes


# --- Arrangement (bars are 1-based) ---------------------------------------
# Intro 1-8, build 9-16, drop A 17-32, break 33-40, drop B 41-56, outro 57-64.
clip(kick, 5, 28, kick_bars(28), "kick A")            # 5-32
clip(kick, 41, 24, kick_bars(24), "kick B")           # 41-64
clip(hats, 1, 32, hat_bars(32), "hats A")
clip(hats, 41, 20, hat_bars(20), "hats B")            # 41-60
clip(bass, 9, 24, bass_bars(24, 0), "bass A")         # 9-32
clip(bass, 41, 20, bass_bars(20, 0), "bass B")        # 41-60
clip(clap, 13, 20, clap_bars(20), "clap A")           # 13-32
clip(clap, 41, 16, clap_bars(16), "clap B")
clip(snare, 17, 16, clap_bars(16), "snare A")
clip(snare, 39, 2, snare_roll(), "roll")
clip(snare, 41, 16, clap_bars(16), "snare B")
clip(lead, 17, 16, lead_bars(16, 0), "riff A")
clip(lead, 33, 8, lead_bars(8, 0), "riff break")
clip(lead, 41, 16, lead_bars(16, 0) + lead_bars(16, 0, octave=1), "riff B")
clip(shout, 13, 4, hook_at([2, 3]), "hook build")     # bars 15-16
clip(shout, 17, 16, hook_at([3, 7, 11, 15]), "hook A")
clip(shout, 33, 8, hook_at([3]), "hook break")        # bar 36
clip(shout, 41, 16, hook_at([1, 3, 5, 7, 9, 11, 13, 15]), "hook B")
clip(pad, 1, 64, pad_bars(64, 0), "drone")
clip(riser, 37, 4, [N(53, 0, 16, 110)], "riser")
clip(riser, 13, 4, [N(53, 0, 16, 90)], "riser build")

# --- Automation (beats from the song start) -------------------------------
def beat(bar):
    return (bar - 1) * 4.0

# The lead filter closes in the break and opens over the build to drop B.
s.call("automation_write", owner=str(lead), target=f"d{lead_filter}:2", replace=True, points=[
    {"beat": beat(32.75), "value": 12000}, {"beat": beat(33), "value": 500},
    {"beat": beat(37), "value": 900}, {"beat": beat(41), "value": 12000}])
# The lead is lower in the break, so the drop B hits harder.
s.call("automation_write", owner=str(lead), target="volume", replace=True, points=[
    {"beat": beat(32.9), "value": "-4db"}, {"beat": beat(33), "value": "-12db"},
    {"beat": beat(37), "value": "-12db"}, {"beat": beat(41), "value": "-4db"}])
# The master fades out over the last 4 bars.
s.call("automation_write", owner="master", target="volume", replace=True, points=[
    {"beat": beat(61), "value": "0db"}, {"beat": beat(65), "value": "-40db"}])

s.call("transport", loop_start_bar=17, loop_bars=8, loop_enabled=False)
s.call("project_save")
print(s.call("console", quiet=True, line="tracks"))
s.close()

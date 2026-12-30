"""The instruments of version 4. The basses, the acid line, the two leads, the metal, the keys and the
pad are the sounds of version 3 with new effects. New: the signal, the drone, the slow lead, the robot."""
from v4_studio import AUDIO

NOVA, MONO, FM6 = "plugin:org.sounder.supernova", "plugin:org.sounder.mono", "plugin:org.sounder.fm6"
WORKSTATION, MDRC = "plugin:org.sounder.workstation", "plugin:org.sounder.chip"
# The keys of the words.
ONE, TWO, THREE, LETS_GO = 36, 37, 38, 39


def drums(st, t):
    # The fold kick goes two semitones up: like the gabber kick it ends on C, the fifth of the key.
    # Short tails: the room for the low end after the hit belongs to the bass.
    t["Kick"] = st.drums("Kick", "hardcore", [(3, "kicks/kick_industrial")], Pad_1_Sustain="0 %", Pad_1_Decay="300 ms",
                         Pad_2_Sustain="0 %", Pad_2_Decay="300 ms", Pad_3_Sustain="0 %", Pad_3_Decay="320 ms",
                         Pad_1_Pitch_envelope="12 st", Pad_1_Pitch_envelope_time="0.03 s",
                         Pad_2_Pitch_envelope="12 st", Pad_2_Pitch_envelope_time="0.03 s", Pad_2_Tune="2 st")
    st.eq(t["Kick"], (1, None, "50 Hz", 2), (2, None, "260 Hz", -4, 1), (4, None, "3.5 kHz", 3, .8))
    st.fx(t["Kick"], "saturator", Drive="3 dB", Curve="Tape")
    t["Snare"] = st.drums("Snare", "industrial", [], Pad_2_Pan="-20 %", Pad_6_Pan="-25 %", Pad_8_Pan="25 %",
                          Pad_13_Pan="35 %")
    st.eq(t["Snare"], (1, None, "150 Hz", -6), (4, None, "2.6 kHz", 3, .8))
    # A short piece of a room: concrete walls, no tail.
    st.fx(t["Snare"], "convolution", Space="Room", Length="45 %", Fade_out="20 %", Dry="100 %", Wet="40 %", Low_cut="200 Hz",
          High_cut="9 kHz")
    # The metal hit rings on E. Tuned down, it rings on C, the fifth of the key.
    t["Hats"] = st.drums("Hats", "industrial", [(15, "perc/shaker")], Pad_7_Pan="10 %", Pad_10_Pan="-45 %", Pad_15_Pan="50 %",
                         Pad_16_Pan="25 %", Pad_12_Pan="-30 %", Pad_15_Level="-6 dB", Pad_10_Tune="-3.6 st", Pad_10_Decay="160 ms",
                         Pad_10_Sustain="0 %")
    st.eq(t["Hats"], (1, "Low cut 24", "350 Hz", 0), (4, None, "3.2 kHz", -2, .9), (5, None, "9 kHz", 2))
    t["FX hits"] = st.drums("FX hits", "hardcore", [(1, "fx/gong"), (2, "fx/impact"), (5, "fx/downer"), (6, "cymbals/china")])
    st.eq(t["FX hits"], (1, "Low cut 12", "45 Hz", 0))


def basses(st, t):
    # Bass 1: a moving table goes through a filter, a fold and a drive. The sub goes around them.
    bass = t["Bass table"] = st.track("Bass table", preset="builtin.synth2/Init")
    st.table(bass, frames=64, name="Dead growl",
             formula="sin(2*pi*x + (1 + 5*y)*sin(4*pi*x)*0.8) * (1 - 0.3*y) + 0.3*y*(2*x - 1)")
    st.table(bass, osc=2, factory="Wavefold")
    st.patch(bass, params={
        "Voice mode": "Mono", "Glide": "Legato", "Glide time": "30 ms",
        "Osc 1 octave": "0", "Osc 1 level": "100 %", "Osc 1 warp 1": "Bend +", "Osc 1 depth 1": "20 %",
        "Osc 2 octave": "0", "Osc 2 level": "45 %", "Osc 2 warp 1": "Phase dist", "Osc 2 depth 1": "40 %",
        "Osc 2 fine": "-7 ct", "Sub level": "70 %", "Sub wave": "Sine", "Sub octave": "-1",
        "Unison voices": "2", "Unison detune": "10 ct", "Unison spread": "25 %",
        "Filter 1 type": "SVF morph", "Filter 1 cutoff": "700 Hz", "Filter 1 resonance": "35 %",
        "Filter 1 env": "2.5 oct", "Filter 1 key track": "30 %", "Filter env attack": "1 ms",
        "Filter env decay": "160 ms", "Filter env sustain": "15 %", "Amp attack": "1 ms", "Amp decay": "200 ms",
        "Amp sustain": "60 %", "Amp release": "40 ms", "FX 1 type": "Fold", "FX 1 amount": "30 %",
        "FX 2 type": "Hard drive", "FX 2 amount": "65 %", "Compressor": "On", "Compressor depth": "35 %", "Volume": "2.0 dB"})
    st.patch(bass, route={"links": [
        {"from": "Osc 1", "to": "Filter 1", "level": 1}, {"from": "Osc 2", "to": "Filter 1", "level": 1},
        {"from": "Filter 1", "to": "FX 1", "level": 1}, {"from": "FX 1", "to": "FX 2", "level": 1},
        {"from": "FX 2", "to": "Out", "level": 1}, {"from": "Sub", "to": "Out", "level": 0.9}]})
    st.mod(bass, "LFO 3", "Osc 1 shape", 0.7, sync=4.0, mode="free", points="0:0,0.25:0.9,0.375:0.3,0.5:1,0.75:0.2:step,0.875:0.6")
    st.mod(bass, "LFO 4", "Filter 1 morph", 0.5, sync=2.0, mode="free", shape="triangle")
    st.mod(bass, "Lane 1", "Osc 1 depth 1", 0.5, steps="0,0.6,0.2,1,0,0.8,0.3,0.5,0,1,0.1,0.7,0.2,0.9,0.4,1", sync=0.25)
    # Macro 1 opens the sound: the cutoff and the fold.
    st.mod(bass, "Macro 1", "Filter 1 cutoff", 0.45)
    st.mod(bass, "Macro 1", "FX 1 amount", 0.4)
    st.eq(bass, (1, "Low cut 12", "30 Hz", 0), (2, None, "280 Hz", -3, 1))
    # Three bands: the low one stays clean, the middle gets the dirt, the top a little fuzz and width.
    st.fx(bass, "distortion", Bands="3", Split_1="140 Hz", Split_2="1.4 kHz", Band_1_type="Clean", Band_1_drive="0 dB",
          Band_2_type="Tube", Band_2_drive="8 dB", Band_2_level="-2 dB", Band_3_type="Fuzz", Band_3_drive="6 dB",
          Band_3_level="-3 dB", Band_3_width="150 %")
    st.fx(bass, "utility", Bass_mono="On", Bass_mono_freq="160 Hz")
    # Bass 2: a reese from drawn harmonics.
    reese = t["Bass reese"] = st.track("Bass reese", NOVA, "org.sounder.supernova/Fold Table Bass")
    st.table(reese, frames=32, morph="spectral", name="Reese keys",
             harmonics=[[1, 0.5, 0.33, 0.25, 0.2, 0.16, 0.14, 0.12, 0.11, 0.1],
                        [1, 0, 0.6, 0, 0.5, 0, 0.4, 0, 0.3, 0, 0.2],
                        [0.3, 1, 0.2, 0.8, 0.1, 0.6, 0, 0.5, 0, 0.4, 0, 0.3]])
    st.patch(reese, params={
        "Table mix": "1.00", "Table unison": "6", "Table detune": "28.0 ct", "Table blend": "0.60",
        "Cutoff": "1.40 kHz", "Resonance": "0.25", "Filter env": "1.50 oct", "Amp attack": "2 ms", "Amp release": "60 ms",
        "Insert 1 type": "Comb", "Insert 1 amount": "0.35", "Insert 1 feedback": "0.40",
        "Insert 2 type": "Hard drive", "Insert 2 amount": "0.50"})
    st.mod(reese, "LFO 3", "Table position", 0.6, sync=1.0, mode="free", shape="saw")
    st.eq(reese, (1, "Low cut 24", "150 Hz", 0), (3, None, "2 kHz", 2, 1))


def acid(st, t):
    track = t["Acid"] = st.track("Acid", MONO, "org.sounder.mono/Seq Acid Line")
    st.patch(track, params={"Filter 2 type": "SVF morph", "Filter 2 cutoff": "1.80 kHz", "Filter 2 resonance": "0.35",
                            "Filter 2 morph": "0.40", "Filter routing": "Serial", "Metalizer": "0.20", "Resonance": "0.70",
                            "Volume": "-10.0 dB"})
    st.mod(track, "LFO 3", "Cutoff", 0.35, sync=8.0, mode="free", shape="sine")
    st.fx(track, "overdrive", Drive="14 dB", Low="150 Hz", High="10 kHz", Tone="4 kHz", Output="-8 dB")
    st.eq(track, (1, "Low cut 24", "220 Hz", 0))
    # Three echoes in three bands: left, right and dark in the middle.
    st.fx(track, "filterdelay", Dry="100 %", Line_1_sync="1/8 dotted", Line_1_type="High-pass", Line_1_freq="900 Hz",
          Line_1_feedback="35 %", Line_1_pan="-90 %", Line_1_volume="-12 dB", Line_3_sync="1/4", Line_3_type="Band-pass",
          Line_3_freq="2 kHz", Line_3_feedback="40 %", Line_3_pan="90 %", Line_3_volume="-12 dB")


def leads(st, t):
    lead = t["Lead"] = st.track("Lead", NOVA, "org.sounder.supernova/Sync Lead")
    st.table(lead, factory="Sync Saw")
    st.patch(lead, params={"Table mix": "0.60", "Table unison": "4", "Table detune": "15.0 ct", "Insert 1 type": "Hard drive",
                           "Insert 1 amount": "0.40", "Insert 2 type": "Formant", "Insert 2 amount": "0.30", "Amp attack": "1 ms"})
    st.mod(lead, "Env 4", "Table position", 0.7, attack=0.001, decay=0.25, sustain=0.2)
    st.eq(lead, (1, "Low cut 24", "230 Hz", 0), (3, None, "1.2 kHz", 2, .8))
    wide = t["Lead wide"] = st.track("Lead wide", preset="builtin.synth2/Hyper saw lead")
    st.patch(wide, params={"Unison voices": "16", "Unison detune": "22 ct", "Unison spread": "100 %", "Amp attack": "1 ms",
                           "Reverb": "Off", "Hyper": "On", "Hyper dimension": "80 %", "Compressor": "On",
                           "Compressor depth": "60 %", "Compressor up": "60 %", "Drive": "On", "Drive mode": "Tube",
                           "Drive amount": "25 %", "FX 1 type": "Comb", "FX 1 amount": "20 %"})
    st.eq(wide, (1, "Low cut 24", "350 Hz", 0), (4, None, "3 kHz", -2, .8))
    # Slow lead: one voice that slides, for the break and the long line of the peak.
    slow = t["Lead slow"] = st.track("Lead slow", MONO)
    st.patch(slow, params={
        "Saw": "70 %", "Ultrasaw": "60 %", "Ultrasaw rate": "0.60 Hz", "Pulse": "40 %", "Pulse width": "34 %",
        "Cutoff": "2.00 kHz", "Resonance": "22 %", "Drive": "35 %", "Env amount": "1.00 oct", "Filter attack": "10 ms",
        "Filter decay": "500 ms", "Filter sustain": "40 %", "Key track": "60 %", "Amp attack": "8 ms", "Amp decay": "300 ms",
        "Amp sustain": "85 %", "Amp release": "220 ms", "Legato": "On", "Glide": "70 ms", "LFO 2 rate": "5.20 Hz",
        "Vibrato": "0.00 st", "Volume": "-8.0 dB"})
    st.mod(slow, "Env 4", "Vibrato", 0.22, delay=0.35, attack=0.5, sustain=1.0, release=0.1)
    st.fx(slow, "phaser", Rate="0.12 Hz", Amount="70 %", Feedback="45 %", Stages="6", Mix="45 %", Spread="150")
    st.eq(slow, (1, "Low cut 24", "240 Hz", 0), (4, None, "3 kHz", 2, .8))
    st.fx(slow, "delay", Sync="1/8 dotted", Feedback="45 %", Mix="26 %", Ping__pong="On", Low_cut="500 Hz", High_cut="5 kHz",
          Ducking="50 %")


def metal(st, t):
    fm = t["Metal FM"] = st.track("Metal FM", FM6, "org.sounder.fm6/Matrix Bell 8")
    st.patch(fm, params={
        "Op 2 coarse": "3.00", "Op 2 fine": "53.00", "Op 4 coarse": "7.00", "Op 4 fine": "13.00", "Op 5 coarse": "1.00",
        "Op 5 output level": "90.00", "Op 6 coarse": "5.00", "Op 6 fine": "19.00", "Op 6 output level": "80.00",
        "Op 1 rate 2": "45.00", "Op 3 rate 2": "45.00", "Op 5 rate 2": "50.00", "Op 5 level 2": "0.00", "Op 6 rate 2": "60.00",
        "Op 6 level 2": "0.00"},
        fm_routing={"links": [{"from": 2, "to": 1, "level": 0.55}, {"from": 8, "to": 2, "level": 0.3},
                              {"from": 4, "to": 3, "level": 0.45}, {"from": 6, "to": 5, "level": 0.6},
                              {"from": 7, "to": 7, "level": 0.2}, {"from": 3, "to": 5, "level": 0.2}],
                    "outputs": [{"op": 1, "level": 1.0}, {"op": 3, "level": 0.5}, {"op": 5, "level": 0.6}, {"op": 7, "level": 0.25}]})
    st.eq(fm, (1, "Low cut 24", "300 Hz", 0), (3, None, "700 Hz", -3, 1))
    st.fx(fm, "redux", Bits="9", Rate="22 kHz", Mix="0.35")
    st.fx(fm, "autopan", Shape="Sine", Sync="1/2", Amount="55 %")
    keys = t["Metal keys"] = st.track("Metal keys", WORKSTATION)
    folder = AUDIO + "drums/perc/"
    st.patch(keys, zones=[{"file": folder + "fm_bell.wav", "root": 72, "keys": [66, 108]},
                          {"file": folder + "steel_hit.wav", "root": 60, "keys": [54, 65]},
                          {"file": folder + "metal_hit.wav", "root": 48, "keys": [24, 53]}],
             params={"Amp release": "300 ms", "FX 1 type": "Room", "FX 1 mix": "0.20"})
    st.eq(keys, (1, "Low cut 24", "300 Hz", 0))
    st.fx(keys, "utility", Width="130 %")


def dark(st, t):
    pad = t["Pad"] = st.track("Pad", preset="builtin.synth2/Glass hyper pad")
    st.table(pad, factory="Vowels AEIOU")
    st.patch(pad, params={"Unison voices": "16", "Unison detune": "25 ct", "Unison spread": "100 %", "FX 1 type": "Formant",
                          "FX 1 amount": "40 %", "Reverb": "Off", "Amp attack": "300 ms", "Amp release": "1.20 s"})
    st.mod(pad, "LFO 5", "Osc 1 shape", 0.8, sync=16.0, mode="free", points="0:0,0.3:1,0.55:0.4,0.8:0.9,1:0")
    st.eq(pad, (1, "Low cut 24", "260 Hz", 0), (3, None, "700 Hz", -2, .8))
    # The drone of the dead machine: one low key.
    drone = t["Drone"] = st.track("Drone", NOVA, "org.sounder.supernova/Dark Drone")
    st.patch(drone, params={"Amp release": "250 ms"})
    st.eq(drone, (1, "Low cut 24", "38 Hz", 0), (2, None, "250 Hz", -2, 1))
    st.fx(drone, "utility", Bass_mono="On", Bass_mono_freq="160 Hz")
    t["Riser"] = st.track("Riser", NOVA, "org.sounder.supernova/Noise Sweep")
    st.patch(t["Riser"], params={"Voice mode": "Poly"})


def signal(st, t):
    """The signal: one pulse of the MDRC chip through a small bad speaker."""
    track = t["Signal"] = st.track("Signal", MDRC)
    st.patch(track, params={"Voice mode": "Mono", "Osc 1 wave": "Pulse", "Osc 1 to filter": "On", "Osc 1 attack": "2 ms",
                            "Osc 1 decay": "6 ms", "Osc 1 sustain": "15", "Osc 1 release": "6 ms", "Cutoff": "80 %",
                            "Resonance": "50 %"},
             frame_tables={"pulse": {"steps": ["=1600", "+40*20", "-40*20"], "speed": 1, "loop": 2, "oscillators": [1]}})
    st.eq(track, (1, "Low cut 24", "500 Hz", 0), (3, None, "1.8 kHz", 4, 1.2), (5, "High cut 12", "6.5 kHz", 0))
    st.fx(track, "saturator", Curve="Diode", Drive="10 dB", DC_filter="On", Output="-6 dB")


def robot(st, t):
    """The robot: words (pieces of one sample) and vowels (a synth) open the bands of a vocoder. The
    carrier plays the chords. Its track is mute: only the vocoder hears it."""
    carrier = t["Robot carrier"] = st.track("Robot carrier", NOVA, "org.sounder.supernova/Unison Lead")
    st.patch(carrier, params={
        "Osc 1 wave": "Supersaw", "Osc 1 control 1": "30 %", "Osc 1 control 2": "55 %", "Cutoff": "16.0 kHz",
        "Filter env": "0.00 oct", "Amp attack": "5 ms", "Amp decay": "300 ms", "Amp sustain": "100 %", "Amp release": "200 ms",
        "Voice mode": "Poly", "Unison": "1", "Velocity to amp": "20 %", "Volume": "-8.0 dB"})
    words = t["Words"] = st.track("Words", "instrument:drums")
    for pad, start, end in ((1, 1.5, 11.2), (2, 11.2, 18.5), (3, 18.5, 26.9), (4, 26.7, 48)):
        st.call("device_add", key=f"sample:{AUDIO}vocal_count_in.wav", track=words, pad=pad)
        for name, value in (("Start", f"{start} %"), ("End", f"{end} %"), ("Sustain", "100 %"), ("Velocity to level", "30 %"),
                            ("Filter", "Off"), ("Choke", "None"), ("Tune", "-3 st")):
            st.call("param_set", track=words, param=f"Pad {pad} {name}", value=value)
    vowels = t["Vowels"] = st.track("Vowels", preset="builtin.synth2/Init")
    st.table(vowels, factory="Vowels AEIOU")
    st.patch(vowels, params={
        "Osc 1 level": "100 %", "Osc 1 shape": "0 %", "Osc 2 level": "0 %", "Noise level": "4 %", "Filter 1 type": "Low 12",
        "Filter 1 cutoff": "18.0 kHz", "Filter 1 env": "0.0 oct", "Amp attack": "40 ms", "Amp decay": "300 ms",
        "Amp sustain": "90 %", "Amp release": "200 ms", "Amp velocity": "0 %", "Voice mode": "Mono", "Volume": "0.0 dB"})
    # The velocity of a note is the vowel.
    st.mod(vowels, "Velocity", "Osc 1 shape", 1.0)
    st.mod(vowels, "LFO 3", "Osc 1 shape", 0.05, rate=1.1, shape="sine", mode="free")


VOWELS = {"a": 3, "e": 33, "i": 64, "o": 95, "u": 124}


def make_all(st):
    """Make all instruments. Gives the track numbers by name."""
    t = {}
    for make in (drums, basses, acid, leads, metal, dark, signal, robot):
        make(st, t)
    return t

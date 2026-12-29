"""The instruments of the synthwave parts: drums, basses, pads, keys, leads and the robot voice."""
from studio import AUDIO

SUPERNOVA, MONO, FM6 = "plugin:org.sounder.supernova", "plugin:org.sounder.mono", "plugin:org.sounder.fm6"
SKETCH = "plugin:org.sounder.sketch"

# The keys of the words. The vowels are the position in the wavetable "Vowels AEIOU".
ONE, TWO, THREE, LETS_GO, CHECK = 36, 37, 38, 39, 40
VOWELS = {"a": 3, "e": 33, "i": 64, "o": 95, "u": 124}


def make_drums(st, t):
    # Kick: short and round, its punch sits between the deep tone of the bass and its growl.
    t["Kick"] = st.drums("Kick", "electro", [(1, "kick"), (2, "kicks/kick_909")], Pad_1_Decay="300 ms", Pad_1_Sustain="0 %",
                         Pad_1_Drive="3 dB", Pad_2_Decay="260 ms", Pad_2_Sustain="0 %", Pad_2_Level="-5 dB")
    st.eq(t["Kick"], (1, None, "60 Hz", 1), (2, None, "300 Hz", -4, 1.0), (4, None, "3.2 kHz", 5, 0.8))
    # Snare: the body of a gated snare, a bright top and a clap. The space is a short piece of a hall.
    t["Snare"] = st.drums("Snare", "electro", [(3, "snares/snare_gated"), (5, "snare"), (4, "claps/clap_big")],
                          Pad_3_Tune="-2 st", Pad_3_Drive="3 dB", Pad_4_Decay="240 ms", Pad_4_Sustain="0 %",
                          Pad_4_Level="-5 dB", Pad_5_Level="-8 dB")
    st.eq(t["Snare"], (1, None, "110 Hz", -4), (2, None, "160 Hz", -5, 1.6), (4, None, "4.5 kHz", 2.5, 0.8))
    st.fx(t["Snare"], "convolution", Space="Hall", Length="13 %", Fade_out="6 %", Dry="100 %", Wet="45 %",
          Low_cut="180 Hz", High_cut="9 kHz")
    t["Hats"] = st.drums("Hats", "electro", [(7, "hat_closed"), (11, "hat_open"), (15, "perc/shaker"),
                                             (16, "ride")],
                         Pad_7_Decay="70 ms", Pad_7_Sustain="0 %", Pad_11_Decay="190 ms", Pad_11_Sustain="0 %",
                         Pad_11_Level="-5 dB", Pad_7_Level="-3 dB", Pad_15_Pan="-45 %", Pad_15_Level="-6 dB", Pad_7_Pan="12 %",
                         Pad_16_Level="-15 dB", Pad_16_Pan="35 %")
    st.eq(t["Hats"], (1, "Low cut 24", "450 Hz", 0), (4, None, "4 kHz", -2, 0.8))
    # Toms: the same gated space, spread over the stereo field.
    t["Toms"] = st.drums("Toms", "electro", [(6, "toms/tom_low"), (10, "toms/tom_mid"), (13, "toms/tom_high")],
                         Pad_6_Pan="30 %", Pad_13_Pan="-30 %", Pad_6_Drive="9 dB", Pad_10_Drive="9 dB",
                         Pad_13_Drive="9 dB")
    st.fx(t["Toms"], "convolution", Space="Hall", Length="15 %", Fade_out="6 %", Dry="100 %", Wet="50 %", Low_cut="120 Hz")
    t["Cymbals"] = st.drums("Cymbals", "electro", [(1, "fx/impact"), (14, "cymbals/crash_dark"),
                                                   (15, "fx/reverse_cymbal")], Pad_1_Level="-8 dB")
    st.eq(t["Cymbals"], (1, None, "120 Hz", -4))


def make_bass(st, t):
    # No sub oscillator: the played octave is the deep one.
    t["Bass"] = st.track("Bass", MONO)
    st.patch(t["Bass"], params={
        "Sub": "0 %",
        "Saw": "85 %", "Pulse": "45 %", "Pulse width": "42 %",
        "Cutoff": "420 Hz", "Resonance": "26 %", "Drive": "28 %", "Env amount": "2.6 oct", "Velocity to cutoff": "1.2 oct",
        "Filter attack": "1 ms", "Filter decay": "150 ms", "Filter sustain": "18 %", "Filter release": "80 ms",
        "Amp attack": "1 ms", "Amp decay": "260 ms", "Amp sustain": "70 %", "Amp release": "45 ms",
        "Key track": "40 %", "Volume": "-8.0 dB"})
    st.fx(t["Bass"], "saturator", Curve="Tube", Drive="7 dB", DC_filter="On", Output="-3 dB", Mix="60 %")
    st.eq(t["Bass"], (1, None, "75 Hz", 3), (2, None, "190 Hz", -2.5, 0.9), (3, None, "900 Hz", 2.5, 0.8))
    st.fx(t["Bass"], "utility", Bass_mono="On", Bass_mono_freq="200 Hz")


def make_pads(st, t):
    # Pad: two detuned layers, the filter breathes over eight bars, a string ensemble after it.
    t["Pad"] = st.track("Pad", SUPERNOVA, "org.sounder.supernova/Super Pad")
    st.patch(t["Pad"], params={
        "Osc 1 control 1": "42 %", "Osc 1 control 2": "72 %", "Tone mode": "Dual", "B detune": "9.0 ct", "Layer spread": "90 %",
        "Voices": "16", "Cutoff": "1.10 kHz", "Resonance": "14 %", "Filter env": "0.80 oct", "Amp attack": "260 ms",
        "Amp release": "900 ms", "Volume": "-13.0 dB"})
    st.mod(t["Pad"], "LFO 3", "Cutoff", 0.08, sync=32.0, mode="free", shape="sine")
    st.eq(t["Pad"], (1, "Low cut 24", "170 Hz", 0), (2, None, "380 Hz", -3, 0.9), (5, None, "9 kHz", 2))
    st.fx(t["Pad"], "chorus", Mode="Ensemble", Mix="45 %", Width="100 %", Rate="0.5 Hz")
    st.fx(t["Pad"], "utility", Width="150 %")
    # Strings: a pulse with a moving width, for the high line of the last part.
    t["Strings"] = st.track("Strings", SUPERNOVA, "org.sounder.supernova/PWM Strings")
    st.eq(t["Strings"], (1, "Low cut 24", "300 Hz", 0), (3, None, "2.2 kHz", -2, 0.9), (5, None, "9 kHz", 2))
    st.fx(t["Strings"], "chorus", preset="String machine")
    st.fx(t["Strings"], "utility", Width="150 %")


def make_keys(st, t):
    # Arpeggio: held chords go through an arpeggiator with a drawn pattern into Sketch.
    t["Arpeggio"] = st.track("Arpeggio", SKETCH)
    arp = st.fx(t["Arpeggio"], "arp", Style="Up and down", Rate="1/16", Octaves="2", Gate="45 %", Steps="16", Retrigger="Off")
    accents = [100, 55, 70, 60, 92, 50, 78, 0, 96, 56, 72, 88, 60, 80, 54, 66]
    for step, value in enumerate(accents, 1):
        st.call("param_set", device=arp, param=f"Step {step} velocity", value=f"{value} %")
    st.patch(t["Arpeggio"], params={
        "Wave": "Saw", "Cutoff": "900 Hz", "Resonance": "34 %", "Env amount": "2.40 oct", "Attack": "1 ms", "Decay": "150 ms",
        "Sustain": "12 %", "Release": "160 ms", "Vibrato": "0.00 st", "Unison": "2", "Detune": "9.0 ct", "Volume": "-6.0 dB"})
    st.eq(t["Arpeggio"], (1, "Low cut 24", "260 Hz", 0), (3, None, "1.6 kHz", 2, 0.8))
    st.fx(t["Arpeggio"], "delay", Sync="1/8 dotted", Feedback="42 %", Mix="28 %", Ping__pong="On", Low_cut="400 Hz",
          High_cut="6 kHz", Ducking="40 %")
    st.fx(t["Arpeggio"], "utility", Width="150 %")
    # Electric piano: FM tines with a slow phaser.
    t["Keys"] = st.track("Keys", FM6, "org.sounder.fm6/Tine Piano")
    st.eq(t["Keys"], (1, "Low cut 12", "150 Hz", 0), (2, None, "350 Hz", -2, 1.0), (4, None, "3 kHz", 4, 0.7), (5, None, "8 kHz", 3))
    st.fx(t["Keys"], "phaser", Rate="0.18 Hz", Amount="55 %", Feedback="25 %", Mix="35 %", Spread="140")
    t["Bells"] = st.track("Bells", FM6, "org.sounder.fm6/Glass Bell")
    st.eq(t["Bells"], (1, "Low cut 24", "500 Hz", 0))
    # Brass: the stabs that answer the hook.
    t["Brass"] = st.track("Brass", SUPERNOVA, "org.sounder.supernova/Brass Section")
    st.patch(t["Brass"], params={
        "Cutoff": "900 Hz", "Filter env": "2.60 oct", "Filter attack": "14 ms", "Filter decay": "260 ms", "Filter sustain": "35 %",
        "Osc 1 control 1": "30 %", "Osc 1 control 2": "60 %", "Amp release": "140 ms", "Tone mode": "Dual", "B detune": "8.0 ct",
        "Layer spread": "70 %", "Volume": "-17.0 dB"})
    st.eq(t["Brass"], (1, "Low cut 24", "220 Hz", 0), (3, None, "1.3 kHz", 2, 0.8))
    st.fx(t["Brass"], "utility", Width="140 %")


def make_leads(st, t):
    # Lead: one voice that slides between bound notes. The vibrato comes in on long notes.
    t["Lead"] = st.track("Lead", MONO)
    st.patch(t["Lead"], params={
        "Saw": "80 %", "Ultrasaw": "55 %", "Ultrasaw rate": "0.60 Hz", "Pulse": "45 %", "Pulse width": "36 %",
        "LFO 1 rate": "0.45 Hz", "LFO 1 to width": "30 %", "Cutoff": "2.60 kHz", "Resonance": "18 %", "Drive": "18 %",
        "Env amount": "1.20 oct", "Filter attack": "4 ms", "Filter decay": "380 ms", "Filter sustain": "45 %", "Key track": "60 %",
        "Amp attack": "4 ms", "Amp decay": "300 ms", "Amp sustain": "88 %", "Amp release": "140 ms", "Legato": "On",
        "Glide": "55 ms", "LFO 2 rate": "5.60 Hz", "Vibrato": "0.00 st", "Volume": "-8.0 dB"})
    st.mod(t["Lead"], "Env 4", "Vibrato", 0.24, delay=0.28, attack=0.45, sustain=1.0, release=0.1)
    st.eq(t["Lead"], (1, "Low cut 24", "240 Hz", 0), (3, None, "1.2 kHz", 1.5, 0.8), (4, None, "3.4 kHz", 2, 0.8))
    st.fx(t["Lead"], "chorus", Mode="Chorus", Voices="2", Mix="22 %", Rate="0.7 Hz", Amount="35 %")
    st.fx(t["Lead"], "delay", preset="Lead dotted duck")
    # Wide lead: the second voice of the hook, on both sides behind the first one.
    t["Lead wide"] = st.track("Lead wide", SUPERNOVA, "org.sounder.supernova/Unison Lead")
    st.patch(t["Lead wide"], params={
        "Tone mode": "Dual", "Layer spread": "100 %", "B detune": "11.0 ct", "Cutoff": "2.20 kHz", "Glide": "40 ms",
        "Amp attack": "8 ms", "Amp release": "220 ms", "LFO 2 to pitch": "0.08 st", "Volume": "-18.0 dB"})
    st.eq(t["Lead wide"], (1, "Low cut 24", "320 Hz", 0), (4, None, "3 kHz", -2, 0.8))
    st.fx(t["Lead wide"], "utility", Width="160 %")
    t["Riser"] = st.track("Riser", SUPERNOVA, "org.sounder.supernova/Noise Sweep")
    st.patch(t["Riser"], params={"Voice mode": "Poly"})


def make_robot(st, t):
    """The robot: words (samples) and vowels (a synth) open the bands of a vocoder. The carrier is a
    synth that plays the chords. Its track is mute: only the vocoder hears it."""
    t["Robot carrier"] = st.track("Robot carrier", SUPERNOVA, "org.sounder.supernova/Unison Lead")
    st.patch(t["Robot carrier"], params={
        "Osc 1 wave": "Supersaw", "Osc 1 control 1": "34 %", "Osc 1 control 2": "55 %", "Cutoff": "16.0 kHz", "Filter env": "0.00 oct",
        "Amp attack": "5 ms", "Amp decay": "300 ms", "Amp sustain": "100 %", "Amp release": "200 ms", "Voice mode": "Poly",
        "Unison": "1", "Velocity to amp": "20 %", "Volume": "-8.0 dB"})
    # The words: five parts of two samples on the pads of a drum machine.
    count, check = "vocal_count_in", "vocal_check_this_out"
    t["Words"] = st.track("Words", "instrument:drums")
    parts = [(ONE, count, 1.5, 11.2), (TWO, count, 11.2, 18.5), (THREE, count, 18.5, 26.9), (LETS_GO, count, 26.7, 48),
             (CHECK, check, 3, 82)]
    for key, sample, start, end in parts:
        pad = key - 35
        st.call("device_add", key=f"sample:{AUDIO}{sample}.wav", track=t["Words"], pad=pad)
        for name, value in [("Start", f"{start} %"), ("End", f"{end} %"), ("Sustain", "100 %"), ("Velocity to level", "30 %"),
                            ("Filter", "Off"), ("Choke", "None"), ("Tune", "0 st")]:
            st.call("param_set", track=t["Words"], param=f"Pad {pad} {name}", value=value)
    st.set(t["Words"], Pad_5_Level="3 dB")
    t["Vowels"] = st.track("Vowels", preset="builtin.synth2/Init")
    st.call("wavetable_make", track=t["Vowels"], osc=1, factory="Vowels AEIOU")
    st.patch(t["Vowels"], params={
        "Osc 1 level": "100 %", "Osc 1 shape": "0 %", "Osc 2 level": "0 %", "Noise level": "4 %",
        "Filter 1 type": "Low 12", "Filter 1 cutoff": "18.0 kHz", "Filter 1 env": "0.0 oct",
        "Amp attack": "30 ms", "Amp decay": "300 ms", "Amp sustain": "90 %", "Amp release": "160 ms", "Amp velocity": "0 %",
        "Voice mode": "Mono", "Volume": "0.0 dB"})
    st.mod(t["Vowels"], "Velocity", "Osc 1 shape", 1.0)
    # The mouth moves a little inside a long vowel.
    st.mod(t["Vowels"], "LFO 3", "Osc 1 shape", 0.05, rate=1.3, shape="sine", mode="free")


def make_all(st):
    """Make all instruments. Gives the track numbers by name."""
    t = {}
    for make in (make_drums, make_bass, make_pads, make_keys, make_leads, make_robot):
        make(st, t)
    return t

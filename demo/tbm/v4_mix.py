"""The mix of version 4: levels, groups, returns, side-chains, the master and all automation."""
from v4_score import (BARS, BREAK, BUILD, DROP_A, DROP_A2, DROP_B, DROP_B2, END, INTRO, MACHINE, PEAK, PULSE, RISE, STRIP)

# The faders in dB.
LEVEL = {
    "Kick": 1, "Snare": 0, "Hats": 1.5, "FX hits": -5, "Bass table": -3, "Bass reese": -3, "Acid": -4, "Lead": -1,
    "Lead wide": -1.5, "Lead slow": -3, "Metal FM": -8, "Metal keys": -6, "Pad": -8, "Drone": -8, "Riser": -8, "Signal": -9,
    "Robot carrier": 0, "Words": 0, "Vowels": 0,
}
GROUPS = {
    "Drums": ["Kick", "Snare", "Hats", "FX hits"], "Basses": ["Bass table", "Bass reese"],
    "Synths": ["Acid", "Lead", "Lead wide", "Lead slow", "Metal FM", "Metal keys", "Pad"], "Robot": ["Words", "Vowels"],
}
# The gain in dB before the last limiter, for each part: (bar, end, at the start, at the end).
LOUDNESS = [(INTRO, BUILD, 2.5, 3), (BUILD, DROP_A, 3, 2), (DROP_A, DROP_A2, 5.2, 5.2), (DROP_A2, MACHINE, 4.8, 4.8),
            (MACHINE, BREAK, 4, 4), (BREAK, RISE, 1.5, 1.5), (RISE, DROP_B, 1.5, 3), (DROP_B, DROP_B2, 6.7, 6.7),
            (DROP_B2, PEAK, 5.6, 5.6), (PEAK, STRIP, 4.6, 4.6), (STRIP, END, 4.6, 4.2), (END, BARS + 1, 3, 3)]
# Sends in dB: (hall, room, echo, smear).
SENDS = {
    "Snare": (None, -14, None, None), "Hats": (None, -22, None, None), "FX hits": (-10, None, None, None),
    "Acid": (-24, None, None, None), "Lead": (-24, -16, -18, None), "Lead wide": (-20, None, None, None),
    "Lead slow": (-9, None, None, None), "Metal FM": (-16, None, -14, -10), "Metal keys": (-16, None, None, -12),
    "Pad": (-12, None, None, -8), "Drone": (-14, None, None, None), "Signal": (-12, -12, -16, None), "Riser": (-12, None, None, None),
    "Robot": (-12, -10, -16, None),
}


def make_groups(st, t):
    for name, members in GROUPS.items():
        st.group(name, [t[m] for m in members])
        t.clear()
        t.update({track["name"]: track["track"] for track in st.tracks()})


def make_returns(st, t):
    """A hall, a concrete room, an echo, a cloud and the rumble of the kick. Gives the hall."""
    for name in ("Hall", "Room", "Echo", "Smear", "Rumble"):
        st.console(f"addreturn {name}")
    hall = st.fx("r1", "reverb", Type="Hall", Decay="3.8 s", Size="90 %", Pre__delay="25 ms", Damping="50 %", Low_cut="250 Hz",
                 High_cut="8 kHz", Modulation="35 %", Low_decay="0.7", Ducking="35 %", Mix="100 %")
    st.fx("r2", "convolution", Space="Room", Dry="0 %", Wet="100 %", Stretch="1.6", Low_cut="250 Hz", High_cut="7 kHz")
    st.fx("r2", "saturator", Curve="Tube", Drive="8 dB", DC_filter="On", Output="-4 dB")
    st.fx("r3", "delay", Sync="1/8 dotted", Feedback="0.45", Low_cut="400 Hz", High_cut="6 kHz", Ping__pong="On", Mix="1.0",
          Ducking="35 %")
    smear = st.console("addfx r4 patchfx")
    smear = int(str(smear).split("Device d")[1].split(":")[0])
    st.console(f'patch d{smear} load "factory:Spectral smear"')
    for knob, value in (("Knob 1", "70 %"), ("Knob 2", "50 %"), ("Knob 4", "30 %"), ("Knob 5", "100 %")):
        st.call("param_set", device=smear, param=knob, value=value)
    st.eq("r4", (1, "Low cut 24", "300 Hz", 0))
    # Rumble: the kick in a dark room, driven, mono, and away at each hit. It is the low end of the
    # parts where the bass rests.
    st.fx("r5", "reverb", Type="Room", Decay="0.9 s", Size="60 %", Pre__delay="0 ms", Damping="60 %", Mix="100 %")
    # The room rings on E and A (83 and 108 Hz), which are not in the key. The EQ keeps the C under them.
    st.eq("r5", (1, "Low cut 24", "36 Hz", 0), (2, None, "83 Hz", -15, 3), (3, None, "108 Hz", -15, 3),
          (5, "High cut 24", "80 Hz", 0))
    st.fx("r5", "saturator", Curve="Tube", Drive="14 dB", DC_filter="On", Output="-4 dB")
    st.fx("r5", "utility", Width="0 %")
    st.duck("r5", t["Kick"], "-34 dB", ratio="10", release="150 ms")
    return hall


def make_sends(st, t):
    for name, sends in SENDS.items():
        for number, level in enumerate(sends, 1):
            if level is not None:
                st.console(f"send {t[name]} r{number} {level}db")
    st.console(f"send {t['Kick']} r5 -60db")
    st.automate(t["Kick"], "send:r5", [
        (1, "-6db"), (BUILD + 3.99, "-6db"), (BUILD + 4, "-60db"), (MACHINE - 0.01, "-60db"), (MACHINE, "-8db"),
        (BREAK - 0.01, "-8db"), (BREAK, "-60db"), (STRIP + 3.99, "-60db"), (STRIP + 4, "-7db"), (BARS, "-7db")])


def make_ducking(st, t):
    kick = t["Kick"]
    st.duck(t["Bass table"], kick, "-28 dB", ratio="8", release="70 ms")
    st.duck(t["Bass reese"], kick, "-28 dB", ratio="8", release="80 ms")
    for name, release, ratio in (("Acid", "90 ms", "4"), ("Lead", "110 ms", "3"), ("Lead wide", "140 ms", "4"),
                                 ("Lead slow", "130 ms", "3"), ("Metal keys", "110 ms", "4"), ("Pad", "200 ms", "6"),
                                 ("Drone", "200 ms", "6")):
        st.duck(t[name], kick, "-28 dB", ratio=ratio, release=release)


def make_robot(st, t):
    vocoder = st.fx(t["Robot"], "vocoder", Carrier="Side-chain", Bands="32", Width="38 %", Attack="3 ms", Release="70 ms",
                    Consonants="45 %", Consonant_type="Noise", Consonant_freq="4.5 kHz", Spread="35 %", Gain="14 dB",
                    Gate="-55 dB", Formant="-3 st")
    for band in range(1, 33):
        gain = -4 if band <= 4 else max(0.0, (band - 12) * 0.5)
        st.call("param_set", device=vocoder, param=f"Band gain {band}", value=f"{gain} dB")
    st.console(f"sidechain d{vocoder} {t['Robot carrier']} post")
    st.call("track_set", track=t["Robot carrier"], mute=True)
    st.eq(t["Robot"], (1, "Low cut 24", "180 Hz", 0), (4, None, "3 kHz", 4, 0.8))
    st.fx(t["Robot"], "compressor", Threshold="-26 dB", Ratio="4", Attack="4 ms", Release="100 ms", Makeup="9 dB")
    st.fx(t["Robot"], "overdrive", Drive="8 dB", Low="200 Hz", High="9 kHz", Tone="4 kHz", Output="-4 dB", Mix="0.5")


def make_groups_sound(st, t):
    st.fx(t["Drums"], "glue", Threshold="-10 dB", Ratio="2:1", Attack="30 ms", Release="Auto", Makeup="1 dB")
    st.fx(t["Drums"], "overdrive", Drive="10 dB", Low="50 Hz", High="9 kHz", Tone="4 kHz", Output="-6 dB", Mix="0.25")
    # The end of some phrases: the machine hangs for two beats.
    hang = st.fx(t["Drums"], "beatrepeat", preset="Stutter sixteenths", Chance="0 %", Mode="Insert", Grid="1/16")
    points = [(1, "Off")]
    for bar in (DROP_A2 - 1, MACHINE + 3, DROP_B2 - 1, STRIP - 1):
        points += [(bar + 0.624, "Off"), (bar + 0.625, "On"), (bar + 0.98, "On"), (bar + 0.99, "Off")]
    st.automate_device(t["Drums"], hang, "Hold", points)
    # A gate of sixteenths cuts the pad while the energy goes up.
    gate = st.fx(t["Pad"], "autopan", preset="Trance gate")
    st.automate_device(t["Pad"], gate, "Amount", [(1, 0), (BUILD, 0), (DROP_A, .9), (DROP_A + .01, 0), (RISE, 0), (RISE + 2, .5),
                                                  (DROP_B, .95), (DROP_B + .01, 0)])


def movement(st, t, hall):
    """The filters and the rooms follow the form."""
    bass, acid_track = t["Bass table"], t["Acid"]
    st.automate_instrument(bass, "Macro 1", [
        (1, 0), (BUILD + 4, 0), (DROP_A - .01, .3), (DROP_A, .2), (MACHINE - .1, .55), (MACHINE, .1), (BREAK - .1, .4),
        (DROP_B, .6), (DROP_B2 - .1, .85), (DROP_B2, .5), (PEAK - .1, .75), (PEAK, .7), (STRIP - .1, .95), (STRIP, .4), (END, 0)])
    st.automate_instrument(acid_track, "Cutoff", [
        (PULSE, 180), (BUILD, 420), (DROP_A - .1, 1100), (DROP_A2, 450), (MACHINE - .1, 1200), (MACHINE, 260), (BREAK - .1, 800),
        (RISE, 220), (DROP_B - .1, 1500), (PEAK, 650), (STRIP - .1, 1800), (STRIP, 700), (END, 180)])
    lead_filter = st.fx(t["Lead"], "filter", Type="Low-pass", Slope="24 dB", Cutoff="18 kHz", Resonance="0.25")
    st.automate_device(t["Lead"], lead_filter, "Cutoff", [(1, 18000), (RISE - .01, 18000), (RISE, 380), (RISE + 4, 1100),
                                                          (DROP_B - .1, 9000), (DROP_B, 18000)])
    drums_cut = st.fx(t["Drums"], "filter", Type="High-pass", Slope="24 dB", Cutoff="20 Hz", Resonance="0.2")
    st.automate_device(t["Drums"], drums_cut, "Cutoff", [
        (1, 20), (DROP_A - 2, 20), (DROP_A - .5, 320), (DROP_A - .01, 320), (DROP_A, 20), (DROP_B - 2, 20), (DROP_B - .5, 420),
        (DROP_B - .01, 420), (DROP_B, 20)])
    kick_cut = st.fx(t["Kick"], "filter", Type="Low-pass", Slope="24 dB", Cutoff="20 kHz", Resonance="0.1")
    st.automate_device(t["Kick"], kick_cut, "Cutoff", [(1, 110), (PULSE + 4, 160), (BUILD - .1, 500), (BUILD, 20000), (END - .01, 20000),
                                                       (END, 300), (END + 4, 120)])
    noise = st.fx(t["Riser"], "filter", Type="Band-pass", Cutoff="300 Hz", Resonance="35 %")
    st.automate_device(t["Riser"], noise, "Cutoff", [(BUILD + 4, 250), (DROP_A - .5, 6000), (RISE, 250), (DROP_B - .5, 9000)])
    # The hall holds the last sound of the rise, then the beat comes in dry.
    st.automate_device("r1", hall, "Freeze", [(1, "Off"), (DROP_B - .55, "Off"), (DROP_B - .5, "On"), (DROP_B - .02, "On"),
                                             (DROP_B - .01, "Off")])
    st.automate("r1", "volume", [(1, "0db"), (DROP_B - .5, "3db"), (DROP_B - .02, "0db"), (DROP_B, "-24db"), (DROP_B + .5, "-3db"),
                                 (STRIP, "0db")])
    # The last word of a phrase flies into the echo.
    points = [(1, "-18db")]
    for bar in (DROP_A2, MACHINE, PEAK, STRIP):
        points += [(bar - .5, "-18db"), (bar - .45, "-5db"), (bar, "-8db"), (bar + .5, "-18db")]
    st.automate(t["Lead"], "send:r3", points)
    # The snare roll starts behind the riff and comes to the front.
    st.automate(t["Snare"], "volume", [(1, "0db"), (RISE - .01, "0db"), (RISE, "-6db"), (DROP_B - .6, "-2db"), (DROP_B - .01, "-2db"),
                                       (DROP_B, "0db")])
    # The signal is near in the machine part and at the end, far away in the drops.
    st.automate(t["Signal"], "volume", [
        (1, "-14db"), (BUILD, "-10db"), (DROP_A, "-15db"), (MACHINE - .01, "-15db"), (MACHINE, "-9db"), (BREAK, "-14db"),
        (RISE, "-14db"), (DROP_B - .01, "-8db"), (DROP_B, "-9db"), (DROP_B2, "-15db"), (STRIP, "-11db"), (END, "-10db")])


def make_master(st):
    st.eq("master", (1, "Low cut 12", "28 Hz", 0), (2, None, "330 Hz", -1.5, .7), (4, None, "3 kHz", 1, .7), (5, None, "9 kHz", 2.5))
    stop = st.fx("master", "timeshaper", Pattern="Off", Length="1 bar")
    points = [(1, "Off")]
    for bar in (BREAK - 1, END + 3):
        points += [(bar - .001, "Off"), (bar, "Tape stop"), (bar + .999, "Tape stop"), (bar + 1, "Off")]
    st.automate_device("master", stop, "Pattern", points)
    st.fx("master", "utility", Bass_mono="On", Bass_mono_freq="120 Hz")
    st.fx("master", "glue", Threshold="-10 dB", Ratio="2:1", Attack="30 ms", Release="Auto", Side__chain_low_cut="100 Hz")
    st.fx("master", "saturator", Curve="Tape", Drive="2 dB")
    # The scenes of the Session view have no automation of the master: they play with this gain.
    level = st.fx("master", "utility", Gain="4 dB")
    # The clipper takes the tips of the kicks, thus the limiter does not push the whole mix down.
    st.fx("master", "clipper", Ceiling="-0.8 dB", Knee="30 %", Oversampling="4x")
    st.fx("master", "limiter", Ceiling="-1.2 dB", Release="80 ms", True_peak="On")
    points = []
    for bar, end, first, last in LOUDNESS:
        points += [(bar, first), (end - .02, last)]
    st.automate_device("master", level, "Gain", points)


def make(st, t):
    for name, level in LEVEL.items():
        st.call("track_set", track=t[name], volume_db=level)
    make_groups(st, t)
    hall = make_returns(st, t)
    make_sends(st, t)
    make_ducking(st, t)
    make_robot(st, t)
    make_groups_sound(st, t)
    movement(st, t, hall)
    make_master(st)

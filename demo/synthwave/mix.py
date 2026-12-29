"""The mix: levels, groups, returns, side-chains, the master and all automation."""
from score import BARS, BREAK, CHIP, HOOK, INTRO, LIFT, OUTRO, RETURN, THEME

# The faders in dB.
LEVEL = {
    "Kick": 4, "Snare": 4, "Hats": 6, "Toms": -4, "Cymbals": -1, "Bass": 1, "Pad": 6, "Strings": 5, "Arpeggio": 2, "Keys": 4.5,
    "Bells": -4, "Brass": 1.5, "Lead": -2, "Lead wide": -6, "Riser": -4, "Robot carrier": 0, "Words": 0, "Vowels": 0,
    "Chip arp": 0, "Chip bass": -2, "Chip lead": 0, "Chip kick": 2, "Chip snare": 1, "Chip hat": -1, "Coin": 0,
}
GROUPS = {
    "Drums": ["Kick", "Snare", "Hats", "Toms", "Cymbals"],
    "Synths": ["Bass", "Pad", "Strings", "Arpeggio", "Keys", "Bells", "Brass", "Lead", "Lead wide"],
    "Robot": ["Words", "Vowels"],
    "Cartridge": ["Chip arp", "Chip bass", "Chip lead", "Chip kick", "Chip snare", "Chip hat", "Coin"],
}


# The gain in dB before the last limiter, for each part: (bar, end, at the start, at the end).
LOUDNESS = [(INTRO, THEME, -3.7, -0.7), (THEME, THEME + 8, 1, 1), (THEME + 8, LIFT, 1.2, 1.2), (LIFT, HOOK, 1.2, 2.5),
            (HOOK, BREAK, 3.8, 3.8), (BREAK, CHIP, -0.7, -1.2), (CHIP, RETURN - 4, 1, 1), (RETURN - 4, RETURN, 1, 0.7),
            (RETURN, OUTRO, 3.6, 3.6), (OUTRO, OUTRO + 4, 0.8, 0.8), (OUTRO + 4, BARS + 1, -0.7, -2.2)]
# Sends in dB: (hall, plate, echo).
SENDS = {
    "Snare": (-16, None, None), "Toms": (-14, None, None), "Hats": (-26, None, None), "Cymbals": (-14, None, None),
    "Pad": (-10, None, None), "Strings": (-9, None, None), "Arpeggio": (-16, None, None), "Keys": (-13, None, -18),
    "Bells": (-7, None, -10), "Brass": (-15, None, None), "Lead": (None, -13, -20), "Lead wide": (-13, None, None),
    "Riser": (-12, None, None), "Robot": (None, -10, -17), "Cartridge": (None, -60, -60),
}


def make_groups(st, t):
    """Put the tracks into groups. The numbers of the tracks change: `t` gets the new ones."""
    for name, members in GROUPS.items():
        st.group(name, [t[m] for m in members])
        t.clear()
        t.update({track["name"]: track["track"] for track in st.tracks()})


def make_returns(st):
    """The rooms: a hall, a plate and an echo. Gives the device number of the hall."""
    for name in ("Hall", "Plate", "Echo"):
        st.console(f"addreturn {name}")
    hall = st.fx("r1", "reverb", Type="Hall", Decay="3.4 s", Size="85 %", Pre__delay="28 ms", Damping="45 %", Low_cut="260 Hz",
          High_cut="8.5 kHz", Modulation="40 %", Low_decay="0.7", Mix="100 %")
    st.fx("r2", "convolution", Space="Plate", Dry="0 %", Wet="100 %", Pre__delay="18 ms", Low_cut="350 Hz", High_cut="9 kHz",
          Ducking="35 %")
    st.fx("r3", "filterdelay", Dry="0 %", Line_1_sync="1/8 dotted", Line_1_type="High-pass", Line_1_freq="700 Hz",
          Line_1_feedback="38 %", Line_1_pan="-85 %", Line_1_volume="-3 dB", Line_3_sync="1/4", Line_3_type="Band-pass",
          Line_3_freq="2.2 kHz", Line_3_Q="0.8", Line_3_feedback="42 %", Line_3_pan="85 %", Line_3_volume="-3 dB")
    return hall


def make_sends(st, t):
    for name, sends in SENDS.items():
        for number, level in enumerate(sends, 1):
            if level is not None:
                st.console(f"send {t[name]} r{number} {level}db")


def make_ducking(st, t):
    """The kick pushes the bass and the wide sounds down for a moment."""
    kick = t["Kick"]
    st.duck(t["Bass"], kick, "-30 dB", ratio="8", release="110 ms", attack="1 ms")
    st.duck(t["Pad"], kick, "-34 dB", release="260 ms")
    st.duck(t["Strings"], kick, "-32 dB", ratio="4", release="220 ms")
    st.duck(t["Arpeggio"], kick, "-28 dB", ratio="4", release="180 ms")
    st.duck(t["Lead wide"], kick, "-26 dB", ratio="3", release="160 ms")
    st.duck(t["Brass"], kick, "-24 dB", ratio="3", release="120 ms")


def make_robot(st, t):
    """The vocoder is on the group of the words and the vowels. The carrier plays the chords."""
    vocoder = st.fx(t["Robot"], "vocoder", Carrier="Side-chain", Bands="32", Width="38 %", Attack="4 ms", Release="90 ms",
                    Consonants="38 %", Consonant_type="Noise", Consonant_freq="4.5 kHz", Spread="45 %", Gain="14 dB",
                    Gate="-55 dB")
    # A saw has little sound in the high bands: they get more gain, so that the words stay clear.
    for band in range(1, 33):
        gain = -4 if band <= 4 else max(0.0, (band - 12) * 0.5)
        st.call("param_set", device=vocoder, param=f"Band gain {band}", value=f"{gain} dB")
    st.console(f"sidechain d{vocoder} {t['Robot carrier']} post")
    # Nobody hears the carrier itself: its fader is down, and the vocoder gets the sound before the fader.
    st.call("track_set", track=t["Robot carrier"], mute=True)
    st.console(f"gain {t['Robot carrier']} 0")
    st.eq(t["Robot"], (1, "Low cut 24", "180 Hz", 0), (4, None, "3 kHz", 3, 0.8))
    # The words are alone at the ends of three parts: there the robot steps to the front.
    st.automate(t["Robot"], "volume", [(1, "0db")] + [(bar + at, level) for bar in (HOOK, CHIP, RETURN) for at, level in (
        (-1.01, "0db"), (-1, "4db"), (-0.02, "4db"), (0, "0db"))])
    st.fx(t["Robot"], "chorus", Mode="Ensemble", Mix="25 %")
    st.fx(t["Robot"], "compressor", Threshold="-26 dB", Ratio="3", Attack="6 ms", Release="120 ms", Makeup="8 dB")


def make_gate(st, t):
    """A gate of sixteenths cuts the pad in the second half of the lift and of the hook."""
    gate = st.fx(t["Pad"], "autopan", preset="Trance gate")
    points = []
    for start, end, amount in ((LIFT + 4, HOOK - 0.5, 0.75), (HOOK + 8, BREAK - 0.5, 0.45)):
        points += [(start - 0.01, 0), (start, amount), (end, amount), (end + 0.01, 0)]
    st.automate_device(t["Pad"], gate, "Amount", [(1, 0)] + points)


def fall_into_the_chip(st, t, hall):
    """The end of the break: the wide band loses its bits and its width, then the tape stops."""
    synths = t["Synths"]
    redux = st.fx(synths, "redux", Bits="7", Rate="9 kHz", High_cut_before="9 kHz", High_cut_after="14 kHz", Mix="0 %")
    width = st.fx(synths, "utility")
    tape = st.fx(synths, "timeshaper", Pattern="Off", Length="1 bar")
    end = CHIP - 1
    st.automate_device(synths, redux, "Mix", [(1, 0), (end - 4, 0), (end - 0.2, 0.85), (CHIP - 0.01, 0.85), (CHIP, 0)])
    st.automate_device(synths, width, "Width", [(1, 1), (end - 3, 1), (end, 0.1), (CHIP - 0.01, 0), (CHIP, 1)])
    st.automate_device(synths, tape, "Pattern", [(1, "Off"), (end - 0.001, "Off"), (end, "Tape stop"),
                                                 (CHIP - 0.001, "Tape stop"), (CHIP, "Off")])
    # At the end of the song the hall holds the last chord under the coin, then it lets go. The end of
    # a render plays with the automation of the last bar: a hall that stays frozen has no end.
    st.automate_device("r1", hall, "Freeze", [(1, "Off"), (BARS + 0.49, "Off"), (BARS + 0.5, "On"), (BARS + 0.94, "On"),
                                         (BARS + 0.95, "Off")])
    # The large rooms close with the tape: the chip starts dry.
    for number in ("r1", "r2", "r3"):
        st.automate(number, "volume", [(1, "0db"), (end, "0db"), (CHIP - 0.3, "-40db"), (CHIP, "-60db"), (RETURN - 4.5, "-60db"),
                                       (RETURN - 4, "-14db"), (RETURN - 0.3, "0db")])


def chip_mix(st, t):
    """The chip is mono and dry. For the last part its low sound goes away and it moves to the sides."""
    group = t["Cartridge"]
    cut = st.fx(group, "filter", Type="High-pass", Cutoff="20 Hz", Resonance="15 %")
    st.automate_device(group, cut, "Cutoff", [(1, 20), (RETURN - 4, 20), (RETURN - 0.5, 900), (RETURN, 750), (OUTRO - 0.01, 750),
                                               (OUTRO, 300)])
    st.automate(t["Chip lead"], "volume", [(1, "0db"), (RETURN - 0.01, "0db"), (RETURN, "-3db")])
    # In the last part the arpeggio is a glitter over the band, the chip lead is the one to hear.
    st.automate(t["Chip arp"], "volume", [(1, "0db"), (RETURN - 0.01, "0db"), (RETURN, "-3db")])
    # The cartridge has a bad contact: one short stutter in bar 70.
    stutter = st.fx(group, "beatrepeat", preset="Stutter sixteenths", Chance="0 %", Mode="Insert", Grid="1/16")
    st.automate_device(group, stutter, "Hold", [(1, "Off"), (CHIP + 13.499, "Off"), (CHIP + 13.5, "On"), (CHIP + 13.99, "On"),
                                                (CHIP + 13.995, "Off")])
    pan = st.fx(t["Chip arp"], "autopan", Shape="Sine", Sync="1/2", Amount="0 %")
    st.automate_device(t["Chip arp"], pan, "Amount", [(1, 0), (RETURN - 4, 0), (RETURN, 0.8)])
    st.automate(group, "send:r2", [(1, "-60db"), (RETURN - 4, "-60db"), (RETURN - 0.5, "-6db"), (RETURN, "-14db")])
    st.automate(group, "send:r3", [(1, "-60db"), (RETURN - 4, "-60db"), (RETURN - 0.5, "-8db"), (RETURN, "-15db")])


def movement(st, t):
    """The filters open and close with the form."""
    st.automate_instrument(t["Pad"], "Cutoff", [(INTRO, 320), (THEME, 950), (THEME + 8, 800), (LIFT, 1000), (HOOK - 0.1, 2400),
                                                (HOOK, 1700), (BREAK - 0.1, 2200), (BREAK, 1000), (CHIP, 700), (RETURN - 4, 300),
                                                (RETURN - 0.1, 3000), (RETURN, 1900), (OUTRO, 1700), (BARS, 500)])
    st.automate_instrument(t["Arpeggio"], "Cutoff", [(INTRO, 180), (THEME - 0.1, 1100), (THEME + 8, 600), (LIFT, 900),
                                                     (HOOK - 0.1, 2600), (HOOK + 8, 1500), (BREAK - 0.1, 2300), (BREAK + 4, 400),
                                                     (CHIP - 1, 2200), (OUTRO, 1600), (BARS - 1, 250)])
    st.automate_instrument(t["Bass"], "Cutoff", [(INTRO, 240), (THEME, 300), (THEME + 8, 380), (LIFT, 380), (HOOK - 0.1, 900),
                                                 (HOOK, 460), (BREAK - 0.1, 640), (BREAK, 220), (CHIP, 220), (RETURN, 520),
                                                 (OUTRO - 0.1, 760), (OUTRO, 400), (OUTRO + 4, 200)])
    noise = st.fx(t["Riser"], "filter", Type="Band-pass", Cutoff="400 Hz", Resonance="35 %")
    st.automate_device(t["Riser"], noise, "Cutoff", [(LIFT + 4, 300), (HOOK - 0.1, 7000), (RETURN - 4, 250), (RETURN - 0.1, 9000)])
    # The last word of a phrase flies into the echo.
    st.automate(t["Lead"], "send:r3", [(1, "-20db"), (HOOK + 7.4, "-20db"), (HOOK + 7.5, "-7db"), (HOOK + 8, "-20db"),
                                       (BREAK - 0.5, "-20db"), (BREAK - 0.4, "-5db"), (BREAK, "-14db"), (CHIP, "-20db"),
                                       (OUTRO - 0.5, "-20db"), (OUTRO - 0.4, "-5db"), (OUTRO + 0.5, "-14db")])


def make_master(st):
    st.eq("master", (1, "Low cut 12", "26 Hz", 0), (2, None, "320 Hz", -1, 0.7), (5, None, "9 kHz", 3))
    st.fx("master", "utility", Bass_mono="On", Bass_mono_freq="120 Hz")
    st.fx("master", "glue", Threshold="-14 dB", Ratio="2:1", Attack="30 ms", Release="Auto", Side__chain_low_cut="90 Hz")
    st.fx("master", "saturator", Curve="Tape", Drive="2 dB")
    level = st.fx("master", "utility")
    st.fx("master", "limiter", Ceiling="-1.2 dB", Release="120 ms", True_peak="On")
    points = []
    for bar, end, first, last in LOUDNESS:
        points += [(bar, first), (end - 0.02, last)]
    st.automate_device("master", level, "Gain", points)


def make(st, t):
    for name, level in LEVEL.items():
        st.call("track_set", track=t[name], volume_db=level)
    make_groups(st, t)
    hall = make_returns(st)
    make_sends(st, t)
    make_ducking(st, t)
    make_robot(st, t)
    make_gate(st, t)
    fall_into_the_chip(st, t, hall)
    chip_mix(st, t)
    movement(st, t)
    make_master(st)

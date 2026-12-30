"""The mix of v3: groups, rooms, the vocoder, the fills, the loudness of the parts and all automation."""
from v3_score import *  # noqa: F403
from v3_sounds import CHIP_TRACKS, ROBOT_TRACKS, SYNTH_TRACKS

# The faders in dB. The other tracks keep the level of v2.
LEVEL = {"Chip arp": -9, "Chip bass": -5, "Chip lead": -7, "Chip kick": -1, "Chip snare": -4, "Chip hat": -9, "Coin": -8,
         "Robot carrier": 0, "Robot words": 0, "Robot vowels": 0, "Piano": -5, "Whistle": -21}
# The gain in dB before the limiter: (first bar, last bar, at the start, at the end).
LOUDNESS = [(INTRO, AMEN_IN, 0, 0), (AMEN_IN, BUILD1, -1, -0.5), (BUILD1, DROP_A, -0.3, 0.5), (DROP_A, CHIP, 0.9, 0.9),
            (CHIP, DROP_A2, 1, 1), (DROP_A2, CHOIR, 1.2, 1.2), (CHOIR, PIANO, 0.6, 0.6), (PIANO, HALF_AMEN, 0, 0),
            (HALF_AMEN, BUILD2, -2, -1), (BUILD2, DROP_B, -0.3, 0.5), (DROP_B, CHOPS, -0.2, -0.2), (CHOPS, HALF_TIME, 0.3, 0.3),
            (HALF_TIME, FINAL, 0, -0.5), (FINAL, FINAL2, -0.4, -0.4), (FINAL2, OUTRO - 1, 0, 0), (OUTRO - 1, OUTRO, -1, -1),
            (OUTRO, LAST, 0.3, 0.3), (LAST, LAST + 8, 0, 0), (LAST + 8, END, -2, -2)]


# The first bars of the answers of the chip: the line of the hook ends there.
LANDINGS = (ANSWER + 2, ANSWER + 6, CHOPS + 2, CHOPS + 6)


def spans(*parts):
    """Points that hold a value over each part: (first bar, last bar, start value, end value)."""
    points = []
    for first, last, start, end in parts:
        points += [(first, start), (last - 0.01, end)]
    return points


def fades(landings, last, level):
    """The hook goes down under the first notes of each answer and is back at its level for the next line."""
    parts = []
    for bar, end in zip(landings, (*landings[1:], last)):
        parts += [(bar, bar + 0.5, f"{level}db", f"{level - 14}db"), (bar + 0.5, end, f"{level}db", f"{level}db")]
    return parts


def make_rooms(st):
    """r1 is a new hall that makes room for the dry sound, r3 a plate for the snare and the voices."""
    st.call("device_remove", device=st.device("r1", "Reverb"))
    hall = st.fx("r1", "reverb", position=1, Type="Hall", Decay="2.8 s", Size="80 %", Pre__delay="24 ms", Damping="40 %",
                 Low_cut="280 Hz", High_cut="9 kHz", Modulation="35 %", Low_decay="0.7", Ducking="40 %", Mix="100 %")
    st.console("addreturn Plate")
    st.fx("r3", "reverb", Type="Plate", Decay="1.3 s", Size="60 %", Pre__delay="12 ms", Low_cut="350 Hz", High_cut="10 kHz",
          Ducking="25 %", Mix="100 %")
    st.send("Snare", "r1", -60)
    st.send("Snare", "r3", -15)
    st.send("Piano", "r1", -13)
    return hall


def make_chip(st):
    """The chip is mono and dry in its own part. In the band it steps back and gets the echo."""
    st.fx("Chip", "utility", Width="0 %")
    st.duck("Chip lead", "-24 dB", "3")
    st.duck("Chip arp", "-28 dB", "4")
    st.fx("Chip arp", "autopan", Shape="Sine", Sync="1/2", Amount="0 %")
    st.lane("Chip arp", "volume", spans((INTRO, CHIP, "-9db", "-9db"), (CHIP, DROP_A2, "-9db", "-9db"), (DROP_A2, FINAL, "-5db", "-5db"), (FINAL, END, "-1.5db", "-1.5db")))
    st.lane("Chip lead", "volume", spans((INTRO, CHIP, "-3.5db", "-3.5db"), (CHIP, DROP_A2, "-7db", "-7db"), (DROP_A2, END, "-2db", "-2db")))
    st.lane("Chip", "send:r2", spans((INTRO, CHIP, "-14db", "-14db"), (CHIP, DROP_A2, "-60db", "-60db"), (DROP_A2, LAST, "-14db", "-14db"),
                                     (LAST, END, "-8db", "-8db")))
    st.lane("Chip", "send:r1", spans((INTRO, DROP_A2, "-60db", "-60db"), (DROP_A2, LAST, "-22db", "-22db"), (LAST, END, "-10db", "-10db")))
    tape = st.fx("Chip", "timeshaper", Pattern="Off", Length="1 bar", Change="Now")
    st.switch("Chip", tape, "Pattern", "Off", "Tape stop", [(DROP_A2 - 1, DROP_A2)])


def make_robot(st):
    vocoder = st.fx("Robot", "vocoder", Carrier="Side-chain", Bands="32", Width="38 %", Attack="3 ms", Release="70 ms",
                    Consonants="40 %", Consonant_type="Noise", Consonant_freq="4.5 kHz", Spread="45 %", Gain="14 dB",
                    Gate="-55 dB")
    for band in range(1, 33):
        gain = -4 if band <= 4 else max(0.0, (band - 12) * 0.5)
        st.call("param_set", device=vocoder, param=f"Band gain {band}", value=f"{gain} dB")
    st.console(f"sidechain d{vocoder} {st.number['Robot carrier']} post")
    st.call("track_set", track=st.number["Robot carrier"], mute=True)
    st.eq("Robot", (1, "Low cut 24", "200 Hz", 0), (4, None, "3 kHz", 3, 0.8))
    st.fx("Robot", "compressor", Threshold="-26 dB", Ratio="3", Attack="6 ms", Release="120 ms", Makeup="8 dB")
    st.fx("Robot", "chorus", Mode="Ensemble", Mix="35 %")
    st.duck("Robot", "-30 dB", "5", "120 ms")
    st.send("Robot", "r3", -13)
    st.send("Robot", "r2", -16)
    st.lane("Robot", "volume", spans((INTRO, CHOIR, "-1db", "-1db"), (CHOIR, PIANO, "-3db", "-3db"), (HALF_AMEN, BUILD2, "-9db", "-9db"),
                                     (CHOPS, HALF_TIME, "-3db", "-3db"), (FINAL - 1, FINAL, "0db", "0db"), (FINAL, OUTRO, "-1.5db", "-1.5db")))


def make_fills(st):
    """The Amen stutters at the ends of the phrases. The tape of the synths stops before drop B."""
    stutter = st.fx("Amen", "beatrepeat", Chance="0 %", Mode="Insert", Grid="1/16")
    st.switch("Amen", stutter, "Hold", "Off", "On", [(b + 0.75, b + 1) for b in (16, 40, 64, 104, 128)])
    st.lane_of("Amen", stutter, "Grid", [(1, "1/16"), (103.9, "1/16"), (104, "1/32"), (105, "1/16")])
    # The band loses its bits on the way into the chip.
    redux = st.fx("Synths", "redux", Bits="7", Rate="9 kHz", High_cut_before="9 kHz", High_cut_after="14 kHz", Mix="0 %")
    st.lane_of("Synths", redux, "Mix", [(1, 0), (CHIP - 2, 0), (CHIP - 0.1, 0.9), (CHIP, 0)])
    tape = st.fx("Synths", "timeshaper", Pattern="Off", Length="1 bar", Change="Now")
    st.switch("Synths", tape, "Pattern", "Off", "Tape stop", [(DROP_B - 1, DROP_B)])


def movement(st, hall):
    """The filters and the levels follow the form."""
    old = {"amen": st.device("Amen", "Filter"), "saw": st.device("Saw layer", "Filter"), "riser": st.device("Riser", "Filter")}
    st.lane_of("Amen", old["amen"], "Cutoff", [
        (5, 300), (AMEN_IN, 700), (14, 5000), (16.9, 20000), (HALF_AMEN - 0.01, 20000), (HALF_AMEN, 3500), (BUILD2 - 0.1, 7000),
        (BUILD2, 20000), (OUTRO + 4, 20000), (OUTRO + 12, 350)])
    st.lane_of("Saw layer", old["saw"], "Cutoff", [(1, 18000), (HALF_AMEN - 0.01, 18000), (HALF_AMEN, 700), (BUILD2 - 0.1, 7000),
                                                   (BUILD2, 18000)])
    st.lane_of("Riser", old["riser"], "Cutoff", [(BUILD1, 200), (DROP_A - 0.1, 6000), (DROP_A, 200), (BUILD2, 200), (DROP_B - 0.1, 6000),
                                                 (DROP_B, 200), (109, 200), (FINAL - 0.1, 8000)])
    st.lane_of("Bass", None, "Macro 1", [
        (BUILD1, 0.05), (DROP_A - 0.1, 0.3), (DROP_A, 0.25), (CHIP, 0.5), (DROP_A2, 0.45), (PIANO - 0.1, 0.75), (BUILD2, 0.1),
        (DROP_B - 0.1, 0.4), (DROP_B, 0.5), (HALF_TIME - 0.1, 0.75), (HALF_TIME, 0.6), (FINAL - 0.1, 1.0), (FINAL, 0.65), (OUTRO - 0.1, 1.0)])
    st.lane_of("Mono arp", None, "Cutoff", [
        (13, 500), (16.9, 1500), (ANSWER, 1800), (CHIP - 0.1, 3500), (DROP_A2, 2800), (CHOIR, 3500), (HALF_AMEN, 400), (BUILD2 - 0.1, 3000),
        (CHOPS, 2500), (HALF_TIME, 3500), (FINAL2, 3000), (OUTRO - 0.1, 4500)])
    st.lane("Vox shots", "volume", [(1, "0db"), (103, "0db"), (104, "5db")])
    st.lane("Bass", "volume", [(1, "-3db"), (DROP_B - 0.01, "-3db"), (DROP_B, "-1.5db")])
    st.lane("Hook", "volume", spans((1, LANDINGS[0], "-4.5db", "-4.5db"), *fades(LANDINGS[:2], DROP_A2, -4.5),
                                    (DROP_A2, PIANO, "-2.5db", "-2.5db"), (DROP_B, CHOPS, "-3.5db", "-3.5db"),
                                    (CHOPS, LANDINGS[2], "-1.5db", "-1.5db"), *fades(LANDINGS[2:], HALF_TIME, -1.5), (HALF_TIME, FINAL, "-3.5db", "-3.5db"),
                                    (FINAL, END, "-2db", "-2db")))
    # The last beat of a line goes into the echo: the lead does not stop at once.
    throws = [(bar - 0.25, bar + 0.45) for bar in (*LANDINGS, PIANO, OUTRO)]
    st.lane("Hook", "send:r2", [(1, "-18db")] + [point for first, last in throws for point in (
        (first - 0.01, "-18db"), (first, "-7db"), (last, "-7db"), (last + 0.01, "-18db"))])
    st.lane("Amen", "volume", spans((1, 32, "-4db", "-4db"), (32, CHIP, "0db", "0db"), (DROP_A2, 64, "-2db", "-2db"), (64, PIANO, "0db", "0db"),
                                    (HALF_AMEN, DROP_B, "-4db", "-4db"), (DROP_B, HALF_TIME, "0db", "0db"),
                                    (HALF_TIME, FINAL, "-1db", "-1db"), (FINAL, OUTRO, "0db", "0db"), (OUTRO, END, "-4db", "-4db")))
    st.lane("Pad", "volume", spans((1, AMEN_IN, "-15db", "-14db"), (AMEN_IN, DROP_A2, "-13db", "-13db"), (DROP_A2, PIANO, "-7.5db", "-7.5db"),
                                   (PIANO, HALF_AMEN, "-16db", "-13db"), (HALF_AMEN, DROP_B, "-13db", "-13db"),
                                   (DROP_B, HALF_TIME, "-5db", "-5db"), (HALF_TIME, FINAL, "-11db", "-9db"), (FINAL, OUTRO, "-5db", "-5db"),
                                   (OUTRO, LAST, "-13db", "-14db"), (LAST, END, "-15db", "-13db")))
    # Alone, the piano is close and has a large room. In the band it is a rhythm.
    st.lane("Piano", "volume", spans((1, AMEN_IN, "-3db", "-3db"), (AMEN_IN, PIANO, "-5db", "-5db"), (PIANO, HALF_AMEN, "-2db", "-2db"),
                                     (HALF_AMEN, LAST, "-5db", "-5db"), (LAST, END, "-3db", "-3db")))
    st.lane("Piano", "send:r1", spans((1, AMEN_IN, "-7db", "-7db"), (AMEN_IN, PIANO, "-14db", "-14db"), (PIANO, HALF_AMEN, "-7db", "-7db"),
                                      (HALF_AMEN, LAST, "-14db", "-14db"), (LAST, END, "-7db", "-5db")))
    # The large snare of the half-time part.
    st.lane("Snare", "send:r3", spans((1, HALF_AMEN, "-15db", "-15db"), (HALF_AMEN, BUILD2, "-9db", "-9db"),
                                      (BUILD2, HALF_TIME, "-15db", "-15db"), (HALF_TIME, FINAL, "-6db", "-6db"), (FINAL, END, "-15db", "-15db")))
    # The hall holds the last chord over the two gaps and over the end. It lets go before the end of the song.
    st.switch("r1", hall, "Freeze", "Off", "On", [(DROP_B - 0.4, DROP_B - 0.02), (FINAL - 0.4, FINAL - 0.02), (LAST + 9, LAST + 9.7)])


def make_master(st):
    glue, limiter = st.device("master", "Glue compressor"), st.device("master", "Limiter")
    st.tune(glue, Threshold="-12 dB", Attack="30 ms", Side__chain_low_cut="90 Hz")
    # The limiter gets the gain of each part from a utility: its own gain cannot go under 0 dB.
    st.tune(limiter, Gain="0 dB")
    level = st.fx("master", "utility", position=5, Bass_mono="On", Bass_mono_freq="120 Hz")
    st.lane_of("master", level, "Gain", spans(*LOUDNESS))
    # The clipper takes the short peaks of the kick. Without it the limiter pushes the full mix down by 3 dB.
    st.fx("master", "clipper", position=6, Ceiling="-1.5 dB", Knee="30 %", Oversampling="4x")


def make_all(st):
    for name, level in LEVEL.items():
        st.call("track_set", track=st.number[name], volume_db=level)
    st.fx("Pad", "chorus", Mode="Ensemble", Mix="40 %", Width="100 %")
    st.group("Synths", SYNTH_TRACKS)
    st.group("Chip", CHIP_TRACKS)
    st.group("Robot", ROBOT_TRACKS)
    hall = make_rooms(st)
    st.refresh()
    make_chip(st)
    make_robot(st)
    make_fills(st)
    movement(st, hall)
    make_master(st)

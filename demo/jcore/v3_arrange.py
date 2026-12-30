"""The arrangement of v3: which part plays in which bars."""
from v3_score import *  # noqa: F403


def crash_hits():
    """Crashes, impacts, reverse cymbals and zaps at the borders of the parts."""
    crash, impact, reverse, downer, swell, zap = 49, 36, 50, 37, 48, 47
    at = lambda bar: (bar - 1) * 4  # noqa: E731
    out = [note(crash, at(b), 2, 122) for b in (DROP_A, ANSWER, DROP_A2, CHOIR, PIANO, DROP_B, CHOPS, HALF_TIME, FINAL,
                                                FINAL2, OUTRO)] + [note(crash, at(LAST + 8), 2, 74)]
    out += [note(impact, at(b), 2, 127) for b in (DROP_A, DROP_A2, DROP_B, HALF_TIME, FINAL)]
    out += [note(reverse, at(b) - 3.9, 3.9, 108) for b in (AMEN_IN, DROP_A, DROP_A2, HALF_AMEN, DROP_B, FINAL, OUTRO, LAST + 8)]
    out += [note(downer, at(b), 4, 115) for b in (CHIP, PIANO, HALF_TIME)]
    out += [note(swell, at(b) - 4, 3, 105) for b in (DROP_A, DROP_B, FINAL)]
    for bar in (20, 22, 84, 86):
        out += [note(zap, at(bar) + 3.5, 0.25, 96), note(zap, at(bar) + 3.75, 0.25, 104)]
    return out


def in_new_key(amen):
    """The snare of the Amen rings at A: it goes up with the key."""
    return [dict(n, pitch_offset=LIFT) if n["pitch"] == AMEN_SNARE else n for n in amen]


def drums(st, m):
    clip = st.clip
    # Kick. It stops for the fills at the ends of the phrases.
    clip("Kick", BUILD1, 8, cut(m.take("kick build 1"), 30, 32), "kick build 1")
    drop = m.take("kick A")
    clip("Kick", DROP_A, 8, cut(drop, 31, 32), "kick A")
    clip("Kick", ANSWER, 8, cut(drop, 28, 32), "kick A answer")
    clip("Kick", DROP_A2, 8, cut(drop, 31, 32), "kick A2")
    clip("Kick", CHOIR, 8, cut(drop, 30, 32), "kick A2 choir")
    clip("Kick", BUILD2, 8, cut(m.take("kick build 2"), 30, 32), "kick build 2")
    clip("Kick", DROP_B, 8, cut(m.take("kick B"), 31, 32), "kick B")
    gallop = m.take("kick B2")
    clip("Kick", CHOPS, 8, cut(gallop, 30, 32), "kick B gallop")
    clip("Kick", HALF_TIME, 8, half_kick(), "kick half-time")
    clip("Kick", FINAL, 8, cut(gallop, 31, 32), "kick final")
    clip("Kick", FINAL2, 8, cut(gallop, 30, 32), "kick final 2")
    clip("Kick", OUTRO, 8, m.take("kick outro"), "kick outro")

    # Snare: the backbeat. Its short rolls at the bars 4 and 8 stay.
    clip("Snare", 15, 2, m.take("pickup", 1, 2), "pickup")
    clip("Snare", 21, 4, cut(m.take("roll 1", 1, 4), 15, 16), "roll 1")
    beat = m.take("backbeat A")
    for bar, title in ((DROP_A, "A"), (ANSWER, "A answer"), (DROP_A2, "A2"), (CHOIR, "A2 choir"), (DROP_B, "B"),
                       (CHOPS, "B chops"), (FINAL, "final"), (FINAL2, "final 2")):
        clip("Snare", bar, 8, beat, f"backbeat {title}")
    clip("Snare", HALF_AMEN, 8, m.take("backbeat half"), "backbeat half")
    clip("Snare", 85, 4, cut(m.take("roll 2", 1, 4), 15, 16), "roll 2")
    roll = cut(move(m.take("roll 1", 1, 4), 16), 0, 24)
    clip("Snare", HALF_TIME, 8, cut(m.take("backbeat half", gain=1.15), 24, 32) + cut(roll, 31, 32), "backbeat half-time")
    clip("Snare", OUTRO, 8, m.take("backbeat outro"), "backbeat outro")

    # Hats.
    clip("Hats", AMEN_IN, 8, m.take("hats intro"), "hats intro")
    clip("Hats", BUILD1, 4, m.take("hats build", 1, 4), "hats build")
    clip("Hats", DROP_A, 8, m.take("hats A"), "hats A")
    clip("Hats", ANSWER, 8, cut(m.take("hats A"), 28, 32), "hats A answer")
    clip("Hats", DROP_A2, 16, m.take("hats A2", 1, 16), "hats A2")
    clip("Hats", 75, 6, m.take("hats break", 1, 6), "hats break")
    clip("Hats", BUILD2, 8, cut(m.take("hats build 2"), 28, 32), "hats build 2")
    clip("Hats", DROP_B, 8, m.take("hats B"), "hats B")
    clip("Hats", CHOPS, 8, m.take("hats B2"), "hats B chops")
    clip("Hats", HALF_TIME, 6, m.take("hats break", 1, 6), "hats half-time")
    clip("Hats", FINAL, 16, m.take("hats B2", 1, 16), "hats final")
    clip("Hats", OUTRO, 8, m.take("hats intro"), "hats outro")

    # Amen: alone, then as the fill of each phrase, then over the kick, then cut into new orders.
    clip("Amen", 5, 4, m.take("amen intro", 5, 4), "amen intro")
    clip("Amen", AMEN_IN, 8, m.take("amen intro 2"), "amen intro 2")
    clip("Amen", BUILD1, 4, m.take("amen chop build", 1, 4), "amen chop build")
    fill = m.take("amen chop build", 4, 1)
    clip("Amen", 32, 1, fill, "amen fill")
    clip("Amen", 40, 1, m.take("amen chopped", 4, 1), "amen fill 2")
    clip("Amen", DROP_A2, 16, m.take("amen top A2", 1, 15) + move(fill, 60), "amen top A2")
    clip("Amen", HALF_AMEN, 8, m.take("amen half-time"), "amen half-time")
    clip("Amen", BUILD2, 4, m.take("amen chop build 2", 1, 4), "amen chop build 2")
    clip("Amen", 85, 4, cut(m.take("amen roll", 1, 4), 15, 16), "amen roll")
    clip("Amen", DROP_B, 8, m.take("amen over kick"), "amen over kick")
    clip("Amen", CHOPS, 8, m.take("amen chopped"), "amen chopped")
    clip("Amen", HALF_TIME, 8, cut(m.take("amen half-time", 1, 6) + move(m.take("amen chop build", 3, 2), 24), 31, 32),
         "amen half-time 2")
    clip("Amen", FINAL, 16, in_new_key(m.take("amen chopped", 1, 16)), "amen final")
    clip("Amen", OUTRO, 12, in_new_key(m.take("amen outro", 1, 12)), "amen outro")
    clip("FX hits", 1, END - 1, crash_hits(), "fx hits")


def low_end(st, m):
    clip = st.clip
    clip("Bass", BUILD1, 8, cut(m.take("bass build"), 30, 32), "bass build")
    clip("Bass", DROP_A, 8, m.take("bass A"), "bass A")
    clip("Bass", ANSWER, 8, cut(m.take("bass A"), 30, 32), "bass A answer")
    clip("Bass", DROP_A2, 16, m.take("bass A rolling", 1, 16), "bass A2 rolling")
    clip("Bass", BUILD2, 8, cut(m.take("bass build 2"), 30, 32), "bass build 2")
    clip("Bass", DROP_B, 8, m.take("bass B"), "bass B")
    clip("Bass", CHOPS, 8, m.take("bass B2 bounce"), "bass B bounce")
    clip("Bass", HALF_TIME, 8, half_bass(), "bass half-time")
    clip("Bass", FINAL, 16, m.take("bass B2 bounce", 1, 16, LIFT), "bass final")
    clip("Reese", DROP_B, 16, m.take("reese B", 1, 16), "reese B")
    clip("Reese", HALF_TIME, 8, half_reese(), "reese half-time")
    clip("Reese", FINAL, 16, m.take("reese B", 1, 16, LIFT), "reese final")


def leads(st, m):
    clip = st.clip
    hook, high = m.take("hook A"), m.take("hook A", 17)
    # Drop A: first the full hook, then the saw asks and the chip answers.
    clip("Hook", DROP_A, 8, hook, "hook A")
    clip("Hook", ANSWER, 8, calls(hook, 1.8), "hook A asks")
    clip("Hook", DROP_A2, 8, high, "hook A2")
    clip("Hook", CHOIR, 8, hook, "hook under the choir")
    clip("Hook", DROP_B, 8, hook, "hook B")
    clip("Hook", CHOPS, 8, calls(high, 1.8), "hook B asks")
    clip("Hook", HALF_TIME, 8, half_hook(m), "hook half-time")
    clip("Hook", FINAL, 8, move(hook, 0, LIFT), "hook final")
    clip("Hook", FINAL2, 8, move(high, 0, LIFT), "hook final 2")
    saw = m.take("saw A")
    clip("Saw layer", DROP_A, 8, saw, "saw A")
    clip("Saw layer", ANSWER, 8, calls(saw, 0.5), "saw A asks")
    clip("Saw layer", DROP_A2, 8, saw, "saw A2")
    clip("Saw layer", CHOPS, 8, calls(saw, 0.5), "saw B asks")
    clip("Saw layer", HALF_AMEN, 8, m.take("saw break"), "saw break")
    clip("Saw layer", FINAL, 16, m.take("saw A", 1, 16, LIFT), "saw final")
    clip("FM chip", BUILD1, 8, m.take("chip teaser"), "chip teaser")
    clip("FM chip", BUILD2, 7, m.take("chip build 2", 1, 7), "chip build 2")
    clip("FM chip", DROP_B, 8, m.take("chip B"), "chip B")
    clip("FM chip", FINAL2, 8, m.take("chip B", 1, 8, LIFT), "chip final")
    whistle = m.take("whistle B")
    clip("Whistle", FINAL, 8, move(whistle, 0, LIFT), "whistle final")
    clip("Whistle", LAST, 8, move(slow_hook(m, LIFT, 0.7), 0, 12), "whistle end")


def half_hook(m):
    """The hook at half speed. Its last bar takes A# in place of A: the way to B major."""
    line = [dict(n, pitch=n["pitch"] + 1) if n["pitch"] % 12 == 9 and n["start"] >= 28 else n for n in slow_hook(m, 0, 0.95)]
    return cut(line, 31, 32)


def chords(st, m):
    clip = st.clip
    # The piano has the hook at the start, in the break and at the end, slow and alone.
    clip("Piano", INTRO, 8, slow_hook(m, 0, 0.72) + left_hand(8), "piano hook")
    clip("Piano", AMEN_IN, 8, m.take("piano intro"), "piano intro")
    clip("Piano", BUILD1, 8, cut(m.take("piano build"), 28, 32), "piano build")
    stabs = m.take("piano A")
    clip("Piano", DROP_A, 16, m.take("piano A", 1, 16), "piano A")
    clip("Piano", CHOIR, 8, stabs, "piano A2")
    clip("Piano", PIANO, 8, slow_hook(m, 0, 0.8) + left_hand(8, 0, 62, True), "piano hook 2")
    clip("Piano", HALF_AMEN, 8, m.take("piano break 2"), "piano break")
    clip("Piano", BUILD2, 8, m.take("piano build 2"), "piano build 2")
    clip("Piano", DROP_B, 16, m.take("piano B", 1, 16), "piano B")
    clip("Piano", FINAL, 16, m.take("piano B", 1, 16, LIFT), "piano final")
    clip("Piano", OUTRO, 8, m.take("piano outro", 1, 8, LIFT), "piano outro")
    # The chords of the hook never go home. The last chord does: B major.
    home = [note(p, 32 + i * 0.12, 7.5 - i * 0.12, 84 - 3 * i) for i, p in enumerate([47, 54, 59, 63, 66, 71, 75, 83])]
    clip("Piano", LAST, 10, slow_hook(m, LIFT, 0.72) + left_hand(8, LIFT, 58) + home, "piano hook 3")

    pairs = lambda semitones=0: held([c for c in CHORDS], 8, semitones)  # noqa: E731
    clip("Pad", INTRO, 8, pairs(), "pad intro")
    clip("Pad", AMEN_IN, 8, m.take("pad intro", 9), "pad intro 2")
    clip("Pad", BUILD1, 8, m.take("pad build"), "pad build")
    clip("Pad", DROP_A2, 16, m.take("pad A", 1, 16), "pad A2")
    clip("Pad", PIANO, 8, pairs(), "pad break")
    clip("Pad", HALF_AMEN, 8, m.take("pad break 2"), "pad break 2")
    clip("Pad", BUILD2, 8, m.take("pad build 2"), "pad build 2")
    clip("Pad", DROP_B, 16, m.take("pad B", 1, 16), "pad B")
    clip("Pad", HALF_TIME, 8, half_pad(), "pad half-time")
    clip("Pad", FINAL, 16, m.take("pad B", 1, 16, LIFT), "pad final")
    clip("Pad", OUTRO, 8, m.take("pad B", 1, 8, LIFT), "pad outro")
    clip("Pad", LAST, 10, pairs(LIFT) + [note(p, 32, 7.5, 90) for p in (59, 63, 66, 71)], "pad end")

    high = [[c[0] + 12] for c in CHORDS]
    clip("Cloud", INTRO, 8, held(high, 8), "cloud intro")
    clip("Cloud", AMEN_IN, 8, m.take("cloud intro", 9), "cloud intro 2")
    clip("Cloud", PIANO, 8, held(high, 8), "cloud break")
    clip("Cloud", HALF_AMEN, 8, m.take("cloud break 2"), "cloud break 2")
    clip("Cloud", LAST, 10, held(high, 8, LIFT) + [note(71, 32, 7, 90)], "cloud end")
    clip("FM bells", AMEN_IN, 8, m.take("bells intro"), "bells intro")
    clip("FM bells", HALF_AMEN, 8, m.take("bells break 2"), "bells break")
    clip("FM bells", LAST + 8, 2, [note(p, 0.5 + i * 0.5, 2, 84) for i, p in enumerate((83, 87, 90, 95))], "bells end")
    clip("Mono arp", 13, 4, m.take("arp teaser", 1, 4), "arp teaser")
    clip("Mono arp", ANSWER, 8, m.take("arp A"), "arp A")
    clip("Mono arp", DROP_A2, 8, m.take("arp A"), "arp A2")
    clip("Mono arp", HALF_AMEN, 8, m.take("arp break"), "arp break")
    clip("Mono arp", CHOPS, 8, m.take("arp B2"), "arp B")
    clip("Mono arp", FINAL2, 8, m.take("arp B2", 1, 8, LIFT), "arp final")
    for bar, name in ((BUILD1, "riser 1"), (BUILD2, "riser 2")):
        clip("Riser", bar, 8, m.take(name), name)
    clip("Riser", 109, 4, [note(57, 0, 15, 116)], "riser 3")


def half_pad():
    chords = [HALF_CHORDS[0], HALF_CHORDS[0], HALF_CHORDS[1], HALF_CHORDS[1], HALF_CHORDS[2], HALF_CHORDS[2], HALF_CHORDS[3], F_SHARP]
    return cut(held(chords, 4), 31, 32)


def chip(st, m):
    clip = st.clip
    kick, snare, hat = chip_drums(8)
    clip("Chip kick", CHIP, 8, cut(kick, 30, 32), "chip kick")
    clip("Chip snare", CHIP, 8, cut(snare, 30, 32), "chip snare")
    clip("Chip hat", CHIP, 8, cut(hat, 28, 32), "chip hat")
    clip("Chip bass", CHIP, 8, chip_bass(8), "chip bass")
    clip("Chip arp", CHIP, 8, chip_chords(8), "chip chords")
    # The hook of the chip: low and plain, then high with ornaments.
    lead = m.take("hook A", 1, 4) + move(m.take("chip B", 5, 4), 16)
    for bar, pitches in RUNS.items():
        lead = cut(lead, bar * 4 + 3, bar * 4 + 4) + [note(p, bar * 4 + 3 + i * 0.25, 0.22, 100) for i, p in enumerate(pitches)]
    clip("Chip lead", CHIP, 8, sorted(lead, key=lambda n: n["start"]), "chip hook")
    clip("Chip lead", ANSWER, 8, answers(m), "chip answers")
    clip("Chip lead", CHOPS, 8, answers(m), "chip answers B")
    # In the full parts the chip chords are a glitter over the band.
    clip("Chip arp", DROP_A2, 8, chip_chords(8, 12, 80), "chip glitter")
    clip("Chip arp", FINAL, 16, chip_chords(16, 12 + LIFT, 80), "chip glitter final")
    clip("Coin", CHIP, 1, [note(81, 0, 0.5, 110)], "coin")
    clip("Coin", LAST + 9, 1, [note(83, 2, 0.5, 100)], "coin end")


def robot(st, m):
    clip = st.clip
    clip("Vox shots", 23, 1, m.take("check this out", 1, 1), "check this out")
    clip("Vox shots", 86, 3, m.take("count in", 1, 3), "count in")
    clip("Vox shots", 104, 1, m.take("word up", 1, 1), "word up")
    for bar, bars, semitones, sings, title in ((CHOIR, 8, 0, True, "choir A2"), (HALF_AMEN, 8, 0, True, "choir break"),
                                               (FINAL2, 8, LIFT, True, "choir final"), (CHOPS, 8, 0, False, "chops B"),
                                               (FINAL, 8, LIFT, False, "chops final")):
        carrier, vowels = choir(bars, semitones)
        clip("Robot carrier", bar, bars, carrier, title)
        if sings:
            clip("Robot vowels", bar, bars, vowels, title)
        else:
            clip("Robot words", bar, bars, chops(bars), title)
    # The robot speaks into the two gaps: the end of the chip and the beat before the new key.
    clip("Robot carrier", 47, 2, held([CHOIR_CHORDS[6], CHOIR_CHORDS[7]], 4), "carrier check")
    clip("Robot words", 47, 2, [note(CHECK, 2, 1.5, 120), note(LETS_GO, 5.5, 2.4, 120)], "check this out, let's go")
    clip("Robot carrier", 112, 1, [note(p, 2, 1.95, 90) for p in (54, 58, 61, 66)], "carrier let's go")
    clip("Robot words", 112, 1, [note(LETS_GO, 2.4, 1.6, 120)], "let's go")


def make_all(st, clips):
    m = Material(clips)
    for part in (drums, low_end, leads, chords, chip, robot):
        part(st, m)
    for bar, name in SECTIONS:
        st.console(f"loc {bar} {name}")

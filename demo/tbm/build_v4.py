"""Build "Dead Signal" version 4 (industrial techno, 140 BPM, 104 bars) through the MCP server.

Run it from the root of the repository, after `cargo build --release`:

    python3 demo/tbm/build_v4.py [PROJECT]

It writes `demo/tbm/tbm_v4.sounder`, or the project that you name. This file has the arrangement.
`v4_score.py` has the harmony and the lines, `v4_drums.py` the beats, `v4_sounds.py` the instruments,
`v4_mix.py` the mix and the automation, `v4_studio.py` and `mcp.py` the way to Sounder.
"""
import os
import sys

import v4_drums as d
import v4_mix
import v4_sounds
from v4_score import (A, B, B_END, BREAK, BUILD, CLIMB_END, DROP_A, DROP_A2, DROP_B, DROP_B2, END, INTRO, MACHINE, PEAK, PULSE,
                      REST_END, RIFF_A, RIFF_B, RISE, SECTIONS, STRIP, TEMPO, answer, bells, call, carrier, dead_signal, growl,
                      half_roll, held, later, line, long_line, lurch, morse, note, offbeats, pad, reese, roll, slow, stabs, without)
from v4_sounds import LETS_GO, ONE, THREE, TWO, VOWELS
from v4_studio import Studio

PROJECT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "tbm_v4.sounder")
# Eight bars of the riff: the fourth bar leaves room for an answer, the eighth climbs.
RIFF_8 = RIFF_A[:3] + [REST_END] + RIFF_A[:3] + [CLIMB_END]
RIFF_8B = RIFF_B + RIFF_B[:3] + [B_END]
F = 53


def drums(st, t):
    kick, snare, hats = t["Kick"], t["Snare"], t["Hats"]
    st.clip(kick, INTRO + 4, 4, d.heartbeat(4, d.RAW), "heartbeat")
    st.clip(kick, PULSE, 8, d.without(d.four(8, d.RAW, 104), 30, 32), "far kick")
    st.clip(kick, BUILD, 8, d.speed_up(8, d.RAW), "kick build")
    st.clip(kick, DROP_A, 8, d.drive(8, d.FOLD), "kick A1")
    st.clip(kick, DROP_A2, 8, d.drive(8, d.FOLD, gallop=True), "kick A2")
    st.clip(kick, MACHINE, 8, d.four(8, d.FOLD, 120), "kick machine")
    st.clip(kick, RISE + 4, 4, d.speed_up(4, d.RAW), "kick rise")
    st.clip(kick, DROP_B, 8, d.broken(8, d.GABBER), "kick broken")
    st.clip(kick, DROP_B2, 8, d.drive(8, d.GABBER), "kick B2")
    st.clip(kick, PEAK, 8, d.drive(8, d.GABBER, gallop=True), "kick peak")
    st.clip(kick, STRIP, 8, d.four(8, d.FOLD, 122), "kick strip")
    st.clip(kick, END, 4, d.heartbeat(4, d.RAW), "last heartbeat")

    st.clip(snare, BUILD, 4, later(d.backbeat(2), 2), "snare build")
    st.clip(snare, BUILD + 4, 4, d.roll(4), "roll 1")
    for bar, ghosts, fill in ((DROP_A, 0, "toms"), (DROP_A2, 1, "gap"), (DROP_B2, 1, "toms"), (PEAK, 2, "rush")):
        st.clip(snare, bar, 8, d.backbeat(7, ghosts) + later(d.fill(fill), 7), f"snare {bar}")
    st.clip(snare, MACHINE, 7, [n for n in d.backbeat(7, 1, noise=False) if n["pitch"] in (d.RIM, d.CLAP)], "clap machine")
    st.clip(snare, RISE, 8, d.roll(8), "roll 2")
    st.clip(snare, DROP_B, 8, d.half_time(7) + later(d.fill("rush"), 7), "snare half time")
    st.clip(snare, STRIP, 6, d.backbeat(6, 1), "snare strip")

    st.clip(hats, PULSE, 8, d.ticks(8), "clock")
    st.clip(hats, BUILD, 8, d.without(d.hats(8, metal=False), 30, 32), "hats build")
    st.clip(hats, DROP_A, 8, d.without(d.hats(8), 30, 32), "hats A1")
    st.clip(hats, DROP_A2, 8, d.without(d.hats(8, opened=True, shaker=True), 30, 32), "hats A2")
    st.clip(hats, MACHINE, 8, d.machine_hats(8), "hats machine")
    st.clip(hats, RISE + 4, 4, d.without(d.ticks(4), 14, 16), "clock rise")
    st.clip(hats, DROP_B, 8, d.without(d.hats(4) + later(d.hats(4, opened=True, shaker=True), 4), 30, 32), "hats B1")
    st.clip(hats, DROP_B2, 8, d.without(d.hats(8, opened=True, metal=False), 30, 32), "hats B2")
    st.clip(hats, PEAK, 8, d.without(d.hats(4, opened=True, ride=True) +
            later(d.hats(4, opened=True, ride=True, shaker=True), 4), 30, 32), "hats peak")
    st.clip(hats, STRIP, 8, d.hats(4, opened=True) + later(d.machine_hats(4), 4), "hats strip")

    hits = {INTRO: d.GONG, BREAK: d.GONG, END: d.GONG, MACHINE: d.CHINA, STRIP: d.CHINA, DROP_A2: d.CRASH, PEAK: d.CRASH,
            DROP_B2: d.CRASH}
    for bar, pitch in hits.items():
        st.clip(t["FX hits"], bar, 2, [note(pitch, 0, 4, 116)], f"hit {bar}")
    for bar in (DROP_A, DROP_B):
        st.clip(t["FX hits"], bar - 2, 2, [note(d.REVERSE, 4.1, 3.8, 112)], f"reverse {bar}")
        st.clip(t["FX hits"], bar, 2, [note(d.IMPACT, 0, 3, 127), note(d.CRASH, 0, 2, 122), note(d.DOWNER, 0, 4, 92)], f"impact {bar}")
    st.clip(t["Riser"], BUILD + 4, 4, [note(60, 0, 14, 100)], "riser 1")
    st.clip(t["Riser"], RISE, 8, [note(60, 0, 30, 100)], "riser 2")


def basses(st, t):
    bass, second = t["Bass table"], t["Bass reese"]
    st.clip(bass, BUILD + 4, 4, without(roll(A, run=False), 14, 16), "bass build")
    st.clip(bass, DROP_A, 8, without(roll(A * 2), 30, 32), "bass A1")
    st.clip(bass, DROP_A2, 8, without(roll(A * 2), 30.5, 32), "bass A2")
    st.clip(bass, MACHINE, 8, call((A * 2)[:7]) + [note(39, 28.2, 3.7, 120)], "bass machine")
    st.clip(bass, DROP_B, 8, without(lurch(B * 2), 30.5, 32), "bass lurch")
    st.clip(bass, DROP_B2, 8, half_roll(B * 2), "bass B2")
    st.clip(bass, PEAK, 8, without(roll(A * 2), 30.5, 32), "bass peak")
    st.clip(bass, STRIP, 6, roll((A * 2)[:6]), "bass strip")
    st.clip(second, DROP_B, 8, without(growl(B * 2), 30, 32), "growl")
    st.clip(second, DROP_B2, 8, reese(B * 2), "reese B2")
    st.clip(second, STRIP, 4, reese(A), "reese strip")


def synths(st, t):
    lead, wide, acid = t["Lead"], t["Lead wide"], t["Acid"]
    st.clip(acid, PULSE, 16, held([F] * 15), "acid build")
    st.clip(acid, DROP_A2, 8, held([F] * 8), "acid A2")
    st.clip(acid, MACHINE + 4, 4, held([F] * 4), "acid machine")
    for bar in (RISE, RISE + 4):
        st.clip(acid, bar, 3, held([F] * 3), "acid rise")
    st.clip(acid, PEAK, 8, held([F] * 8), "acid peak")
    st.clip(acid, STRIP, 8, held([F] * 8), "acid strip")

    st.clip(lead, DROP_A, 8, line(RIFF_8), "riff A1")
    st.clip(lead, DROP_A2, 8, line(RIFF_8), "riff A2")
    st.clip(lead, RISE, 8, without(line(RIFF_8B), 30, 32), "riff rise")
    # Drop B1: the riff is gone. The lead spells DEAD, the growl answers.
    st.clip(lead, DROP_B, 8, [n for part in (0, 4) for n in later(morse("DEAD", 65, 112), part)] +
            later(line([RIFF_B[2], RIFF_B[3]]), 2) + later(line([RIFF_B[2], B_END]), 6), "morse B1")
    st.clip(lead, DROP_B2, 8, line(RIFF_8B), "riff B2")
    st.clip(lead, PEAK, 8, line(RIFF_8), "riff peak")
    st.clip(wide, DROP_A2 + 4, 4, line(RIFF_8[4:], 1, 100), "wide A2")
    st.clip(wide, DROP_B2 + 4, 4, line(RIFF_8B[4:], 0, 104), "wide B2")
    st.clip(wide, PEAK, 8, line(RIFF_8, 1, 100), "wide peak")
    slow_lead = t["Lead slow"]
    st.clip(slow_lead, BREAK + 2, 6, slow([RIFF_B[1], RIFF_B[2], RIFF_B[3]]), "slow riff")
    st.clip(slow_lead, PEAK, 8, long_line(), "long line")

    metal, keys = t["Metal FM"], t["Metal keys"]
    st.clip(metal, INTRO + 2, 14, bells((A * 4)[:14]), "bells intro")
    st.clip(metal, DROP_A + 4, 12, stabs(A) + later(stabs(A * 2, busy=True), 4), "stabs A")
    st.clip(metal, BREAK, 8, bells(B, 2), "bells break")
    st.clip(metal, DROP_B2, 16, stabs(B * 2) + later(stabs(A * 2, busy=True), 8), "stabs B")
    st.clip(metal, END, 4, bells(A), "bells end")
    st.clip(keys, DROP_A, 8, answer(A * 2), "answer A1")
    st.clip(keys, MACHINE, 8, offbeats(A * 2), "keys machine")
    st.clip(keys, DROP_B2, 8, offbeats(B * 2), "keys B2")
    st.clip(keys, PEAK, 8, answer(A * 2), "answer peak")

    st.clip(t["Pad"], INTRO, 24, pad(A * 6), "pad intro")
    st.clip(t["Pad"], BREAK, 16, pad(B, 2) + later(pad(B * 2), 8), "pad break")
    st.clip(t["Pad"], END, 4, pad(["Fm"], 4), "pad end")
    st.clip(t["Drone"], INTRO, 8, [note(41, 0, 31.5, 100)], "drone intro")
    st.clip(t["Drone"], BREAK, 8, [note(root, i * 8, 7.4, 96) for i, root in enumerate((41, 37, 34, 36))], "drone break")
    st.clip(t["Drone"], END, 8, [note(41, 0, 16, 100)], "drone end")


def voices(st, t):
    signal = t["Signal"]
    st.clip(signal, INTRO, 8, dead_signal(84), "dead signal")
    st.clip(signal, BUILD, 7, dead_signal(84)[:-9], "signal build")
    st.clip(signal, DROP_A2, 8, dead_signal(84, 90), "signal A2")
    st.clip(signal, MACHINE, 7, dead_signal(84)[:-9], "signal machine")
    st.clip(signal, RISE + 6, 2, without(morse("DEAD", 84), 6, 8), "signal rise")
    st.clip(signal, DROP_B + 4, 2, morse("DEAD", 84, 110), "signal B1")
    st.clip(signal, PEAK, 8, dead_signal(84, 90), "signal peak")
    st.clip(signal, STRIP, 8, dead_signal(84), "signal strip")
    # The end: the word for the last time, then the line is flat.
    st.clip(signal, END + 4, 4, morse("DEAD", 84) + [note(84, 8, 7, 100)], "flat line")

    words = t["Words"]
    st.clip(words, MACHINE, 8, [note(ONE, 4, 1, 120), note(ONE, 6, .25, 96), note(ONE, 6.5, .25, 104), note(TWO, 12, 1, 120),
                                note(TWO, 14, .25, 96), note(TWO, 14.5, .25, 104), note(THREE, 20, 1, 120),
                                note(THREE, 22, .25, 100), note(THREE, 22.5, .25, 104), note(THREE, 22.75, .25, 112)], "count")
    st.clip(words, DROP_A - 1, 1, [note(LETS_GO, 2, 2, 124)], "let's go 1")
    st.clip(words, DROP_B - 1, 1, [note(LETS_GO, 2, 2, 124)], "let's go 2")
    # The key of a vowel is the root of the chord: a little of it comes through the vocoder.
    sung = [(0, 53, "u", 7), (8, 49, "o", 7), (16, 46, "a", 7), (24, 48, "o", 3.5), (28, 48, "i", 3.5)]
    st.clip(t["Vowels"], BREAK, 8, [note(root, at, length, VOWELS[v]) for at, root, v, length in sung], "robot sings")
    carrier_track = t["Robot carrier"]
    st.clip(carrier_track, DROP_A - 1, 1, carrier(["C"]), "carrier 1")
    st.clip(carrier_track, MACHINE, 8, carrier(A * 2), "carrier 2")
    st.clip(carrier_track, BREAK, 8, carrier(B, 2), "carrier 3")
    st.clip(carrier_track, DROP_B - 1, 1, carrier(["C"]), "carrier 4")


def build(project=PROJECT):
    project = os.path.abspath(project)
    st = Studio(allow=[os.path.dirname(project)])
    try:
        st.call("project_new")
        st.call("transport", tempo=TEMPO, signature="4/4", metronome=False)
        st.call("scale_set", root="F", scale="minor")
        st.call("project_save", path=project)
        tracks = v4_sounds.make_all(st)
        for part in (drums, basses, synths, voices):
            part(st, tracks)
        for bar, name in SECTIONS:
            st.console(f"loc {bar} {name}")
        v4_mix.make(st, tracks)
        # One scene for each part, for the Session view.
        for number in range(1, len(SECTIONS) + 1):
            st.console(f"sectiontoscene {number}")
        st.call("project_save")
        print(st.console("tracks"))
    finally:
        st.sounder.close()


if __name__ == "__main__":
    build(*sys.argv[1:2])

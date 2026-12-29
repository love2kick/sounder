"""The arrangement: which part plays where. One function for each part of the song."""
import chip
import drums as d
from score import (BARS, BREAK, BREAK_CHORDS, CHIP, CHIP_TURN, HARMONY_LINE, HOOK, HOOK_CHORDS, HOOK_END, HOOK_LINE, INTRO, LIFT,
                   LIFT_CHORDS, LIFT_LINE, OUTRO, OUTRO_CHORDS, RETURN, THEME, THEME_CHORDS, THEME_LINE, UP, beat_at,
                   bass_eighths, bass_rolling, broken_keys, chord_at, cut, held, human, line, move, note, stabs)
from sounds import CHECK, LETS_GO, ONE, THREE, TWO, VOWELS

FULL_HOOK = HOOK_LINE[:6] + HOOK_END
# The rhythm of the brass: it answers in the second half of the bar, where the hook holds a note.
BRASS_A = [[], [2.5, 3.0, 3.5], [], [2.5, 3.5]]
BRASS_B = [[0], [2.5, 3.0, 3.5], [0], [0, 1.5]]
BRASS_C = [[0], [0, 1.5], [0], [0, 1.5]]


def sing(text, velocity_of=VOWELS):
    """The robot sings vowels: (beat, vowel, beats). The velocity of a note is the vowel."""
    return [note(50, beat, length, velocity_of[vowel]) for beat, vowel, length in text]


def intro(st, t):
    """1-8: the pad and the arpeggio come out of the dark. A far coin and bells call."""
    chords = THEME_CHORDS
    st.clip(t["Pad"], INTRO, 8, held(chords, 78), "pad intro")
    st.clip(t["Arpeggio"], INTRO, 8, held(chords, 88, octave=0), "arpeggio intro")
    # The deep tone of each chord.
    st.clip(t["Bass"], INTRO + 2, 6, [note(p, b, length, v) for p, b, length, v in [
        (34, 0, 7.5, 58), (31, 8, 7.5, 64), (36, 16, 3.8, 70), (40, 20, 3.5, 78)]], "bass intro")
    # The bells know the hook already: its leap of an octave, slow and far away.
    bells = [(0, 69, 1), (1, 74, 1), (2, 81, 2), (8, 70, 1), (9, 74, 1), (10, 82, 2), (16, 67, 1), (17, 72, 1), (18, 79, 1.5)]
    st.clip(t["Bells"], INTRO + 3, 5, human([note(p, b, length, 84) for b, p, length in bells], 1), "bells intro")
    st.clip(t["Vowels"], INTRO + 4, 4, sing([(0, "u", 3.5), (4, "o", 3.5), (8, "o", 3.5), (12, "a", 3)]), "ooh intro")
    st.clip(t["Robot carrier"], INTRO + 4, 4, held([("Gm9", 8), ("Cadd9", 4), ("C/E", 4)], 92), "carrier intro")
    st.clip(t["Hats"], INTRO + 6, 2, move(d.hats(2, "eighths"), gain=0.7), "hats intro")
    st.clip(t["Toms"], INTRO + 7, 1, d.tom_fill("medium"), "fill intro")


def theme(st, t):
    """9-24: the groove. First the keys play the theme, then the lead sings it."""
    st.clip(t["Kick"], THEME, 16, d.kick(16, (0, 2), {1: [3.5], 3: [2.75]}, rest=[(63, 64)]), "kick theme")
    st.clip(t["Snare"], THEME, 16, d.snare(16, velocity=108, rest=[(62.9, 64)]), "snare theme")
    st.clip(t["Hats"], THEME, 8, human(d.hats(8, "eighths"), 2, 0.006, 5), "hats theme")
    st.clip(t["Hats"], THEME + 8, 8, human(d.hats(8, "sixteenths", rest=[(31, 32)]), 3, 0.006, 5), "hats theme 2")
    st.clip(t["Toms"], THEME + 7, 1, d.tom_fill("small"), "fill theme")
    st.clip(t["Toms"], THEME + 15, 1, d.tom_fill("medium"), "fill theme 2")
    st.clip(t["Bass"], THEME, 8, bass_eighths(THEME_CHORDS, 8), "bass theme")
    second = bass_eighths(THEME_CHORDS, 8, octave_on=(3, 7))
    second += [note(chord_at(THEME_CHORDS, b * 4)[0] + 12, b * 4 + 3.25, 0.2, 90) for b in range(1, 8, 2)]
    st.clip(t["Bass"], THEME + 8, 8, second, "bass theme 2")
    st.clip(t["Pad"], THEME, 8, held(THEME_CHORDS, 72, voices=(0, 1, 3)), "pad theme")
    st.clip(t["Pad"], THEME + 8, 8, held(THEME_CHORDS, 80), "pad theme 2")
    st.clip(t["Arpeggio"], THEME + 8, 8, held(THEME_CHORDS, 86), "arpeggio theme")
    # The keys play the theme with a third or a sixth under it. The second time they play the chords.
    melody = line(THEME_LINE, 96)
    under = [note(n["pitch"] - 12, n["start"], n["length"], n["velocity"] - 22) for n in melody if n["length"] >= 1.5]
    st.clip(t["Keys"], THEME, 8, human(melody + under, 4), "keys theme")
    st.clip(t["Keys"], THEME + 8, 8, human(broken_keys(THEME_CHORDS, 8), 5), "keys chords")
    st.clip(t["Lead"], THEME + 8, 8, human(line(THEME_LINE, 92, legato=0.03), 6, 0.008), "lead theme")
    bells = [(6, 88, 1.5), (7, 91, 2), (14, 86, 1.5), (15, 88, 2), (22, 81, 1.5), (23, 86, 2)]
    st.clip(t["Bells"], THEME + 8, 7, human([note(p, b, length, 78) for b, p, length in bells], 7), "bells theme")


def lift(st, t):
    """25-32: the bass climbs the scale, the robot sings the chords and counts the hook in."""
    st.clip(t["Kick"], LIFT, 8, d.kick(7, (0, 2), {1: [3.5], 3: [2.75, 3.5]}) + d.at(d.KICK, [0, 1, 2, 3], 112, 7), "kick lift")
    st.clip(t["Snare"], LIFT, 6, d.snare(6, velocity=104), "snare lift")
    st.clip(t["Snare"], LIFT + 6, 2, d.roll(2, last=3.0), "roll lift")
    st.clip(t["Hats"], LIFT, 7, human(d.hats(7, "sixteenths"), 8, 0.006, 5), "hats lift")
    st.clip(t["Toms"], LIFT + 3, 1, d.tom_fill("small"), "fill lift")
    st.clip(t["Bass"], LIFT, 8, cut(bass_eighths(LIFT_CHORDS, 8, 106, octave_on=(3, 6, 7)), 0, 31), "bass lift")
    st.clip(t["Pad"], LIFT, 8, held(LIFT_CHORDS, 86), "pad lift")
    st.clip(t["Arpeggio"], LIFT, 8, held(LIFT_CHORDS, 92), "arpeggio lift")
    st.clip(t["Lead"], LIFT + 4, 4, human(line(LIFT_LINE[4:], 96, legato=0.03), 9, 0.008), "lead lift")
    st.clip(t["Keys"], LIFT, 6, human(broken_keys(LIFT_CHORDS, 6), 10), "keys lift")
    # The robot: a new vowel on each of the three accents of the bar.
    text = []
    for bar, vowels in enumerate(["oaa", "oae", "oao", "aia", "oae", "oio"]):
        text += [(bar * 4 + beat, vowel, length) for beat, vowel, length in zip((0, 1.5, 3), vowels, (1.3, 1.3, 0.85))]
    text += [(24, "a", 3.6)]
    st.clip(t["Vowels"], LIFT, 7, sing(text), "robot lift")
    st.clip(t["Words"], LIFT + 7, 1, [note(ONE, 0, 0.5, 118), note(TWO, 1, 0.5, 118), note(THREE, 2, 0.5, 118),
                                     note(LETS_GO, 3, 1, 124)], "one two three")
    st.clip(t["Robot carrier"], LIFT, 8, held(LIFT_CHORDS, 100), "carrier lift")
    st.clip(t["Riser"], LIFT + 4, 4, [note(69, 0, 15.5, 100)], "riser lift")


def hook(st, t):
    """33-48: the hook, all doors open."""
    st.clip(t["Kick"], HOOK, 16, d.kick(16, (0, 1, 2, 3), {3: [3.5]}, 120, rest=[(30, 32), (62, 64)]), "kick hook")
    st.clip(t["Snare"], HOOK, 16, d.snare(16, velocity=118, rest=[(30.9, 32), (62, 64)]), "snare hook")
    st.clip(t["Hats"], HOOK, 16, human(d.hats(16, "drive", rest=[(62, 64)]), 11, 0.005, 5), "hats hook")
    st.clip(t["Toms"], HOOK + 3, 1, d.tom_fill("small"), "fill hook")
    st.clip(t["Toms"], HOOK + 7, 1, d.tom_fill("medium"), "fill hook 2")
    st.clip(t["Toms"], HOOK + 15, 1, d.tom_fill("large"), "fill hook 3")
    st.clip(t["Bass"], HOOK, 16, bass_rolling(HOOK_CHORDS, 16, 106), "bass hook")
    st.clip(t["Pad"], HOOK, 16, held(HOOK_CHORDS * 2, 88), "pad hook")
    st.clip(t["Lead"], HOOK, 16, human(line(HOOK_LINE + FULL_HOOK, 104, legato=0.04), 12, 0.007, 4), "lead hook")
    st.clip(t["Lead wide"], HOOK + 8, 8, line(HARMONY_LINE, 92), "second voice hook")
    st.clip(t["Arpeggio"], HOOK + 8, 8, held(HOOK_CHORDS, 90, octave=1), "arpeggio hook")
    st.clip(t["Brass"], HOOK, 8, human(stabs(HOOK_CHORDS, BRASS_A, 8, 100, 0.32), 13, 0.006), "brass hook")
    st.clip(t["Brass"], HOOK + 8, 8, human(stabs(HOOK_CHORDS, BRASS_B, 8, 104, 0.32), 14, 0.006), "brass hook 2")
    # The robot answers a long note of the hook, then it sings the end.
    st.clip(t["Vowels"], HOOK, 16, sing([(46, "o", 0.9), (47, "a", 0.9), (56, "a", 3.7), (60, "o", 1.9),
                                            (62, "a", 1.8)]), "robot hook")
    st.clip(t["Robot carrier"], HOOK + 8, 8, held(HOOK_CHORDS, 100), "carrier hook")


def break_part(st, t):
    """49-56: the drums stop. The keys and the robot are alone, then the tape stops."""
    st.clip(t["Pad"], BREAK, 8, held(BREAK_CHORDS, 76), "pad break")
    st.clip(t["Keys"], BREAK, 8, human(cut(broken_keys(BREAK_CHORDS, 8, 84), 0, 28) + [
        note(p, 28, 3.8, 84) for p in (45, 57, 61, 64, 69)], 15), "keys break")
    st.clip(t["Lead"], BREAK + 2, 5, human(cut(line(THEME_LINE, 78, legato=0.03), 8, 28), 16, 0.012), "lead break")
    st.clip(t["Bass"], BREAK, 8, [note(p, b, length, 62) for p, b, length in
                                  [(38, 0, 7.6), (34, 8, 7.6), (31, 16, 7.6), (33, 24, 7.6)]], "bass break")
    st.clip(t["Arpeggio"], BREAK + 4, 4, held(BREAK_CHORDS[2:], 80), "arpeggio break")
    st.clip(t["Vowels"], BREAK, 7, sing([(0, "u", 3.6), (4, "o", 3.6), (8, "a", 5.5), (14, "e", 1.7), (16, "o", 3.6),
                                         (20, "u", 3.6), (24, "a", 3.6)]), "robot break")
    st.clip(t["Robot carrier"], BREAK, 8, held(BREAK_CHORDS, 96), "carrier break")
    st.clip(t["Words"], BREAK + 7, 1, [note(CHECK, 1.5, 2, 120)], "check this out")
    st.clip(t["Hats"], BREAK + 4, 3, move(human(d.hats(3, "eighths"), 17, 0.006, 5), gain=0.6), "hats break")
    st.clip(t["Coin"], BREAK + 7, 1, [note(74, 3.25, 0.7, 118)], "insert coin")


def cartridge(st, t):
    """57-72: one small chip plays the song. In the last bars the wide world comes back."""
    kick, snare, hat = chip.drums(8)
    more = chip.drums(6, 8, busy=True)
    for name, first, second in (("Chip kick", kick, more[0]), ("Chip snare", snare, more[1]), ("Chip hat", hat, more[2])):
        st.clip(t[name], CHIP, 14, first + second, name.lower())
    st.clip(t["Chip arp"], CHIP, 16, chip.arp(HOOK_CHORDS, 8) + chip.arp(CHIP_TURN, 8, 8), "chip arp")
    bass = chip.bass(HOOK_CHORDS, 8) + chip.bass(CHIP_TURN, 7, 8, busy=True)
    st.clip(t["Chip bass"], CHIP, 15, bass, "chip bass")
    st.clip(t["Chip lead"], CHIP, 16, chip.lead() + chip.lead_solo(8), "chip lead")
    # The last beat before the return is empty: only the robot speaks.
    st.clip(t["Pad"], RETURN - 4, 4, held(CHIP_TURN[4:7] + [("B7", 3)], 84), "pad comes back")
    st.clip(t["Riser"], RETURN - 4, 4, [note(71, 0, 14.6, 112)], "riser return")
    st.clip(t["Snare"], RETURN - 2, 2, d.roll(2, last=2.0), "roll return")
    st.clip(t["Toms"], RETURN - 1, 1, move(d.tom_fill("large"), -1), "fill return")
    st.clip(t["Words"], RETURN - 1, 1, [note(LETS_GO, 3, 1, 124)], "let's go")
    st.clip(t["Robot carrier"], RETURN - 1, 1, held([("B7", 4)], 100), "carrier return")


def return_part(st, t):
    """73-88: the hook one tone higher. The chip plays with the band now."""
    chords = HOOK_CHORDS

    def up(notes):
        return move(notes, semitones=UP)

    st.clip(t["Kick"], RETURN, 16, d.kick(16, (0, 1, 2, 3), {1: [3.75], 3: [3.5]}, 122, rest=[(30, 32), (62, 64)]), "kick return")
    st.clip(t["Snare"], RETURN, 16, d.snare(16, velocity=120, rest=[(30.9, 32), (62, 64)]), "snare return")
    st.clip(t["Hats"], RETURN, 8, human(d.hats(8, "drive"), 18, 0.005, 5), "hats return")
    ride = [note(d.RIDE, b, 0.2, 84 if b % 2 == 0 else 70) for b in range(30)]
    shaker = [note(d.SHAKER, s * 0.25, 0.1, [74, 44, 60, 50][s % 4]) for s in range(120)]
    st.clip(t["Hats"], RETURN + 8, 8, human(d.hats(8, "drive", rest=[(30, 32)]) + ride + shaker, 19, 0.005, 5), "hats return 2")
    st.clip(t["Toms"], RETURN + 3, 1, d.tom_fill("small"), "fill return 1")
    st.clip(t["Toms"], RETURN + 7, 1, d.tom_fill("medium"), "fill return 2")
    st.clip(t["Toms"], RETURN + 11, 1, d.tom_fill("small"), "fill return 3")
    st.clip(t["Toms"], RETURN + 15, 1, d.tom_fill("large"), "fill return 4")
    st.clip(t["Bass"], RETURN, 16, up(bass_rolling(chords, 16, 108)), "bass return")
    st.clip(t["Pad"], RETURN, 16, up(held(chords * 2, 90)), "pad return")
    st.clip(t["Lead"], RETURN, 16, up(human(line(HOOK_LINE + FULL_HOOK, 106, legato=0.04), 20, 0.007, 4)), "lead return")
    st.clip(t["Lead wide"], RETURN, 16, up(line(HARMONY_LINE * 2, 94)), "second voice return")
    brass = stabs(chords, BRASS_C, 8, 104, 0.32) + move(stabs(chords, BRASS_B, 8, 104, 0.32), 32)
    st.clip(t["Brass"], RETURN, 16, up(human(brass, 21, 0.006)), "brass return")
    # The chip: fast chords all the time, answers first, then the hook in sixteenths.
    st.clip(t["Chip arp"], RETURN, 16, up(move(chip.arp(chords, 8, rest_on_snare=False) + chip.arp(chords, 8, 8, False),
                                               semitones=12)), "chip arp return")
    st.clip(t["Chip lead"], RETURN, 16, up(chip.answer(8) + chip.ornament(FULL_HOOK, 8)), "chip lead return")
    high = [(0, 81, 11.8), (12, 79, 3.8), (16, 82, 3.8), (20, 81, 3.8), (24, 77, 3.8), (28, 76, 1.9), (30, 73, 1.9)]
    st.clip(t["Strings"], RETURN + 8, 8, up([note(p, b, length, 88) for b, p, length in high]
                                            + [note(p - 12, b, length, 60) for b, p, length in high]), "strings return")
    text = []
    for bar in range(8, 14, 2):
        text += [(bar * 4, "a", 3.7), (bar * 4 + 4, "o", 2.0), (bar * 4 + 6, "e", 1.8)]
    st.clip(t["Vowels"], RETURN, 16, sing(text + [(56, "a", 3.7), (60, "o", 1.9), (62, "a", 1.8)]), "robot return")
    st.clip(t["Robot carrier"], RETURN, 16, up(held(chords * 2, 100)), "carrier return 2")


def outro(st, t):
    """89-96: the road gets empty. The chip has the last word."""
    def up(notes):
        return move(notes, semitones=UP)

    chords = OUTRO_CHORDS
    st.clip(t["Kick"], OUTRO, 4, d.kick(4, (0, 2), {1: [3.5]}, 108), "kick outro")
    st.clip(t["Snare"], OUTRO, 4, d.snare(4, velocity=98, ghosts=False), "snare outro")
    st.clip(t["Hats"], OUTRO, 5, move(human(d.hats(5, "eighths"), 22, 0.006, 5), gain=0.85), "hats outro")
    st.clip(t["Bass"], OUTRO, 4, up(bass_eighths(chords, 4, 94)), "bass outro")
    st.clip(t["Bass"], OUTRO + 4, 4, up([note(31, 0, 7.6, 60), note(38, 8, 6, 56)]), "bass end")
    st.clip(t["Pad"], OUTRO, 8, up(held(chords, 78)), "pad outro")
    st.clip(t["Arpeggio"], OUTRO, 7, up(cut(held(chords, 84), 0, 24)), "arpeggio outro")
    st.clip(t["Keys"], OUTRO, 8, up(human(cut(broken_keys(chords, 8, 78), 0, 24) + [
        note(p, 24 + i * 0.06, 6, 74) for i, p in enumerate((50, 57, 64, 69, 76))], 23)), "keys outro")
    st.clip(t["Lead"], OUTRO, 4, up(human(line(THEME_LINE[:4], 86, legato=0.03), 24, 0.01)), "lead outro")
    st.clip(t["Vowels"], OUTRO + 4, 3, sing([(0, "o", 3.6), (4, "u", 3.6), (8, "u", 3.8)]), "robot outro")
    st.clip(t["Robot carrier"], OUTRO + 4, 4, up(held(chords[2:], 92)), "carrier outro")
    last = line([HOOK_LINE[0], [(0, 76, 2.5)]], 92)
    st.clip(t["Chip lead"], OUTRO + 5, 2, up(last), "chip goodbye")
    st.clip(t["Coin"], OUTRO + 7, 1, [note(76, 2, 0.8, 96)], "game over")


def cymbals(st, t):
    """Crashes at the starts of the parts, reversed cymbals before them, impacts for the big moments."""
    hits = [note(d.CRASH, beat_at(b), 3, v) for b, v in [(THEME, 100), (THEME + 8, 92), (LIFT, 96), (HOOK, 118), (HOOK + 8, 108),
                                                         (BREAK, 104), (RETURN, 124), (RETURN + 8, 112), (OUTRO, 104)]]
    hits += [note(d.REVERSE, beat_at(b) - 3.9, 3.9, v) for b, v in [(THEME, 84), (LIFT, 76), (HOOK, 100), (RETURN, 104),
                                                                   (OUTRO, 84)]]
    hits += [note(d.IMPACT, beat_at(b), 3, v) for b, v in [(HOOK, 104), (BREAK, 116), (RETURN, 116)]]
    st.clip(t["Cymbals"], 1, BARS, hits, "cymbals")


def make_all(st, t):
    for part in (intro, theme, lift, hook, break_part, cartridge, return_part, outro, cymbals):
        part(st, t)

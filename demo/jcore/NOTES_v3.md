# Neon Sakura Overdrive v3 (J-Core)

180 BPM, 4/4, A major, the last part is in B major. 146 bars, 3:15 (3:17 with the tail).
The build script opens the project v2, keeps its instruments, and makes the new arrangement and the new mix through
MCP. Run it from the root of the repository:

```sh
cargo build --release
python3 demo/jcore/build_v3.py
```

## Files

- `neon_sakura_overdrive_v3.sounder`: the project. `neon_sakura_overdrive_v3.mid`: its MIDI.
- `build_v3.py`: the start of the build. `v3_score.py` has the form and the new notes, `v3_arrange.py` the parts of
  the song, `v3_sounds.py` the new instruments, `v3_mix.py` the mix and the automation. `v3_studio.py` has short
  names for the tools.
- The hook, the Amen, the bass lines and the drum grooves come from the clips of `neon_sakura_overdrive.sounder`.

## Structure

| Bars | Time | Part | What plays |
|---|---|---|---|
| 1-16 | 0:00 | Intro | The piano plays the hook at half speed. From bar 5 the Amen behind a filter, from bar 9 bells |
| 17-24 | 0:21 | Build | As in v2. The last beat before the drop has only the voice and the rooms |
| 25-40 | 0:32 | Drop A | The full hook. From bar 33 the saw asks and the chip answers. Amen fills in bars 32 and 40 |
| 41-48 | 0:53 | Cartridge | Only the chip. "Check this out", the tape stops, "let's go" |
| 49-64 | 1:04 | Drop A2 | The hook one octave higher with the rolling bass. From bar 57 a robot choir over the hook |
| 65-80 | 1:25 | Breakdown | The piano alone with the hook. From bar 73 the half-time Amen, the choir and the filtered saw |
| 81-88 | 1:47 | Build 2 | As in v2. In bar 88 the tape of the synths stops |
| 89-104 | 1:57 | Drop B | Gabber kick, full Amen, reese. From bar 97 the chip answers again, "word up" in pieces |
| 105-112 | 2:19 | Half-time | A slow large snare, long bass notes, the hook at half speed. It ends on F# major |
| 113-128 | 2:29 | Final | One tone higher. First the whistle, then the choir and the hook one octave higher |
| 129-146 | 2:51 | Outro | The Amen and the piano, then the piano alone. The last chord is B major |

The chords of the hook (D E C#m F#m) never play the tonic. The last chord of the song does.

## New tracks

| Group | Tracks |
|---|---|
| Chip | Seven tracks with MDRC: chords, bass, lead, kick, snare, hat, coin |
| Robot | Words (parts of three samples on the pads of a drum machine), Vowels (Synth v2 with a table of vowels) |

"Robot carrier" is not in a group. It is mute: only the vocoder hears it.

## How the main sounds work

- **Chip**: the pitch table of MDRC plays one of the held keys in each frame (50 frames in one second). The FM chip of
  v2 stays for the builds and as a second voice of the hook. MDRC has its own part and the answers.
- **Robot**: the vocoder is on the group "Robot". The velocity of a note in "Robot vowels" is the vowel.
- **Question and answer** (bars 33 to 40 and 97 to 104): the saw holds its last note into the answer and goes down under
  the chip. Its last beat goes into the echo.
- **Fills**: a Beat repeat on the Amen holds the last beat of a phrase. The kick stops for the fill.
- **Tape stops**: a Time Shaper on the group "Chip" (bar 48) and on the group "Synths" (bar 88).
- **Way into the chip** (bars 39 and 40): Redux takes bits from the group "Synths".
- **Rooms**: r1 is a hall with ducking, r3 a plate for the snare and the robot. The plate gets more of the snare in the
  half-time part. The hall freezes over the gaps in bars 88 and 112 and over the last chord.
- **Key**: the snare of the Amen rings at A3. In B major each hit has a pitch offset of two semitones.
- **Loudness**: a Utility before the limiter has the gain of each part (`LOUDNESS` in `v3_mix.py`). A Clipper between
  them takes the short peaks of the kick. Without it the limiter pushed the full mix down by 3 dB.

## Changes to the tracks of v2

- Hall in place of the Classic reverb. The snare goes to the plate.
- Pad: an ensemble chorus. Hook, Amen, Pad and Piano have new volume automation.
- Master: slower attack of the glue compressor, its side-chain does not hear the low end. Mono under 120 Hz.

## Measurements

| | v2 | v3 |
|---|---|---|
| Loudness | -8.4 LUFS | -8.9 LUFS |
| Loudness range | 3.9 LU | 7.3 LU |
| True peak | -1.3 dBTP | -1.3 dBTP |

| Part | Intro | Build | Drop A | Cartridge | Drop A2 | Breakdown | Drop B | Half-time | Final | Outro |
|---|---|---|---|---|---|---|---|---|---|---|
| LUFS | -16, then -12.5 | -10 | -7.3 | -12.4 | -7.3 | -15, then -10.8 | -6.7 | -8.8 | -6.7 | -11, then -13.5 |

- `mix_audit`: the snare is heard at 32 to 43 % in the drops, the kick at 35 to 44 %. No part that plays in a drop is
  "not heard" (the lowest is 16 %).
- `rhythm_check`: on the grid. The bass is silent on each hit of the kick.
- `music_check`: 0 to 6 clashes in a part. The notes from bar 112 are out of the scale of the project (A major): this
  is the new key.
- Two builds of the project give the same WAV bytes.

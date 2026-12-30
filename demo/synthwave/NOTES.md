# Cartridge Sunset (synthwave with a chiptune part)

108 BPM, 4/4, D minor, the last part is in E minor. 96 bars, 3:33 (3:35 with the tail).
The build script makes the full project through MCP. Run it from the root of the repository:

```sh
cargo build --release
python3 demo/synthwave/build.py
```

## Files

- `cartridge_sunset.sounder`: the project. It uses samples from `demo/audio/`.
- `build.py`: the start of the build. `score.py` has the harmony and the melodies, `drums.py` the
  beats, `chip.py` the chiptune, `sounds.py` the instruments, `arrange.py` the parts of the song,
  `mix.py` the mix and the automation. `studio.py` has short names for the tools, `mcp.py` is the
  MCP client.

## Structure

| Bars | Time | Part | What plays |
|---|---|---|---|
| 1-8 | 0:00 | Intro | Pad and arpeggio with a filter that opens. The bells play the start of the hook. The robot sings vowels |
| 9-24 | 0:18 | Theme | The groove. The electric piano plays the theme, from bar 17 the lead |
| 25-32 | 0:53 | Lift | The bass climbs the scale. The robot sings the chords and counts "one, two, three, let's go" |
| 33-48 | 1:11 | Hook | The hook with the rolling bass. From bar 41 a second voice, the arpeggio and more brass |
| 49-56 | 1:47 | Break | No drums. Bar 56: the tape stops, "check this out", a coin |
| 57-72 | 2:04 | Cartridge | Only the chip: the hook, then the hook in sixteenths. From bar 69 a riser and the pad |
| 73-88 | 2:40 | Return | The hook one tone higher. The band and the chip play together |
| 89-96 | 3:16 | Outro | The theme for the last time, then the chip and the coin. The hall holds the last chord |

## Scenes

The Session view has one scene for each part of the song. "▶ In order" plays the full song. A scene has
no automation of the master, the groups and the returns. Thus all scenes play with the same gain of the
master, the tape does not stop in "Break", and the filter on the group "Cartridge" does not move.

## Tracks

| Group | Tracks |
|---|---|
| Drums | Kick, Snare (with a short piece of a hall: the gated sound), Hats, Toms, Cymbals |
| Synths | Bass (Mono), Pad and Strings (Supernova), Arpeggio (Sketch), Keys and Bells (FM6), Brass (Supernova), Lead (Mono), Lead wide (Supernova) |
| Robot | Words (two samples on the pads of a drum machine), Vowels (Synth v2 with a table of vowels) |
| Cartridge | Seven tracks with MDRC: arpeggio, bass, lead, kick, snare, hat, coin |

Two tracks are not in a group: Riser and Robot carrier.

## How the main sounds work

- **Robot**: a vocoder is on the group "Robot". The words and the vowels open its bands. Its carrier
  is the track "Robot carrier", which plays the chords. That track is mute: only the vocoder hears it.
  The velocity of a note in "Vowels" is the vowel.
- **Chip arpeggio**: the clip has held chords. The pitch table of MDRC plays one key in each frame
  (50 frames in one second).
- **The fall into the chip** (bars 52 to 56): Redux takes bits from the group "Synths", the width goes
  to 0, a Time Shaper stops the tape. The returns close, thus the chip starts dry and mono.
- **The way back** (bars 69 to 72): a high-pass filter takes the low end from the chip, the rooms open
  again. The last beat before bar 73 has only the robot and the rooms.
- **Loudness**: a Utility before the last limiter has the gain of each part (`LOUDNESS` in `mix.py`).

## Measurements

The full song: -10.1 LUFS, loudness range 5.5 LU, true peak -1.3 dBTP. The low end is mono.

| Part | Intro | Theme | Lift | Hook | Break | Cartridge | Return | Outro |
|---|---|---|---|---|---|---|---|---|
| LUFS | -14.3 | -11.7, then -10.6 | -9.9 | -8.8 | -12.8 | -10.8 | -8.2 | -12.0 |

Two builds of the project give the same WAV bytes.

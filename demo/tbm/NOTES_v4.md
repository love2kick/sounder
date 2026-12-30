# Dead Signal v4 (TBM)

140 BPM, 4/4, F minor. 104 bars, 2:58 (3:00 with the tail). The build script makes the full project
through MCP. Run it from the root of the repository:

```sh
cargo build --release
python3 demo/tbm/build_v4.py
```

Version 3 stays as it was: you can compare the two songs.

## Files

- `tbm_v4.sounder`: the project. It uses samples from `demo/audio/`. `tbm_v4.mid`: the MIDI of all tracks.
- `build_v4.py`: the arrangement. `v4_score.py` has the harmony and the lines, `v4_drums.py` the beats,
  `v4_sounds.py` the instruments, `v4_mix.py` the mix and the automation. `v4_studio.py` has short
  names for the tools, `mcp.py` is the MCP client.

## Structure

| Bars | Time | Part | What plays |
|---|---|---|---|
| 1-8 | 0:00 | Intro | The signal: the words DEAD DEAD SIGNAL in Morse code. Drone, pad, bells. A far kick from bar 5 |
| 9-16 | 0:14 | Pulse | The kick in quarters, far away, with a rumble. The clock of the hats, the acid line |
| 17-24 | 0:27 | Build | The kick comes near. Snare from bar 19, bass and riser from bar 21. Two empty beats: "let's go" |
| 25-32 | 0:41 | Drop A1 | The riff of version 3 with the rolling bass. From bar 29 the metal |
| 33-40 | 0:55 | Drop A2 | Open hats, acid, the signal. From bar 37 the wide lead one octave up |
| 41-48 | 1:09 | Machine | No riff. The robot counts, the metal plays groups of three. Bar 48: the tape stops |
| 49-56 | 1:22 | Break | No drums. The robot sings vowels. The slow lead plays the riff in half time |
| 57-64 | 1:36 | Rise | The riff behind a filter, a snare roll, the kick from bar 61. The hall freezes, "let's go" |
| 65-72 | 1:50 | Drop B1 | A broken beat with one snare in each bar. The lead spells DEAD, the reese answers |
| 73-80 | 2:03 | Drop B2 | Four on the floor. The riff on new chords |
| 81-88 | 2:17 | Peak | The first riff again, with a long line over it, ride, acid and the signal |
| 89-96 | 2:31 | Strip | The riff goes. Bass, acid and signal, then only the kick and the signal |
| 97-104 | 2:45 | End | The far kick, the tape stops. DEAD for the last time, then the line is flat |

The harmony A is Fm Fm Db Eb (version 3). The harmony B is Fm Db Bbm C: the break, the rise, B1 and B2
use it. The E of the C chord is not in the scale. It pulls back to F.
Each part has one scene in the Session view. A scene has no automation of the master, thus it has
no tape stop and no change of the loudness.

## How the main sounds work

- **Signal**: one pulse of MDRC through a narrow EQ and a diode. "DEAD" fills 2 bars in sixteenths,
  "SIGNAL" fills 4. In drop B1 the lead plays the same rhythm.
- **Robot**: a vocoder is on the group "Robot". The words are pieces of `vocal_count_in.wav`, the vowels are
  a Synth v2 with a table of vowels. The velocity of a note is the vowel. The track "Robot carrier" plays
  the chords. It is mute: only the vocoder hears it.
- **Rumble**: a return track with a short dark room, a low-pass filter, a drive and a side-chain from the
  kick. It is the low end in the parts where the bass rests.
- **Bass**: the sounds of version 3. A distortion with three bands keeps the low band clean, and the low end
  is mono.
- **Fills**: a beat repeat holds the drums for two beats at the end of a phrase. Each 8 bars end with a
  different fill.
- **Rooms**: a hall that ducks, a short concrete room (convolution and drive), an echo that ducks, and the
  "Spectral smear" of version 3.
- **Loudness**: a Utility before the clipper and the limiter has the gain of each part (`LOUDNESS` in `v4_mix.py`).

## Measurements

| | Version 3 | Version 4 |
|---|---|---|
| Length | 1:52 | 3:00 |
| Loudness | -8.2 LUFS | -9.0 LUFS |
| Loudness range | 6.6 LU | 11.1 LU |
| True peak | -1.1 dBTP | -1.3 dBTP |
| Low end under 150 Hz | almost mono (width 3.8 %) | mono (width 0.1 %) |

| Part | Intro | Pulse | Build | A1 | A2 | Machine | Break | Rise | B1 | B2 | Peak | Strip | End |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| LUFS | -17 | -16 | -12 | -8 | -7 | -9 | -13 | -11 | -6 | -6 | -6 | -9 | -18 |

Two builds of the project give the same WAV bytes.

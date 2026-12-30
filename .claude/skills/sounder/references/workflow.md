# Sounder workflow for agents

## Contents

- [A client in Python](#a-client-in-python)
- [A first song](#a-first-song)
- [Console commands for agents](#console-commands-for-agents)
- [The demo build scripts](#the-demo-build-scripts)
- [The check loop](#the-check-loop)
- [Pitfalls](#pitfalls)

## A client in Python

An agent with an MCP connection calls the tools directly. A script can use
the small client `demo/jcore/mcp.py` (the same as `demo/tbm/mcp.py`). It
starts `target/release/sounder --mcp --no-audio --allow-path demo` with its
own HOME and XDG folders in `.mcp-run/` next to the script, sends
`initialize`, and gives the `result` of the envelope of each call:

```python
import json, sys
sys.path.insert(0, "demo/jcore")
from mcp import Sounder

s = Sounder()
print("sounder pid", s.p.pid)
s.call("project_new")
track = json.loads(s.call("track_add", kind="midi", name="Bass"))["track"]
s.close()   # closes the standard input: Sounder ends after the running exports
```

`call` raises `RuntimeError` when the answer has `isError`.

## A first song

The calls of a small song, in order. The answers give the numbers that the
next calls use.

```text
project_new
transport        {"tempo": 128, "signature": "4/4", "metronome": false}
scale_set        {"root": "A", "scale": "minor"}
project_save     {"path": "<allowed folder>/song.sounder"}

track_add        {"kind": "midi", "name": "Kick", "instrument": "drums"}           → track 1
clip_create      {"track": 1, "bar": 1, "bars": 4}                                 → clip 1
notes_write      {"track": 1, "clip": 1, "notes": [{"pitch": 36, "start": 0, "length": 0.25, "velocity": 120}, ...]}

browser_search   {"query": "bass", "category": "presets"}                          → keys
track_add        {"kind": "midi", "name": "Bass"}                                  → track 2
device_add       {"track": 2, "key": "preset:.../Analog bass.sounderpreset"}
clip_create      {"track": 2, "bar": 1, "bars": 4}
notes_generate   {"track": 2, "clip": 2, "generate": ...}                          (or notes_write)

device_add       {"track": 2, "key": "effect:compressor"}                          → device N
console          {"line": "sidechain dN 1"}
console          {"line": "addreturn Reverb"}
device_add       {"channel": "r1", "key": "effect:reverb"}
console          {"line": "send 2 r1 -12db"}

render           {"stems": true, "views": ["loudness", "low_end"]}
mix_audit        {}
music_check      {}
project_save     {}
console          {"line": "export mp3 320 \"song.mp3\""}
```

Read the schema of `notes_generate` and `notes_transform` from the server:
they have many kinds. The generators make a Euclidean rhythm, chords, a
melody or a bass line. The transforms transpose in the scale, humanize,
strum, arpeggiate and more.

## Console commands for agents

The `console` tool runs one console line. The resource `sounder://console-help`
has all commands. These are the commands that the demo scripts use:

| Command | Function |
|---------|----------|
| `addreturn [NAME]` | Add a return track (`r1`, `r2`, ...). |
| `send <TRACK> <RETURN> <GAIN> [pre\|post]` | Set a send level, for example `send 3 r1 -12db`. `0` turns the send off. |
| `sidechain <DEVICE> <TRACK> [TAP]`, `sidechain <DEVICE> off` | Set the side-chain source of a compressor, gate, glue compressor or vocoder. The device is `d<N>`. |
| `grouptracks <TRACK>...` | Put tracks into a new group track. |
| `loc <BAR> <NAME>` | Add a locator. The pictures show the locators. |
| `kit <TRACK> <PATH>` | Load a drum kit file into the drum machine of a track. |
| `savekit <TRACK> <PATH>` | Save the drum machine of a track as a kit file. |
| `padclear <TRACK>` | Turn off all mutes and solos of the drum pads of a track. |
| `patch <TRACK> load factory:<NAME>` | Load a factory patch into a Sounder Patch. The rest of the line is the name. |
| `patch <TRACK> sample <N> <FILE>` | Load a sample into sample slot N of a patch. The answer comes when the sample is ready. |
| `export ... <PATH>` | Render to WAV, FLAC or MP3 (see SKILL.md, section 8). |
| `exportsong <PATH>` | Write the MIDI clips of the arrangement as one MIDI file. |
| `tracks` | Show the tracks as text. |

## The demo build scripts

`demo/jcore/build_jcore.py` builds "Neon Sakura Overdrive" (J-Core, 180 BPM,
A major, 128 bars) from nothing. `demo/tbm/build_v3.py` builds "Dead Signal"
v3 (industrial techno, 140 BPM, F minor, 64 bars). Both use the same
structure:

1. **Constants**: the tempo, the harmony (chord lists, roots), the mix levels
   in one `MIX` table, the section bars.
2. **Helpers** around the tools:
   - `new_track(name, volume_db, plugin=None, preset=None)`: `track_add`,
     `device_add` with the plugin key and the preset key, `track_set`.
   - `drum_track(name, volume_db, kit, pads, **params)`: a drum machine,
     `kit <TRACK> <PATH>`, samples on pads with `device_add` (`sample:` key,
     `pad`), pad parameters with `param_set`.
   - `fx(track, kind, channel=None, position=None, **params)`: `device_add`
     with `effect:<kind>`, then `param_set` for each parameter. It takes the
     device number from `new_devices[-1]["device"]`.
   - `patch(track, **parts)`: `synth_patch_write`. `mod(...)`: `mod_route`.
   - `clip(track, bar, bars, notes, name)`: `clip_create`, then
     `notes_write` in parts of 900 notes (`replace`, then `add`).
   - `N(pitch, start, length, vel)`: one note object.
3. **Instruments**: Synth v2 with `wavetable_make` (a formula table) and a
   `synth_patch_write` of params, route and mods. Supernova, Mono (note
   sequencer), FM6 (`fm_routing`), Workstation (`zones`) with factory
   presets. A Sounder Patch with `patch <T> load factory:Granular cloud`.
4. **Notes**: functions that make one bar of a part (`backbeat`,
   `hat_bars`, `bass_off`, `hook_bars`), joined into clips for each section.
5. **Mix**: a `utility` gain first in each synth chain, side-chain
   compressors on the kick, `addreturn` and `send`, a group "Drum bus" with
   `grouptracks` and a glue compressor, a master chain (high-pass, EQ, glue,
   limiter).
6. **Automation**: `automation_write` with `replace: true` on filter
   cutoffs (`d<N>:2`), on instrument parameters (`inst:<N>`), on volumes, and
   on the master limiter gain to give each section its level.
7. **End**: `project_save`, `console` `tracks`, `close`.

`demo/synthwave/build.py` builds "Cartridge Sunset" (synthwave with a chiptune
part, 108 BPM, D minor, 96 bars) with the same steps in more than one module.
The gain of its sections is on a `utility` before the limiter: the gain of the
limiter starts at 0 dB, and a lower value becomes 0 dB without a message.

The notes files (`demo/jcore/NOTES.md`, `demo/tbm/NOTES_v3.md`) tell the
check rounds: what each tool found and what changed in the script.

## The check loop

Do rounds. In each round, render, read, change one thing, render again.

1. `render` with `stems: "leaf"`: the loudness of each part. A part 13 to
   20 LU under the drums is too quiet: raise its gain before the effects.
2. `mix_audit`: the share of each part that is heard, and the part that
   covers it. Fix the "not heard" parts first.
3. `masking`: the pairs of parts in one band. Move one part (EQ, octave,
   level). No pair must be in the low end.
4. `music_check`: notes out of the scale, clashes, bass notes outside the
   chord. Chord-tone ornaments reduce clashes.
5. `rhythm_check`: hits on the grid, punch, the side-chain depth.
6. `repetition_check`: the longest stretch without a change.
7. The `loudness` picture: the sections must differ in loudness. If the
   limiter makes all sections equally loud, automate the limiter gain
   (`d<N>:1` on the master) for each section.
8. `render_variants` to choose a value: 2 to 6 tries in one call, on copies.
   The solo of a pad (`track_set` with `pad`) isolates one drum pad. Turn it off again.
9. Export, then `analyze_file` of the exported file for the final numbers.

## Pitfalls

These are the points where agents made errors. The tools now behave as
written here.

**Paths and files**

- Only the project folder, the data folder and the `--allow-path` folders
  are allowed. A path with `..` is refused. A relative path in a console
  command is in the project folder.
- Save the project to a path early. A project without a file renders to
  `agent/Renders` in the data folder.
- Put a path with spaces in quotes: `export`, `exportsong` and the `patch`
  commands take quoted paths.
- `--no-audio`: playback makes no sound. Renders, samples and kits work.

**Tracks, devices and presets**

- `device_add` with a preset for another instrument than the instrument of
  the track makes a new track. The answer (`preset`, `note`) names the new
  track. A preset into the same instrument gives the changed parameters.
- `browser_search` with `category: "kits"` lists each kit file one time.
- `project_info` gives `kind: "group"` for a group track.
- `params_read` on a Sounder Patch gives only the knobs that the patch uses,
  with their names. `param_set` takes these names.
- An amount (`Mix`, `Feedback`, `Sustain`, `Pan`) shows percent and is 0 to 1 as a stored value. As a
  number, send the stored value (`0.5`). As a text, `"50 %"`, `"50"` and `"0.5"` are all 50 %, and `"1"` is
  100 %: write `"1 %"` for one percent. Ratios, `Q` and gain factors are plain numbers.
- `idle` in `params_read` and `param_set` tells why a parameter does nothing now, for example `Band 3 drive`
  of a Distortion with 2 bands. The value stays for later.
- A new EQ (`effect:eq`) has 5 flat points: low shelf 80 Hz, bells at 250 Hz, 1 kHz
  and 4 kHz, high shelf 10 kHz. It can have 8. To add a point, set `Point 6 freq`,
  `Point 6 gain`, `Point 6 Q` and `Point 6 type` (`Bell`, `Low cut 24`, `Notch`),
  then `Point 6 state` to `On`. `None` removes a point. The old names (`Low gain`,
  `Mid 1 freq`, `High gain`) are the points 1 to 4: on a new EQ, point 4 is a bell.
- A new Reverb (`effect:reverb`) is a `Hall` with a decay of 2 s. `Type` is `Classic`, `Room`,
  `Hall`, `Plate` or `Ambience`. `Decay` sets the length. `Size` is the room size. For the
  old sound, set `Type` to `Classic`: there `Size` sets the length, and only `Size`, `Damping`,
  `Width`, `Pre-delay` and `Mix` act. `Balance` goes from -100 % (early reflections) to 100 % (tail).
  `Damping` and `High freq` make the high sound shorter, `Low decay` and `Low freq` the low sound.
  `Low cut`, `High cut` and `Ducking` act on the wet sound. On a return track set `Mix` to `100 %`.
  `Freeze` `On` holds the tail: turn it on after the sound starts (automation). A render ends after its tail time.
- A Convolution reverb (`effect:convolution`): `Space` is `Room`, `Plate` or `Hall`. `Start`, `Length`,
  `Fade in`, `Fade out` and `Stretch` (`0.5` to `2`) shape the impulse: `Length` `12 %` with `Hall` is a gated
  reverb. These 6 parameters take no automation. `Low gain`, `High gain`, `Low cut`, `High cut`, `Width` and
  `Ducking` act on the wet sound. On a return track set `Dry` to `0 %` and `Wet` to `100 %`.
- A compressor (`effect:compressor`): `Threshold`, `Ratio`, `Knee`, `Attack`, `Release`, `Makeup` and `Mix`. `Detector` is
  `Peak` or `RMS`. `Auto release` `On` comes back slowly after long loud parts. `Side-chain low cut` `150 Hz` keeps
  the kick and the bass out of the detector, `Side-chain high cut` the high sound. The sound itself keeps them. `effect:glue` has
  the same filter, `Knee` and `Detector`; its `Ratio`, `Attack` and `Release` are steps (`Release` `Auto`).
- A gate (`effect:gate`): it opens over `Threshold` and closes at `Threshold` minus `Return`, after `Hold`. `Range` is the gain of the
  closed gate (`-80 dB` is silence). `Side-chain low cut` `2000 Hz` stops a kick without a loud click from opening the gate of a snare,
  `Side-chain high cut` `200 Hz` lets only the kick open it. The sound itself keeps all frequencies.
- A saturator (`effect:saturator`): `Drive`, `Curve` (`Soft`, `Tape`, `Hard`, `Fold`, `Tube`, `Diode`, `Fuzz`, `Free`), `Output` and `Mix`.
  `Tone before` `6 dB` drives the high sound more, `Tone after` `-6 dB` takes the brightness back. Turn `DC filter` `On` with
  `Tube` and `Diode`. `Free` uses the 8 values `Curve at -100 %` to `Curve at 100 %`: the output for each input after the drive.
- A filter (`effect:filter`): `Type` (`Low-pass`, `High-pass`, `Band-pass`, `Notch`, `Comb +`, `Comb -`, `Vowel`), `Slope` (`12 dB`, `24 dB`),
  `Cutoff`, `Resonance`, `Drive` (`0 dB` is off) and `Mix`. The cutoff of a comb is its pitch: set it to a note of the song. With `Vowel`
  the cutoff selects the vowel: `20 Hz` A, `112 Hz` E, `632 Hz` I, `3560 Hz` O, `20 kHz` U.
- An auto filter (`effect:autofilter`) has the same values, an LFO (`LFO amount` in octaves, `Shape`, `Rate` or `Sync`, `Phase`) and an
  envelope (`Env amount`, `Env attack`, `Env release`). A wobble bass: `Slope` `24 dB`, `LFO amount` `2.5`, `Sync` `1/8`.
- A chorus (`effect:chorus`): `Mode` (`Chorus`, `Ensemble`, `Vibrato`), `Voices` (`Auto`, `1` to `8`), `Shape` (`Sine`, `Triangle`), `Rate`,
  `Amount`, `Spread`, `Delay`, `Feedback`, `Width` and `Mix`. More `Voices` make a pad wider and denser.
- A phaser (`effect:phaser`): `Mode` (`Phaser`, `Flanger`), `Stages`, `Center`, `Feedback`, `Shape`, `Rate` or `Sync`, `Amount`, `Spread` and `Mix`.
- An auto pan (`effect:autopan`): `Shape` (seven shapes or `Drawn`), `Rate` or `Sync`, `Amount`, `Phase` (`180°` pans, `0°` is a tremolo), `Offset`, `Soften`. For
  a gate set `Shape` `Drawn`, `Line` `Steps`, `Phase` `0`, `Sync` `1 bar`, `Points`, and `Point 1 time`, `Point 1 level` and so on: each
  level stays until the time of the next point.
- A grain delay (`effect:graindelay`): `Sync` or `Time`, `Grains` (`2`, `4`, `8`), `Frequency` (20 Hz are grains of 50 ms), `Pitch`, `Random pitch`,
  `Spray`, `Reverse`, `Spread`, `Feedback` and `Mix`. For a wide cloud set `Grains` `8`, `Frequency` `6 Hz`, `Spray` `200 ms`, `Spread` `100 %`.
- A filter delay (`effect:filterdelay`): for each line `Line 1 sync` or `Line 1 time`, `Line 1 type` (`Band-pass`, `Low-pass`, `High-pass`, `Notch`),
  `Line 1 freq`, `Line 1 Q`, `Line 1 feedback`, `Line 1 pan`, `Line 1 volume`, and `Dry`. Line 2 is off by default: raise `Line 2 volume`.
- Beat repeat (`effect:beatrepeat`): `Interval`, `Offset` and `Gate` (in 1/16 notes), `Grid`, `Triplet`, `Chance`, `Variation` (half or double the
  length by chance), `Decay`, `Pitch decay`, `Mode` (`Mix`, `Insert`, `Gate`), `Volume`, and `Filter`, `Filter freq`, `Filter Q` for the repeats. For a fill
  automate `Hold`: it repeats from the next line of the grid until it goes off.
- A time shaper (`effect:timeshaper`): `Pattern`, `Length`, `Change`, `Gate`, `Gate width`, `Smooth`, `Mix`. For an own curve set `Pattern` `Drawn`,
  `Points`, and `Point 1 time`, `Point 1 back` (how far back, as a part of the pattern), `Point 1 line` (`Corners`, `Smooth`, `Steps`) and so on, and `Repeats`.
  For a pump set `Volume curve` `On`, `Volume repeats` (`x4` is each beat of a bar), `Volume points`, and `Volume point 1 time`, `Volume point 1 level`.
- A vocoder (`effect:vocoder`) goes on the track with the voice (the modulator). `Carrier` `Side-chain` needs a source: `sidechain dN <synth track> post`, else
  the output is silent. Mute the synth track: with `post` the vocoder still gets it. `Noise` and `Pitch` need no source. For clear words set `Bands` `32`, `Width` `35 %`,
  `Consonants` `60 %`, `Consonant type` `Voice`. `Formant` (-24 to 24 st) makes the voice smaller or larger. `Band gain 1` to `Band gain 32` go from `Low` to `High`
  with each number of bands (`-36 dB` is silence). Also `Spread`, `Gate`, `Freeze`.
- A redux (`effect:redux`): `Bits`, `Rate`, `Jitter` and `Mix`. `High cut before` at half of `Rate` stops the sound that folds back,
  `High cut after` rounds the steps (`20 kHz` is off). `Dither` `100 %` makes quiet parts soft in place of harsh.
- A multiband compressor (`effect:multiband`): 3 bands with `Low split` and `High split`. Each band has, for example, `Mid threshold`, `Mid ratio`
  (down), `Mid up threshold`, `Mid up ratio` (quiet sound gets louder, `1` is off), `Mid gain`, and `Mid attack` and
  `Mid release` as a part of `Attack` and `Release` (`200 %` is two times as long). `Up limit` is the most gain up. Sound under
  `Up floor` gets none: keep it over the noise. `Amount` `50 %` gives half of all gain changes. The preset `Dense and loud` compresses both ways.
- A Delay (`effect:delay`): `Sync` and `Triplet` set the note value. With `Sync` `Off`, `Time` sets the
  time. `Right time` `150 %` with `Sync` `1/8` gives 1/8 left and 1/8 dotted right. `Character` is `Tape` or
  `Digital`. `Feedback` goes to 95 %. `Reverse` `On` has no modulation and no diffusion. `Freeze` `On` holds the loop: turn it on
  after the sound starts (automation). A render ends after its tail time. On a return track set `Mix` to `100 %`.
- A new Distortion (`effect:distortion`) has 2 bands with a split at 150 Hz: band 1 is
  `Clean`, band 2 is `Soft` with a drive of 12 dB. `Bands` (1 to 4) sets the number,
  `Split 1` to `Split 3` the frequencies. Each band has `Band 2 type` (`Clean`, `Soft`,
  `Tube`, `Hard`, `Fuzz`, `Fold`, `Rectify`, `Crush`, `Cross`, `Slew`), `drive`, `shape`,
  `bias`, `filter`, `cutoff`, `resonance`, `level`, `pan`, `mix` and `state`. The level stays
  almost the same when the drive changes, so set the sound with the drive and the
  loudness with the level. Keep the low band `Clean` for a firm low end.
- `utility`: `Bass mono` with `Bass mono freq` makes the low end mono and keeps the width over it.
  `Channels` = Mid and Side in two chains of an audio rack: an effect for the middle or the sides alone.
  Each band also has `Band 2 gate` (-80 dB is off), `gate amount`, `gate release`, `dynamics`
  (below 0 % lifts quiet parts, above 0 % lifts attacks), `feedback` (0 to 95 %, rings at
  `feedback freq`), `feedback spread` and `width`. They work with the type `Clean` too.
- `mod_route` `settings` takes the shape of `synth_patch_read`
  (`"mode": "Free"`, `points` as a list of objects).
- `automation_write` takes the value texts of `param_set` (`200 Hz`, a step
  name) for parameter targets.
- `param_set`, `automation_write`, `synth_patch_write` and `render_variants` put a value outside
  the range to the nearest limit. `messages` tells it: read them. A volume point is a linear gain:
  write `"-6db"`, not `-6`.
- `patch <T> sample` answers when the sample is ready ("Sample N is
  ready"). A render after that answer has the sample.
- A Granular module on a sample with a long silence can be silent. The
  answer of `patch <T> sample`, `synth_patch_read` and `sound_check` gives a
  warning then.
- `notes_write` takes at most 1000 notes in one call.

**Levels and mix**

- Synth presets can be 13 to 20 LU under the drums. Put a `utility` with
  `Gain` at position 1 of the chain.
- Volume automation wins over the fader. On a track with a volume lane,
  change the points (`automation_write`), not `track_set`.
- `render_variants` with `change: "volume"` takes fader levels (`-6 dB`).
  For a change from the current level, write `-3 dB change`. A volume try
  also moves the points of a volume lane. The answer tells when a change has
  no effect (for example the Release of a one-shot pad).

**Analysis**

- LUFS of a sound shorter than 0.4 s is not useful. `analyze_file` gives
  `momentary_max_lufs` and a `loudness_note` for a one-shot: read them and
  the peak.
- A low sound (a kick, a bass) reads low in LUFS. Compare it by RMS and
  peak.
- `tempo_bpm` is the candidate of `tempo_candidates` (the tempo, its half
  and double) that fits the project tempo.
- `music_check` and `sound_check` read the notes of the steps of a Mono
  note sequencer. `sound_check` does not judge the notes at the ends of a
  slide.
- `music_check` leaves a part with no clear pitch (speech, noise) out of the
  key, chord and clash checks and lists it in `unpitched_parts`.
- `rhythm_check` puts builds, slow swells and impacts with no note into
  `fx_hits`. They are not in the timing and make no flams. Layered hits that
  start together are not flams.
- `timbre_compare` suggests filter moves. For a distorted sound, the drive
  and the tone of the distortion are often the better controls.

**Export**

- The `console` `export` answers when the file is done. When the standard
  input of `--mcp` closes, Sounder waits for a running export.
- MP3: the answer gives the true peak of the decoded MP3. If it is over the
  ceiling, export again with the `margin=` value of the warning.
- `lufs=-9 tp=-1` sets the loudness and the true peak limit of the file. The
  stems get the gain of the mix.
- WAV and FLAC use the engine sample rate. `44.1k` and `48k` are for MP3
  only.

**With the window**

- While the person plays or records, the transport and launch tools are
  refused. Wait, or ask the person.
- The window tools (`ui_click`, `ui_drag`, `ui_key`) act like the mouse and
  the keyboard. Use the MCP tools for edits. Use the window tools only for
  what has no tool.
- These three tools run only without a task, or in an "Apply" task for the
  whole project. They are refused in a "Read only" or "Suggest" task, in a task
  for a part of the project, after "Stop" until the next `task_next`, and while
  a proposal waits for the person. The Settings window, the agent panel, the
  proposal bar and "Rescan plugins" are only for the person.
  `ui_find` always works.

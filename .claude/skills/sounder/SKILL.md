---
name: sounder
description: Make music with the Sounder DAW as a user - start Sounder for an agent (`sounder --mcp`, `--console`, `--no-audio`), build a song through the MCP tools (project, tracks, instruments and presets, clips and notes, drum kits, synth patches, mix, automation), check the sound with the analysis tools (render, mix_audit, music_check, sound_check, rhythm_check and others), and render or export WAV, FLAC or MP3. Use when a task asks to make, change, mix, check or export a song or a sound in Sounder. Do not use it to change the Rust code of Sounder (read AGENTS.md for that).
---

# Sounder for agents

Sounder is a DAW with a Session view, an Arrangement view, tracks,
devices and a mixer. An agent uses it through the MCP server or the
console. An agent cannot hear: it renders the song and reads an analysis of
the sound.

Reference files:

- [references/mcp-tools.md](references/mcp-tools.md): all 85 tools with
  their arguments and answer fields.
- [references/workflow.md](references/workflow.md): a client in Python, the
  console commands for agents, the demo build scripts as worked examples,
  and the pitfalls.
- The user guide, section 17 ([docs/user-guide.md](../../../docs/user-guide.md#17-use-sounder-with-an-ai-agent)):
  the tools for users, the limits and the companion mode. The server also
  gives it as the resource `sounder://user-guide`.

## 1. Start Sounder

| Mode | Command | Use |
|------|---------|-----|
| MCP without a window | `sounder --mcp` | Standard input and output. The project starts empty. |
| MCP with the window | Settings → Agents → "Allow MCP connections" | HTTP on `http://127.0.0.1:7343/mcp` with `Authorization: Bearer <token>`. The person sees each change. |
| Console | `sounder --console` | Text commands. Type `help`. |
| Export only | `sounder song.sounder --export song.mp3` | Render and stop. No audio device. |

Flags for `--mcp`:

- `--no-audio`: open no audio output. Renders work. Playback does not make
  sound. Use it on a computer without audio, in tests and in scripts.
- `--allow-path <FOLDER>`: the agent can use the files in this folder. Give
  the flag again for more folders.

Claude Code: `claude mcp add sounder -- /path/to/sounder --mcp`. Other
agents: `{"mcpServers": {"sounder": {"command": "/path/to/sounder", "args": ["--mcp"]}}}`.

For tests and automated runs, give Sounder its own folders, so the settings
and the recent projects of the user do not change:

```sh
S=/tmp/sounder-run   # a scratch folder
HOME=$S/home XDG_DATA_HOME=$S/data XDG_CONFIG_HOME=$S/config \
XDG_CACHE_HOME=$S/cache XDG_STATE_HOME=$S/state \
PULSE_SERVER=unix:$S/no-pulse PIPEWIRE_REMOTE=$S/no-pipewire \
    target/release/sounder --mcp --no-audio --allow-path "$PWD/demo"
```

Stop Sounder by closing its standard input. If you must stop the process,
use the PID that you started. Do not use `pkill` or `killall` with a name.

## 2. Answers

Each tool answers with one JSON envelope in the text content:

```json
{"summary": "track_add: track 3", "result": {"track": 3, "group": null}, "messages": []}
```

- `summary`: one line. It is always there.
- `result`: an object. A list is in `result.items`. The tool description
  names the main fields.
- `messages`: the notices of Sounder during the call (warnings, "Sample 1
  is ready"). Read them.
- An error has `isError: true` and a text that tells the cause.

Each call that changes the project is one undo step "Agent: <tool>".
`undo` and `redo` move one call.

## 3. Units and numbers

- Tracks, scenes, clips, devices, pads and bars start at 1. Return tracks
  are `r1`, `r2`. The master is `master`.
- Note times are in beats (quarter notes) from the clip start. Automation
  point times are in beats from the song start (from the clip start for a
  slot owner `3:2` or a clip owner `3:c5`).
- Pitch 60 is C4. Drum pad 1 plays note 36, pad 2 note 37, and so on.
- Parameter values take a number in the unit of the parameter, or a text
  with the unit: `800 Hz`, `-6 dB`, `30 ms`, `Saw`. `automation_write` takes
  the same texts.

## 4. The typical flow

1. **Project**: `project_new`, then `transport` (`tempo`, `signature`,
   `metronome: false`), `scale_set` (`root`, `scale`). Save at once with
   `project_save` and a `path` in an allowed folder: the renders then go to
   `Agent/Renders` next to the project.
2. **Tracks and instruments**: `track_add` (`kind: "midi"`, `name`,
   `instrument`: `synth` (Synth v2), `classic`, `patch`, `sampler`, `drums`,
   `rack`, `external`, or a browser key such as `plugin:org.sounder.supernova`).
   With `after` the track goes next to that track, in the same group (`in_group: false`:
   after the group). Without it, the track goes to the end. The answer has its `group`.
   `browser_search` finds instruments, effects, presets, kits and samples and
   gives their keys. `device_add` with a `preset:...` key loads a preset.
   `preset_info` and `preset_preview` describe a preset before you use it.
   If the person wants to choose ("five kicks that fit this bass"), put your picks aside
   with `candidates` (`action: "add"`, `paths` or `keys`). The person compares them in the
   browser with Shift+Right. Tell the person when an item has `in_browser: false`.
   Read the text notes of the project at the start (`notes`, `action: "list"`): they have the open
   points of the person. Leave a finding that you do not fix as a note with its place
   (`action: "add"`, `text`, `bar`, `track`), for example from `mix_audit`.
   `track_preset_load` adds a full track (`browser_search` with `category:
   "tracks"`, for example "Hardcore kick" or "Breakbeat bus"), and `track_preset_save` saves one.
3. **Clips and notes**: `clip_create` (`track`, `bar`, `bars`) on the
   timeline, or `scene` for a session slot (without `bars` it gets the length
   of the scene, see `scene_set`). `notes_write` (at most 1000
   notes for each call: send more with `mode: "add"`). `notes_generate`
   and `notes_transform` make and change notes in the project scale.
   `pattern_view` shows the notes of a track as a text grid.
4. **Sound**: `params_read` and `param_set` for each device or instrument.
   `synth_patch_read` and `synth_patch_write` for the full state of a synth
   (section 5).
5. **Mix**: `track_set` (`volume_db`, `pan`, `mute`, `solo`), `device_add`
   with `effect:<kind>` (`eq`, `compressor`, `glue`, `limiter`, `reverb`,
   `delay`, `filter`, `clipper`, `saturator`, `overdrive`, `distortion`, `timeshaper`, `utility` and others. The
   keys come from `browser_search`.). Return tracks, sends, side-chains,
   groups and locators are console commands (`console` tool, see
   [references/workflow.md](references/workflow.md#console-commands-for-agents)).
   `automation_write` moves volumes and parameters over time (`shape`: ramps, a pump).
   `section_move`, `section_duplicate` and `section_delete` change the song form.
   To write the song in the Session: one scene for each part (`scene_set` with `name`, `bars`,
   `repeats`), then `scenes_to_arrangement` makes the song with locators. `section_to_scene` is the
   way back, and `launch` with `in_order: true` plays the scenes in order.
   `bounce_range` renders bars of tracks into audio, with `in_place: true` instead of their clips.
6. **Check**: `render` and the analysis tools (section 7). Change, then
   check again. Stop when the numbers do not get better.
7. **Save and export**: `project_save`. Then the `console` tool with
   `export`, for example `export mp3 320 "song.mp3"` (section 8).

## 5. Synth programming

The Sounder synths are Synth v2 (`instrument: "synth"`), Sketch, Mono,
Supernova, FM6, Workstation (`plugin:org.sounder.<name>`), MDRC
(`plugin:org.sounder.chip`) and Sounder Patch
(`instrument: "patch"` in `track_add`, or the key `instrument:patch`).

- `synth_patch_read` (`track`, or `device` for a Sounder Patch effect)
  gives the full state as JSON: `params` by names, `fx_chain` (Synth v2),
  `mods` (the Mod kit), `waves`, `fm_routing` (FM6), `route` (Synth v2),
  `sequencer` (Mono), `zones` (Workstation), `frame_tables` (MDRC), `patch`
  and `patch_params` (Sounder Patch). `only_changed: true` gives a short answer.
- `synth_patch_write` (`track`, `patch`) changes only the parts that you
  give. The read shape is also a correct write shape. Sounder checks the
  whole patch first: on an error nothing changes, and the error has a path
  (`mods.routes[1].target: No parameter`). Use `dry_run: true` to check.
  `params` can be an object: `{"Filter 1 cutoff": "800 Hz"}`.
- MDRC is the synth for chiptune, for the 8-bit part of a synthwave song, and for fast chords from
  one key. Start with a preset (`browser_search` with `mdrc` and `bass`, `lead`, `arp`, `kick`,
  `snare`, `hat`, `minor`, `major`). A preset with the tag `unison` or `mono` plays one key at a time.
- `frame_tables` of MDRC change a note 50 times in one second. A table has `steps`, `speed` (frames
  for each step), `loop` and `release` (step numbers from 1, or `null`) and `oscillators`:
  - A minor chord from one key: `{"pitch": {"steps": ["+0", "+3", "+7"], "loop": 1}}`. Without
    `loop`, the last step stays.
  - A drum: `{"wave": {"steps": ["N", "TP", "P"]}, "pitch": {"steps": ["=90", "=50", "=36"]}}`
    (`=` is a fixed key), with `Osc 1 sustain` 0.
  - A moving pulse: `{"pulse": {"steps": ["=800", "+30*50", "-30*50"], "loop": 2}}`.
  - Held keys as an arpeggio: `k1`, `k2`, `k3` with `Voice mode` `Mono`. In the tempo of the song:
    `Frame clock` `1/32` with `speed` 2 gives sixteenths.
  The user guide ("Frame tables") has all steps.
- `mod_route` adds, changes or removes one Mod kit route by names:
  `source` (`LFO 3`, `Env 4`, `Velocity`, `Macro 1`) to `target`
  (`Filter 1 cutoff`, or `route 2` for the amount of route 2), with
  `amount` (-1 to 1), `bipolar`, `curve`, `aux`. `settings` sets the source,
  for example `{"rate": 0.3, "shape": "sine"}`.
- `wavetable_make` (`track`, `osc` 1 to 3, Supernova only 1) makes a table from
  a `formula` of `x` (phase) and `y` (frame position), from `harmonics`
  (with `morph`), from a `factory` table by name, or from audio (`clip` or
  `path`). A `mod_route` to `Osc N shape` (Supernova: `Table position`)
  sweeps the frames. The project keeps the recipe of a formula or harmonic
  table, not its samples.
- Sounder Patch: the console command `patch <TRACK> load factory:<name>`
  loads a factory patch, `patch <TRACK> sample <N> <FILE>` loads a sample.
  `params_read` gives the knobs of the patch by their names.
- To make a sound like a sample: `timbre_compare` (`track`, `path`) gives
  `moves` and `try`. Run `render_variants` with the arguments of `try`, then
  `synth_patch_write` with the patch of the `closest` variant. Do it again
  until the distance does not go down.

## 6. Drum kits

- `track_add` with `instrument: "drums"` makes a drum machine. The default
  pads follow the General MIDI drum map from note 36.
- A drum note can have `pitch_offset` (-24 to 24 semitones), `pan_offset` and
  `decay_offset` (-100 to 100) in `notes_write`: they change this hit only. Other
  instruments ignore them.
- Kit files (`.sounderkit`) hold the pad settings and samples. Load one with
  the console command `kit <TRACK> <PATH>`, or with `device_add` and a
  `kit:...` key from `browser_search` (`category: "kits"`). The demo kits
  are in `demo/kits/` (`hardcore`, `industrial`, `electro`, `acoustic-ish`).
- The drum presets "Hardcore kit", "Industrial kit", "Electro kit" and
  "Acoustic-ish kit" (`presets/builtin.drums/`) load these kits.
- `device_add` with a `sample:<PATH>` key and `pad: N` puts a sample on one
  pad. `param_set` sets a pad: `Pad 1 Decay`, `Pad 1 Sustain`.
- `Pad 1 Start` and `Pad 1 End` cut the sample (0 to 1, the part between the two
  plays). `Pad 1 Pitch envelope` (-48 to 48 semitones) and `Pad 1 Pitch envelope time`
  bend the pitch at the start of a hit: for example 24 semitones and 0.08 s give a kick more punch.
- `track_set` with `pad: N` and `mute` or `solo` mutes or solos one pad.
  `project_info` lists `muted_pads` and `soloed_pads` of a track. Exports, renders,
  freezes and bounces follow them: turn them off before the final export
  (console: `padclear <TRACK>`).
- `savekit <TRACK> <PATH>` saves the drum machine as a kit file, without the mutes.
- Name drum tracks "Kick", "Snare", "Hats" or "Perc", or use a drum
  machine: the music and rhythm checks then treat them as drums.

## 7. Analysis tools

| Question | Tool |
|----------|------|
| How loud, how wide, where are the peaks, which bands? | `render` (`detail`, `views`: `spectrogram`, `loudness`, `low_end`, `stem_panel`; `stems: true` or `"leaf"`; `track` for one track) |
| Which track is not heard, and what covers it? | `mix_audit` (`not_in_mix`: the tracks that the master does not get, for example a vocoder carrier) |
| Which tracks sound in the same band at the same time? | `masking` |
| Are the notes in the key? Clashes? Bass outside the chord? Does the audio fit the notes? | `music_check` (`audio: false` reads only the notes) |
| Does the sound of a track play the written notes (octave, pitch, release)? | `sound_check` (`track`) |
| Timing, swing, punch, flams, side-chain depth of the drums? | `rhythm_check` |
| Too much repetition? Where does something new come? | `repetition_check`, `arrangement_map` |
| What changed between now and before? | `render_diff` (`undo_steps` or `bypass_device`) |
| Which of 2 to 6 values is best? | `render_variants` (`change`: `param`, `preset`, `bypass`, `volume`, `patch`) |
| How does the song compare with a reference file or a genre? | `reference_compare`, `profile_build`, `profile_compare` |
| How does a sound compare with a sample? | `timbre_compare` |
| What does an audio file contain? | `analyze_file` |

Renders use a copy of the project: the solo, the mute and the play position
do not change. A render is at most 10 minutes long. A range sounds like this part of the
full song: Sounder renders at least 4 seconds before it, or back to the start of a held note.

## 8. Render and export

- `render` writes WAV files to `Agent/Renders` next to the project (at most
  20 stay) and gives the analysis. Use it to check, not to deliver.
- Export the final file with the `console` tool:
  `export [wav|flac|mp3] [16|24|32f] [128|192|256|320|v0|v2] [44.1k|48k] [all|loop|A-B] [dither] [tail=SECONDS] [stems|session] [title=T] [artist=A] [album=B] [margin=DB] [lufs=LUFS] [tp=DBTP] <PATH>`.
  The answer comes when the file is done. Put a path with spaces in quotes.
  A relative path is in the project folder.
- MP3: the answer gives the loudness and the true peak of the decoded MP3.
  If the encoder put the true peak over the limiter ceiling, the answer has
  a warning with a `margin=` value. Export again with that margin.
- Loudness: `lufs=-9 tp=-1` brings the mix to -9 LUFS with one gain, and the
  true peak limit wins. The answer tells how many dB are missing. Then put a
  `clipper` or a `limiter` on the master and export again. Do not use it with
  `margin=`.
- WAV and FLAC use the sample rate of the engine. The words `44.1k` and
  `48k` are for MP3 only.
- `exportsong <PATH>` writes the MIDI of the arrangement. `exportmidi`
  writes one clip.
- Without MCP: `sounder song.sounder --export song.mp3 --bitrate 320 --lufs -9 --true-peak -1`.

## 9. Worked examples

Three demo songs were made from nothing through MCP. Read their scripts
before a big task:

- `demo/jcore/build_jcore.py`: "Neon Sakura Overdrive", J-Core, 180 BPM,
  128 bars. Drum machines with kits, Synth v2 wavetable bass, Supernova,
  FM6, Mono arp, Workstation piano, a granular Sounder Patch, returns,
  side-chains, a drum bus and automation. Notes: `demo/jcore/NOTES.md`.
- `demo/tbm/build_v4.py`: "Dead Signal" v4, industrial techno, 140 BPM,
  104 bars. A Morse signal with MDRC, a vocoder, a rumble return, a broken
  beat. Notes: `demo/tbm/NOTES_v4.md`.
- `demo/synthwave/build.py`: "Cartridge Sunset", synthwave with a chiptune
  part, 108 BPM, 96 bars. MDRC with frame tables, a vocoder with a carrier
  track, Time Shaper, groups, automation of the loudness. The script has one
  module for each subject. Notes: `demo/synthwave/NOTES.md`.
- `demo/<song>/mcp.py`: a small MCP client over standard input and output.

Run a script from the repository root after `cargo build --release`:
`python3 demo/jcore/build_jcore.py`. It starts Sounder with its own HOME
in `demo/jcore/.mcp-run/` and `--no-audio`.

## 10. Pitfalls

The full list is in [references/workflow.md](references/workflow.md#pitfalls).
The most frequent:

1. A path outside the project folder, the data folder and the allowed
   folders is refused. A path with `..` is refused.
2. A preset for another instrument goes to a **new track**. The answer
   (`preset`, `note`) names it. Use that track number after the call.
3. Synth presets can be much quieter than the drums. Check with
   `render` and `stems`, and put a `utility` with `Gain` first in the chain.
4. A track with volume automation does not follow `track_set` volume:
   change the points with `automation_write`.
5. `render_variants` with `change: "volume"` takes fader levels (`-6 dB`).
   For a change from the current level write `-3 dB change`.
6. LUFS of a one-shot (shorter than 0.4 s) is not useful: read
   `momentary_max_lufs` and the peak.
7. With the window, the person can play. While the person plays or records,
   the transport and launch tools answer "The person plays or records
   now": wait or ask.
8. The Session grid and the arrangement do not play together. `launch` makes the
   arrangement silent on all tracks, and the grid does not read the automation and
   the tempo points of the song. `transport` with `action: play` plays the
   arrangement again. `source` in `project_info` tells which one plays. Renders
   always use the arrangement.

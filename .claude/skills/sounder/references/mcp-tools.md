# Sounder MCP tools

This list comes from `src/mcp/tools.snapshot.json` (85 tools). An argument with `*` is required.
The full description and the schema of each tool come from the server (`tools/list`).
Numbers of tracks, scenes, clips, devices and bars start at 1.

## Project and undo

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `project_info` | - | Give the project as JSON: the `source` that plays (`arrangement` or `session`), tempo, time signature, loop, scale, tracks with their devices, slots and timeline clips, scenes, return tracks, the open control surfaces, the file and the undo history. | `source`, `tempo`, `time_signature`, `loop`, `scale`, `tracks` (list with `kind` midi, audio or group, `devices`, `slots`, `clips`), `sections` (list of `section`, `name`, `start_beat`, `end_beat`), `scenes`, `returns`, `rendering`, `undo`. |
| `project_new` | - | Start a new empty project. The old project closes without a save. | a `summary` text only (`result` is empty). |
| `project_open` | `path`* | Open a project file (`.sounder`). | the fields of `project_info`. |
| `project_save` | `path` | Save the project. A new project without a path goes into the agent folder of Sounder. | `saved` (the path). |
| `project_pack` | `path`*, `skip_missing` | Write the project and all its audio files into one ZIP file, to send it to another person or to keep it. Never replaces a file. The plugins of other makers are not in it: tell the user their names. | `packed` (the path), `bytes`, `files`, `missing_files`, `plugins`, `plugins_with_paths`, `warnings`. |
| `project_unpack` | `path`*, `folder` | Make a new project folder from a packed project. Then call `project_open` with `project`. | `project`, `files`, `missing_files`, `plugins`. |
| `versions_list` | `path` | List the versions of the open project, or of another project file, the newest first. Sounder writes them at a save, at a close, while a person works and before a large step. | `items` (list of `version`, `time`, `reason`, `name`, `project`, `bytes`, `tracks`, `tempo`, `saved`). |
| `version_open` | `version`*, `path` | Open a version as a copy: a project without a file. | `project`, `missing_files`. |
| `undo` | - | Undo the last change. A tool call is one undo step. | a `summary` text only (`result` is empty). |
| `redo` | - | Do the last undone change again. | a `summary` text only (`result` is empty). |

## Transport, scenes and scale

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `transport` | `action`, `bar`, `loop_bars`, `loop_enabled`, `loop_start_bar`, `metronome`, `signature`, `tempo` | Play or stop, and set the tempo, the time signature, the position, the loop and the metronome. | a `summary` text only (`result` is empty). |
| `scene_set` | `bars`, `name`, `repeats`, `scene`*, `signature`, `tempo` | Change a scene: its name, its length in bars, its repeats, and the tempo and the time signature that its launch sets. | `scene`, `name`, `tempo`, `signature`, `bars`, `bars_auto`, `repeats`. |
| `scale_set` | `root`, `scale` | Set the project scale (root and scale) or remove it. The scale tools and generators use it. | a `summary` text only (`result` is empty). |
| `launch` | `in_order`, `scene`, `track` | Launch a scene, or the slot of one track in a scene, in the Session view, or play the scenes in order (`in_order`). The arrangement is silent then on all tracks, until `transport` with `action: play`. | a `summary` text only (`result` is empty). |
| `stop_clips` | `track` | Stop the session clips of one track or of all tracks. The tracks are silent then. | a `summary` text only (`result` is empty). |

## Tracks

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `track_add` | `after`, `in_group`, `instrument`, `kind`*, `name` | Add an audio or MIDI track at the end, or next to the track `after` in its group. Gives the track number and its group. | `track` (the number), `group` (the number of its group track, or null). |
| `track_remove` | `track`* | Remove a track with its clips and devices. | a `summary` text only (`result` is empty). |
| `track_set` | `arm`, `mute`, `name`, `pad`, `pan`, `solo`, `track`*, `volume_db` | Change the name, mute, solo, arm, volume or pan of a track, or the mute and solo of a drum pad (`pad`). | a `summary` text only (`result` is empty). |
| `track_input` | `midi_from_track`, `monitor`, `resample_master`, `track`* | Set when a track plays its input (monitor), let an armed audio track record the master output (resampling), or let a MIDI track play the notes of another MIDI track. | a `summary` text only (`result` is empty). |
| `track_freeze` | `track`* | Freeze a MIDI track to audio: the instrument and its effects render, the track becomes an audio track, and each MIDI clip becomes an audio clip at the same start (the clip and the tail of its sound, no silence). | a `summary` text only (`result` is empty). |
| `freeze_all` | - | Freeze each MIDI track to audio like `track_freeze`, with renders at the same time, as one undo step. | a `summary` text only (`result` is empty). |
| `track_unfreeze` | `track`* | Give a frozen track its instrument, effects and MIDI clips back. | a `summary` text only (`result` is empty). |
| `track_flatten` | `track`* | Convert a track to audio for good, like `track_freeze` but with no way back to MIDI. | a `summary` text only (`result` is empty). |
| `track_bounce` | `track`* | Render a track after its effects to a new audio track after it and mute the track. | a `summary` text only (`result` is empty). |
| `bounce_range` | `in_place`, `range`*, `tail`, `tracks`* | Render a range of tracks after their effects, before the fader, to an audio track below each track with the same fader, pan and sends, as one undo step. `in_place` removes the clips of the range from the source, so the song sounds the same. | a `summary` text only (`result` is empty). |
| `track_preset_save` | `name`*, `track`* | Save a track as a preset for other projects: the instrument, the devices, the color, the volume, the pan, the sends and the routing, without clips and automation. | `key` (the browser key). |
| `track_preset_load` | `after`, `key`* | Add the track of a track preset, factory or user. Sends and routing go to the tracks with the same names. `messages` tells what this project does not have. | `track` (the number), `group` (the number of its group track, or null). |

## Clips and notes

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `clip_create` | `bar`, `bars`, `name`, `scene`, `track`* | Make an empty MIDI clip in a session slot (`scene`) or on the timeline (`bar`). | `clip` (a timeline clip), or `track` and `scene` (a slot). |
| `notes_read` | `clip`, `scene`, `track` | Give the notes of a MIDI clip: index, pitch, note name, start and length in beats, velocity, chance, muted, and `pitch_offset`, `pan_offset`, `decay_offset` of drum hits. | `clip`, `length_beats`, `looped`, `loop_start_beat`, `notes` (list of `start`, `length`, `pitch`, `velocity`), `grid`. |
| `notes_write` | `clip`, `indices`, `mode`, `notes`, `scene`, `track` | Replace, add or remove notes of a MIDI clip. Times are in beats from the clip start. | `clip`, `notes` (the count). |
| `notes_transform` | `clip`, `indices`, `scene`, `track`, `transform`* | Change the notes of a MIDI clip, all or the given indices: transpose in the scale, invert, reverse, stretch, humanize, strum, arpeggiate, chop, join, velocity ramp or spread, length, mute, chance, velocity range, drum offset (pitch, pan, decay). | `tool`, `changed` (list of notes). |
| `notes_generate` | `add`, `clip`, `from_beat`, `generate`*, `scene`, `to_beat`, `track` | Fill a MIDI clip, or a range of it, with new notes: a Euclidean rhythm, chords or a melody in the project scale, or a bass line from the chords of another clip. | `generator`, `new_notes` (list of notes). |
| `pattern_view` | `range`, `step`, `track`* | Give the notes of one MIDI track as a text grid: one row for each pitch (drum pads by name), one column for each step, a digit 1 to 9 for a note start with its velocity, `-` for a held note, `.` for silence, `\|` at each bar. | `track`, `name`, `range`, `first_bar`, `step`, `grid`, `legend`. |
| `clip_groove` | `clip`, `groove`, `scene`, `timing_percent`, `track`, `velocity_percent` | Play a MIDI clip with a groove of the groove pool, or remove its groove. | a `summary` text only (`result` is empty). |
| `clip_warp` | `bars`, `bpm`, `clip`, `mode`, `quantize`, `scene`, `strength`, `track`, `warp` | Let an audio clip (a timeline clip or a session slot) follow the project tempo: turn warp on or off, set the original tempo of the audio or the length in bars, and the warp mode. | `warp_bpm`, `quantized_hits`. |
| `clip_stretch` | `clip`*, `factor`* | Stretch a timeline clip with its content: the notes, the clip envelopes and the loop of a MIDI clip, or the warp of an audio clip. An audio clip without warp gets warp. The start stays. | `clip`, `start_beat`, `end_beat`, `warp_bpm`, `warp_turned_on`. |
| `section_move` | `before`, `section`* | Move a section of the song before another section (without `before`: to the end). A section goes from its locator to the next locator, the last one to the end of the song. Its clips, take lanes, automation, tempo points, time signatures and locators on all tracks move with it. | `sections` (list of `section`, `name`, `start_beat`, `end_beat`). |
| `section_duplicate` | `before`, `section`* | Put a copy of a section of the song after it, or before another section. The later sections move later. | `sections`. |
| `section_delete` | `section`* | Delete a section of the song with its time on all tracks. The later sections move earlier. | `sections`. |
| `scenes_to_arrangement` | `bar`, `replace`, `scenes`, `tracks` | Make the song from the scenes: copy them one after the other into the arrangement, each with its repeats, a locator, its tempo and its time signature. Or copy only the clips of some tracks. | `text`, `start_beat`, `end_beat`, `clips` (list of `clip`, `track`, `start_beat`, `end_beat`), `sections`, `copy` (with `replace`: the version from before for `version_open`, or null). |
| `section_to_scene` | `section`* | Make a new scene from a section of the song, with one clip for each track. The arrangement does not change. | `text`, `scene`, `name`, `tempo`, `signature`, `bars`, `bars_auto`, `repeats`. |
| `sampler_warp` | `bpm`, `mode`, `on`, `sample`, `track`* | Make a sampler sample follow the project tempo with its pitch (warp), or play at its own speed. | `track`, `sample`, `warp` (`bpm`, `mode`). |

## Browser, devices and parameters

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `browser_search` | `category`, `limit`, `query` | Find instruments, effects, plugins, presets, track presets, kits and samples. | `items` (list of `key`, `name`, `category`). |
| `candidates` | `action`*, `keys`, `paths` | Show or change the candidates (`list`, `add`, `remove`, `clear`): at most 32 browser items that wait for a choice of the person. No undo step. | `items` (list of `key`, `name`, `in_browser`), `limit`. |
| `notes` | `action`*, `bar`, `note`, `text`, `track` | Show or change the text notes of the project (`list`, `add`, `done`, `remove`): at most 200 ideas and open points of the person and of agents, not MIDI notes. No undo step, and an undo changes no note. An open note of the person cannot be removed. | `items` (list of `note`, `text`, `done`, `bar`, `track`, `by_agent`), `added`, `last_edits`. |
| `device_add` | `channel`, `key`*, `pad`, `position`, `replace_device`, `scene`, `track` | Add a browser item: an instrument, an effect, a preset, a kit or a sample, to a track, a return track, the master, a slot or a drum pad. | `new_devices` (list of `device`, `name`), `new_tracks`, `preset`, `note`. |
| `device_remove` | `bypass`, `device`* | Remove a device. | a `summary` text only (`result` is empty). |
| `device_bypass` | `bypass`, `device`* | Turn the bypass of a device on or off. | a `summary` text only (`result` is empty). |
| `params_read` | `device`, `track` | Give the parameters of a device or of the instrument of a track: number, name, value, text with unit, range and steps. `idle` tells why a parameter does nothing now (a band of a Distortion or a point of an EQ that is not there). | `items` (list of `param`, `name`, `value`, `text`, `idle`). |
| `param_set` | `device`, `param`*, `track`, `value`* | Set a parameter of a device or of the instrument of a track, by name or number, with a number or a text with the unit. | `param`, `name`, `value`, `text`, `idle`. |
| `chain_instrument` | `chain`*, `instrument`*, `track`* | Set the instrument of a chain of an instrument rack: a built-in synth, the sampler, a plugin, or none. | a `summary` text only (`result` is empty). |
| `plugin_restart` | `defaults`, `device`, `track` | Start a crashed plugin process again, with the last state or with the default values. | a `summary` text only (`result` is empty). |
| `modulation_set` | `amount`, `bipolar`, `device`*, `target`* | Make a parameter a target of a modulator, change its amount, or remove it. | a `summary` text only (`result` is empty). |
| `preset_info` | `preset`* | Give the facts of a preset without a render: the device, the tags, a description of the sound or the effect, and for built-in devices the parameters that differ from the defaults. | `name`, `device`, `factory`, `description`, `tags`, `changed` (list), `changed_count`. |
| `preset_preview` | `chord`, `length_beats`, `note`, `preset`* | Render one note (or a chord) of an instrument preset in a project of its own and describe the sound in numbers and words: loudness, brightness (spectral centroid), tonal or noisy (flatness), attack, sustain, length of the tail, the pitch that sounds, pitch movement and stereo width. | `preset`, `device`, `description`, `tags`, `file`, `played`, `silent`, `sound`. |

## Synth programming

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `synth_patch_read` | `device`, `only_changed`, `samples`, `track` | Give the full state of a synth as JSON: Synth v2, Supernova, Mono, MDRC, Sketch, FM6, Workstation or Sounder Patch (`track`), or a Sounder Patch effect (`device`). | `synth`, `track` or `device`, `params` (list of `param`, `name`, `section`, `value`, `text`, `unit`), `fx_chain` (list of `fx`, `on`, `params`), `mods` (`routes` (list of `source`, `target`, `amount`, `bipolar`, `curve`, `aux`, `on`, `text`), `lfos`, `envelopes`, `lanes`, `follower`), `kit`, `waves` (`oscillators`: list of `osc`, `table`, `remap`), `fm_routing` (`routing`, `algorithm`, `links`, `outputs`), `route` (`links`, `responses`), `sequencer` (`on`, `hold`, `lane`, `length`, `sync`, `retrigger`, `steps`: list of `note`, `gate`, `velocity`, `slide`, `accent`), `zones` (list of `zone`, `name`, `file`, `root`, `keys`, `velocities`, `tune`, `gain`, `loop`, `group`, `embedded_seconds`), `frame_tables` (`wave`, `pitch`, `pulse`, `cutoff`: each with `steps`, `speed`, `loop`, `release`, `oscillators`), `patch`, `patch_params`, `patch_errors`, `patch_warnings`. |
| `synth_patch_write` | `device`, `dry_run`, `patch`*, `track` | Change the state of a synth with a JSON patch of the shape of `synth_patch_read`: the given parts and parameters change, the others stay. | `changes` (list of texts), `dry_run`. |
| `mod_route` | `action`, `amount`, `aux`, `bipolar`, `curve`, `on`, `route`, `settings`, `source`, `target`, `track`* | Add, change or remove one modulation route of the Mod kit of a Synth v2, Supernova, Mono, MDRC, FM6 or Workstation by names: a source ("LFO 3", "Env 4", "Velocity", "Macro 1") to a target parameter ("Filter 1 cutoff") or the amount of another route ("route 2"), with the amount, bipolar, curve and aux. | `route` (the number), `routes` (list of texts), `mods`. |
| `wavetable_make` | `clip`, `cut`, `factory`, `formula`, `frame_size`, `frames`, `harmonics`, `morph`, `name`, `osc`*, `path`, `seconds`, `start_seconds`, `track`* | Make a wavetable on oscillator 1, 2 or 3 of a Synth v2 (or the wavetable oscillator of a Supernova: oscillator 1) and make the oscillator play it: from a formula of x (phase) and y (frame position), from harmonic levels (one list for each frame, or key frames with a spectral or crossfade morph), from a factory table by name, or from audio (an audio clip of the project or a part of it, or a file in an allowed folder). | `osc`, `table` (`name`, `factory`, `frames`), `wave`. |

## Automation

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `automation_read` | `owner`*, `points`, `replace`, `shape`, `target`* | Give the target name, its value without automation (the fader or the knob) and the points of an automation lane in beats. | `target`, `value`, `value_text`, `points` (list of `beat`, `value`). |
| `automation_write` | `owner`*, `points`, `replace`, `shape`, `target`* | Add points to an automation lane, or replace its points. `shape` (`kind`, `from`, `to`, `cycle`, `low`, `high`) writes a ramp, saw, triangle, sine, square or pump (side-chain pumping) into a beat range as normal points. | `target`, `value`, `value_text`, `points`. |

## Render and analysis

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `render` | `content`, `detail`, `image_height`, `image_width`, `images`, `range`, `stems`, `tail_seconds`, `track`, `views` | Render the project to WAV files in the agent folder of the project and analyze them. | `seconds`, `files` (list of `file`, `analysis`), `stems` (list of `name`, `kind`, `group`, `file`, `loudness_lufs`, `rms_dbfs`, `peak_dbfs`, `share_percent`, `under_100hz_percent`, `note`, `bands`), `stems_table`, `stems_note`, `detail`, `pictures` (list of `name`, `file`). |
| `analyze_file` | `detail`, `image_height`, `image_width`, `images`, `path`*, `start_bar`, `views` | Analyze an audio file like `render` does, with the same `detail`, `images` and `views` options (no `stem_panel`). | `file`, `analysis` (`peak_dbfs`, `rms_dbfs`, `loudness_lufs`, `momentary_max_lufs`, `loudness_note`, `true_peak_dbtp`, `bands`, `under_100hz_percent`, `tempo_bpm`, `tempo_candidates`, `pitch_note`), `detail`, `pictures`. |
| `render_diff` | `bypass_device`, `image`, `image_height`, `image_width`, `range`, `tail_seconds`, `undo_steps` | Render a range now and in a second state, and give the difference: loudness, true peak, peak, RMS, the 7 bands and the 31 third-octave bands in dB (now minus the other state), with a PNG picture of the difference spectrogram (orange: louder now, blue: quieter now, with a dB scale). | `range`, `compared`, `now`, `other`, `difference`, `pictures`. |
| `render_variants` | `change`*, `device`, `image_height`, `image_width`, `images`, `param`, `range`, `reference`, `tail_seconds`, `track`, `values` | Compare 2 to 6 tries of one change in one call, without a change of the project: a parameter value (`change: "param"`, for example 3 cutoff values), a preset, a device on or bypassed, a track volume (a fader level such as `-6 dB`, or a change such as `-3 dB change`), or a synth patch (`change: "patch"`, `values` are patches of `synth_patch_write`, for example the `patch` of each move of `timbre_compare`). | `range`, `change`, `now`, `variants` (list of `variant`, `label`, `loudness_lufs`, `true_peak_dbtp`, `peak_dbfs`, `bands_db`, `track_audible_percent`, `track_mark`, `track_drowns_in`, `vs_now`, `reference_distance`), `closest`, `table`, `note`, `pictures`. |
| `mix_audit` | `range`, `track` | Tell for each track (also inside a group) if it is heard in the mix: its audible share (its loudness in the mix against its loudness alone, from a partial loudness model in critical bands), a mark (not heard, low, good, too loud), the band where it drowns and the track that covers it there, and a ranking of the most masked parts. | `range`, `parts` (list of `part`, `group`, `audible_percent`, `mark`, `loudness_share_percent`, `drowns_in`, `masked_by`, `text`), `not_in_mix` (list of `part`, `reason`), `ranking`, `table`, `note`. |
| `masking` | `kick_track`, `range` | Render each track alone and find the parts that sound in the same frequency band at the same time (they mask each other), with the overlap and the level difference, and check the side-chain: how much each part ducks on the kick. | `range`, `pairs` (list of `parts`, `band`, `overlap_percent`, `level_difference_db`, `text`), `shares`, `kick`, `ducking`. |
| `rhythm_check` | `range`, `tracks` | Render each drum part alone and check the groove: the timing of the hits against the 1/16 grid (mean and spread in ms: "the beat drags"), the swing, the punch of the hits (the first 30 ms against the body, the crest factor, the attack time: "the snare has no punch"), flams (two notes or two parts under 15 ms apart; parts whose notes start together are a layer, not a flam; a written 1/32 note or roll counts from its note), and the side-chain depth of each ducked track in each bar. | `range`, `beat` (`mean_ms`, `spread_ms`, `text`), `parts` (list of `part`, `hits`, `fx_hits`, `off_grid_hits`, `mean_ms`, `spread_ms`, `swing_percent`, `timing`, `punch_db`, `crest_db`, `attack_ms`, `punch`, `worst_hits`, `text`), `flams` (list of `parts`, `count`, `gap_ms`, `at`, `text`), `sidechain` (list of `part`, `source`, `depth_db`, `bars`, `text`), `table`, `note`. |
| `repetition_check` | `image`, `image_width`, `range` | Render the mix and find the bars that repeat (audio and MIDI similarity: "bars 41-56 repeat every 2 bars at 87 %"), the longest stretch without a change (no part comes in or stops, no new note pattern, no automation: "nothing changes for 16 bars"), the moments that bring something new, and the novelty of each bar, as a table and a PNG picture with the columns of the song map. | `range`, `repeats` (list of `first_bar`, `last_bar`, `period_bars`, `similarity_percent`, `text`), `longest_stretch`, `long_stretches`, `moments` (list of `bar`, `section`, `novelty_percent`, `what`), `novelty` (list of `bar`, `percent`), `table`, `note`, `pictures`. |
| `arrangement_map` | `image`, `image_width`, `range` | Give the map of the song: for each bar the section (locator), the loudness, the transients, the punch of the hits, the novelty (see `rhythm_check` and `repetition_check`), the MIDI notes and the tracks that play, as a table and as a PNG picture with a row for each track. | `range`, `bars` (list of `bar`, `section`, `loudness_lufs`, `transients`, `punch_db`, `novelty_percent`, `notes`, `tracks`), `table`, `note`, `pictures`. |
| `music_check` | `audio`, `range` | Check the MIDI parts of a range like a musician reads a score: the chord of each bar, the key that the notes fit, the notes out of the scale, clashes between two parts (minor second, minor ninth, a tritone outside the chord), bass notes on a beat that are not in the chord, two parts on the same pitch (masking), the range of each part and the notes in each bar. | `key` (`name`, `correlation`, `best_fit`), `scale`, `clashes`, `out_of_scale`, `bass_outside_chord`, `unisons`, `ranges`, `bars`, `table`, `notices`, `unpitched_parts`, `audio` (`key`, `compared_bars`, `differing_bars`, `differences` (list of `bar`, `midi`, `audio`, `text`), `parts` (list of `part`, `fit_percent`, `shift_semitones`, `text`), `bars` (list of `bar`, `midi`, `audio`, `agree`), `table`). |
| `sound_check` | `range`, `track`* | Render one MIDI track alone and compare its sound with its notes: notes that sound in another octave, notes off pitch, a pitch that moves in a note (glide, pitch envelope), releases that fill the rest before the next note, drum notes that give no sound. | `track`, `range`, `checked`, `findings`, `notes`, `octave_errors`, `off_pitch`, `moving_pitch`, `long_releases`, `formant_notes`, `unclear_notes`, `drums`, `notices`. |
| `reference_compare` | `image`, `image_height`, `image_width`, `path`*, `range` | Compare the project with a reference track (an audio file of the user in an allowed folder): loudness, loudness range, true peak, tempo, key, stereo width and the tone balance in third octaves without the loudness, with a PNG picture of both tone curves. | `reference`, `project`, `difference` (`loudness_lu`, `bands_db`, `third_octaves_db`, `stereo`), `pictures`. |
| `timbre_compare` | `image`, `image_height`, `image_width`, `length_beats`, `note`, `path`*, `preset`, `range`, `track` | Compare the sound of a track (its render alone) or of an instrument preset (one note) with a reference sample in an allowed folder: brightness (spectral centroid), attack (rise time of the notes), noise (spectral flatness), stereo width, the spectral envelope (MFCC distance, loudness-free) and the tone balance in third octaves, in words ("Lead sync is darker and softer than the reference") with the parameters of the track or the preset that most likely close the gap (filter cutoff, drive, attack, noise, unison), and a PNG picture of both tone curves. | `subject` and `reference` (each `name`, `centroid_hz`, `attack_ms`, `flatness`, `width_percent`, `pitch`, `loudness_lufs`), `difference` (`brightness_percent`, `attack_ms`, `flatness`, `width_percent`, `mfcc_distance`, `bands_db`), `words`, `suggestions` (list of `param`, `device`, `track`, `now`, `direction`, `reason`), `moves` (list of `what`, `reason`, `tool`, `args`, `patch`), `try` (a `render_variants` call), `pictures`. |
| `profile_build` | `folder`, `name`*, `paths` | Make a genre profile from 3 to 10 reference tracks of the user (audio files in allowed folders, at most 256 MB each): for each section (intro, drop, break, outro, found from the loudness of the bars) the loudness, the loudness range, the share of the length, the tone balance in third octaves and 7 bands, the stereo width in 3 bands, the punch of the hits and the events per second, and for the whole tracks the tempo, loudness, loudness range and true peak, each as the mean, the lowest and the highest value of the references. | `profile`, `file`, `bytes`, `references` (list of `file`, `seconds`, `tempo_bpm`, `loudness_lufs`, `sections`), `table`. |
| `profile_compare` | `image`, `image_width`, `profile`*, `range` | Render the song and compare it with a profile of `profile_build`, section by section (intro, drop, break, outro, found in the same way from the loudness of the bars): the values outside the range of the references, the biggest difference first, each with a text ("Drop: quieter by 2.3 LU") and a hint, and a PNG picture of the loudness of each bar against the range of each section and of the tone curves of each section (the references: grey mean and range, the song: orange). | `profile`, `references`, `range`, `song` (`seconds`, `tempo_bpm`, `loudness_lufs`, `sections` (list of `kind`, `bars`, `from_seconds`, `to_seconds`, `locators`)), `differences` (list of `section`, `measure`, `song`, `references_mean`, `references_min`, `references_max`, `difference`, `unit`, `text`, `hint`), `table`, `note`, `pictures`. |

## Window only

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `screenshot` | `view` | Give a PNG picture of the Sounder window. Only when Sounder runs with its window. | empty: the picture follows the text. |
| `ui_find` | `label` | Find widgets of the Sounder window by their label: gives the label, the kind, the place (x, y, width, height in points) and if the widget is enabled. | `count`, `widgets` (list of `label`, `role`, `x`, `y`, `width`, `height`, `enabled`). |
| `ui_click` | `button`, `double`, `modifiers`, `target`* | Click a widget of the window (by its label) or a point, like a person with the mouse. | a `summary` text only (`result` is empty). |
| `ui_drag` | `from`*, `modifiers`, `to`* | Drag with the mouse from one widget or point of the window to another, for example a browser item to a track. | a `summary` text only (`result` is empty). |
| `ui_key` | `key`, `text` | Press a key with its modifiers in the window, or type a text into the focused field. | a `summary` text only (`result` is empty). |

## Companion mode (window only)

The person writes a task in the agent panel. The scope is the whole project:
the text names the track, the clip or the file.

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `task_next` | `wait_seconds` | Companion mode: take the next task that the person asks in the Sounder window ("Ask the agent"). | `task`, `text`, `level`, `scope`, `template` (`task` is null without a task). |
| `context_read` | `task` | Companion mode: give the context of a task: the thing the person asked about (a track, a clip, a device, a time range, a file or the master), the scope, the tracks of the scope, and the tempo, the key and the master loudness at the ask and now. | `tracks` (the tracks of the scope), `now` (the live values). |
| `task_progress` | `task`*, `text`* | Companion mode: show one progress line of a task to the person in the agent panel. | a `summary` text only (`result` is empty). |
| `task_done` | `numbers`, `pictures`, `report`*, `task`* | Companion mode: end a task with a report for the person (text, numbers before and after, pictures of the agent folder). | a `summary` text only (`result` is empty). |
| `proposal_begin` | `task`* | Companion mode: open a proposal for a suggest task before the first edit. | a `summary` text only (`result` is empty). |
| `proposal_commit` | `task`* | Companion mode: a suggest task cannot commit its proposal: the person keeps or throws it away. | a `summary` text only (`result` is empty). |
| `proposal_drop` | `task`* | Companion mode: throw away your own proposal of a running suggest task: the project is as before it. | a `summary` text only (`result` is empty). |

## Console

| Tool | Arguments | Function | `result` |
|------|-----------|----------|----------|
| `console` | `line`* | Run one console command of Sounder (see the resource sounder://console-help). | the text of the console in `summary`. |

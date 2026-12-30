# MCP server

Sounder has a Model Context Protocol (MCP) server for AI agents. An agent
uses the same functions as the window and the console: it makes projects,
writes notes, sets the sound, mixes, renders and reads an analysis of the
sound.

- For users: [Use Sounder with an AI agent](user-guide.md#17-use-sounder-with-an-ai-agent)
  in the user guide tells how to connect an agent, the list of tools, the
  limits and the companion mode.
- For agents: the skill [`.claude/skills/sounder/SKILL.md`](../.claude/skills/sounder/SKILL.md)
  tells an agent how to make music with Sounder through MCP and the console.
- For developers: this file tells how the server works inside. The rules
  for changes of the agent interface are in [AGENTS.md](../AGENTS.md).

## Modes

| Mode | Start | Transport |
|------|-------|-----------|
| Without a window | `sounder --mcp` (add `--no-audio` for no audio output, `--allow-path <FOLDER>` for more folders) | Standard input and output |
| With the window | Settings → Agents → "Allow MCP connections" | HTTP on `127.0.0.1` with a bearer token |
| Console | `sounder --console` | Text commands on standard input. The MCP tool `console` runs the same commands. |

The tool schemas are in [`src/mcp/tools.snapshot.json`](../src/mcp/tools.snapshot.json).

## One tool call, step by step

This section shows a real session. The client `example-agent` works on the demo song
"Neon Sakura Overdrive" through the HTTP server of the window. The tool for the pictures runs the
session again each time (see [development.md](development.md#pictures-of-the-documentation)).

```mermaid
sequenceDiagram
    participant C as Client (agent)
    participant S as Server thread (rmcp, Tokio)
    participant A as Controller thread (Agent)
    participant P as Project and engine
    C->>S: POST /mcp, tools/call with the token
    S->>S: Check the token, the host and the input types
    S->>A: mcp::Call through a channel
    A->>A: Check the paths, the task level and the scope
    A->>P: The same controller functions as the window
    P-->>A: The steps of the call
    A->>P: squash_history: one undo step "Agent: device_add"
    A-->>S: Answer through a oneshot channel
    S-->>C: Envelope: summary, result, messages
```

1. The client sends the tool name and the arguments:

   ```json
   {
     "jsonrpc": "2.0",
     "id": 6,
     "method": "tools/call",
     "params": {
       "name": "device_add",
       "arguments": { "track": 6, "key": "effect:eq", "position": 1 }
     }
   }
   ```

2. The server thread checks the request. It sends the call to the controller thread and
   waits.
3. The controller thread puts the EQ on the track, in the same way as a click in the
   browser. The call becomes one undo step.
4. The text of the answer is the envelope:

   ```json
   {
     "summary": "device_add: new_devices: 1 items, new_tracks: 0 items",
     "result": {
       "new_devices": [{ "channel": "6", "device": 52, "name": "EQ" }],
       "new_tracks": []
     },
     "messages": []
   }
   ```

`messages` tells the agent about side effects. The volume of the bass has automation, so
`track_set {"track": 6, "volume_db": -4.0}` gives this answer:

```json
{
  "summary": "Done.",
  "result": {},
  "messages": ["The automation of Volume on track 6 is off now. Use \"Re-enable automation\" to turn it on."]
}
```

### What the person sees

![The Agents tab of the settings](images/mcp-settings.png)

*Settings → Agents turns the server on. The window does not show the token.*

![The agent panel with the list of calls](images/mcp-agent-panel.png)

*The agent panel after the first six calls. Each call that changed the project has "Undo to here". The
calls that only read or render have no such button.*

![The window with the proposal of an agent](images/mcp-proposal.png)

*A task with the level "Suggest". The person asked for a brighter saw layer. The agent sent
`synth_patch_write {"track": 9, "patch": {"params": {"Filter 1 cutoff": "9 kHz"}}}`, and the answer was
"Filter 1 cutoff 4.50 kHz → 9.00 kHz". The bar at the top compares A and B, keeps the proposal or throws it away.*

### What the agent gets

An agent cannot hear the song. The analysis tools give numbers and pictures. These are the
unchanged pictures of the answers in the same session: `render` with the views of bars 33 to 40, and
`arrangement_map` for the full song.

| ![The spectrogram of bars 33 to 40](images/mcp-spectrogram.png) | ![The loudness of bars 33 to 40](images/mcp-loudness.png) |
|---|---|
| *`spectrogram`: the frequencies over the bars.* | *`loudness`: the level over the bars.* |

| ![The low frequencies with note names](images/mcp-low-end.png) | ![One spectrogram strip for each stem](images/mcp-stem-panel.png) |
|---|---|
| *`low_end`: 20 to 300 Hz with the note names.* | *`stem_panel`: one strip for each stem.* |

![The song map with the sections and the tracks](images/mcp-song-map.png)

*`arrangement_map`: the form of the full song.*

The numbers come as text. For example, `mix_audit` gave this summary for bars 33 to 40: "Bass
is heard well (47.8 %). It loses the most in 2-4 kHz under Hook."

## How the server works

The module `src/mcp` is an MCP server with `rmcp` (Apache-2.0, the official
Rust SDK). HTTP uses `hyper` and `hyper-util` (MIT) on a Tokio runtime.

1. The server runs on its own thread with a current-thread Tokio runtime:
   `mcp::stdio` (`--mcp`) or `mcp::server::HttpServer` (the window). It never
   touches the project. `SounderServer` sends each tool call as an
   `mcp::Call` through a channel to the thread that owns the `Controller`,
   and waits for the answer on a `oneshot` channel.
2. `mcp::agent::Agent::handle` runs on the controller thread: each frame of
   the window (`gui::agents`), or a 20 ms loop in `--mcp`. The tools make the
   same controller calls as the window and the console. `console` parses a
   console line and runs `ConsoleCommand::run`. After a call,
   `Controller::squash_history` makes one undo step "Agent: <tool>" from all
   steps of the call. Each answer has one envelope (`mcp::envelope`):
   `{"summary", "result", "messages"}`. The summary is always there. A list
   goes into `result.items`, a text into the summary. The server puts the
   envelope on the answers of the window and of `task_next` too, and writes
   the keys in this order (`mcp::envelope_text`). The tool descriptions name
   the main fields of `result` (`Tool::answer`).
   The table of the tools is in `mcp::tools`: one module for each subject has
   the entries, the input types and the code. An entry (`tools::table::Tool`)
   has the name, the texts, the input type, and tells when a call takes the
   transport, which arguments are paths, what the call can change and how it
   runs: at once, on a worker thread, as a console line, in the window, or when
   the person asks a task. `Agent::handle` makes the checks from the entry.
   A path in an input is an `AgentPath`: only `Roots::check` reads its text.
   `track_add` and `track_preset_load` take the place of a new track from
   `Controller::place_next_to`, as the window does: with `after`, the track is
   in the group of that track, and the answer names the `group`.
   `candidates` changes `Controller::candidates`, not the project: it makes no undo step
   and, unlike the other tools, it does not end the try of the person. A path goes through
   `Roots::check`. A key must be in the catalog of `browser_search`.
   `notes` changes the text notes of the project (`Controller::add_note`). This is an
   exception from "one tool call is one undo step": the notes are not in the undo history,
   so the tool makes no undo step, and an undo changes no note. The unsaved mark shows the
   change. The tool does not end the try of the person, and a read-only task can use it. A note of an
   agent has `by_agent`. An agent cannot remove an open note of the person.
3. `render` takes `Controller::export_task_of` (the same export as the window,
   on a copy of the project) and runs it with the analysis (`mcp::analysis`)
   in a worker thread, so the window does not wait. The loudness is
   `sounder_dsp::analysis::integrated_loudness` (BS.1770 K-weighting and
   gates). The worker tools (`render`, `render_diff`, `arrangement_map`,
   `analyze_file`) are in `mcp::ears`: each prepares its copies on the
   controller thread and gives a task for the worker thread.
   - `mcp::hearing::listen` makes one pass of 4096-point spectrum frames
     (hop 1024) over both channels: 31 third-octave levels, 7 band levels,
     240 log-frequency rows for the spectrogram, the centroid of each bar,
     and mid, side and cross sums in 3 bands for the width and the mono
     check. The loudness of each bar comes from K-weighted 100 ms steps. The
     true-peak places come from `sounder_dsp::loudness::true_peak_windows`.
     `BarClock` turns a time of the file into bar.beat with the tempo map.
   - `mcp::pictures` draws the spectrogram, the loudness picture and the
     song map on an RGB canvas with a built-in 5 × 7 font (capital and small
     letters, two more rows for the descenders), and encodes PNG with the
     `png` crate. A picture with 256 colors or less gets a palette (one byte
     for each pixel): `heat` and `diverging` give 96 steps for this.
     `Answer::Pictures` sends them as MCP image content.
   - The `views` of `render` and `analyze_file` select the pictures. Each
     time and frequency plot (`Hearing::frequency_plot`) has a color bar
     with the dB values at the right. 0 dB is the power of a full-scale sine
     in the loudest bin of a Hann frame (N² / 16), so the values of a tone
     are about its peak level in dBFS. `low_end` makes a second pass over
     the mid signal with frames of `rate / 6` samples or more (8192 at
     48 kHz, 5.9 Hz bins) on the centers of the spectrogram frames, and
     draws 20–300 Hz on a linear axis with a 60 dB range and the note names
     at the right (C first, then A, E and G, where they have room).
     `stem_panel` turns on the leaf stems, reduces the spectrogram of each
     stem to the columns of the panel (`hearing::Strip`, the loudest power
     of each cell) and draws them on the bar clock of the mix, with one
     color scale for all stems. The columns follow the frames of the mix: a
     stem file that ends with its last sound does not stretch.
   - `Analysis::tempo_candidates` holds the detected tempo and its half or
     double. `render` and `analyze_file` set `tempo_bpm` to the candidate
     within 4 % of the project tempo (`Analysis::fit_tempo`).
   - A `console` call with `export` runs as a worker task: the answer comes
     when the file is done. At the end of the session `--mcp` and the
     console wait for a running export and for the agent renders, and
     `Controller::shutdown` cancels an export of the window (the export
     removes its unfinished file).
   - Stems: `Controller::stem_project` routes the other tracks into a muted
     group (their side-chain taps still work), keeps only the sends of the
     stem and removes the master effects. `Controller::stems_of(leaf)` gives
     the stems: the tracks into the master, or with `stems: "leaf"` each
     track that is not a group. Each stem gets the LUFS, the RMS, the peak
     and the share of the energy under 100 Hz. `render_diff` renders the
     state of `History::state_back` or a copy with one device bypassed.
   - `mcp::checks` holds the worker tools that check the music. `masking`
     renders the leaf stems without the return tracks (the stem of a track
     has the sound of its sends in the returns, so a track never counts
     against its own return or group) and compares the power of 9 bands in
     frames of 2048 samples, and the level of each stem at the kick onsets
     against the level between them. `sound_check` renders one track and runs
     `sounder_dsp::analysis::detect_pitch` (YIN) on each note that sounds
     alone, in three parts for the pitch movement. The spectral peaks check
     a pitch that differs from the note (`harmony::harmonic_fit`, the share
     of the peaks on the harmonics): when the harmonics of the written note
     fit better, the note counts as written (a formant). When the detected
     pitch does not fit the harmonics either, or the sound is noise, the
     note has no clear pitch and is not judged. A detected pitch that is a
     small ratio of the note (1/3, 4/3) counts as written when no strong
     peak is a harmonic of it and not of the note or of the notes of the last
     second (their releases). A note without a YIN pitch (a supersaw) counts
     as written when its strongest pitch class is the written one. In the
     three parts, a jump to a harmonic is not a pitch movement. `reference_compare`
     compares the third-octave curves with their mean from 250 Hz to 4 kHz
     at 0 dB and finds the key from a chroma (Krumhansl profiles).
   - `mcp::harmony` gives the chroma of the audio: the spectral peaks of
     Hann frames of 8192 samples (step 4096), 50 Hz to 2.1 kHz, within 0.4
     semitones of the equal scale. A peak at the 3rd, 5th, 6th, 7th, 9th or
     10th harmonic of a lower peak of at least half its magnitude does not
     count, so one bright note is one pitch class. `music_check` with
     `audio` renders each pitched MIDI track alone (leaf stems from the
     render cache), finds the chord of each bar from the sum of the chromas
     (the bass from the lowest part that sounds) and compares it with the
     chord of the notes: the same root (and the same third when both have
     one), or each tone of the audio chord is a pitch class of the notes, or
     the chords share three tones and the notes play each tone of the audio
     chord (A major and F# m7). The key of the notes and of the audio is the
     project scale when that scale holds at least as much of the weight as
     the best key and its correlation is at most 0.3 lower (`best_fit` gives
     the best key). A part sounds shifted when its chroma fits its notes moved by 1 to 6
     semitones at 70 % or more (the mean cosine) and 15 points better than
     the notes as written.
   - `mcp::timbre` (`timbre_compare`) measures a track (its stem from the
     render cache) or one note of a preset (`checks::preview::prepare_preview`) and
     the sample: the spectral centroid, the median rise time of the notes
     (10 % to 90 % of the peak, in steps of 2 ms, from the transients), the
     spectral flatness, the side energy, the mean MFCC 1 to 12 of the frames
     in the 30 dB under the loudest frame (40 mel bands from 40 Hz to
     16 kHz in dB, each band at most 60 dB under the loudest band) and the
     third-octave tone curve. The words and the parameter suggestions come
     from the gaps: brightness from 15 %, attack from 10 ms and a factor of
     1.5, flatness from 0.05, width from 5 points. For the synth of a track
     (`synth::move_base`) the gaps also give `moves` with values: a log
     parameter moves by 0.5 to 3 octaves, a linear one by 10 % to 40 % of its
     range, and the new features add the Distortion or Hyper of the effect
     chain and a route from a new kit envelope to the cutoff. `try` is the
     `render_variants` call with the moves (`change: "patch"`, `reference`).
   - `mcp::synth` (`synth_patch_read`, `synth_patch_write`, `mod_route`,
     `wavetable_make`) gives the state of Synth v2, the synth plugins of
     Sounder and Sounder Patch as one JSON object (parameters by names, the
     effect chain, the Mod kit by source and target names, the wavetables,
     the voice route, the frame tables of MDRC, the patch). A write reads the whole object first
     (`plan`): each error gets its path, and the parts become one
     `controller::synth_edit::SynthEdit`. `Controller::apply_synth_edit` calls
     the setters of each part (`set_waves`, `set_route`, `set_mods`,
     `set_instrument_params`, `set_frame_tables`, `set_patch`) in one undo step
     (`Controller::in_one_step` undoes the parts before a part that fails).
     `render_variants` puts each edit into a copy of the project
     (`Controller::project_with_synth_edit`), and with a `reference` sample it
     measures the track alone of each variant (`timbre::Timbre::distance`).
   - `mcp::profile` (`profile_build`, `profile_compare`) finds the sections
     of a file from the gated loudness of its bars: a bar at most 3 LU under
     the 90th percentile is loud, a run of fewer than 4 bars joins the bars
     around it, the loud runs are drops, and the quiet runs are the intro,
     the breaks and the outro by their place. A reference has 4/4 bars at
     its detected tempo (120 BPM without a clear beat), the song has the
     bars of the project. The bars of one kind of section play one after
     the other in one buffer, which gives its loudness and loudness range
     (`LoudnessMeter`), the tone curve (`checks::reference::tilt`) and the 7 bands
     (`checks::reference::broad_bands`), the width in 3 bands (`hearing::listen`), and
     the hits and their punch (`rhythm::hits`, `rhythm::punch`). The
     profile keeps the mean, the lowest and the highest value of the
     references in `agent/Profiles/<name>.json` of the data folder (about
     23 KB, format 1). It keeps the file names, not the paths or the audio.
     The song renders from the render cache. A value differs when it is
     outside the range of the references and at least one step from their
     mean (1 LU, 1.5 dB of tone, 3 points of width, 0.5 hits a second, 2 dB
     of true peak, 3 BPM). A tone band 30 dB under the middle in the song
     and in all references does not count. The score is the distance to the
     mean in half the range (at least one step), times the share of the
     references with the section, and times 0.8 for the whole song. A
     missing section comes first.
   - `mcp::audit` (`mix_audit`) gives the audible share of each part: the
     power of 24 critical bands in frames of 2048 samples, the masking of the
     other parts spread over the bands (12 dB a band up, 27 dB down, the
     threshold 13 dB under it), and the loudness of each band with the
     exponent 0.23 over the threshold in quiet. The share is the loudness in
     the mix against the loudness alone. Each part is a render of
     `Controller::part_project`: a stem that keeps the mute of its track and of the
     groups around it. A part that is silent there and whose fader or group is closed
     (`Controller::closed_reason`) goes into `not_in_mix`, not into the parts.
     `masking` uses the same renders. Only its kick plays with an open fader, for its
     hits, and does not count in the pairs. The stems of `render` still play
     a muted track with an open fader.
   - `mcp::rhythm` (`rhythm_check`) renders each drum part alone (a leaf stem
     from the render cache). A hit is a transient of `sounder_dsp::onset`,
     moved to the first sample at a quarter of the peak of the next 50 ms.
     The offset of a hit is its time minus the nearest 1/16 step of the
     tempo map. The swing is the median offset of the odd steps against the
     even steps. A hit more than a quarter step from the median offset is off
     the grid, unless a note of the part starts there (a written 1/32 note or
     roll). Two hits of two parts 3 to 15 ms apart are a flam, unless their
     notes start together (a layer). The punch is the RMS level of the first 30 ms against the body
     (30 ms to 150 ms or the next hit). The side-chain depth is the level of
     a ducked track between two kicks against its level after a kick, for
     each bar. `masking` uses the same level function (`rhythm::ducks`).
   - `mcp::repetition` (`repetition_check`) gives each bar an audio print of
     the mix: the level of 24 critical bands in 16 steps. Two bars are similar
     by the mean level difference of the cells in the 50 dB under the loudest
     cell, and by the share of the same MIDI notes on the same 1/16 steps. A
     repeat is a run of bars at 80 % or more against the bar 1, 2, 4 or 8
     bars before. The novelty of a bar is 100 % minus its similarity to the
     most similar of the 8 bars before it. A change is a part that comes in,
     stops or plays a new pattern when it did not play so in the 8 bars
     before, an automation that moves, or a novelty of 40 % or more.
     `arrangement_map` adds the punch of the hits of the mix and the novelty
     of each bar as two rows (`hearing::Row`). `hearing::bar_picture` draws
     the repetition picture with the bar columns of the song map.
   - `mcp::variants` (`render_variants`) makes a copy of the project for each
     try of a change. `controller::live_tracks` gives the tracks that the
     change can reach (the group, the feeders, the side-chain and input
     targets). Only these play in each try. The other tracks play from one
     render of their sum before the master (`controller::rest_project`), as
     an audio clip in memory (`controller::live_project`). A volume try
     also moves the points of a volume automation lane by the same dB. The
     note tells when a change cannot have an effect (a drum pad Decay with a
     sustain of 100 %, a one-shot sample pad Release, the End of a synthesized
     pad, the time of a pitch envelope of 0 semitones) and when no try sounds
     different from the current state.
   - The render cache (`ears::render_cached`) keeps the renders of the stems
     and of the rest in `Agent/Cache` while Sounder runs. Its key is a hash of
     the project file text of the copy, the range and the tail. It keeps at
     most 40 files and 1 GB, and Sounder removes the files when it exits and
     at the first use in a new run. A stem copy
     has only the tracks that feed the stem, so a stem stays in the cache
     when another track changes. `render_diff` draws the difference
     spectrogram (`Hearing::difference_picture`).
     `preset_preview` renders a project of its own from
     `Controller::preset_project`: a plugin preset loads into a temporary
     instance (`PluginHost::describe_state`) for its values and state.
   - `mcp::music` reads the notes of all MIDI tracks without a render: the
     chord of each bar from the weights of the 12 pitch classes, the key,
     clashes, the bass against the chord, unisons, and the text grid of
     `pattern_view` and `notes_read`.
   - `presets/descriptions.json` has a description and tags for each factory
     preset, from a preview of one note or written by hand (`mcp::describe`, an
     ignored test adds the missing ones and keeps the others). `presets::all_tags`
     adds the tags to the browser.
4. `--mcp` moves the standard output to a new file descriptor for the MCP
   messages and puts a pipe in its place (`libc::dup`, `pipe`, `dup2`). A
   thread copies the pipe to the standard error and keeps the lines for the
   answer of `console`. Thus `println!` and the log cannot break the protocol.
5. Safety: `mcp::paths::Roots` checks each path (no `..`, the real path must
   be in the project folder, the data folder or an allowed folder). The
   project path is always absolute (`std::path::absolute` in
   `set_project_file`), and an allowed folder that is empty or relative does
   not count: every path starts with the empty path. The console tool checks
   the paths of the command and runs it with the checked absolute paths
   (`ConsoleCommand::access`), and refuses `rescan` and `quit`. The browser
   commands get the allowed folders in place of the browser folders of the
   settings (`Access::Browser`). The test
   `each_command_with_a_file_states_its_paths` reads the source of the
   commands: a command with a path must state it, and a command with a new text
   must go into the list of the texts that are no path. Numbers
   of bars are at most `sounder_model::MAX_BARS` (10000) in `transport`,
   `render` (`ExportRange::parse`), `clip_create` and `set_loop_bars`. A
   render of the session clips counts the sum of the clip lengths
   (`project_io::session_clips_ticks`) against the 600 s limit. Before a
   render, Sounder removes the oldest `render-*.wav` files, so at most 20
   stay in the render folder. The analysis refuses files larger than
   256 MB (`analysis::MAX_FILE_BYTES`) before the load. HTTP listens on
   `127.0.0.1` only, needs the bearer token (constant-time compare), and
   refuses requests with an `Origin` header (no calls from web pages). The
   `rmcp` config accepts only loopback host names (DNS rebinding) and bodies
   of at most 4 MB. The test `web_pages_other_hosts_and_big_bodies_are_refused`
   keeps these defaults.
6. The tool schemas come from the input types (`schemars`). The test
   `tool_schemas_match_snapshot` compares them with `src/mcp/tools.snapshot.json`:
   a change of the agent interface must be on purpose.
   The window tools that act (`Effect::WindowInput`) have their own checks:
   - `Agent::check_window_call` refuses them during a pause, after a stop, while
     a proposal is open, and in a task that is read only, that has the level
     `Suggest`, or that is for a part of the project (`companion/window.rs`).
     Thus they run only without a task, or in an `Apply` task for the whole
     project. Nothing can check their edit after the call or put it into a
     proposal. The calls that wait for their turn in the window get the check again
     (`ui_driver::check_waiting`).
   - `ui_driver::person_only` marks the controls that only the person can use:
     the agent panel, the proposal bar and "Rescan plugins" of the device menus. A place in them is refused, also the
     keys while one of them has the focus. They are off in each frame with
     events of an agent. The Settings window closes for an agent
     (`keep_agents_out_of_settings`). Put each new control of this kind into
     `person_only`.
   - `SounderApp::run_console_line` runs a line of the command palette. A line
     that an agent typed or started goes through `Agent::run_window_line`, which
     has the checks of the tool `console`.
   - A recent project opens for an agent only from a folder that it can use,
     because the folder of the open project is an allowed folder.
7. Window side (`gui::agents`): each `mcp::Call` has the client name from the
   MCP handshake. `Agent` keeps for each log line the undo depth before the
   call, if the call made an undo step: "Undo to here" undoes to that depth.
   "Pause agent" (`Agent::set_paused`) answers each call with an error text
   (`mcp::agent::PAUSED`). `mcp::server::test_connection` sends an
   `initialize` request with the token over plain TCP ("Test connection").
   Tokens come from `/dev/urandom` on Unix and from `getrandom` (MIT or
   Apache-2.0) on other systems.
8. The agent stays out of the way of the person (`controller::agent_marks`):
   - `Agent::handle` wraps each call in `begin_agent_edit` and
     `end_agent_edit`. A fingerprint (a hash of the debug text) of each track,
     clip and device before and after the call gives the agent marks. The
     window paints a violet dot on them (`gui::agents::paint_mark`). The next
     checkpoint of the person clears the marks.
   - `Controller::play` notes the owner of the play. While the person plays
     or records, the tools and console commands that start, stop or move the
     transport or launch clips get the answer `PERSON_PLAYS`. `--mcp` makes
     the agent with `Agent::without_person`: no guard there.
   - A render goes to `Agent/Renders` in the project folder. It renders a copy
     of the project on its own thread with the nice value 10 (Linux), and
     `Agent::renders_running` gives the count for the status bar.
9. Companion mode (`mcp::companion`): the person asks an external agent for one
   task in the window. Sounder keeps no API key and calls no model.
   - The form "Ask the agent" is only in the agent panel (Ctrl+Shift+G). No
     menu and no palette entry opens it. `AgentAction::Submit` calls
     `Companion::ask`, which puts a task in the queue with the text, the level
     (`ReadOnly`, `Suggest`, `Apply`), the scope (`Scope`: the tracks that the
     agent can change, and if it can change the returns and the master) and
     the context (`context_of`). A task of the window has the scope
     `Scope::project()`: the person names the track or the clip in the text.
   - `task_next` keeps the reply sender of the call until a task comes or the
     wait ends (`Companion::tick` each frame). The resource `sounder://tasks`
     gives the list.
   - `Companion::before_call` and `after_call` wrap each agent call of a
     running task. A read-only task undoes each edit. An edit of a track
     outside the scope (`Fingerprints::change_outside`) is undone. The edits
     of a Suggest task are squashed into one undo step, the proposal. A and B
     are undo and redo of that step. "Keep" leaves it, "Throw away" undoes it.
     An Apply task becomes one undo step at `task_done`.
   - "Stop" undoes the steps back to the mark of the task start and blocks
     the agent until its next `task_next`. A task that the person edited at
     the same time keeps its steps (the panel says so).
   - The reports go to `Agent/tasks.jsonl` in the project folder. The panel
     shows them with their numbers and pictures.
   - A track that the agent makes in a task joins the scope of the task
     (`Fingerprints::new_tracks`). The changes of the synth tools go into
     the open proposal (`Companion::note_synth_change`), and the proposal
     bar shows them. The templates "Reese bass", "Brighter lead" and "Pad
     like a sample" name the synth tools.

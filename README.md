# Sounder

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
The model for the workflow is Ableton Live: a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer.

> **Status:** all phases of the development plan are complete on Linux. The
> macOS and Windows builds are not tested. Sounder plays and records audio and MIDI
> clips in a Session view and an Arrangement view, with instruments (synth,
> sampler, drum machine with a step sequencer), effects,
> CLAP plugins, automation, a mixer, project files and WAV export. You
> control it in a window, or with text commands in the console. The user
> guide is in [`docs/user-guide.md`](docs/user-guide.md).

## Goals

- Play audio clips and MIDI clips in time with a global tempo.
- Start and stop clips in a grid (Session view).
- Record and edit clips on a timeline (Arrangement view).
- Send each track through a chain of devices (instruments and effects).
- Mix the tracks to one master output.
- Keep the audio thread real-time safe: no memory allocation, no locks and no
  file access in the audio callback.

## Requirements

- Rust 1.95 or later (edition 2024). The window library `egui` 0.38 needs 1.95.
- Linux: ALSA development files. On Debian or Ubuntu, install them with
  `sudo apt install libasound2-dev`.
- Linux: an X11 or Wayland session for the window. The build links
  `libwayland-client` (package `libwayland-dev` on Debian or Ubuntu).
- Linux: the file dialog uses the XDG desktop portal
  (`xdg-desktop-portal`). Most desktops have it.
- Optional: JACK or PipeWire for low latency.

## Build and run

```sh
cargo build --release
cargo run --release                              # the window with the last project (first start: the demo)
cargo run --release -- --no-demo                 # the window without the last project and the demo
cargo run --release -- song.sounder              # the window with a project file
cargo run --release -- drums.wav bass.flac       # the window with two files
cargo run --release -- --console                 # text commands in the console
cargo run --release -- song.sounder --export mix.wav   # render to WAV and stop, no audio device
```

The five Sounder synths (Sketch, Mono, Supernova, FM6 and Workstation) are
part of the program. After `cargo run` they are in the browser under
"Instruments → Sounder synths". No extra build step is necessary.

## Usage

The user guide is in [`docs/user-guide.md`](docs/user-guide.md): the window,
the views, recording, effects and plugins, automation, projects and export,
settings, keyboard shortcuts, the console commands and troubleshooting.

The tests that need a person (mouse, listening, audio and MIDI hardware,
third-party plugins, AI agents, release packages) are in
[`docs/manual-tests.md`](docs/manual-tests.md). Each test has a result line
and tells which steps the window tests do automatically.

Quick start:

- `cargo run --release` opens the window with the demo project at the first
  start, then with the last project. Press Space to play. Press F1 for the
  keyboard shortcuts.
- The window opens maximized at the first start, then as you left it. F11
  turns the full screen on or off. Ctrl+Alt+= and Ctrl+Alt+- change the
  interface size, Ctrl+Alt+0 sets 100 % (also in the View menu).
- "Settings" in the status bar (Ctrl+,) selects the audio and MIDI devices,
  the interface size, the project at the start, the theme (Dark, Light or
  High contrast) and the worker threads. Each change applies at once.
- `cargo run --release -- --console` gives the text commands. Type `help`.
- Right-click a track header, a mixer strip, a device box or an empty area
  to add or remove tracks, instruments and effects.
- Use racks for parallel chains with macros: "Audio effect rack", "MIDI
  effect rack" and "Instrument rack" in the browser, or Ctrl+G on a selected
  device. A drum pad can have its own effect chain.
- Click a device box to select it: Delete, Ctrl+D, Ctrl+C, Ctrl+X and Ctrl+V
  remove, duplicate, copy, cut and paste it. Drag the name of a device to move
  it (Ctrl: copy), also to a track header or a clip slot.
- In the Arrangement view, drag on an empty part of a track to select a time
  range (Shift: more tracks). Ctrl+C, Ctrl+X, Ctrl+D and Delete act on the
  range or on the selected clips. Ctrl+V pastes at the insert marker, and
  "Clipboard: …" in the status bar shows the copy.
- The overview strip above the ruler shows the full song: drag its frame to
  move the view, drag a frame edge to zoom. Shift and a drag on the ruler
  scrub (the audio under the pointer plays). Alt+Left and Alt+Right move the
  selected clips by one grid step (Shift: one bar). Ctrl+Delete deletes the
  time selection on all tracks and closes the gap. "Ripple" makes a clip
  delete or move close the gap on its track. Ctrl+click on S solos one track.
- The browser at the left (Ctrl+Alt+B, search with Ctrl+F) has all
  instruments, effects, plugins, presets, drum kits and samples. Double-click
  an item or drag it to a track, a chain, a slot or a pad. Add your sample
  folders in Settings.
- The info view above the status bar (F2) tells what the control under the
  pointer does. "History" (Ctrl+H) shows the undo history.
- Right-click a control → "MIDI learn" or "Map computer key". The window
  "Mappings" (Ctrl+Shift+M) lists all connections.
- Settings → Controllers: a Mackie Control surface (faders, pans, mute, solo,
  arm, select, banks, transport, display, meters) and a Launchpad X, Mini MK3
  or Pro MK3 (the Session grid with launch, scene launch and arrows).
- File → "Save as template…" and "New from template". The template "Default"
  starts each new project.
- Export (Ctrl+Shift+R) to WAV or FLAC, with dither, for a bar range, as
  stems or as one file for each session clip.
- AI agents use Sounder through MCP: `sounder --mcp` (no window, standard
  input and output), or Settings → Agents → "Allow MCP connections" (HTTP on
  `127.0.0.1` with a token). See "Use Sounder with an AI agent" in the user guide.

### Synth plugins

The synths of Sounder are CLAP plugins in the workspace. Each synth has two
crates: `sounder-<name>` (a library with the sound, on `sounder-synths`) and
`sounder-<name>-clap` (a `cdylib` with only `export_synth!`, the plugin file
for other hosts). The Sounder program links the libraries and registers them
as built-in plugins (`register_builtin_synths` in `src/controller/plugins.rs`):
it does not load their `.clap` files. Two `clap_entry` symbols in one program
do not link, so the libraries must not call `export_synth!`.

1. Write the parameter list (`ParamSpec`, stable IDs) and the sound
   (`SynthEngine`: `note_on`, `note_off`, `set_param`, `render`).
2. Describe the plugin (`SynthDef`). Call `export_synth!` in the `-clap` crate,
   and add the synth to `register_builtin_synths`.
3. The shared code does the CLAP part: parameters and their text, the state
   (UTF-8 text, `sounder-synth 1` and one `ID value` line for each
   parameter), events at the exact frame, the sustain pedal, the transport.
   A synth can also save an extra state (`SynthDef::EXTRA_STATE`, lines
   `x <index> <value>`), for example the motion recordings of Supernova or
   the voice name of FM6. A synth with the Mod kit (`SynthDef::KIT`) keeps
   its routes in the line `kit 1 <RON>`, a synth with user wavetables
   (`SynthDef::WAVES`, Supernova) keeps its tables in the line `waves <N>
   <RON>`. The main thread makes the band-limited tables, and the audio
   thread gets the kit and the tables through a lock-free mailbox
   (`sounder_synths::mailbox`). A synth that has data files next to its plugin
   file (the samples of Workstation) gets the plugin path from
   `SynthDef::set_bundle_path`. The MIDI channel of a note goes to
   `SynthEngine::note_on_channel` and `note_off_channel`.
4. Test the engine with `sounder_synths::testing` (offline render, pitch,
   aliasing, bad samples) and through the CLAP host (`sounder-plugin`
   tests). Add a `criterion` benchmark.

Build the plugin files for other hosts:

```sh
scripts/build-plugins.sh release    # target/release/plugins/<Name>.clap
```

Sounder does not scan the `plugins` folder next to the program. A `.clap`
file of a Sounder synth in a CLAP folder is "Not used" (Settings → Plugins):
the built-in synth plays. The factory presets are files in `presets/<plugin ID>/`.
A test of each synth compares them with the presets in the code. Run
`SOUNDER_WRITE_PRESETS=1 cargo test -p <crate>` to write them again.

The built-in devices use the same preset files in `presets/builtin.<kind>/`.
Their state is a text with one `<parameter name> = <value>` line for each
parameter. A missing name gets the default value. The table of the factory
presets is in `src/factory_presets.rs`: run
`SOUNDER_WRITE_PRESETS=1 cargo test --bin sounder factory` to write the files.

### Release package

```sh
scripts/package.sh          # target/package/sounder-<version>-<os>-<arch>.tar.gz
```

The package has the program (built with the `dist` profile: thin LTO, one
codegen unit, no symbols), the synth plugin files for other hosts and the Workstation samples (`plugins/`), the factory
presets (`presets/`), the `demo` folder, `README.md` and the user guide.
Extract it and start `./sounder` in the extracted folder.

The workflow `.github/workflows/release.yml` builds the packages for Linux,
macOS and Windows on GitHub. Start it by hand or with a version tag (`v*`).

### Checks

Run these checks before each commit. The CI runs the same checks.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The window tests (`src/gui/window_tests.rs`) are part of `cargo test`. They start the
real window with `egui_kittest`, without a display and without an audio device, and
click, drag and press keys like a person. `cargo test window_tests` runs only them.
`cargo test window_tests -- --ignored` runs the tests of known defects, which fail
until their fix.

Build profiles for development (phase 122, i5-1145G7, 4 cores):

- `cargo build --profile fast` makes `target/fast/sounder`: a release build with
  incremental builds and 16 codegen units. After a one-line change in
  `src/gui/session.rs` it takes 40 s, `cargo build --release` takes 76 s. The first
  fast build takes 6 min. The fast program is about 12 % slower (the export of
  `tbm_v3.sounder`: 20.0 s against 17.8 s, the same bytes). Use `--release` or
  `--profile dist` for measurements and packages.
- The tests build the dependencies with `opt-level = 2` (`[profile.dev.package."*"]`).
  `cargo test --workspace` runs in 347 s instead of 393 s, the build after a one-line
  change takes about 6 s with both settings. The first build of the dependencies
  takes 6.5 min instead of about 1 min. The window tests wait for a worker at least
  400 frames and at least 20 s (`WAIT_TIME`): the frames are faster with optimized
  dependencies, and 400 frames can end before an export of the unoptimized engine.

The frame budget test measures the time of the Sounder code of one frame (the
mean of 200 frames) with the demo in each view (budget 1.5 ms) and with the
device panel of each synth (budget 2.5 ms), and prints a table. It is a timing
test and does not run with the other tests:

```sh
cargo test --release -- --ignored frame_budget --nocapture
```

Screenshot of the window for a check (no X11 capture, so other windows are
never in the picture):

```sh
SOUNDER_SCREENSHOT=/tmp/shot.png SOUNDER_SCREENSHOT_DELAY=4 SOUNDER_SCREENSHOT_EXIT=1 \
    cargo run --release
```

The window saves its own content as a PNG file after the delay (default 3 s)
and closes if `SOUNDER_SCREENSHOT_EXIT` is set. With unsaved changes the
window asks for a save first. `SOUNDER_SCREENSHOT_EXIT=discard` closes without
the question and loses the changes. `SOUNDER_VIEW=arrangement`
(or `mixer`) selects the view at the start. `SOUNDER_VIEW=clip` with
`SOUNDER_CLIP` opens that clip as a view tab. `SOUNDER_WINDOWS=mappings,history`
opens these windows at the start. The window names are `mappings`, `history`,
`help`, `whats_new`, `palette`, `settings`, `agent` (the agent panel) and
`messages`.
`SOUNDER_WINDOW_SIZE=1920x1080` sets the start size of the window in points
(each side 320 to 8000), for screenshots of other sizes. It wins over the
saved window state: the window is not maximized, and Sounder does not save the
window state of this run.
`SOUNDER_FRAME_STATS=5` logs the frame times of the window every 5 s (frames,
frame rate, mean, 95th percentile and maximum of the Sounder code time and of
the full frame CPU time).
`SOUNDER_BROWSE` is the text in the browser search at the start. The first
result is selected, as Enter in the search does.
`SOUNDER_PALETTE` is the text in the command
palette at the start. With `SOUNDER_SCREENSHOT`, the "What's new" window opens
only if `SOUNDER_WINDOWS` names it.

## Architecture

### Threads

| Thread       | Task                                                        |
|--------------|-------------------------------------------------------------|
| Audio thread | Makes the output samples for each block. Real-time safe.    |
| UI thread    | Shows the interface. Owns and changes the project model.    |
| Disk thread  | Reads chunks of cache files into the stream caches.         |
| Import threads | Decode and convert audio files. One thread for each file. |
| Dialog thread  | Shows the file dialog. The dialog blocks, so it has its own thread. |
| MIDI input thread | The driver thread of `midir` (one for each open input port). Adds a timestamp and the port index to each message and puts it into the MIDI input queue. Sends the controller messages (CC) and the clock messages to the UI thread. |
| MIDI output thread | Sends the MIDI messages of the engine to the open output ports at their times. |
| Plugin scan thread | Searches the plugin folders. Starts one scan process for each new plugin file. The window opens before it ends. |
| Scan processes | `sounder --clap-scan <FILE>`: loads one plugin file (CLAP or VST3), writes its plugin list and stops. |

### Data flow

1. The UI thread changes the project model.
2. The UI thread compiles the model into a render graph. The render graph is
   a read-only structure. The engine processes it without allocation.
3. The UI thread sends the render graph to the audio thread through a
   lock-free queue.
4. The audio thread sends the old render graph back. The UI thread drops it.
   Thus the audio thread never frees memory.
5. Small changes, for example a fader value, go through a command queue.
6. The audio thread sends the play position and meter levels back through a
   status queue.

### Crates

| Crate            | Task                                                          |
|------------------|---------------------------------------------------------------|
| `sounder`        | The application. Starts the threads and connects the crates.  |
| `sounder-core`   | Shared types: time, tempo map, sample buffers, IDs, errors.   |
| `sounder-model`  | Project model: tracks, clips, devices, automation, the project file (RON). |
| `sounder-engine` | Real-time engine: render graph, transport, playback, mixer.   |
| `sounder-dsp`    | Built-in devices: the synth, the classic synth, the sampler, the drum machine, the effects, filters and wavetables. |
| `sounder-io`     | Audio driver, MIDI, file import, recording and WAV export.    |
| `sounder-plugin` | CLAP and VST3 plugin host: plugin scan and catalog, plugin instances, the audio-thread processor, plugin processes. |
| `sounder-test-plugins` | CLAP and VST3 test plugins for the tests and for a check by hand. |
| `sounder-synths` | Shared code of the Sounder synth plugins: CLAP glue, parameters and state, voice allocation, MIDI expression, glide, arpeggiator, test harness. |
| `sounder-sketch` | Sketch: a small subtractive synth plugin, the example of `sounder-synths`. |
| `sounder-mono`   | Mono: a monophonic analog type synth plugin with a multimode filter, a second filter, an arpeggiator and a note sequencer. |
| `sounder-supernova` | Supernova: a polyphonic virtual analog synth plugin with a supersaw, a wavetable oscillator with 16 unison copies, two inserts in each voice, dual and split modes, motion control and effects. |
| `sounder-fm6`    | FM6: an FM synth plugin with 32 algorithms of six operators, a free matrix of eight operators, wavetable waves, the Mod kit and the SysEx voice format of the reference. Sounder uses its `sysex` module for the SysEx import and export. |
| `sounder-workstation` | Workstation: a sample-based synth plugin with multisamples, user sample zones, programs of one or two oscillators, two effects and combis of 8 timbres. |
| `sounder-ui`     | User interface.                                               |

`sounder-engine` and `sounder-dsp` must not depend on `sounder-ui`.

### User interface

- The controller (`src/controller.rs`) owns the project and the engine
  handle. It keeps the audio output running and changes the project. It never
  prints and never waits for the audio thread. The console and the window use
  the same controller.
- The window (`src/gui/`) calls `Controller::tick` at each frame. Then the
  views read the state and give a list of actions. The window applies the
  actions after the views.
- The window asks for a new frame every 16 ms (60 frames per second) while
  the transport plays, a meter moves, a file loads or the file dialog is
  open. Else it asks every 100 ms, so the controller still follows the device
  and the imports.
- `sounder-ui` has the widgets (fader, pan slider, meters, the knob of
  `knob.rs`, device meter, gain reduction bar, activity mark), the graphs
  (`graphs.rs`: frequency plot, envelope) and the display logic (scales,
  meter ballistics, text formats, the spectrum analyzer of `spectrum.rs`).
  It depends only on `egui` and `sounder-core`. It has no engine types: the
  knob works with a position from 0 to 1, the caller maps it to the value.
- `src/gui/params.rs` has the parameter controls of the device panel: knobs
  with drag, fine drag (Shift), typed values and a right-click menu (MIDI
  learn, favorites), the sections of a device side by side (one section at a
  time for plugins with more than 24 parameters), the favorites row, and the
  name rules that make a parameter gray when it has no effect
  (`params::inactive`).
- `src/gui/layouts.rs` has the hand-made sections of the built-in devices
  (parameter names in each section). A test checks that each layout names
  each parameter one time.
- The detail area at the bottom of the window (`SounderApp::detail_area` in
  `src/gui/mod.rs`) has two tabs: the device panel and the clip editor. A
  wide window can show both side by side. The settings keep the tab
  (`Settings::detail_tab`). The clip editor (`src/gui/clip_editor.rs`) gets
  the keys after a click in it (`ClipEditorUi::set_focus`): it takes its keys
  out of the input (`consume_key`) before the Session and Arrangement views
  read them, because the detail area shows before the center view.
- `Controller::clip_play_position` gives the play position in the content of
  a clip from the session state of the track or the timeline position. The
  clip editor draws it.
- `src/gui/devices.rs` has the device panel: the device selection and its
  keys (Delete, Ctrl+D, Ctrl+C, Ctrl+V), the collapse of the boxes and the
  drag of devices (egui drag and drop with the payload `DeviceDrag`). The
  panel takes the keys of a selected device before the views read them.
- `src/gui/menus.rs` has the right-click menus for tracks, instruments and
  effects. The Session view, the Arrangement view, the mixer and the device
  panel use them. A background area that takes the right-click is a
  `UiBuilder::sense` scope: egui puts it below the widgets in it, so the
  widgets get their clicks first.
- The window code is in the binary, not in `sounder-ui`, because it needs the
  controller. The controller needs the engine, the model and the I/O crates.
  Thus `sounder-ui` stays small and easy to test.

### Session in the audio thread

- Each track node in the render graph has a session lane
  (`sounder-engine/src/session.rs`) with one clip player for each slot.
- A press, a release or a stop makes a pending action. At each frame, the
  lane calculates the next grid step after the position and fires the action
  at the first sample at or after it. A transport jump moves the action to the
  next grid step after the new position.
- The lane uses the read-ahead position of the latency compensation, so
  session clips stay in time with the arrangement clips.
- A warped audio slot (phase 65) plays its render for one tempo and stretches
  it in real time at the ratio of the render tempo and the transport tempo,
  like a warped timeline clip (phase 67). The controller renders the slot clips for the current tempo
  (`WarpTarget::Slot` in `src/controller/warp_queue.rs`). The lane matches a
  slot by its original audio, so a playing slot continues at the same place
  when the new render comes (`ClipPlayer::take_launch_from`).
- A stopped slot fades out in 4 ms and reads its content during the fade. A
  launch over a clip that plays gives a 4 ms crossfade.
- The arrangement clip of a track has a level ramp (4 ms): 0 while a session
  clip has the track, 1 after "back to arrangement".
- The engine sends `Status::Session(track, LaneStatus)` after each change
  and after each graph swap. The controller keeps the last state of each track.
- A graph swap keeps the session clips that play. The lane finds each slot
  by its audio data, so a new or removed scene does not stop a clip.
- Clip launch settings (`ClipLaunch` in the model): a launch grid of the
  clip (`Pending.quantization`), legato (the new clip keeps the launch tick
  `since` of the clip that plays), a velocity amount (the gain of an audio
  clip, the note velocities of a MIDI clip) and a follow action.
- A slot recording from stop with a count-in: the controller sends
  `Command::CountIn` before `Command::RecordSlot`. During the count-in the
  lane gets the record as a pending action that fires at the first frame of
  the play. `BlockStatus::count_in` gives the beats that are left for the
  display, `LaneStatus::record_start` the start of a recording.
  `Command::CancelRecord` drops a waiting or running slot recording with no
  clip (the double-click on an empty slot uses it).
- Audio input: the input callback writes into an `InputLink`
  (`sounder_core::input`) that lives as long as the engine. The engine
  (`InputReader`) keeps a reserve of frames and skips or repeats one frame
  for the clock drift. One input stream feeds the monitoring and the recorder.
  A resample recording (`Command::Resample`) takes tracks or the master from
  the engine into a `QueueRecorder`.
- The launch grid counts from `Transport::bar_origin`, so it follows the time
  signature changes. Timeline clip players find their frame after a jump with
  the tempo map (`RenderGraph::set_tempo_timeline`).
- A clip follow action has a tick (`follow_at`): launch tick + time, or + the
  clip length if linked. It fires on its sample without the grid. The target
  is in the group of the clip: the full slots next to it. Random choices use
  a xorshift generator in the lane (no allocation, no lock).
- Scenes (`sounder-engine/src/scenes.rs`): the engine owns the scene launch.
  `Command::LaunchScene(scene, velocity)` finds the launch tick (next grid
  step) and queues it in the tracks for the display. At the tick, the engine
  sets the scene tempo and time signature, launches the slots of all tracks
  at the same tick and starts the scene follow time. The engine ends the
  graph block before the frame of a scene event, so the tracks process the
  rest with the new tempo and grid. `Status::Scene` reports the playing and
  the queued scene, `Status::Transport` a tempo or signature change.

### MIDI in the engine

1. All MIDI input for the engine (MIDI ports, computer keyboard, console)
   goes into one MIDI input queue. Each message has a time from the MIDI
   clock and the index of its input port. The computer keyboard is port 32.
2. The engine plays the messages of a block one block later, at the same
   time distances.
3. Each MIDI track takes the messages of its input route (port, channel).
   An input route with MPE maps the pitch bend, CC 74 and the pressure of
   the note channels 2 to 16 to the note of the channel (`MpeInput`:
   `NoteBend`, `NoteSlide` and `PolyPressure` of that note). The track plays
   the events if its monitor setting allows it (In, or Auto and armed). An
   armed track records them for a slot, for the arrangement recording or for
   an overdub. While the transport stops, an armed track reports them for the
   step input of the clip editor.
4. The MIDI clip players (timeline and session) give notes and controller
   values at the read-ahead position. A looped clip plays from 0 to its
   length one time, then repeats from its loop start. The player skips muted
   notes. The note chance and the velocity range use a random number from
   the note index, the loop pass and the clip start, so a render is
   repeatable.
5. The MIDI effects of the track change the events, then the events go to
   the instrument (`Instrument::control` for controller values) and to the
   output route (port, channel) with the output time of the frame. The MIDI
   clock messages join the output in time order.
6. A track with a source track in its input route (`midi_input.track`)
   takes the events of the source after its MIDI effects, and no port input.
   The source keeps its events of the block in a list with a fixed capacity.
   The play level of the target track is above the level of the source (see
   `Project::routing_levels`), so the source processes the block first, and
   `gather_inputs` copies the list without an allocation. A cycle is refused.
7. Controllers with a MIDI learn connection go only to the UI thread.
8. Control surfaces (`src/controller/surfaces.rs`) have their own ports. The
   input callback puts the bytes into a queue and wakes the window. The UI
   thread reads the queue in `Controller::tick` and sends the changes back
   through the feedback caches of `sounder_io::surface`: a fader, a light or
   a display cell goes out only when its value changes, and a meter at most
   every 100 ms. The audio thread does not take part.

### Time model

- The engine counts time in samples.
- The musical time unit is the tick: 960 ticks for each quarter note.
- `TempoMap` (`sounder-core`) converts ticks to samples and samples to ticks
  at one tempo. `TempoTimeline` adds tempo and time signature changes: between
  two changes the tempo is constant, so each conversion is a sum of exact
  parts. `SongModel::tempo_steps` gives a ramp as steps of a 1/32 note.
- The controller puts the changes into the render graph
  (`RenderGraph::set_tempo_changes`). On a graph swap the transport copies
  them into a fixed array (8192 changes, no allocation). At each change the
  transport sets a new anchor without a new generation, so the clip players
  continue. Without changes the output is the same as before.
- The transport keeps an anchor tick and a count of samples since the anchor.
  The transport sets a new anchor only on play, locate, tempo change, time
  signature change, loop change and loop wrap.
- Each beat time comes from the beat number and the anchor directly. Thus
  rounding errors do not add up from block to block, and the metronome does
  not drift.
- A beat plays at the first sample at or after its exact time.

### Render graph

1. The UI thread keeps the project model (`sounder-model`): tracks with clips,
   channels, sends and device chains, return tracks and the master track.
2. After a structural change (track, return track, device, latency), the UI thread
   compiles the model into a new render graph (`sounder_engine::compile`).
   The compiler allocates all buffers and delay lines.
3. The UI thread sends the graph with `Command::SwapGraph`.
4. At the start of the next block, the engine moves the play state from the
   old graph to the new graph: clip voices, instrument voices, devices with
   the same ID (with their reverb and delay tails), ramps, delay lines and
   meters.
   Thus a graph swap does not restart or click the playback.
5. The engine sends the old graph back through the return queue. The UI
   thread frees it.
6. Value changes (volume, pan, mute, solo, send level, clip settings, device
   parameters, bypass) go through the command queue. They do not need a new
   graph.
7. The engine sends a meter report for each channel every 30 ms through the
   status queue.

### Routing

Tracks can send their output into group tracks and other audio tracks, take
the signal of another track as an audio input, and give their signal to the
side-chain of a compressor or a gate (`sounder_model::routing`). The tracks
and these connections make a graph without loops:

- `Project::routing_levels` gives each track a play level: a track needs only
  tracks of lower levels. A change that makes a loop gives an error and
  changes nothing.
- The engine plays the levels in order. Between two levels, the audio thread
  copies the outputs of the members, the audio input and the side-chain
  signals into the buffers of the next tracks (`gather_inputs`). The tracks
  of one level can run on the worker threads. A project without routing has
  one level and gives the same output as before, bit for bit.
- Latency (`sounder_engine::routing`): the members of a group arrive at the
  input of the group at the same time. All outputs to the master and all
  sends arrive at the same time. The track delay moves a track from that
  time. A side-chain that is early gets a delay. An audio input is a live
  input: it is not delayed.
- Solo keeps a soloed track, the groups around it and the tracks inside it.
- The crossfader gain of a track has a ramp (`Command::SetCrossfader`).
- Bounce, freeze and flatten render the track with the export code in a
  worker thread: the track is soloed, sends to the master with a neutral
  channel, and the return tracks are muted. A frozen track keeps its
  original in the controller. A save writes the original.
- A freeze or a flatten (phase 93) puts one audio clip in the place of each
  timeline clip of the track (`RenderRegion`): the clip from its start, then
  the tail until it falls under −90 dBFS or the next clip starts. The render
  has a tail of 10 s for the last clip. A clip player that starts at or
  before its clip start has no declick ramp: the fade in of the clip is the
  ramp, so the first hit of a frozen clip stays sharp.

### Blocks and worker threads

1. The engine splits each audio callback into graph blocks of at most 256
   frames. For each block, the audio thread first steps the transport, the
   metronome and the test tone for each frame and keeps the values.
2. Each track then processes the whole block into its own buffers: the
   direct output and one output for each send. MIDI input, recorded notes
   and MIDI output go into buffers of the track with their frame. The track
   does this in parts. A part ends before a transport jump and, for a track
   with automation lanes, before each automation read (every 32 frames). In
   a part, the clips make the chain input frame by frame. A plain instrument
   (no separate outputs, no audio input, not a rack) renders each slice
   between two of its events in one `Instrument::next_frames` call, and the
   track then adds the slice to the clips frame by frame (phase 124). The
   device chain processes the part one device after the other, and the
   channel (volume, pan, sends) processes it frame by frame.
3. Then the audio thread sums the sends into the return tracks and the
   direct outputs into the master, in the track order. The return chains
   and the master chain process the whole block (they have no automation),
   then the limiter. The sums have the same order as frame by frame, so the
   output did not change to the bit.
4. Step 2 does not depend on other tracks. A `WorkerPool`
   (`sounder-engine/src/workers.rs`) can do it on several threads:
   - The UI thread starts a fixed number of threads. The pool never
     allocates or locks after the start.
   - The audio thread publishes a job with one atomic word (generation and
     next track). Workers and the audio thread claim tracks with a
     compare-and-swap. A claim of an old generation fails.
   - An idle worker spins for 0.1 ms, then parks. At the end of each block
     the audio thread calls `WorkerPool::rest`: the idle workers then park
     at once, because no job comes before the next block. The audio thread
     wakes them with `unpark` (a system call that does not block).
   - The engine uses the pool only for a heavy project: the load of a block
     (the work of all threads as a part of the block time) over 50 % turns
     the pool on, and a load under 30 % turns it off. A light project plays
     on the audio thread only: spinning workers cost CPU and give nothing
     there (phase 85, D86).
   - A track with a CLAP or VST3 plugin always runs on the audio thread.
     The built-in Sounder synths in the Sounder process are part of the
     program: workers can run them (`Device::needs_audio_thread`, phase 119).
5. The mix in step 3 has the same order of operations with and without
   workers. Thus the output is the same to the bit (a test checks this).

Measurement (`cargo bench -p sounder-engine --bench tracks`, a block of 512
frames, each track with a looped clip, an EQ, a compressor and a reverb, 8
processor threads, 3 workers, quiet system):

| Tracks | One thread | Worker pool |
|--------|------------|-------------|
| 32     | 2.06 ms    | 0.63 ms     |
| 64     | 4.05 ms    | 1.18 ms     |

On the same machine with other programs busy (load average 3), the pool was
slower: 24 tracks took 4.03 ms with the pool and 1.36 ms without it. A
worker that the system stops while it holds a track makes the audio thread
wait. Thus the default was 0 workers (Settings: "Worker threads") until
phase 81. Phase 81 measured the demo in real time (a sleep after each block
until the next block is due) with real-time priority: the pool with the
workers on their own cores has a lower p99 than one thread, so the default
is now the physical cores less one.

Phase 52 measured again (3 workers, 8 processor threads, load average 2 to
3.7, other programs open). `SOUNDER_BENCH_PAUSE_MS=2` puts a pause after
each block, like the wait for the next callback, so the workers park and
wake up as in the program. `SOUNDER_BENCH_RT=1` gives the workers real-time
priority.

| 32 tracks                         | One thread     | Worker pool    |
|-----------------------------------|----------------|----------------|
| No pause                          | 2.87 to 2.97 ms | 1.08 to 1.13 ms |
| No pause, real-time workers       | 2.97 to 2.99 ms | 1.10 to 1.27 ms |
| Pause of 2 ms                     | 2.64 to 2.98 ms | 1.57 to 2.62 ms |
| Pause of 2 ms, real-time workers  | 2.59 to 3.08 ms | 2.29 to 2.55 ms |

A worker that wakes up for each block costs most of the gain. Real-time
priority did not change the times on this system. The default stayed 0
workers until phase 81 (see the decision log of `dev_plan.md`).

### The cost of a block

Phase 80 made the work of each block smaller. The output stays the same: an
offline render of the demo is the same to the bit in 99.8 % of the samples,
and the other samples differ by less than 1e-7.

- **Flush-to-zero.** `sounder_core::denormal::flush_denormals` turns on
  flush-to-zero and denormals-are-zero for the thread (MXCSR on x86_64, FPCR
  on aarch64). `Engine::process`, each worker, each job thread and the plugin
  process call it. A filter that decays to silence no longer costs 80 times
  more than a loud signal. The biquad also keeps its state at 0 below 1e-20.
- **Parts with clips only.** A part of a track that has only arrangement
  clips (no instrument, no MIDI, no input, no session clip) reads the clips
  in one loop. The first frame of the part does the full work: the
  automation read and the transport for the devices.
- **A channel that does not move.** If the volume, the pan, the mute fade,
  the crossfader and the sends do not move and the channel has no delay, the
  channel processes the part with one gain. The pan gains are kept until the
  pan moves.
- **The device chain.** A device with no side-chain and a bypass that does
  not move processes the whole part (`Device::process_frames`). The
  modulators move their phase for the whole part and compute the value only
  for the last frame, the one that the engine reads.
- **Silent tracks sleep.** While the transport stops, a track, a return
  track or the master chain skips the block if no input comes, nothing moves
  and it gave only silence for longer than its delay lines and one block. A
  track with a modulator, a plugin, a rack, a loudness meter or a scope does
  not sleep. A pad click, a note of the piano roll, MIDI input, an input that
  the track monitors and the transport start wake it in the same block.
  "Silence" is a level under -140 dBFS: the filters of a drive, a saturator
  or a compressor decay to a tiny constant (about -230 dBFS), not to an
  exact zero, and an exact test kept those tracks awake (phase 85, D86).
- **No work without a voice.** Synth version 2 skips its voices while no
  voice sounds, and a device scans its parameter ramps only while a ramp
  moves. The EQ, the compressor, the sampler and the test tone keep their
  gains until the values move.

The numbers are in the phase 80 notes of `dev_plan.md`.

Phase 81 removed the spikes and made the worker pool the default:

- **The convolution reverb** spreads its work over the frames (see the
  device notes below). A 4 s impulse costs 51 µs for a block of 512 frames
  (it was 291 to 343 µs) and at most 122 µs (it was 551 µs).
- **The worker threads.** The default number of workers is the physical
  cores less one (`sounder_io::realtime::physical_core_count`, from the
  topology in `/sys/devices/system/cpu`). Each worker keeps to the logical
  CPUs of its own physical core (`keep_worker_apart`): two workers never
  share the two threads of one core, and the first core stays free for the
  audio thread. The audio thread wakes the parked workers at the start of
  each block (`WorkerPool::wake`), so their wake-up time overlaps with the
  command and MIDI work. Old settings files keep their worker count.
- **The return tracks and the master** run their channel over the whole
  block when no automation lane reads inside it. The loudness meter of the
  master measures the block in one loop (`LoudnessMeter::process_block`).
- **The status bar** shows the audio thread and the workers apart:
  "CPU 8 % · workers 3 × 12 %", and "CPU idle" while nothing plays.

Phase 82 made the window cheap while nothing moves:

- **The idle window.** While the transport stops and nothing moves, the window
  draws one frame every 2 s (the check of the default output device). A wake
  signal (`sounder_core::wake::Wake`, one atomic counter) brings the news at
  once: the engine counts a transport start or stop and, while the transport
  stops, a meter over -100 dB, a sounding instrument and a session, scene or
  recording change. The MIDI input counts the controller and clock messages.
  The watch thread of the window (`src/gui/wake_watch.rs`) reads the counter
  15 times a second and asks for a frame after a change. The stopped window
  costs 0.0 to 0.3 % of a core (it was 1.4 to 2.0 %).
- **Less work in each frame.** The hover texts are made only under the pointer
  (`Hint::hint_with`). Knobs and slots out of view skip their texts and paint.
  The views share one tempo map for each change of the project. The notes of a
  MIDI clip in the Arrangement view are one cached mesh. The list of automation
  targets is made only in the open "A" menu.

Phase 83 made big projects (64 tracks, 64 × 16 slots, 200 clips) like the demo:

- **The project file text on a worker.** The text of a big project takes 3 to
  10 ms. The check for unsaved changes and the autosave copy the project on the
  window thread (0.2 ms: the audio and the MIDI data are shared) and make the
  text on a worker thread. Until the worker ends, the check gives "changed". A
  save, an open and a stop wait for a running autosave, so an old autosave
  never lands after a new save. The tests make the texts on the calling thread.
- **One render for many clips.** Clips and slots with the same audio, warp
  settings and tempo share one warp render. Before, each of the 512 audio slots
  of the stress project had its own render.
- **The open.** The project shows at once. Each audio file imports on its own
  thread, the clips are grey ("loading…") until their audio comes, and the
  overviews of the waveforms come from worker threads.
- **Scroll and zoom.** The waveform and the note shapes are in clip
  coordinates and cover a quarter of the view more on each side: a scroll only
  moves them. The waveform overview has levels (each level has the highest
  value of two values of the level before), so a zoomed-out column reads a few
  values. The Session view lays out only the rows, the headers and the slots in
  view.
- **The undo history** drops its oldest step from a deque.

Phase 92 made the playback of MIDI tracks cheaper (the TBM song with 9
Synth version 2 tracks: about half of the audio work):

- **Silent tracks sleep while the song plays.** A track that gave only
  silence skips the block when the play reaches no clip of the track in that
  block, no automation lane, session clip or recording input is on the track,
  its instrument can sleep (`Instrument::can_sleep`: no mono LFO, the effects
  of the synth are quiet) and each device is at rest (`Device::at_rest`: the
  EQ, the filter, the drive, the saturator and the utility, and a compressor
  with no gain reduction). A device with a free-running part (an LFO, the
  sample clock of Redux, an echo in a delay line) keeps the track awake. The
  sound is the same within 1e-6 (-120 dB): a sleep keeps only states under
  -140 dBFS and a gain reduction under 1e-5 dB.
- **Only the live voices.** Synth version 2 keeps a bit for each voice that
  sounds or waits for its start, and the frame loop visits only these voices.
  It visited all 32 voices two times in each frame before.
- **The effects of the synth sleep.** With no voice, the chorus, the echo and
  the reverb of the synth stop after 0.2 s of silence under -140 dBFS (4.5 s
  with the echo on, longer than the longest echo).
- **The ladder filter** makes its coefficients once for each control block
  (`LadderCoefficients`), not for each sample.
- **The oversampler** of the drive effects uses the polyphase form of its
  half-band filter: 33 products for each sample instead of 93. The drive and
  the saturator use `approx::tanh_fine` (error under 2e-6), keep their gains
  until a value moves, and run one channel for a mono input.
- **Ring buffers** go to the next index with a compare instead of `%`.

### Real-time priority

`sounder_io::realtime` (Linux): first `sched_setscheduler(SCHED_FIFO, 10)`,
else RTKit on the system D-Bus (`zbus`, already a dependency of `eframe`).
RTKit requires `RLIMIT_RTTIME`: Sounder sets the hard limit to the RTKit
maximum (200 ms) and the soft limit to half of it. At the soft limit the
`SIGXCPU` handler sets all threads that RTKit promoted back to
`SCHED_OTHER | SCHED_RESET_ON_FORK` (without the flag a normal user gets
`EPERM`). Without the handler the kernel kills the process at the hard
limit: a first test with `alsa:null` (a device that never waits) got
`SIGKILL` after 0.2 s.

- The audio thread writes its thread ID (`gettid`, once) in the first
  callback. The controller promotes it in `tick`.
- The workers call the start function of `WorkerPool::with_start` before
  their loop. A worker sleeps 20 µs after 20 ms without a sleep: with small
  blocks it can otherwise spin from job to job and reach the limit.
- Setting `realtime` (default on), console `info`.

### CPU load

- The engine measures the time of each callback with the monotonic clock
  (`Instant`, no blocking system call) and sends the load (time divided by
  the audio time of the block) in each block status.
- Each track adds its processing time. Every meter interval (30 ms), the
  engine sends the load of each track (`Status::TrackLoad`).
- The controller averages the engine load over 0.5 s and keeps the peak.
  The window shows it in the status bar and in each track strip.
- A device chain reads the clock one time for each device and part (see
  [Blocks and worker threads](#blocks-and-worker-threads)), not for each
  frame. Every meter interval the engine sends `Status::Device` (output peak,
  largest gain reduction, load) for each effect device and
  `Status::Instrument` (output peak, voices, note starts, load) for each MIDI
  track. The instrument load is the time of the clips and the instrument of
  the track. The extra clock reads did not change the time of the tracks
  benchmark: 8 and 32 tracks stayed inside ±4 % (the noise on this machine).

### Device feedback

- The engine keeps the meter values of each device in the device node: no
  allocation, no lock. The dynamics devices (compressor, gate, glue
  compressor, multiband, limiter) give their gain reduction through
  `Device::gain_reduction`, the built-in instruments give their voices through
  `Instrument::active_voices` (a plugin gives 0).
- The spectrum display: `Command::SetScope(device)` gives one fixed queue
  (`rtrb`, 8192 samples) to one effect device. The device pushes the mono sum
  of its output. The engine takes the queue back before an old graph goes to
  the UI thread and gives it to the device in the new graph.
- The controller (`src/controller/feedback.rs`) keeps the last values and the
  samples. `sounder_ui::spectrum` makes the levels with an FFT of 2048 samples
  (Hann window) every 30 ms. The levels fall 48 dB per second.
- The tuner: the controller finds the pitch of the last 2048 samples of the
  spectrum queue with `sounder_dsp::analysis::detect_pitch` (YIN) at each
  analysis. Only a tuner device that the display shows starts this work.
- The curves come from the parameters, not from the signal:
  `sounder_dsp::effects::eq::response_db` (the biquad formulas) and
  `sounder_dsp::effects::filter::response_db` (the analog prototype of the
  state variable filter, exact after the bilinear transform). Tests compare
  them with the measured gain of a sine.
- Loudness (`sounder_dsp::loudness::LoudnessMeter`, ITU-R BS.1770-4, EBU R 128,
  EBU Tech 3341 and 3342): the K-weighting, steps of 100 ms for the momentary
  (400 ms) and the short-term (3 s) windows, histograms of 0.1 LU bins with
  the power sums for the gates of the integrated loudness and of the loudness
  range, and the true peak from a 4 times polyphase interpolation (48 taps).
  The memory is fixed, so the meter runs in the audio thread. The loudness
  meter device reports its values through `Device::loudness` and
  `DeviceStatus::loudness`. The engine measures the master output (before the
  metronome, the preview and the output limiter) while the transport plays,
  sends `Status::MasterLoudness` with the meter values, and starts again at
  each play start. `Command::ResetLoudness` clears a meter device or the
  master. The mix export measures the written samples (`ExportSummary::loudness`).

### Settings

- `src/settings.rs` reads and writes the settings file (RON) in the user
  configuration folder. Each value has a default (`#[serde(default)]`), so
  an old file loads.
- Command line flags change the settings for one start, not the file.
- The Settings window (`src/gui/settings.rs`) applies the values through
  the controller. A change of the output, the sample rate or the threads
  restarts the output with the restart path of a lost device.

### Devices

- `sounder_dsp::Device` is the interface of all devices: `process` (one
  stereo frame), `process_block` (a block, for benchmarks), `set_param`,
  `latency`, `set_tempo` and `reset`. `Instrument` adds note events to it.
- The transport and the clip launches are exact to the sample. A chain calls
  `process` for each frame, one device after the other over a part of the
  block (see [Blocks and worker threads](#blocks-and-worker-threads)).
- The project model keeps each device as plain data (`DeviceModel`): ID,
  kind, parameter values and bypass. That is the saved state of a device.
  A plugin reference (`PluginRef`) also keeps the favorite parameters, as
  CLAP parameter IDs, so a new plugin version with other indices keeps them.
- Instruments and hardware (phase 72):
  - The sampler plays zones (`sounder_model::SampleZone`): a sample, keys,
    a root, velocities and a round-robin group. `sounder_model::zones` maps a
    folder by the file names. A voice keeps its zone, and a stolen voice gets
    the new zone after its fast release.
  - The external instrument (`sounder_dsp::external`) gives the device input
    channels of its parameters as its output, and reports its latency
    parameter, so the graph compensates it. A change of its `Measure` counter
    sends one click and counts the frames until the input passes 0.1. The
    result reaches the controller as the display value of the instrument
    status. The input, the channels and the latency are parts of the graph:
    a change makes a new graph.
  - The convolution reverb (`sounder_dsp::effects::convolution`) is an
    overlap-save convolution in two segments. The head (the first 7680
    frames of the impulse) has parts of 512 frames. The tail has parts of
    4096 frames. One complex FFT (`rustfft`, with AVX, SSE or NEON) carries
    both channels (left real, right imaginary). The products of the older
    head parts and all the tail work (the FFT, the products and the inverse
    FFT) are spread over the frames of the next block, so no block does the
    work of the whole impulse. The tail starts late enough in the impulse
    that its result is ready in time. Its latency is 512 frames. The hall
    uses about 0.5 % of one core in a release build (phase 81). The controller imports impulse files into
    `sounder_engine::impulses()` at the engine rate, then makes a new graph.
    A device with a file that is not loaded yet is silent.
- A copy of a device (duplicate, paste, a move to another channel) is a new
  device with a new ID: the plugin host starts a new instance with the saved
  state. A graph swap moves a device state only inside the same chain, so a
  move to another chain cannot keep the running instance.
- `sounder_engine::device_params` gives the parameter list of a device kind.
  The window and the console make their controls from this list.
- Run the benchmarks with `cargo bench -p sounder-dsp` (devices and the warp stretch).
- `Device::instance_key` identifies a plugin instance (0 for built-in
  devices). A graph swap moves a device to the new graph only if the keys
  are the same.
- The drum machine (`sounder_dsp::drums`) has 16 pads with 23 parameters
  each, in one flat list (`pad_param(pad, param)`). `next_frame_pads` gives
  the main output, the output of each pad that plays to its pad chain, and
  the pad sends. The pad sends go to the send outputs of the track, after a
  delay of the track latency.
- The step view does not keep its own data. `StepSettings` in a MIDI clip
  (step length, swing, row lengths) tells how to read the notes as steps.
  The note `chance` (1 to 100 %) is the only new note field: the MIDI clip
  player skips a note by chance at each pass.
  The row and pattern tools (`steps::{shift_row, fill_row, random_row,
  euclid_row}`, `StepSettings::row` and `write_row`) work on the steps of
  one row and write the notes again.
- Note repeat (`sounder-engine/src/note_repeat.rs`) acts only on the live
  input of a track (MIDI input, computer keyboard, pad clicks). The clip
  notes go past it. The controller keeps one repeat track and sets it on
  each new graph.
- The synth (`sounder_dsp::synth2`, `InstrumentKind::Synth2`) has 222
  parameters in a fixed index order (constants in the module). The classic
  synth (`sounder_dsp::synth`, `InstrumentKind::Synth`) stays for old
  projects: `crates/sounder-engine/tests/classic_synth.rs` renders a version
  10 project with it and compares a hash of the samples with the render before
  the synth version 2. `synth2::from_classic` and `classic_param_map` convert
  a classic synth (`Controller::convert_synth`).
- Synth voices: the parameters that no slot modulates come from plans that
  the synth makes when a value changes (`OscPlan`, `FilterPlan`, `Copies`).
  A voice caches its pitch increment and its filter coefficients, so a held
  note needs no `exp2` and no `tan` for each sample. `approx` has the fast
  `exp2`, `tan_pi`, `sin_cycles` and `tanh` of the voices. The wavetables
  (`wavetable`) come from harmonic spectra with an inverse FFT, with ten
  band-limited copies of each wave.
- The synth panel (`src/gui/synth_panel.rs`) reads the pictures from
  `synth2::display` (wave cycle, filter response, LFO shape, used matrix
  slots) in the UI thread. The scope and the spectrum of the filter page come
  from the instrument scope queue (`Command::SetInstrumentScope`,
  `EngineHandle::read_instrument_scope`): one track at a time, lock-free.
- The shared filters are in `sounder_dsp::filter`: `Svf`, `StackedSvf` (12
  and 24 dB, also the filter of Supernova), `Ladder` and `Formant`, and in
  `filter::more` `Diode`, `SallenKey`, `Phaser`, `Comb` and `Drawn`. The
  glide (`sounder_dsp::glide`) is shared with the synth plugins.
- The voice route of the synth (`sounder_core::route::RoutePatch`, model
  field `route`) compiles in the graph build into a flat `Schedule`
  (`synth2::route`, fixed arrays). A graph swap moves the new route into the
  running synth with `Instrument::voice_route` and `VoiceRoute::take_from`:
  the boxes change places, the audio thread does not allocate. The insert
  effects of a voice are in `synth2::insert`. An empty route is the fixed
  flow: the voices take their older code. The Route page of the panel
  (`src/gui/route_page.rs`) draws the route and sends one action for each
  change (`Action::LinkNodes`, `UnlinkNodes`, `RoutePreset`, `ClearRoute`,
  `FilterResponse`). `src/gui/point_editor.rs` is the point curve editor of
  the drawn filter response and the remap curve.
- The effect chain after the voices is `synth2::fx::Chain`: ten effects (the
  Sounder ensemble, phaser, chorus, echo, reverb, EQ and filter, the older
  drive with more modes and an OTT-style compressor) in the order of the
  parameters "FX chain 1" to "FX chain 10". The chain keeps a list of the
  effects that are on, so an empty chain costs one test for each frame. The
  Mod kit moves the main knobs (`FX_TARGETS`) with the modulation of the
  newest voice, once for each control block.

### Racks

- A rack holds parallel chains. Three uses, one engine type
  (`sounder-engine/src/rack.rs`, `Rack`):
  - an audio effect rack (`DeviceKind::AudioRack`) in a device chain;
  - an instrument rack (`InstrumentKind::Rack`): each chain has a synth and effects;
  - the drum machine: each pad can play through its own pad chain.
- A MIDI effect rack (`DeviceKind::MidiRack`) is in `midi_fx.rs` (`MidiRack`):
  its chains are MIDI effect chains.
- The model (`sounder-model/src/rack.rs`): `RackModel` (chains, macro
  mappings, macro names), `RackChain` (devices, a chain instrument, key,
  velocity and selector zones, volume, pan, mute, solo), `MacroMap`. A rack
  device keeps it in `DeviceModel::rack`, an instrument rack in
  `InstrumentModel::rack`. Drum pad chains are `InstrumentModel::pad_chains`.
- Rack parameters (`sounder_dsp::rack::PARAMS`): 8 macros (0 to 1), the chain
  selector (0 to 127) and the mix. So automation, MIDI learn and presets of
  the macros use the normal device and instrument parameter paths.
- A macro sets each mapped parameter to `min + (max - min) * macro`. The
  engine does it at once. The controller also writes the values into the
  model, so the next graph has them.
- Devices in racks have project-wide device IDs. `Project::device`,
  `device_mut`, `remove_device`, `move_device` and `device_place` find them in
  all rack chains and pad chains. `ChainRef` names a device list: a channel,
  a rack chain, an instrument rack chain or a pad chain.
- Blocks: an audio rack copies its input to each chain buffer, each chain
  processes the block, and the rack adds the chains with their gains. An
  instrument rack keeps the frames of its chain instruments in
  `next_frame` and processes the chain devices in `Instrument::render_block`,
  which the track calls after the sources of each part of a block.
- Latency: each chain gets a delay to the latency of the slowest chain. The
  rack reports that latency, so the track compensation includes it.
- Graph swap: chains match by their index. Devices in a chain keep their
  state by ID, a chain instrument of the same kind keeps its voices, the drum
  machine keeps its voices. `Instrument::as_any_mut` lets the graph find the
  `Rack` of an instrument.
- Chain instruments: only the built-in synth (`InstrumentKind::CHAIN`). A
  chain instrument has no samples, so the project file keeps it as plain data.

### Browser and preview

- `crate::browser::scan` makes the catalog (`Catalog`, a flat list of
  `Entry`): the built-in devices, the plugins of the plugin catalog, the
  preset folders, the demo folder and the user folders of the settings (at
  most 20 000 files and 8 levels for each folder, hidden files skipped). The
  window runs the scan in a worker thread when the folders or the plugin
  count change, after "⟳" and after a preset save.
- `Controller::use_item(item, place)` is the only path from the browser into
  the project. The window (double-click, drag and drop) and the console
  (`additem`) use it. Each item kind chooses the action from the place: a new
  instrument or track, `insert_device`, `replace_device`, `load_preset`,
  `load_kit`, `load_sample` or `load_into_slot`. A preset on a new device is
  two undo steps (the add and the load).
- The preview: the importer loads the file off the audio thread
  (`ImportKind::Preview`). The controller sends the buffer with
  `Command::Preview` and keeps its own `Arc`, so the audio thread only
  decrements the count. `Controller::tick` drops the buffers that the engine
  let go. The engine plays the buffer once with a 5 ms fade in and out,
  before the output limiter, at about -3 dB.
- The cue output (phase 77): with `Command::SetCue(Some(gain))` and an output
  device of 4 or more channels, the engine writes the preview to channels 3 and
  4 with the cue gain and not into the master. With 2 channels, or with the cue
  off, the preview stays in the master. The settings file keeps the switch and
  the volume (`cue_output`, `cue_volume`). The cue of a track (pre-listen of a
  track on the cue output) is not done.
- Sampler warp (phase 77): a `SamplerSample` with `warp` gets a warp render for
  the project tempo from the warp queue (`WarpTarget::Sample`). The graph plays
  `SamplerSample::playback`: the render if it is ready, else the sample.
- Timeline clip envelopes (phase 77): the graph compiles the envelopes of each
  timeline clip into `ClipLanes` with the clip start and end. At each
  automation read in the arrangement, the envelopes of the clip at the play
  position apply after the lanes of the track, and the lanes stop at the clip end.

### MCP server for agents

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
   console line and runs `console_app::execute`. After a call,
   `Controller::squash_history` makes one undo step "Agent: <tool>" from all
   steps of the call. Each answer has one envelope (`mcp::envelope`):
   `{"summary", "result", "messages"}`. The summary is always there. A list
   goes into `result.items`, a text into the summary. The server puts the
   envelope on the answers of the window and of `task_next` too, and writes
   the keys in this order (`mcp::envelope_text`). The tool descriptions name
   the main fields of `result` (`tools::ANSWER_FIELDS`).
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
     render cache) or one note of a preset (`checks::prepare_preview`) and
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
     the voice route, the patch). A write reads the whole object first
     (`plan`): each error gets its path, and the parts become one
     `controller::synth_edit::SynthEdit`. `Controller::apply_synth_edit` calls
     the setters of each part (`set_waves`, `set_route`, `set_mods`,
     `set_instrument_params`, `set_patch`) in one undo step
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
     (`LoudnessMeter`), the tone curve (`checks::tilt`) and the 7 bands
     (`checks::broad_bands`), the width in 3 bands (`hearing::listen`), and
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
     the mix against the loudness alone.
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
     sustain of 100 %, a one-shot sample pad Release) and when no try sounds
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
     preset, from a preview of one note (`mcp::describe`, an ignored test
     writes the file again). `presets::all_tags` adds the tags to the browser.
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
   (`ConsoleCommand::paths_mut`), and refuses `rescan` and `quit`. Numbers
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
   - "Ask the agent…" in the track, clip, slot, device, master, browser and
     ruler menus and in the palette sends `AgentAction::Ask` with an
     `AskTarget`. `Companion::ask` puts a task in the queue with the text,
     the level (`ReadOnly`, `Suggest`, `Apply`), the scope (`scope_of`: the
     tracks that the agent can change, and if it can change the returns and
     the master) and the context (`context_of`).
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

### Plugin host

The crate `sounder-plugin` uses `clack-host` (MIT or Apache-2.0) for CLAP
and the `vst3` COM bindings (MIT or Apache-2.0) with `libloading` (ISC) for
VST3.

At the start of the window, `Controller::start_with_plugin_cache` takes the
catalog of the scan cache (`catalog::cached`, no file loads) and starts the
scan of the changed files in the scan thread. The status bar shows
"Plugins: 12 of 50 scanned". While the scan runs, a plugin of the project
that is not in the cache waits ("waiting for the scan", no error notice).
At the end of the scan the catalog changes and the render graph compiles
again, so the plugin loads. `--mcp` and `--console` scan before the first
command, as before.

The scan (`catalog::scan_with`) tells a callback about each file before it
reads it, and reads again only the files that a filter selects. The
controller sends the progress to the window (`Controller::plugin_scan_progress`)
and starts a scan of one failed file (`Rescan::File`). `PluginHost::sync_param`
gives a VST3 controller each value that Sounder sets (`setParamNormalized`),
and `Controller::sync_automated_plugins` gives it the arrangement automation.
`PluginHost::crash_count` counts the crashes of each plugin process.
A graph swap moves a running plugin to the new graph by its instance key
(`Device::instance_key`). First the devices match by their place
(`DeviceChain::take_state_from`), then `DeviceChain::take_plugins_from` finds
each stand-in that is left (`Device::is_stand_in`) in all chains and racks
of the old graph, so a plugin that moves into a rack keeps its instance. The
stand-in tells the same audio input flag as the running plugin (the host
keeps it in its record). The parameter values go to a plugin over several
blocks, 128 in each block (`PendingValues`): at the start
(`PluginProcessor::set_start_params`) and after a swap (`Device::set_params`).
Thus a plugin with more parameters than the event list of one block (512,
or 256 for a plugin process) loses no value.
A plugin process tells Sounder about a restart request (`Reply::Restart`),
new parameter descriptions and an audio input port of an instrument
(`StartedPlugin`). The second audio input bus of a VST3 effect is its
side-chain bus (`Runner::side`, `PluginHost::takes_sidechain`). VST3 note
expressions use the pitch as the note ID.

1. The UI thread owns each plugin instance (the CLAP main thread). The
   render graph owns its `PluginProcessor`. `PluginHost` is a
   `sounder_engine::PluginProvider`: `compile_with` asks it for the
   processor of each plugin device and plugin instrument.
2. For a plugin that runs in the current graph, the provider gives a
   stand-in with the same instance key and latency. The graph swap moves
   the running processor into the new graph. Thus a structural change does
   not start a plugin again, and the plugin keeps its state.
3. The engine processes one frame at a time, but a plugin processes blocks.
   The processor collects 64 frames, calls the plugin for one block, and
   gives the result frame by frame during the next block. The latency of a
   plugin device is 64 frames plus the latency of the plugin. The latency of
   a plugin instrument is part of the latency of its track.
4. Notes and parameter changes become CLAP events with their frame position
   in the block. The event buffers and audio buffers are made before the
   processor goes to the audio thread. The process path does not allocate.
5. A processor that is dropped sets a flag. Then `PluginHost::collect`
   deactivates the instance and frees it in the UI thread.
6. Parameter changes that the plugin makes itself (for example in its
   window) go to the UI thread through a queue and change the project model.
7. A plugin that is not in the catalog, or does not load, becomes a
   `MissingPlugin` stand-in: an effect passes the signal through, an
   instrument is silent.
8. The export makes its own `PluginHost` with new instances of the plugins.

9. Each plugin block gets the transport at its first frame: tempo, song
   position in quarter notes, bar start, time signature and play state.
   The engine tells the devices the transport at the start of each graph
   block and after each jump (`Device::set_transport`). The plugin
   processor moves the position forward to the start of each plugin block.
10. Plugin parameters keep the unit and the section of the plugin
    (`PluginParam::unit` and `module`). The host reads the unit from the
    text of the default value (`440 Hz` gives `Hz`) and the section from the
    CLAP module path. `plugin_params` maps `Hz`, `s` and `dB` to the Sounder
    units, other text to `Unit::Suffix`, and gives a log scale to a range
    with `max / min >= 100`. When a plugin starts with a parameter list
    that has the same IDs but other descriptions (a project of an older
    Sounder), the controller takes the new descriptions
    (`PluginHost::take_param_updates`). The Sounder synths give their
    sections in `SynthDef::GROUPS`.
11. Plugin presets are files (`<plugin ID>/<name>.sounderpreset`, RON) with
    the plugin state. Factory presets are in `presets/` (next to the program
    or in the source tree), user presets in `presets/` in the data folder.
12. VST3 (`sounder_plugin::vst3`): the `PluginProcessor` has a `Runner`
    for each format (`clap_runner.rs`, `vst3/runner.rs`). The 64-frame block
    logic is the same. A VST3 instance (`vst3/instance.rs`) has a component,
    an audio processor and a controller (one object, or a separate controller
    with `IConnectionPoint`). The host gives `IHostApplication`,
    `IComponentHandler`, `IBStream`, `IParameterChanges` and `IEventList`
    objects (`vst3/com.rs`). The parameter queues, the event list and the
    bus buffers are made at activation, so the process call does not
    allocate. The plugin ID of a VST3 plugin is its class ID in 32
    hexadecimal digits. `PluginRef::format` (default CLAP) tells the format.
    The project state of a VST3 plugin is `SVS3`, the length of the
    component state, the component state, then the controller state.

Crash protection: the scan runs each new file in a child process. A
running plugin is in the Sounder process by default. The option "Run in own
process" (`PluginRef::isolated`, saved in the project) runs it in a plugin
process (`sounder_plugin::isolation`):

1. Sounder starts itself as `sounder --plugin-host <FILE>`. `<FILE>` is a
   temporary file with shared memory (`memmap2`): a ring of 40 slots, each
   with the input, the output, the transport and the events of one plugin
   block of 64 frames. All fields are atomics. On Unix the file is removed
   after the start, and the map stays.
2. At the end of each plugin block, the `RemoteProcessor` in the audio
   thread writes the block into the next slot and reads the result of the
   block `lag` blocks ago. The child processes the slots in order. The
   audio thread never waits. The engine processes all plugin blocks of one
   audio callback at once, so the lag covers one callback and one block
   (`isolation::lag_blocks`: 9 blocks for 512 frames). The plugin gets
   `lag × 64` frames more latency, and the engine compensates it.
3. A slot that is not done in time is a dropout: an effect plays its dry
   input, an instrument plays silence. The device box shows the dropouts.
4. The control channel is the standard input and output of the child: one
   RON line `(id, request)` for each request (start, state, preset load,
   window) and `(id, reply)` for its answer with the same ID. Sounder skips
   an answer with an old ID: a late answer never goes to the next request.
   Parameter changes that the plugin makes itself and restart requests come
   as lines with the ID 0. The child is always the same program file as
   Sounder, so both sides use the same form.
5. The UI thread checks each child: a child that stops, or that does not
   finish a block for 2 s, is a crash. Sounder stops a hung child, keeps the
   last state of the plugin (a copy every 5 s) and shows "crashed" with a
   "Restart" button.
6. A change of the audio callback size can change the lag. Then the plugin
   processes start again (`PluginHost::set_audio_block`).

The test plugin `org.sounder.test.fault` stops its process or hangs on
request. The tests in `crates/sounder-plugin/tests/isolation.rs` use it with
the test program `sounder-plugin-host`.

### Audio clips

- A track has a list of timeline clips (`TimelineClip` in `sounder-model`).
  The render graph has one clip player for each audio clip and one MIDI
  player for each MIDI clip. A graph swap keeps the play state of each clip
  by its clip ID.
- A clip is a part of an audio source at a position on the timeline in ticks.
  The source is a buffer in memory or a stream cache. A looped clip can start
  inside its content (`loop_offset`), for example after a split.
- The clips, slots and samples of one file share one buffer in memory. The
  importer keeps a weak reference to each decoded file by its path, the
  engine sample rate, the change time and the length of the file. A second import of the
  file gives the same buffer while a clip keeps it, and an import of the same
  file that runs at the same time waits for the first decode. A changed file
  decodes again. Streamed files are not in this table. `project_info` lists
  each buffer one time (`audio_buffers`). Measured with 96 clips of 8 demo
  loops (phase 122): 436 MB RSS before, 74 MB after (8 buffers, 15.8 MB).
- The player follows the transport. When the position jumps (play, locate,
  loop wrap), the player fades out the old position and fades in the new
  position in 4 ms. When the transport stops, the player fades out in 4 ms.
  Thus there are no clicks.
- Each clip has a short fade at its start and at its end (4 ms).
- The engine mixes all tracks in stereo. A mono clip plays on both sides.

### Timeline edits and undo

- The edits (move, trim, split) are pure functions of `TimelineClip`. A trim
  of the start keeps the content in place on the timeline.
- The length of an audio clip without loop comes from its content: frames
  at the project tempo, or at the original tempo if warp is on.
- Each edit of the controller first records an undo step: a copy of the
  project (`History` in `sounder-model`). A copy is cheap, because the audio
  data and the MIDI clips are shared through `Arc`. Fast edits of the same
  control (for example one fader drag) give one step.
- Changes that are not edits of the user (the audio of an import for a new
  sample rate, a warp render, the clips of the demo) go into the current
  project and into all states of the history.
- "Delete time" (`Project::delete_time`) cuts a range out of the full song:
  the clips and take lanes of all tracks, the automation of the tracks, the
  return tracks and the master, the locators, the tempo points and the time
  signature changes. The automation of session slots stays, because it is
  relative to its clip. A ripple delete or move of clips changes only the
  clips of their tracks.
- A scrub (`Command::Scrub`) plays the transport for 0.12 s after each
  pointer move. The block status does not count it as a play: no loudness,
  no resample recording, no metronome and no MIDI clock start. The controller
  refuses a scrub during an arrangement recording.

### Automation in the engine

- The model keeps the automation as plain data: `AutomationLane` (target,
  `Envelope` with sorted points, override flag) in `sounder-model`. A track
  has its arrangement lanes, a slot has its clip envelopes.
- The compiler gives each track a list of lane nodes (point arrays) for its
  arrangement lanes and for the clip envelopes of each slot. Lanes without
  points and overridden lanes are not in the graph. A change of the points
  makes a new render graph.
- The graph reads the lanes every 32 frames at the position of the clip
  players. A lane node keeps the index of the last point, so a read in play
  order needs few comparisons and no allocation.
- Volume, pan and send levels follow the envelope in straight lines: each
  read starts a ramp to the next value that ends at the next read. The first
  ramp after a start is 20 ms long, so the start of automation has no click.
- Device and instrument parameters get the value at each read. The device
  smooths it (20 ms), so a fast curve has a small delay.
- When a lane stops (a session clip takes the track, a clip stops, an
  override), its parameter goes back to the value of the model in a 20 ms ramp.
- On a graph swap, the automated mixer values continue. A value without a
  lane in the new graph goes back to the model value.
- Each point has a curve for the segment after it (`sounder_model::automation::shape`,
  a power curve). A curve of 0 is the straight line of before.
- Return tracks and the master have arrangement lanes. The graph reads them
  at each block for the devices and the crossfader, and every 32 frames for
  the volume and the pan.
- `Command::TrackNote` plays a note on the instrument of one track: the
  piano roll uses it to play the notes that the user clicks.

### Modulators in the engine

- A modulator (`DeviceKind::Lfo`, `EnvelopeFollower`, `StepModulator`,
  `RandomModulator`, DSP in `sounder_dsp::modulator`) is a device of the chain
  that lets the audio pass. Each frame it makes an output value, and
  `Device::modulation` gives it (`None` for other devices). The envelope
  follower takes the side-chain input when the device has one.
- `DeviceModel::modulation` keeps the targets: an `AutomationTarget` of the
  same channel and an amount from -1 to 1. Project format 12.
- The compiler (`automation::compile_mods`) makes one `ModNode` for each
  target of the modulators at the top level of a chain: the graph target, the
  control scale (dB for the volume and the sends, -1 to 1 for the pan, the
  `ParamInfo` scale for a knob) and the sources with their amounts.
- At each automation read, after the lanes, `TrackNode::modulate` sets each
  target to its base value plus the sum of output × amount on the control
  scale, clamped to the range. The base value is the value of the lane that
  plays, else the value of the model (`DeviceChain::param`, the strip and the
  send targets): a knob change by the user moves the base at once. Return
  tracks and the master do the same in `read_channel_automation`.
- A bypassed modulator gives 0. The model never changes: no undo step and no
  unsaved mark come from the modulation. The device meter of a modulator
  carries its output to the window (`DeviceStatus::display`) for the rings
  on the knobs.

### Warp

- `sounder_dsp::warp::render` makes the audio of a clip for the project
  tempo. A `TimeMap` gives the source frame for each output frame. Warp
  markers (`WarpMarker`: a source frame at a tick) make a line of straight
  parts; without markers it is one straight line (original tempo / project tempo).
- Warp modes (`WarpMode`):
  - Beats: cut at the transients, each part at its original speed, with a
    5 ms fade where a part does not join the next part.
  - Tones: WSOLA with frames of 40 ms and a search of ±10 ms.
  - Texture: grains of 100 ms with a small random offset.
  - Re-Pitch: cubic interpolation, the pitch follows the speed.
  - Complex: a phase vocoder (2048 points, hop 512) with identity phase
    locking. All channels use the phase advance of their sum.
- A transpose renders longer by `2^(semitones / 12)` and reads the result
  faster (all modes except Re-Pitch).
- Quantize audio (`audio_edit::quantize_markers`, phase 75) makes warp markers
  from the transients: the nearest transient of each grid step moves by the
  strength of its distance to the step. The grid starts at the content start.
  The render then plays the hits on the grid.
- The render runs in worker threads (`src/warp_render.rs`, the queue in
  `src/controller/warp_queue.rs` on the job queue of `src/job_queue.rs`), never
  in the audio thread: two threads on a machine with 4 or more cores, else
  one. The queue keeps the newest job of each clip and removes the waiting
  jobs of clips that need no render now. The clips that play render first:
  the timeline clips at the play position and the playing slots, then the
  other timeline clips, then the other slots. One tempo change starts the
  renders at once. A second change within 150 ms is a drag: the jobs wait
  150 ms after the last change, so a drag renders each clip after the drag.
  Each edit that compiles the graph (a move, a paste, a duplicate) also starts
  the renders that the clips need at their new place. The status bar shows
  "Render… N" while N renders wait or run. The result (`Stretched`) has the tempo
  and a key of the settings (`AudioTimelineClip::render_key`). The engine
  plays it as a normal clip: `AudioTimelineClip::playback` maps the frame
  values of the clip settings through the warp map.
- A tempo change is not a jump for the engine: the transport keeps its
  generation and counts a tempo generation. The player of a warped clip knows
  the tempo of its render (`AudioTimelineClip::playback_tempo`). Its grid
  position moves at `render samples per tick / transport samples per tick`.
  At a ratio other than 1 the player stretches the render in real time
  (phase 67, D50) and keeps the pitch:
  - Two grains of 2048 frames with Hann windows always overlap. Each grain
    reads at speed 1, and a new grain starts each 1024 frames.
  - The start of a new grain puts the middle of its window on the grid. A
    search of ±400 frames (normalized cross-correlation of 256 frames, a
    coarse pass at each fourth frame, then a fine pass) moves it to the place
    that joins best to the older grain (WSOLA). A grain is at most
    `1024 × |ratio − 1| + 400` frames from the grid, and the error does not add up.
  - At ratio 1 (the nudge ends) the next grain starts on the grid, and one hop
    later the player reads directly again.
  - The Re-Pitch mode reads the render faster or slower instead: its pitch
    follows the tempo.
  - The state is fixed in the player (`Voice::stretch`, the search memory
    `ClipPlayer::scratch`): no allocation in the audio thread.

  Thus a tempo change, a drag of the BPM field and the tempo nudge are heard
  at once, stay on the grid and keep the pitch. The new render replaces the
  stretch later with a crossfade of 20 ms: the player of the new render keeps
  the old source (`Handover`) and plays it out. The old source stays in the
  player until the next graph swap frees it in the UI thread.
- A warped clip that streams from disk gets no render (D51): it plays the
  real-time stretch all the time. Its "W" is grey, the hover text says that
  warp needs a clip in memory, and the project load gives one notice. Since
  phase 73 (D58) the controller accepts warp for such a clip, and the import
  reads the tempo in the name for a file of any length.
- The tempo guess of a new loop (`sample_info::loop_tempo`, phase 73) needs a
  clear beat (`sample_info::clear_beat`): a clarity of at least 0.2 and a
  transient within 20 ms of at least 3 beats and 40 % of the beats. "Warp" on
  a clip with no tempo in its name and no clear beat uses the length rule
  (`sample_info::length_tempo`): a power of two of beats, the tempo nearest
  to the project tempo.
- `sounder_dsp::onset` finds transients (spectral flux of the log magnitude,
  a moving median threshold, a search for the start of the rise), the tempo
  (autocorrelation of a pulse train at the transients, loop lengths of 1 to
  16 bars first) and drum hits (energy in three bands).

### Clip edits

- Reverse plays the content backwards in the clip player (clips in memory only).
- The loop seam crossfade (`ClipParams::seam_fade`) mixes the end of the
  content with the audio before `source_start`. Without that audio the seam
  has no fade.
- A crossfade between two clips makes them overlap and sets the fade out of
  the first clip and the fade in of the second clip to the overlap.
- Consolidate renders the clips of a range with the clip players
  (`src/audio_edit.rs`) into a file in `Renders`. MIDI clips merge at once.
- Slice writes one file for each slice into `Renders` and loads them into the
  pads of a new drum machine track. A MIDI clip plays the slices.

### Audio recording

- `sounder_io::record::AudioRecorder` opens the input device. The input
  callback copies the samples into a lock-free ring buffer (10 s). A writer
  thread writes one WAV file for each armed audio track, with the input
  channels of the track (`TrackRouting::external`).
- The input callback gives the capture time of the first frame on the engine
  clock (`MidiClock`). Each block status gives the block time, the position
  at the block start and the samples per tick. The output stream gives its
  latency. From these values, the controller finds the tick that was audible
  at the capture time.
- A count-in (`Command::CountIn`) clicks with the transport stopped and
  starts the play on the first sample after the last count-in bar. The audio
  of the count-in is cut away.
- With the loop on, each loop pass becomes a take lane (`TakeLane`); the last
  pass plays. Punch in and punch out cut the take to the loop range.
- The recorded files then go through the normal import (sample rate
  conversion, memory or disk).

### Streaming from disk

1. The import writes a long file as raw 32-bit float samples into a cache file.
   Thus the disk thread can read any chunk with one seek and one read.
2. Each streamed clip has a stream cache with 16 slots. Each slot holds one
   chunk of 32768 frames.
3. The clip player sets hints: the play position, the clip content start and
   the transport loop start.
4. The disk thread loads the chunks at the hints into free slots.
5. The audio thread reads the slots without locks. A seqlock (a tag before and
   after the read) finds a slot that the disk thread changed during the read.
   Then the read gives silence and counts a miss.

### Project files

- Versions: each save writes a copy with absolute paths into
  `<project>.sounder.backups/<UTC time>.sounder` (`project_io::write_backup`).
  The folder keeps 20 copies. The cleanup removes only files with the name
  form of a copy. A failed copy gives a notice and does not stop the save.

- `sounder-model/src/project_file.rs` has the file data: `ProjectFile`. The
  plain model types (channels, devices, automation, notes, clip settings) use
  `serde` directly. Tracks, clips, slots and instruments have file types,
  because the model keeps audio data there and the file keeps a path.
- A load (`ProjectFile::into_project`) gives clips with placeholder audio: an
  empty buffer that plays silence. The controller imports each file one time
  (`ImportKind::Open`) and puts the audio into all clips and slots of the
  file. The frame values change by the rate ratio if the device sample rate
  is not the rate in the file.
- Unsaved changes: each `&mut` method of `Project` gives the project a new
  revision number (`Project::revision`, from one global counter, so an undo
  copy keeps its number). The check compares a key of the revision, the
  transport, the mappings and the path. The key of the last save gives "no
  changes" at once. A new key compares the file text with the text of the last
  save, at most every 500 ms while the project has changes. Thus each change
  of the model counts, and the window does not make the file text each frame.
- A project file with `NaN` or `inf` outside the strings does not open
  (`ProjectFileError::NotFinite` names the line).
- `migrate` in `project_file.rs` changes a file of an older format version
  after the parse. Version 2 (phase 14) adds the `midi` flag of a track: a
  MIDI track can have no instrument. A version 1 file gets `midi` from its
  instrument. Version 2 also adds the optional track `color`. Version 3
  (phase 15) adds the scene settings (color, tempo, time signature, follow
  action) and the slot `launch` settings. They have defaults, so the
  migration of version 2 changes nothing. Version 4 (phase 16) adds the
  MIDI input and output routes and the monitor setting of a track, the
  controller values of MIDI clips and the MIDI learn connections. The
  migration changes the old `midi_out` flag into an output route to all ports.
  Version 5 (phase 17) adds the instrument kind `Drums`, the sample list of an
  instrument (`samples`, one entry for each pad) instead of one `sample`, the
  note `chance` and the step view settings of MIDI clips. The migration moves
  the `sample` of a sampler into `samples`. Version 6 (phase 27) adds racks
  (`rack` of devices and instruments) and the drum pad chains
  (`pad_chains`). A pad that played to return track N in version 5 gets a
  pad chain with a copy of the devices of that return track. Version 9
  (phase 30) adds locators, tempo points, time signature changes, the groove
  pool, the automation of the master and of the return tracks, and the curve
  of each automation point. All have defaults.
- Version 9 files can also have a clip `color` (slots and timeline clips) and
  the `hidden` notes of a MIDI clip (the notes after the clip end that a
  shorter length hid, step 34). Both are optional fields with defaults, so
  the version stays 9. Older builds ignore them.
- Version 10 (step 36) adds the note mute, velocity range and release
  velocity, the loop start of a MIDI clip, the MPE switch of a MIDI input
  route and the project scale. All have defaults, so the migration changes
  nothing. A version 9 build cannot open a version 10 file.
- Version 11 (phase 65) adds the warp settings of audio slots (`warp`,
  `warp_mode`, `markers`, `transpose` in the slot). A slot of an older file
  has no warp. The undo history keeps the transport values that the user set
  (`Project::transport`): the file keeps the transport in its own part.
- Version 12 (phase 69) adds the modulator kinds (`Lfo`, `EnvelopeFollower`,
  `StepModulator`, `RandomModulator`) and the targets of a modulator
  (`modulation` of the device: a target and an amount). A device of an older
  file has no targets. A version 11 build cannot open a version 12 file.
- Version 13 (phase 71) adds `solo_safe` of a mixer channel: a solo safe
  return track plays while other return tracks are soloed. A channel of an
  older file is not solo safe. A version 12 build cannot open a version 13
  file.
- Version 14 (phase 72) adds the zones of a sampler (`zones` of the
  instrument: a sample index, the keys, the root, the velocities and a
  round-robin group), the instrument kind `External`, the source track of a
  MIDI input (`midi_input.track`), and the device kind `Convolution` with an
  impulse file (`impulse`, an absolute path). An instrument without zones plays
  sample 0 on all keys. A version 13 build cannot open a version 14 file.
- Version 15 (phase 77) adds the warp of sampler samples (`sample_warps` of
  the instrument: the original tempo and the warp mode of each sample, in the
  order of `samples`) and the clip envelopes of timeline clips (`envelopes` of
  a clip: points from the clip start). The warp render of a sample is not in
  the file: Sounder renders it again after the load. A version 14 build cannot
  open a version 15 file.
- Version 16 (phase 86) keeps frozen tracks: the frozen audio track is in
  `tracks`, and its original track (with the same ID) is in `frozen`. An
  unfreeze puts the original back. The next IDs come after the IDs of the
  originals too. A version 15 build cannot open a version 16 file.
- Version 22 (phase 121) adds the height of the clip row of a track in the
  Arrangement view (`height` of the track, 24 to 200 points). A track of an
  older file has the default height. The load puts a height out of the
  limits at the limit. A version 21 build cannot open a version 22 file.
- Version 23 (phase 122) keeps the recipe of a wavetable of a formula or of
  harmonic levels (`recipe` of a table: the recipe version and the formula
  with the frame count, or the levels with the frame count and the morph)
  instead of its samples. The load makes the samples again with
  `sounder_core::wavedit::make`: the same bits as before the save. A change of
  the makers that changes the samples needs a new `RECIPE_VERSION`. A file
  with an unknown recipe version gives an error. Tables from audio files and
  edited tables keep their samples. Equal tables of a file share one copy
  after the load. A version 22 file opens without a change. The demo
  projects went from 1.5 MB to 0.33 MB (`tbm_v3.sounder`) and 0.83 MB
  (`neon_sakura_overdrive.sounder`). A version 22 build cannot open a version
  23 file.

### Offline render and export

1. `project_io::memory_project` makes a copy of the project with all
   arrangement audio in memory at the export sample rate. Streamed files,
   missing files and other sample rates load again. Warped clips get the
   time-stretch for the tempo.
2. `sounder_engine::render` makes its own engine and render graph, plays from
   the range start, stops the transport at the exact range end and renders
   the tail. A block never crosses the range end.
   `RenderSettings::workers` gives the engine a worker pool
   (`WorkerPool::parked`): the workers park at once when they have no track,
   they do not spin and have no real-time priority. The pool stays on for
   each block. The mix order does not change, so the file is the same to the
   bit with and without workers.
3. Threads (`project_io::export_threads`): the physical cores. The mix renders
   its tracks on all of them. Stems and session clips render one file on each
   thread at a time (`std::thread::scope`), each file on one thread. The
   progress is the mean of the files. The notice, the export window and the
   output of `--export` give the thread count. Phase 119 measured on a 4-core
   i5-1145G7 (`--export`, release build, wall time):

   | Project | Before | After |
   |---------|--------|-------|
   | `demo/demo.sounder` (38.2 s, mix) | 1.96 s | 1.75 s |
   | `demo/tbm/tbm_v3.sounder` (111.7 s, mix) | 25.9 s | 19.3 s |
   | `demo/jcore/neon_sakura_overdrive.sounder` (172.7 s, mix) | 53.1 s | 30.8 s |
   | `demo/tbm/tbm_v3.sounder`, 13 stems | 54.3 s | 21.0 s |

   The return tracks, the master chain and a group after its tracks run on
   one thread: they limit the gain of the mix. Phase 124 (Supernova renders
   its voices in slices, the instruments get each slice between two events in
   one call) gives the same bytes. `jcore` takes 29.1 s (was 32.3 s in the
   same run), `tbm_v3` 19.0 s, the demo 1.75 s.
4. `sounder_io::export::AudioExport` writes a WAV file (`WavExport`, through
   `hound`) or a FLAC file (`FlacExport`, through `flacenc`, pure Rust,
   Apache-2.0) into a temporary file and renames it at the end. An export
   that stops early leaves no file. FLAC keeps the samples in memory and
   encodes them at the end, with blocks of 4096 frames. `flacenc` puts the
   size of a short last block into the minimum block size of STREAMINFO;
   Sounder sets the minimum to 4096 again, because the format leaves out the
   last block and `symphonia` does not read the stream otherwise.
5. Dither (optional): TPDF noise of one step of the last bit, from a fixed
   xorshift sequence, so an export gives the same file each time.
6. Session clips: `project_io::session_jobs` makes one stem project for each
   clip slot, with the clip on the timeline from tick 0 for one pass.
7. In the window and the console, the export runs in a worker thread. The
   status bar shows the progress. The headless export (`--export`) runs in
   the main thread without an audio device.
8. The mix export measures the integrated loudness, the loudness range and the
   true peak of the written samples. The notice, the export window and the
   output of `--export` give them.

The MIDI export of the arrangement (`Controller::export_arrangement_midi`,
`midi_file::write_song`) writes a standard MIDI file of type 1: a track with
the tempo steps of the tempo map and the time signatures, then one track for
each MIDI track with its timeline clips as they play
(`audio_edit::merge_midi`).

MP3 (`sounder_io::mp3`): `Mp3Export` encodes with `rusty_mp3` (pure Rust,
Apache-2.0, no C library). `shine-rs` (LGPL-2.0) and `sori-mp3-enc`
(GPL-3.0) are not used because of their licences. The export renders at 44.1
or 48 kHz (the MP3 rates), so the audio files load again at this rate. The
encoder runs in the export thread, block by block. The file has:

1. An ID3v2.3 tag that Sounder writes itself: title, artist, album, BPM and
   key (`TIT2`, `TPE1`, `TALB`, `TBPM`, `TKEY`). ASCII texts are ISO-8859-1,
   other texts UTF-16.
2. The LAME-style Info (CBR) or Xing (VBR) frame with the encoder delay (528
   samples) and the padding. The encoder knows the frame count only at the
   end, so `finish` writes the complete frame over its placeholder.
3. The audio frames: joint stereo (mid/side or left/right for each frame).
   CBR 128 to 256 kbps uses the bit reservoir.

### Real-time safety check

In debug builds, the audio callback runs inside `assert_no_alloc`. If the
callback allocates or frees memory, the program stops at once. Thus each
real-time error shows during development. Release builds do not have this
check.

The test `crates/sounder-engine/tests/realtime_safety.rs` does the same check
for the engine without an audio device. It runs only in debug builds. The CI
job `engine-release` runs the other engine tests in a release build
(`cargo test --release -p sounder-engine`).

## Project structure

| Path                  | Contents                                      |
|-----------------------|-----------------------------------------------|
| `src/main.rs`         | Start of the program and log setup            |
| `src/cli.rs`          | Command line flags                            |
| `src/controller/`     | Controller: project, engine handle, audio device changes (`mod.rs`), MIDI tracks, recording and MIDI learn (`midi.rs`), effect devices (`devices.rs`), timeline edits, undo, warp and arrangement recording (`timeline.rs`), note edits, automation lanes, override and automation recording (`automation.rs`), save, open, collect, relink, autosave, recovery and export (`project.rs`), scene edits, scene settings and slot edits (`scenes.rs`) |
| `src/midi_io.rs`      | MIDI input queue, MIDI ports and the MIDI output thread |
| `src/gui/`            | Window: transport bar, Session view, Arrangement view (`arrangement.rs`) with automation lanes, clip editor (`clip_editor.rs`: piano roll, lanes and clip envelopes, `clip_editor/tools.rs`: toolbar, menus and quantize settings, `clip_editor/edits.rs`: note edits), automation lane editor (`envelope.rs`), mixer, device panel (instrument and effects), MIDI window, computer keyboard, File menu and project windows (`file.rs`), status bar, actions |
| `src/console.rs`      | Console command parser                        |
| `src/console_app.rs`  | Console mode: command loop and output         |
| `src/mcp/`            | MCP server for AI agents: protocol handler and transports (`server.rs`), tools on the controller thread (`agent.rs`), tool inputs and schemas (`tools.rs`, `tools.snapshot.json`), render analysis (`analysis.rs`), companion mode (`companion.rs`), synth tools (`synth.rs`), hearing aids (`hearing.rs`, `pictures.rs`, `ears.rs`, `checks.rs`, `music.rs`, `describe.rs`), allowed folders (`paths.rs`), `--mcp` mode (`stdio.rs`) |
| `src/gui/agents.rs`   | The window side of the MCP server: start and stop, tool calls each frame, agent log, screenshots |
| `src/gui/ui_driver.rs` | The window tools of agents (`ui_find`, `ui_click`, `ui_drag`, `ui_key`): an `egui` plugin that reads the AccessKit tree and adds mouse and key events |
| `src/gui/window_tests.rs` | Window tests with `egui_kittest`: the real window, clicks, drags and keys |
| `tests/mcp.rs`        | An `rmcp` client drives `sounder --mcp --no-audio`: a song, a render with analysis, the safety limits |
| `src/importer.rs`     | Background import of files and the disk thread |
| `src/overview.rs`     | Waveform overviews (peak levels) of clips in memory and of clips that stream from disk, kept in `<cache file>.peaks` |
| `src/project_io.rs`   | Data folder, autosave paths and their lock files, recent projects, templates, collect, memory copy of a project, export of the mix, the stems and the session clips |
| `src/demo.rs`         | Finds the demo folder                         |
| `demo/`               | The demo project (`demo.sounder`), its audio files (CC0) and their sources (`SOURCES.md`) |
| `src/views.rs`        | Console views: position, tracks, session, mixer, meters |
| `src/controller/plugins.rs` | Plugin scan, plugin devices and instruments, plugin windows and callbacks |
| `src/controller/load.rs` | CPU load of the engine and of each track    |
| `src/controller/clipboard.rs` | Arrangement clipboard: copy, cut and paste of clips and time ranges, delete, duplicate and insert time |
| `src/controller/feedback.rs` | Device meters, MIDI activity and the spectrum of one device |
| `src/gui/curves.rs`   | Response curves of the EQ and the filter, with handles |
| `crates/sounder-ui/src/graphs.rs` | Frequency plot and envelope graph |
| `crates/sounder-ui/src/spectrum.rs` | Spectrum analyzer (FFT) for the display |
| `src/controller/tracks.rs` | Add, insert, duplicate, rename and color tracks, replace or remove the instrument |
| `src/controller/racks.rs` | Rack chains, chain settings, chain devices, macro mappings, pad chains |
| `src/controller/mixing.rs` | Group tracks, track outputs, audio inputs, side-chains, track delay, crossfader, track moves, bounce, freeze and flatten |
| `src/gui/racks.rs`    | Chain list, macro mappings and chain devices of a rack, pad chains |
| `src/gui/menus.rs`    | Right-click menus for tracks, instruments and effects, track colors |
| `src/gui/track_controls.rs` | The track control kit of the Session, Arrangement and Mixer views: the arm, mute and solo buttons (one hint text, one color set, Ctrl+click solo), the small volume and pan sliders of the Session mixer row |
| `src/settings.rs`     | User settings file and platform folders       |
| `src/presets.rs`      | Preset files of plugins and built-in devices: list, read, save, the state text of built-in devices |
| `src/controller/presets.rs` | Load, step and save the presets of a device |
| `src/factory_presets.rs` | The factory presets of the built-in devices (test that writes and checks the files) |
| `src/browser.rs`      | Browser catalog: built-in devices, plugins, presets, kits, samples, user folders, search |
| `src/controller/browser.rs` | Put a browser item at a place (add, replace, load) and the preview |
| `src/gui/browser.rs`  | Browser panel: sections, search, double-click, drag and drop, hot-swap |
| `src/gui/screenshot.rs` | Window screenshot for checks (`SOUNDER_SCREENSHOT`, `SOUNDER_CLIP`, `SOUNDER_PLAY`, `SOUNDER_SYNTH_PAGE`) |
| `src/gui/frame_stats.rs` | Frame time log of the window (`SOUNDER_FRAME_STATS`) |
| `src/gui/synth_panel.rs` | Panel of the synth: pages, pictures, modulation rings and badges, matrix table, scope, preset header with A/B compare |
| `src/gui/info.rs`     | Info view and the `Hint` trait (tooltip and info text) |
| `src/gui/tools.rs`    | Windows of the mappings and of the undo history |
| `src/controller/control.rs` | Key mappings, tap tempo, tempo nudge, steps in the undo history |
| `src/controller/midi_tools.rs` | Note tools and generators of a clip, the clip loop, crop, duplicate loop, insert and delete time, the project scale |
| `src/gui/clip_editor/midi_tools.rs` | Transform menu items, "Generate…" window, clip operations and step input of the piano roll |
| `crates/sounder-model/src/transform.rs`, `generate.rs` | Note transformations and note generators (pure functions) |
| `crates/sounder-engine/src/preview.rs` | Preview voice: plays one file once on top of the mix |
| `src/gui/settings.rs` | Settings window                               |
| `src/gui/shortcuts.rs` | Keyboard shortcuts and the Help list         |
| `crates/sounder-engine/src/workers.rs` | Worker pool for the tracks   |
| `crates/sounder-io/src/realtime.rs` | Real-time priority (kernel, RTKit) and the `SIGXCPU` handler |
| `crates/sounder-engine/src/rack.rs` | Racks: audio effect racks, instrument racks, drum pad chains |
| `crates/sounder-engine/src/routing.rs` | Play levels and latencies of groups, track outputs, audio inputs and side-chains |
| `crates/sounder-model/src/routing.rs` | Routing settings of a track, side-chain sources, taps, crossfader assignment |
| `crates/sounder-dsp/src/effects/gate.rs` | Noise gate with hold, hysteresis and side-chain |
| `crates/sounder-dsp/src/effects/limiter.rs` | Lookahead limiter (window minimum and moving average) |
| `crates/sounder-dsp/src/effects/glue.rs` | Bus compressor with fixed steps, auto release and soft clip |
| `crates/sounder-dsp/src/effects/multiband.rs` | Three-band compressor with Linkwitz-Riley crossovers |
| `crates/sounder-dsp/src/effects/saturator.rs` | Saturator: four curves, 2x oversampling |
| `crates/sounder-dsp/src/effects/overdrive.rs` | Overdrive: band-pass, asymmetric curve, tone filter |
| `crates/sounder-dsp/src/effects/redux.rs` | Bit depth and sample rate reduction |
| `crates/sounder-dsp/src/effects/auto_filter.rs` | Filter with LFO and envelope follower, tempo sync |
| `crates/sounder-dsp/src/effects/auto_pan.rs` | Auto pan and tremolo, tempo sync |
| `crates/sounder-dsp/src/effects/ensemble.rs` | Chorus, ensemble and vibrato |
| `crates/sounder-dsp/src/effects/phaser.rs` | Phaser and flanger, tempo sync |
| `crates/sounder-dsp/src/effects/beat_repeat.rs` | Beat repeat on the transport grid |
| `crates/sounder-dsp/src/effects/grain_delay.rs` | Grain delay with pitch and spray |
| `crates/sounder-dsp/src/effects/filter_delay.rs` | Three delay lines with band-pass filters |
| `crates/sounder-dsp/src/effects/vocoder.rs` | Vocoder with fourth-order bands and a side-chain carrier |
| `crates/sounder-dsp/src/effects/tools.rs` | Spectrum analyzer and tuner (the signal passes unchanged) |
| `crates/sounder-model/src/rack.rs` | Rack model: chains, zones, macro mappings |
| `crates/sounder-engine/benches/tracks.rs` | Benchmark: one thread against the worker pool, and a rack with 1 and 8 chains |
| `docs/user-guide.md`  | The user guide                                |
| `docs/manual-tests.md` | The tests that need a person, with result lines |
| `scripts/package.sh`  | Release package (program, plugins, presets, demo, docs) |
| `scripts/build-plugins.sh` | Build the synth plugins into `target/<profile>/plugins` |
| `presets/`            | Factory presets of the synth plugins          |
| `crates/sounder-synths/` | Shared code of the synth plugins           |
| `crates/sounder-sketch/` | The Sketch synth plugin                    |
| `crates/sounder-mono/` | The Mono synth plugin                        |
| `crates/sounder-supernova/` | The Supernova synth plugin              |
| `crates/sounder-fm6/` | The FM6 synth plugin (see its `NOTICE`)       |
| `crates/sounder-workstation/` | The Workstation synth plugin and its samples (`samples/SOURCES.md`) |
| `scripts/workstation-samples.sh` | Make the Workstation samples again from their sources |
| `crates/`             | Library crates of the workspace               |
| `crates/sounder-test-plugins/` | CLAP and VST3 test plugins (gain effects, sine instruments, a fault effect) |
| `.github/workflows/`  | CI (`ci.yml`) and release packages (`release.yml`) |
| `rustfmt.toml`        | Format rules                                  |
| `clippy.toml`         | Clippy configuration                          |
| `Cargo.toml`          | Workspace, shared dependencies and lint rules |
| `README.md`           | This file                                     |

## Terms

The documentation uses these terms. Each term has one meaning.

| Term       | Meaning                                                                 |
|------------|-------------------------------------------------------------------------|
| Audio thread | The real-time thread that the audio driver calls to get samples.      |
| Block      | The group of samples that the audio thread makes in one callback.       |
| Graph block | A part of a block (at most 256 frames) that the render graph processes in one step. |
| Worker thread | A thread of the worker pool that processes tracks with the audio thread. |
| CPU load   | The processing time as a part of the audio time. At 100 %, the output has gaps. |
| Settings file | The RON file with the user settings in the user configuration folder. |
| Clip       | A part of audio or MIDI data that a track can play.                     |
| Project file | A `.sounder` file: the model of a project as RON text, with paths to the audio files. |
| Autosave   | A copy of a project with unsaved changes that Sounder writes every 30 seconds. |
| Collect    | The copy of all audio files of a project into the `audio` folder of the project. |
| Stem       | An export file with one track only.                                     |
| Offline render | A render of the project by its own engine, without an audio device, faster than real time. |
| Device     | A unit that changes or makes a signal: an instrument or an effect.      |
| Track      | A line of clips with one device chain and one mixer channel.            |
| Scene      | A row in the Session view. A scene starts one clip on each track.       |
| Clip slot  | A cell of the Session view. It can hold a clip that the user launches.  |
| Launch grid | The note value or bar count that launches and stops wait for (launch quantization). |
| Launch mode | What a press and a release of a clip slot do: trigger, gate, toggle or repeat. |
| Follow action | An action that launches another clip or scene by itself after a time. |
| Legato     | A launch that continues at the play position of the clip that stops.  |
| Group      | The full clip slots of a track next to each other, without an empty slot between them. |
| Arrangement clip | A clip of a track on the timeline (timeline clip).               |
| Timeline   | The Arrangement view: the clips of each track in time.                  |
| Snap       | The grid that the positions of timeline edits go to.                    |
| Split      | The cut of a clip into two clips at a position.                         |
| Trim       | A change of the start or the end of a clip. The content stays in place. |
| Undo step  | A copy of the project before an edit. Undo puts it back.                |
| Warp       | The time-stretch of an audio clip, so it follows the project tempo.     |
| Arrangement recording | The recording of the audio input and of the session clips onto the timeline. |
| Transport  | The global play position, tempo and time signature.                     |
| Tick       | The musical time unit: 1/960 of a quarter note.                         |
| Beat       | One note value of the time signature denominator, for example a quarter note in 4/4. |
| Loop       | A range of the timeline that the transport plays again and again.      |
| Import     | The conversion of an audio file to the engine format: decode, sample rate conversion, storage. |
| Cache file | A raw copy of a long audio file at the engine sample rate. The disk thread reads it. |
| Stream cache | The set of chunk slots between the disk thread and the audio thread.  |
| Render graph | The compiled mix that the audio thread processes without allocation. |
| Channel    | The volume, pan, mute and solo of a track, a return track or the master track. |
| Return track | A channel that gets its signal from the sends of the tracks.         |
| Send       | A part of the track signal that goes to a return track.                 |
| Pre-fader  | Before the volume, pan, mute and solo of a channel.                     |
| Post-fader | After the volume, pan, mute and solo of a channel.                      |
| Latency    | The delay of a device in frames.                                        |
| Device chain | The devices of a channel, in signal order.                            |
| Effect     | A device that changes or shows a signal, for example an EQ, a compressor, a delay or a tuner. |
| Bypass     | The state of a device that is off: the signal goes around it.           |
| Lookahead  | The delay of the compressor audio, so the gain falls before a peak arrives. |
| MIDI track | A track with an instrument. MIDI clips give notes to the instrument.    |
| Instrument | A device that makes sound from notes: the synth, the sampler or the drum machine. |
| Pad        | One sound of the drum machine: a sample or a synthesized voice, played by one MIDI note. |
| Step view  | The editor of a drum clip: a grid of pads and steps. It edits the notes of the clip. |
| Arm        | The state of a track that records: a MIDI track gets the MIDI input, an audio track gets the audio input. |
| Note       | A MIDI note in a clip: start, length, pitch, velocity and chance.      |
| MIDI learn | A connection from a MIDI controller (CC) to a parameter.               |
| Key mapping | A connection from a computer key to a parameter, a scene or a clip slot. |
| Template   | A project file in the templates folder. A new project starts as a copy of it. |
| Dither     | Low noise before the rounding to fewer bits. It removes the distortion of quiet signals. |
| Info view  | The line above the status bar that tells what the control under the pointer does. |
| Record quantization | The grid for the note starts of a recording.                   |
| Piano roll | The editor of the notes of a MIDI clip: pitch from top to bottom, time from left to right. |
| Quantize   | The move of notes toward a grid. The strength is the part of the way.   |
| Automation lane | An envelope that changes one parameter of a track on the timeline. |
| Clip envelope | An automation envelope of a slot clip. It repeats with the clip.     |
| Point      | A position and a value on an automation lane.                           |
| Override   | The state of a lane that a manual change turned off.                    |
| Automation recording | The write of manual changes into lanes while the transport plays. |
| Touch      | A series of changes of one parameter during automation recording.       |
| UI thread  | The thread that shows the interface and reads user input.               |
| CLAP       | An open plugin format for audio effects and instruments (`.clap` files). |
| Plugin     | An external device in a `.clap` file or a `.vst3` bundle. A device or an instrument can be a plugin. |
| VST3       | The plugin format of Steinberg (`.vst3` bundles). Sounder hosts it next to CLAP. |
| Plugin state | The data that a plugin saves about itself (CLAP state extension). The project file keeps it. |
| Stand-in   | A device in place of a plugin: a running plugin during a graph swap, or a missing plugin. |

## Development rules

- Write all documentation in ASD-STE100 Simplified Technical English.
- Write all code comments in English.
- Do not allocate memory, lock a mutex or read files in the audio thread.
- Do not write logs from the audio thread.
- Send data between the UI thread and the audio thread through lock-free
  queues.
- Add each new dependency to `[workspace.dependencies]` in the root
  `Cargo.toml`. Crates use it with `name.workspace = true`.
- Each public item must have a doc comment. The `missing_docs` lint checks it.

## License

Not selected yet.

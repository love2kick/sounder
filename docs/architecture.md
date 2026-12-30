# Sounder architecture

This file tells developers how Sounder works inside: the threads, the data
flow, the crates, the engine, the devices, the plugin host, the project
files and the export. The MCP server for agents is in [mcp.md](mcp.md). The
terms are in [terms.md](terms.md). The rules for code changes are in
[AGENTS.md](../AGENTS.md).

The text names the development phase that added or measured a function
("phase 81"). The phase numbers come from the internal development plan.

## Contents

- [Threads](#threads)
- [Data flow](#data-flow)
- [Crates](#crates)
- [User interface](#user-interface)
- [Session in the audio thread](#session-in-the-audio-thread)
- [MIDI input ports](#midi-input-ports)
- [MIDI in the engine](#midi-in-the-engine)
- [Time model](#time-model)
- [Render graph](#render-graph)
- [Routing](#routing)
- [Blocks and worker threads](#blocks-and-worker-threads)
- [The cost of a block](#the-cost-of-a-block)
- [Real-time priority](#real-time-priority)
- [Stop by the system](#stop-by-the-system)
- [Check for a new version](#check-for-a-new-version)
- [Console on Windows](#console-on-windows)
- [Open event on macOS](#open-event-on-macos)
- [CPU load](#cpu-load)
- [Device feedback](#device-feedback)
- [Settings](#settings)
- [Devices](#devices)
- [Racks](#racks)
- [Browser and preview](#browser-and-preview)
- [MCP server for agents](#mcp-server-for-agents)
- [Plugin host](#plugin-host)
- [Audio clips](#audio-clips)
- [Timeline edits and undo](#timeline-edits-and-undo)
- [Automation in the engine](#automation-in-the-engine)
- [Modulators in the engine](#modulators-in-the-engine)
- [Warp](#warp)
- [Clip edits](#clip-edits)
- [Audio recording](#audio-recording)
- [Streaming from disk](#streaming-from-disk)
- [Project files](#project-files)
- [Offline render and export](#offline-render-and-export)
- [Real-time safety check](#real-time-safety-check)
- [Project structure](#project-structure)

## Threads

| Thread       | Task                                                        |
|--------------|-------------------------------------------------------------|
| Audio thread | Makes the output samples for each block. Real-time safe.    |
| UI thread    | Shows the interface. Owns and changes the project model.    |
| Disk thread  | Reads chunks of cache files into the stream caches.         |
| Import threads | Decode and convert audio files. One thread for each file. |
| Dialog thread  | Shows the file dialog. The dialog blocks, so it has its own thread. |
| MIDI input thread | The driver thread of `midir` (one for each open input port). Adds a timestamp and the port index to each message and puts it into the MIDI input queue. Sends the controller messages (CC) and the clock messages to the UI thread. |
| MIDI port thread | Reads the lists of MIDI ports two times a second on Linux, else one time (`src/midi_io/watch.rs`), only in a window with sound. Sends a list to the UI thread after a change. |
| MIDI open threads | One short thread for each input port that opens by itself or that a person opens in the window: a driver that hangs does not stop the window. |
| MIDI output thread | Sends the MIDI messages of the engine to the open output ports at their times. |
| Plugin scan thread | Searches the plugin folders. Starts one scan process for each new plugin file. The window opens before it ends. |
| Scan processes | `sounder --clap-scan <FILE>`: loads one plugin file (CLAP or VST3), writes its plugin list and stops. |

## Data flow

1. The UI thread changes the project model.
2. The UI thread compiles the model into a render graph. The render graph is
   a read-only structure. The engine processes it without allocation.
3. The UI thread sends the render graph to the audio thread through a
   lock-free queue.
4. The audio thread sends the old render graph back. The UI thread drops it.
   Thus the audio thread never frees memory.
5. Small changes, for example a fader value, go through a command queue
   (1024 places). If it is full, Play, Stop, Locate and the count-in wait in
   the controller in their order (`src/controller/engine_link.rs`), and each
   tick sends them again. A lost value of another command comes from the
   project when the queue has room: the controller sends the engine settings
   and a new render graph.
6. The audio thread sends the play position and meter levels back through a
   status queue.

## Crates

| Crate            | Task                                                          |
|------------------|---------------------------------------------------------------|
| `sounder`        | The application. Starts the threads and connects the crates.  |
| `sounder-core`   | Shared types: time, tempo map, sample buffers, IDs, errors.   |
| `sounder-model`  | Project model: tracks, clips, devices, automation, the project file (RON). |
| `sounder-engine` | Real-time engine: render graph, transport, playback, mixer.   |
| `sounder-dsp`    | Built-in devices: the synth, the classic synth, the sampler, the drum machine, the effects, filters and wavetables. |
| `sounder-io`     | Audio driver, MIDI, file import, recording and WAV export.    |
| `sounder-plugin` | CLAP and VST3 plugin host: plugin scan and catalog, plugin instances, the audio-thread processor, plugin processes. |
| `sounder-test-dir` | Folders for the tests that remove themselves. The program does not link it. |
| `sounder-test-plugins` | CLAP and VST3 test plugins for the tests and for a check by hand. |
| `sounder-synths` | Shared code of the Sounder synth plugins: CLAP glue, parameters and state, voice allocation, MIDI expression, glide, arpeggiator, test harness. |
| `sounder-sketch` | Sketch: a small subtractive synth plugin, the example of `sounder-synths`. |
| `sounder-mono`   | Mono: a monophonic analog type synth plugin with a multimode filter, a second filter, an arpeggiator and a note sequencer. |
| `sounder-supernova` | Supernova: a polyphonic virtual analog synth plugin with a supersaw, a wavetable oscillator with 16 unison copies, two inserts in each voice, dual and split modes, motion control and effects. |
| `sounder-fm6`    | FM6: an FM synth plugin with 32 algorithms of six operators, a free matrix of eight operators, wavetable waves, the Mod kit and the SysEx voice format of the reference. Sounder uses its `sysex` module for the SysEx import and export. |
| `sounder-workstation` | Workstation: a sample-based synth plugin with multisamples, user sample zones, programs of one or two oscillators, two effects and combis of 8 timbres. |
| `sounder-mdrc`   | MDRC: a synth with the sound of a home computer chip. It has the chip with its filter and output, the rate converter, and the instrument with up to eight chips. |
| `sounder-modkit` | Mod kit: the modulation system of the Sounder synths (sources, routes, LFOs, envelopes, lanes). |
| `sounder-patch`  | Sounder Patch: the modular patch system (modules, cables, Core code, panel). |
| `sounder-<synth>-clap` | The CLAP plugin file of one Sounder synth for other hosts (`sketch`, `mono`, `mdrc`, `supernova`, `fm6`, `workstation`). Only `export_synth!`. |
| `sounder-ui`     | User interface.                                               |

`sounder-engine` and `sounder-dsp` must not depend on `sounder-ui`.

## User interface

- The controller (`src/controller/mod.rs`) owns the project and the engine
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
  meter ballistics, text formats, the spectrum analyzer of `spectrum.rs`)
  and the fixed cells of `cell.rs` (value texts and value boxes with a width
  from a number of characters, in the monospace font: a changed value does
  not move the controls of its row). It depends only on `egui` and `sounder-core`. It has no engine types: the
  knob works with a position from 0 to 1, the caller maps it to the value.
- `src/gui/params.rs` and `src/gui/params/` have the parameter controls of the device panel: knobs
  with drag, fine drag (Shift), typed values and a right-click menu (MIDI
  learn, favorites), the sections of a device side by side (one section at a
  time for plugins with more than 24 parameters), the favorites row, and the
  name rules that make a parameter gray when it has no effect
  (`params::inactive`).
- `src/gui/layouts.rs` has the hand-made sections of the built-in devices
  (parameter names in each section). A test checks that each layout names
  each parameter one time.
- The detail area at the bottom of the window (`SounderApp::detail_panel` in
  `src/gui/detail.rs`) has two tabs: the device panel and the clip editor. A
  wide window can show both side by side. The settings keep the tab
  (`Settings::detail_tab`) and one `DetailState` (hidden, height) for each
  `TabKind` (`Settings::detail_state`). `show_detail` selects a tab and opens a
  hidden area. `restore_details` puts a saved view back and opens nothing. The
  devices of a box divide with `sounder_ui::widgets::parts_row`: an egui
  separator takes all the height of the panel. The clip editor
  (`src/gui/clip_editor.rs`) gets
  the keys after a click in it (`ClipEditorUi::set_focus`): it takes its keys
  out of the input (`consume_key`) before the Session and Arrangement views
  read them, because the detail area shows before the center view.
- `Controller::clip_play_position` gives the play position in the content of
  a clip from the session state of the track or the timeline position. The
  clip editor draws it.
- The wheel of the piano roll (`NoteView::take_wheel`) asks for `contains_pointer`, not
  for `hovered`: egui gives the hover only to the interactive widget under the
  pointer (the notes, the keys, the lane) and to what is above it, not to the area
  behind it. `src/gui/clip_editor/pitch_view.rs` has the first view of a clip and
  the scroll bar.
- A drag that makes notes (`src/gui/clip_editor/pen.rs`) or steps (`StepPaint` in
  `src/gui/drums/step_paint.rs`) changes only the state of the window. The release changes
  the clip: one undo step and one new render graph. A drag of steps keeps its row
  and the range that the pointer reached, so a fast pointer leaves no hole.
- `src/gui/devices.rs` has the device panel (the keys are in `devices/keys.rs`, the drops in
  `devices/drops.rs`, the fold button in `devices/title_bar.rs`): the device selection and its
  keys (Delete, Ctrl+D, Ctrl+C, Ctrl+V), the collapse of the boxes and the
  drag of devices (egui drag and drop with the payload `DeviceDrag`). The
  panel takes the keys of a selected device before the views read them.
- An action goes from a view to `SounderApp::run_action`. A `WindowAction` runs in the
  window. For each other action, the window first does its own part (`prepare_edit`,
  `edit_clips`, `edit_song`, `use_sound`), then `actions::apply` calls the controller.
- `src/gui/menus.rs` and `src/gui/menus/` have the right-click menus for tracks, instruments and
  effects. The Session view, the Arrangement view, the mixer and the device
  panel use them. A background area that takes the right-click is a
  `UiBuilder::sense` scope: egui puts it below the widgets in it, so the
  widgets get their clicks first.
- The window code is in the binary, not in `sounder-ui`, because it needs the
  controller. The controller needs the engine, the model and the I/O crates.
  Thus `sounder-ui` stays small and easy to test.

- A trim of the end of a MIDI clip without a loop changes the content length too
  (`MidiArrangementClip::trim_length`): it adds empty room, and takes room without notes
  away. A content with notes after the new end stays complete, so a longer clip shows
  them again. The project file needs no new field. The window draws a drag of an edge with
  the same trim (`draw_drag_preview`).
- The start marker is window state (`StartMarker` in
  `src/gui/arrangement/start_marker.rs`), apart from the
  insert marker of the paste. The controller knows only the play position:
  `Controller::locate`, `locate_bar` and a second `stop` keep the last jump, and
  the window takes it each frame (`take_located`) and moves the marker. The
  actions `TransportAction::PlayStart` and `TransportAction::ArrangementRecord(true)` go to the marker first
  (`SounderApp::go_to_start_marker`). With `SpaceStart::PlayPosition` (the default)
  `ArrangementUi::follow_song` puts the marker at the place of each stop, or at the
  start of the recording that the stop ended, so Space is a pause. Shift+Space sends
  `TransportAction::Locate` with `Controller::jump_back`. The
  Session view sends `TransportAction::PlayGrid` in its place (`SounderApp::play_action`). `Controller::play` does not know the marker, so the
  console and MCP start at the play position. A phase correction of the clock
  follow is not a jump.
- `src/project_views.rs` keeps the view of each project (`ProjectView`) in
  `project_views.ron` in the state folder (`settings::state_dir`), at most 100
  projects, the newest first. `src/gui/project_view.rs` saves it when another
  project opens, at "Save as" and at the end, and puts it back. It is not in the
  project file. A damaged file gives no views. Tests use `ProjectViews::at` or
  the test home.
- A rectangle of slots (`SlotSelection` in `src/gui/session/selection.rs`) starts at a press on an empty slot or with
  Shift on any slot. With Shift, the slot parts get a list of actions that the
  grid throws away. `Controller::move_slots` moves or copies the block.
- `src/gui/session/record.rs` decides what "●" of the transport bar and Ctrl+R do
  (`record_press`): the button, its hint and `WindowAction::Record` use the same answer, so the hint
  is never wrong.
- A copy of the grid into the arrangement (`Controller::copy_to_arrangement`) is one undo step
  of the full project. `src/controller/arrange_undo_tests.rs` compares the text of the project
  file before the copy and after the undo. `ArrangePlace::Replace` first writes this text into the
  archive (`Controller::archive_before_replace`) and waits for it. Without the version
  it changes nothing and gives `ArrangeError::NoCopy`. `ReplaceNoCopy` is the answer of the person
  to the second question.
- The "Undo" of a message has the number of its edit (`History::last_edit`). It acts only while
  this edit is the last one.

## Session in the audio thread

- Each track node in the render graph has a session lane
  (`sounder-engine/src/session.rs`, `session/`) with one clip player for each slot.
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
- **One source** (phase 139): the render graph has one `Source`, `Arrangement` or
  `Grid`, for all tracks. `LaneStatus::arrangement` comes from it, and a new
  graph gets it from the old graph. The engine finds the fire tick of a launch and
  ends the graph block there, so all tracks change at the same sample. The
  arrangement clip of a track has a level ramp (4 ms): 0 in the grid, 1 in the
  arrangement. A cancelled launch cancels the change too.
- In the grid, the graph reads no arrangement lanes (tracks, returns, master), and
  the transport does not follow the tempo map: it keeps the tempo of the launch or
  of the scene. The clip envelopes play.
- The engine keeps the song position (`home`) from the launch.
  `Command::BackToArrangement` and `Command::Play` give the transport this
  position and the tempo of the song. `Command::Locate` moves only this
  position while the grid plays. `BlockStatus` has the `source` and the
  `song_position`.
- `Command::PrepareSlot` and `Command::StartGrid` start a set of cells together
  from stop (Space in the Session view).
- When no lane plays, waits or records, the engine stops the transport by itself. The
  tracks still render their tails. A count-in and an arrangement recording keep
  the transport on.
- During an arrangement recording that started from the arrangement
  (`Command::SetArrangementRecord`), a launch takes only its own track
  (the lane flag `taken`), so the clips of the other tracks stay.
- `src/controller/play_source.rs` has the rule for the program: what plays, the
  cells that played last, and what Space, the console and the control surfaces
  start. `Controller::settings` keeps the values of the song, and
  `play_position`, `play_tempo` and `play_signature` give the values that sound.
- An offline render starts in the arrangement, so exports, freezes and bounces do
  not depend on the source.
- The engine sends `Status::Session(track, LaneStatus)` after each change
  and after each graph swap. The controller keeps the last state of each track.
- A graph swap keeps the session clips that play. The lane finds each slot
  by its audio data, so a new or removed scene does not stop a clip.
- Clip launch settings (`ClipLaunch` in the model): a launch grid of the
  clip (`Pending.quantization`), legato (the new clip keeps the launch tick
  `since` of the clip that plays), a velocity amount (the gain of an audio
  clip, the note velocities of a MIDI clip) and a follow action.
- A slot recording with a length (`Command::RecordLine`,
  `Controller::record_line`): the engine starts the count-in or finds the next pass of
  the line, launches the other clips of the scene and starts the recording on the same
  sample. The recording has a `RecordSpan`: it ends exactly at its last sample. 0.8 s before the
  end, `Controller::prepare_recordings` puts a clip of the notes so far into the render
  graph only, not into the project. The lane goes over to this clip at the end without a gap.
  Then the final clip replaces it with one undo step. A take without notes gives no clip.
  With the output latency, the notes of the last moments come after the end: the
  engine waits for them (`take_finished`).
- A slot recording without a length from stop with a count-in: the controller sends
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
  the queued scene, `Status::Transport` a tempo or signature change. The tempo of
  the scene is a value of the grid: the model and the song keep their tempo.
- The order of the lines (`Order` in `scenes.rs`): `Command::PlayLines` starts it and
  `Command::LeaveOrder` ends it. The length, the repeats, the tempo and the signature of each line are
  in the graph (`RenderGraph::set_line_times`), so an edit acts at the next graph. At the end of
  the last pass the engine launches the next line that plays on its exact tick, without the
  launch grid. After the last line the transport stops. The order does not use the follow actions of the
  user and does not change them: they rest while the order runs. `SceneStatus::order` gives the
  pass and the next line.
- The grid in the arrangement: `Project::line_place` gives the range of a line and
  `SlotModel::timeline_clips` its clips (`sounder-model/src/lines.rs`). The controller
  (`Controller::copy_to_arrangement`) uses them for a cell, a block, a line and all lines, and the
  session recording uses them too. `SongModel::set_range` sets the tempo and the signature of the
  range. `crates/sounder-engine/tests/line_order.rs` renders the order and the arrangement and
  compares them. Known differences: the last milliseconds at the end of an audio clip (the grid
  fades 4 ms after the end, the arrangement before it), random notes (another seed), and one tick
  at a jump of an envelope.
- The repeats of a clip in its line (`SlotModel::line`, `sounder-model/src/line_repeat.rs`): `RepeatPlan` gives the step on the grid,
  the passes and the rounds. A round is one start of the player: a loop that joins without a cut has one round for all its passes, each
  other clip has one round for each pass. The lane (`sounder-engine/src/session/rounds.rs`) starts the player again at each round and
  at each pass of the line, `SlotModel::timeline_clips` makes one clip for each round, and the window reads the play position and the
  "×2" of a slot from the same plan. A change while the clip plays fades from the old sound to the new one in 20 ms.
- A track can have hundreds of clips on the timeline, for example the repeats of a short sample. A clip that waits for its start or
  has ended takes a short path with the same samples: one check for each part of a block
  (`ClipPlayer::skip_silent_frames`, `sounder-engine/src/clip/waiting.rs`).
- Read-ahead of tracks with latency (`TrackContext::ahead`) uses the new tempo after the
  next tempo change of the song or the grid.

## MIDI input ports

A window with sound looks for new MIDI input ports (`Controller::watch_midi_ports`). The console,
MCP, `--no-audio`, an export, a screenshot and the tests do not: they open only the ports that they
get told.

- **The kind of a port** (`sounder-io`, `midi/kind.rs`). `midir` gives an ID and a name. On ALSA the ID
  has the client number: 16 to 127 are sound cards, from 128 on programs, below 16 the system.
  On Windows the ID is the device interface: `usb`, `pci`, `hdaudio` and `bth…` are devices, `root` is a
  virtual cable, all others (also `swd#midisrv`, the MIDI service) are unknown. On macOS a source
  without a device belongs to a program, and the driver tells USB and Bluetooth devices from the
  IAC cable and the network. Only `PortKind::Hardware` connects by itself.
- **The rules** (`MidiChoices::to_open`). The ports that the person opened, then the first port of each
  device that has no open port, no port that the person closed and no port of a control surface.
- **The names.** The settings keep `MidiPort::key`, a name without the number of the system: ALSA gives
  a device another number at another start. `midi_inputs` keeps the IDs for the runs without the
  search. A settings file without `midi_choices` is of an older version: `MidiChoices::adopt` keeps
  the other devices closed if one device was open.
- **A device that goes away.** The controller closes its port, so a new connection opens later, and
  sends the ends of the notes and the pedals that were down (`Held`).
- **The lights** (`Activity`): the driver thread writes the time of the last message into an atomic value.
  It wakes the window only while the lights show, or for a note that no track plays.
- A test gives the controller a `TestMidi` (`src/midi_io/test_system.rs`) in place of the computer. No test
  opens a port of the computer.

## MIDI in the engine

1. All MIDI input for the engine (MIDI ports, computer keyboard, console)
   goes into one MIDI input queue. Each message has a time from the MIDI
   clock and the index of its input port. The computer keyboard is port 32.
2. The engine plays the messages of a block one block later, at the same
   time distances.
3. Each MIDI track takes the messages of its input route (port, channel).
   An input route with MPE maps the pitch bend, CC 74 and the pressure of
   the note channels 2 to 16 to the note of the channel (`MpeInput`:
   `NoteBend`, `NoteSlide` and `PolyPressure` of that note). The track plays
   the events if its monitor setting allows it: In, or Auto on a track that
   takes the live input. These tracks take it:
   - The armed tracks. They record the events for the arrangement recording or
     for an overdub.
   - The keys track: the MIDI track that the selection gives to the keys
     (`Command::SetKeys` with `KeysInput`, `src/controller/keys.rs`). It is not
     armed and it is not in the project file. It records a take or an overdub
     only when `KeysInput::records` is on (no track is armed), or into one clip
     (`overdub_slot`).
   - A track that records into a slot, or waits for it, in place of the keys
     track. The engine finds this in each block from the session lanes, so each
     end of the recording gives the keys back.

   A track that stops to take the input ends its live notes, the sustain pedal
   and the pitch bend (`TrackNode::follow_live_input`). The notes of the clips go
   on. All other events of these tracks are for "Capture MIDI", or for the step
   input of the clip editor while the transport stops.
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
   - The effects are in `sounder-engine/src/midi_fx/`, one module for each kind. The chain (`MidiChain`)
     runs them frame by frame, so the size of a block does not change their notes.
   - The public functions of the modules (`arp::plan`, `chord::chord_name`, `scale::KeyMap`,
     `length::seconds`, `velocity::output`, `random::chances`) give the window the same rules as the engine.
   - A note always gets its end. An effect that delays starts or ends keeps them in a fixed queue (`waiting.rs`).
     The ends that have no room in the 64 events of a frame come in the next frame (`NoteBuffer::take_lost_ends`).
     A bypass ends the notes of the effect. If a new graph removes an effect, changes the order or puts an effect in
     that swallows ends (arpeggiator, note length, rack), `MidiChain::take_state_from` gives `false`: the
     instrument releases its notes, and `TrackNode::end_lost_notes` ends them for the MIDI output and for the
     tracks that get the notes.
   - While the window shows an effect, `NoteTrace` keeps up to 256 starts and ends between two meter reports
     and sends them as `Status::MidiTrace` (see `Command::SetTraced`). `controller::note_history` keeps the last 8 s.
6. A track with a source track in its input route (`midi_input.track`)
   takes the events of the source after its MIDI effects, and no port input.
   The source keeps its events of the block in a list with a fixed capacity.
   The play level of the target track is above the level of the source (see
   `Project::routing_levels`), so the source processes the block first, and
   `gather_inputs` copies the list without an allocation. A cycle is refused.
7. Controllers and notes with a MIDI learn connection go only to the UI thread.
   - `src/midi_io/learned.rs` has one bit for each controller and each note that MIDI learn uses. The input
     threads read the bits without a lock. The end of a note goes where its start went (`TakenNotes`), so a
     change of the connections between them leaves no note on.
   - MIDI Machine Control messages, and Start, Stop and Continue of a port whose clock Sounder does not
     follow, go only to MIDI learn. From the followed port, Start, Stop, Continue and MMC Play, Stop and
     Pause belong to the clock.
   - `src/controller/learn_input.rs` finds the presses: one for a controller that goes from below 64 to 64
     or more, one for a note start, and one for a transport message (the same message in 50 ms is one press).
     A repeated 127 of a controller is a press too, 50 ms or more after the last one, if the controller
     sent only 0 and 127: a knob or a 14-bit pair at its end repeats 127 and is no press.
   - A parameter gets only the last controller value of a tick, as one command and with no new graph. The same
     step of a list again does nothing. A parameter that needs a new graph or impulse (`param_changes_latency`, an
     External instrument) gets at most 10 values each second, and always the last one (`SlowValues`).
   - A program button (`LearnTarget::Program`) puts its press into a list. The window takes the list at the
     end of its actions (`src/gui/app/window_actions/presses.rs`) and does what a click on the button does.
     Without a window, `Controller::tick` runs the presses. The console command `presskey` runs them at
     once, so the play of an agent belongs to the agent, and it needs the transport.
   - The settings keep the mappings of the program buttons (`program_midi`, `program_keys`), the project
     file the others. `src/settings/mappings.rs` skips a mapping that this version does not know, with a
     warning in the log, and keeps the other settings. If both use one source, only the target of the project acts. Agents cannot change
     the mappings of the program buttons.
8. Control surfaces (`src/controller/surfaces.rs`) have their own ports. The
   input callback puts the bytes into a queue and wakes the window. The UI
   thread reads the queue in `Controller::tick` and sends the changes back
   through the feedback caches of `sounder_io::surface`: a fader, a light or
   a display cell goes out only when its value changes, and a meter at most
   every 100 ms. The audio thread does not take part.

## Time model

- The engine counts time in samples.
- The musical time unit is the tick: 960 ticks for each quarter note.
- `TempoMap` (`sounder-core`) converts ticks to samples and samples to ticks
  at one tempo. `TempoTimeline` adds tempo and time signature changes: between
  two changes the tempo is constant, so each conversion is a sum of exact
  parts. `SongModel::tempo_steps` gives a ramp as steps of a 1/32 note.
- The controller puts the changes into the render graph
  (`RenderGraph::set_tempo_timeline`). On a graph swap the transport copies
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

## Render graph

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
   A drum machine and a Sampler go on with a new sample too (see [Try a sound](#try-a-sound)).
   Thus a graph swap does not restart or click the playback.
   The running devices get all values again. The same value changes nothing: the held notes, the echoes and
   the ramps go on (`Synth2::set_params`, `Synth::set_params`, `Sampler::set_params`). The test
   `a_new_graph_of_the_same_project_changes_no_sample` checks each device. A value that automation holds away
   from the value of the project goes to the value of the project and back at the swap.
5. The engine ends the processing of the plugins that stay in the old graph
   (`RenderGraph::stop_processing`), then sends the graph back through the
   return queue. The UI thread frees it.
6. Value changes (volume, pan, mute, solo, send level, clip settings, device
   parameters, bypass) go through the command queue. They do not need a new
   graph.
7. The engine sends a meter report for each channel every 30 ms through the
   status queue.

## Routing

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
  original in the project. A save writes the original. Each change of the scenes goes through
  the slots of the originals too (`Project::slot_lists_mut`).
- A freeze or a flatten (phase 93) puts one audio clip in the place of each
  timeline clip of the track (`RenderRegion` in `src/importer.rs`): the clip from its start, then
  the tail until it falls under −90 dBFS or the next clip starts. The render
  has a tail of 10 s for the last clip. A clip player that starts at or
  before its clip start has no declick ramp: the fade in of the clip is the
  ramp, so the first hit of a frozen clip stays sharp.
- A bounce of a time range (phase 136, `src/controller/renders/bounce.rs`) uses
  the same render. Its project has only the clip parts in the range (also on
  the member and input tracks). The render starts 2 s before the range on a
  whole frame, so a device with latency gets the first note as in the song, and the
  transport plays on in the tail, so synced effects go on. The audio goes on a
  track without devices and with the mixer settings of the source. Thus the
  engine needs no "processed" flag for clips.
- The renders of tracks use `ExportContent::Track`: the mix without the
  output limiter. Before phase 136, the limiter changed a freeze or a bounce of
  a track over the ceiling.
- Note offsets (phase 136): `NoteBuffer` keeps one `NoteOffsets` next to each
  event. The MIDI effects and the MIDI routing pass them on, only the
  arpeggiator makes notes without them. `Instrument::note_on_offsets` gives them to
  the instrument, and only the drum machine uses them: each voice keeps its
  own speed, gains and decay.
- Test notes (phase 138): the offsets are a part of `NoteTag`, with the switch
  `test` for a click on a drum pad (`Command::PadNote`). The note repeat keeps the tag.
  The engine gives such a note to `Instrument::test_note_on`, and a silent pad plays it.
  All other notes follow the mutes of the pads.

## Blocks and worker threads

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
   process the whole block, then the master chain, then the limiter. The sums
   have the same order as frame by frame, so the output did not change to the bit.
4. In step 2, the tracks of one play level do not need each other. A `WorkerPool`
   (`sounder-engine/src/workers.rs`) can do it on several threads (`Level::process`
   in `sounder-engine/src/level.rs`):
   - The UI thread starts a fixed number of threads. The pool never
     allocates or locks after the start.
   - The audio thread publishes a job with one atomic word (generation, number
     of tracks and next track). Workers and the audio thread claim tracks with a
     compare-and-swap. A claim of an old generation fails. The number is in the
     word because a late worker must not use the number of the next job (phase 190).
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
5. A return track has no send to another return track, so all return chains
   can run at the same time too (`sounder-engine/src/graph/returns.rs`, phase 189).
   They are a second job of the same pool, but only in an export (`WorkerPool::parked`):
   - Without automation, the channel of the return track (delay, volume, pan) runs in the
     same task. With automation or a modulator on a return track or the
     master, the channels run frame by frame on the calling thread.
   - A return track with a CLAP or VST3 plugin runs on the calling thread.
   - In the live engine, the return chains run on the audio thread, one after the other.
     Measured with 90 tracks and 4 returns of 10 reverbs each (128 frames, 3 workers,
     pauses between the blocks): with the job, the p95 of the block time was higher in all 8
     pairs of runs (5 % to 71 %). With 1 or 2 reverbs in each return track it changed by
     -13 % to +1 %.
6. The sums in step 3 stay on the audio thread, in the same order with and without
   workers. Thus the output is the same to the bit (tests check this).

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
workers until phase 81.

## The cost of a block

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
  "CPU 8 % · workers 3 × 12 %", "workers idle" while the pool is off, and
  "CPU idle" while nothing plays.

Phase 82 made the window cheap while nothing moves:

- **The idle window.** While the transport stops and nothing moves, the window
  draws one frame every 2 s (the check of the default output device). A wake
  signal (`sounder_core::wake::Wake`, one atomic counter) brings the news at
  once: the engine counts a transport start or stop and, while the transport
  stops, a meter over -100 dB, a sounding instrument and a session, scene or
  recording change. The MIDI input counts the controller and clock messages, and all messages while the lights of the ports show.
  The watch thread of the window (`src/gui/wake_watch.rs`) reads the counter
  15 times a second and asks for a frame after a change. The stopped window
  costs 0.0 to 0.3 % of a core (it was 1.4 to 2.0 %).
- **Less work in each frame.** The hover texts are made only under the pointer
  (`Hint::hint_with`). Knobs and slots out of view skip their texts and paint.
  The views share one tempo map for each change of the project. The notes of a
  MIDI clip in the Arrangement view are one cached mesh. The list of automation
  targets is made only while "Add automation" is open, and only after a change of the project.
- **The voice dots stop with the sound** (phase 129). A synth panel draws at 30
  frames a second while the synth sounds. When the synth reports no voice and a
  level under -90 dB, the controller drops the notes that ended, and the window
  goes back to its idle frame. Before, a note kept these frames for 12 s after
  its end.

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

Phase 218 took work out of the edits while a song plays:

- **A new graph sets only what is new.** The running devices get all values of the project again after a
  graph swap. `Synth2::set_params` makes the matrix and the envelopes one time, not for each value. A
  smoothed value that rests at its target starts no ramp (`SmoothedValue::set_target`), so no device
  makes its coefficients again for 10 ms. The samples are the same.
- **Undo compares text.** `Controller::sync_plugin_kits` compares the kit and the wavetable lines of the project
  and of the running plugin as text, and reads the tables only when the text differs.
- **Many undone steps** go away on a helper thread (`sounder-history`) at the next edit.
- **The key of a wavetable** has the hash of its samples from the first use on. Each graph asks for it.
- **The pictures of the drum clips** in the Session view read the notes one time for each pad, not for each step.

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
  until a value moves, and run one channel for a mono input. The delay of the
  oversampler is 14.5 frames, and the reported latency is 15. Below 100 % mix
  the dry path goes through `DryDelay` (a sinc filter with a delay of 14.5
  frames). At 100 % mix it is a delay of 15 frames that cancels.
- **Ring buffers** go to the next index with a compare instead of `%`.

The time shaper (`effects/time_shaper.rs`) has no clock. Its output is a
function of the song position and of the audio since the last start or jump:

- The engine gives `TransportInfo` with the bar origin (`bar_origin`), so the
  pattern starts on the bar lines of a changed time signature too.
- A device behind a latency gets its audio late. `Device::set_transport_lead`
  tells it by how many frames (`graph::set_transport_leads`, after each
  compile), and the pattern stays on the beat of the audio.
- The buffer has 8 quarter notes at 20 BPM (24 s). It is made with the device,
  never on the audio thread. Each 64 frames the device notes the song
  position of the buffer, so a tempo change does not move a slice.
- A pattern is a list of pieces without a step (`time_shaper::curve`): a line, a tape stop, a sine or a cubic. A smooth line of a drawn
  curve goes over no point, and three points of a parabola give the parabola: so "Draw this" of a tape stop has the same curve. All
  points are sorted when a value changes, not in each frame. A new curve fades in like a new pattern.
- The volume curve (`time_shaper::volume`) works after the reader, before the mix. Each edge takes 1 ms, a new curve fades in 10 ms.
- In front of each step the device fades to the audio before the next slice.
  Thus the first frame of a slice has its full level.
- Return tracks and the master get a jump of the transport at the start of
  the next graph block (at most 256 frames).

Phase 128 made the synths cheaper with the same samples to the bit:

- **The CPU level.** The x86-64 builds use `x86-64-v2` (`.cargo/config.toml`,
  see [development.md](development.md#cpu-level)): `floor`, `round` and `fract`
  are one instruction.
- **Slow functions at the rate of their inputs.** Supernova makes the values of
  a voice that stay in one slice once (`VoiceFrame`, `Osc1Settings`). The two
  stages of `StackedSvf::set` share one `tan`. The formant filter gets its
  coefficients once for each control block (`FormantCoefficients`). The echo and
  the distortion of Synth version 2 keep their coefficients until a value
  changes.
- **No vector load after a scalar store.** `Oversampler2x` wrote the newest
  sample into its history and then read four samples with one load. The CPU
  cannot forward the store to such a load and waits for the cache. The sum now
  takes the newest sample from the caller.
- **Ramps.** `Ramps` has a list of its moving ramps, so `advance` visits only
  these. A ramp of Synth version 2 makes only the values that read the parameter
  again (`refresh_parts`), not all plans of the oscillators and the filters.
- **Synths without a voice.** Supernova and Mono move the phases of their LFOs
  on, but do not compute the LFO values. A note after the silence gets the same
  LFO phase as before the change.
- **A track with a plugin instrument does not sleep.** The free LFO of a synth
  adds its increment to the phase in each frame, the plugin blocks of 64 frames
  count from the start of the processor, and the chorus and the echo of a synth
  move in silence. A sleep of the track would change the samples after it. Its
  parts skip the silence instead (phase 161).

Phase 161 made silent tracks cheap while the song plays, also with the drum
machine, the Sounder synths and automation (`sounder_dsp::silence`):

- **What it skips.** A part without a voice and without a tail does not run its
  frame loop. It moves only the state that runs on: LFO phases, envelopes,
  ramps, the clock of Redux. A sound has the same samples, bit for bit, with
  and without the skip. "Silence" is a level under 1e-30 (-600 dB): some
  filters end in a cycle of the smallest numbers and never reach 0.
- **Devices** (`Device::skip_silence`): EQ, Filter, Saturator, Overdrive,
  Distortion, Compressor, Glue, Redux, Chorus, Delay, Reverb (not `Classic`) and Utility. The device chain skips
  a device if its input is silence, its bypass does not move, it has no
  side-chain and the device agrees. This works in tracks, returns, the master
  and racks. All other devices run in silence.
- **Instruments**: the drum machine (`Instrument::skip_silence_frames`) and the
  Sounder synths. The host still calls a plugin in each block, so nothing
  changes for plugin processes and for plugins of other makers. In
  Workstation, only the insert effects Delay, Chorus and Flanger skip.
- **The track**: a part without clips, notes and inputs does not run the loop of
  the source, and silence does not run the loop of the channel.
- `silence::set_skips(false)` turns the skip off for tests and measurements. The
  test `crates/sounder-plugin/tests/silence.rs` compares both ways for each synth.

A new device that can be silent returns `true` from `skip_silence` only if its
state is then the same as after the calls. Add it to the test in
`crates/sounder-dsp/src/silence.rs`.

## Real-time priority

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
- Windows (`realtime/windows.rs`): the task "Pro Audio" of MMCSS. macOS
  (`realtime/macos.rs`): the time constraint policy, 2.7 ms with 1.3 ms of work. CoreAudio gives its
  thread this policy already.
- There, a thread raises only itself. The workers do it at their start. The controller asks the
  audio thread through `OwnPriority` (atomics), the next callback does one system call outside
  `assert_no_alloc`, and `tick` reads the answer.
- `cpal` has the feature `realtime` for Windows. Sounder does not use it: it has no choice for the
  user and gives no answer.
- The workers do not join the audio workgroup of macOS: `cpal` does not give the audio unit.

## The archive of versions

`src/project_io/archive.rs` and `archive/` keep the versions of all projects in the data folder:
`archive/<project name> <project ID>/<UTC time>.sounder.gz`.

- One place: until phase 220, a save wrote into `<project>.sounder.backups` and a Replace into the
  autosave folder, each with a limit of 20 files. Now all writes go into the archive, with one
  rule for old files. The old copies stay a source of the list (`src/project_io/backups.rs`).
  Sounder never writes or removes them.
- The ID (`ProjectId`) is in the project file. "Save as", "Collect" and a copy keep it, so the
  versions stay together. A new project, a template and a song of the program get a new one. An older file
  has none: its ID is a hash of its path until the next save writes it. Each version tells its project
  file, and the thinning rule counts each file apart.
- A version file is the text of the project file, with the same relative paths, so a save, a
  close and an open of the same state have the same text and make one version. The comment in the gzip
  header has the `Facts` (JSON): a list reads 1 KB of each file.
- `Archive::write` takes the name with an empty file (`create_new`), writes a temporary file, syncs
  it, reads it back and renames it. A list ignores empty files. Leftovers go away after a day.
- `ArchiveWriter` runs all orders on one worker thread. The window thread only copies the project
  (`Controller::text_maker`). `Controller::shutdown` gives the last version before the fade-out
  and waits for it at the end: 10 s at most, 1.5 s after a stop by the system, because the autosave
  has the changes then. Only a Replace and a version by hand wait for the write.
- `src/controller/project/archive.rs` has the moments of the versions. `archive_tick` compares the
  `DocumentKey` each 30 s. An error shows one time, until a write works again.
- `thinning.rs` has the rule as a function of a list (`groups`, `oldest`). It reads the version
  that stays before it removes the others of its group. It never removes a damaged file.
- `read_version` looks for the relative paths in the recorded folder of the project, or in the folder of the
  open project if the recorded one is gone.
- Agents: `Roots::check` refuses all paths in the archive. The tools `versions_list` and
  `version_open` give only versions whose project file is in an allowed folder.
- Tests: `Controller` has no archive until `start_archive` (the program) or `use_archive` (a test).

## The packed project

`src/project_io/packed.rs` and `packed/` write and open one file with a project and its audio.

- The format is a plain ZIP file (`zip` crate) with the ending `.zip`. An own ending would need a
  Sounder to look into it, and mail programs refuse unknown files. The project text is deflated.
  The audio is stored without a change. A file over 4 GB uses ZIP64.
- `Project::files` (`crates/sounder-model/src/project/files.rs`) is the one list of the files of a
  project. "Collect and save", the pack and the check of a version use it. `Project::change_files`
  changes the same places. A test compares the list with the paths that the reader of a project file finds: a new place in the
  file that the list does not have fails there.
- `PackSource` is a copy of the project with shared audio. The window thread makes it
  (`Controller::pack_source`), a worker thread does all other work.
- `private_paths.rs` works on the finished text of the project file, so it reaches each name and note. It leaves long runs of
  Base64 text: they are states of plugins. `has_private_path` looks into the states of plugins
  of other makers, and the window warns.
- Write: a temporary file next to the target, a sync, a full read with the checksums, then a rename.
- Open: `read.rs` trusts nothing. It checks all names before the first write, takes only the files
  that the project uses, counts the bytes, and refuses a project with a path outside its folder. The files go into a
  temporary folder, which gets its name at the end.
- The packed file has no project ID, and each open gives a new one. The two projects go apart: with one
  ID their versions would mix. The ID of an old project is a hash of its path. And a file from another person
  must not join the versions of a project of this person.
- `src/controller/project/packed.rs` has the job of the window and the console. The MCP tools
  `project_pack` and `project_unpack` run the same functions on the worker threads of the agent.
- `Controller::collect_and_save` loads the new paths into each running Workstation: its state has the paths of its zones, and the
  next save takes this state.

## Stop by the system

`src/stop_watch.rs` watches for the end. The main thread writes the autosave
(`Controller::autosave_now`), tells `Stage::Saved`, and stops without the save question.

- Unix: `SIGTERM` and `SIGHUP` (not under `nohup`) set an atomic, and a thread wakes the window.
- Windows (`stop_watch/windows.rs`): a hidden window on its own thread gets `WM_ENDSESSION`, and the
  console handler gets `CTRL_CLOSE_EVENT`. Windows ends the process after the answer, so both
  wait for `Stage::Stopped`.
- macOS: a log off and "Quit" call `applicationWillTerminate:`, and `winit` ends the loop.
  `SounderApp::on_exit` writes the autosave if no answer about unsaved changes came.
- The mode `--mcp` has no watch: the end of the input is its normal stop. A kill keeps the last
  autosave.

The lock file of an autosave has the process ID and the start time of the process
(`src/process_mark.rs`). The system uses IDs again, but not with the same start time. A lock file of
version 0.6.0 has only the ID: then the name of the process decides. Version 0.6.0 cannot read the
new lock file.

## Check for a new version

`src/updates.rs` has the version numbers, the parts of the answer and the choices of the user
(`UpdateChoices` in the settings file). `src/updates/request.rs` has the request. `src/gui/updates.rs` has
the question, the line, the window with the text and "Check now".

- Only `gui::run` turns the check on (`UpdatesUi::for_run`), and not with `--no-audio` or `SOUNDER_SCREENSHOT`. The
  console, the MCP server and an export never reach this code. The window tests give their own answers.
- Before a "Yes" (`allowed: Some(true)`) only "Check now" sends a request. `last_day` changes before the request,
  so a check without a network counts too.
- The request runs on the thread `sounder-updates`. Nothing waits for the thread, also not the end of the program.
- `ureq` sends the request with `rustls`, `ring` and the root certificates of `webpki-roots`: no system package, no
  CMake. The limits: 5 s for the connection, 10 s for each request, 512 KiB for the answer, 3 redirects, and only to
  `https://api.github.com/` and `https://github.com/`.
- The answer is untrusted data. Sounder reads the tag and the text. The tag must be `v` and three or four numbers.
  The address of the download page is a constant and this number, not a link of the answer. The text loses its
  control characters, ends after 6000 characters and shows in a label, which makes no links.
- GitHub gives the release that it marks as "latest", without drafts and pre-releases.
- The line lies over the view (`egui::Area`), so it moves no control. It is `person_only`: the window tools
  of an agent cannot use it.

## Console on Windows

Sounder is a console program there. `src/windows_console.rs` has the reasons and leaves
a console that no other process uses. The manifest `assets/windows/sounder.manifest` tells
Windows 11 24H2 to make none. The processes for plugins start with `CREATE_NO_WINDOW`.

## Open event on macOS

`src/gui/open_event.rs` gives the application delegate of `winit` a subclass with the method
`application:openFiles:`. A delegate of our own is not possible: `winit` 0.30.13 looks for its class
and panics. `assets/macos/Info.plist` declares the file type.

## CPU load

- The engine measures the time of each callback with the monotonic clock
  (`Instant`, no blocking system call) and sends the load (time divided by
  the audio time of the block) in each block status.
- Each track adds its processing time. Every meter interval (30 ms), the
  engine sends the load of each track (`Status::TrackLoad`).
- The controller averages the engine load over 0.5 s and keeps the peak.
  The window shows it in the status bar and in each track strip. The track
  loads are means of 0.5 s too.
- `CpuLoad::level` gives the warning level: high (a block of 80 % or more) or
  overloaded (a mean of 100 % or more, 3 underruns in 2 s, or a full command
  queue). Each level and the mark of a heavy track (10 %) hold for 2 s after
  the cause, so the colors do not blink. `src/gui/engine_load.rs` shows the
  warning in a reserved cell and the "Fix…" popup.
- An overloaded engine takes commands at the start of each block. The test
  `crates/sounder-engine/tests/overload.rs` runs an engine at 300 % load: each
  transport command takes effect with the next block, at most two block times
  after the click (130 ms with blocks of 1024 frames). Thus the engine has no
  mode that skips the render for commands.
- The Play button waits for a block status that plays. After 0.3 s without it,
  the button shows "Wait".
- "Stop all sound" starts the audio output again: a graph swap keeps the tails
  of the devices, a new engine does not.
- A device chain reads the clock one time for each device and part (see
  [Blocks and worker threads](#blocks-and-worker-threads)), not for each
  frame. Every meter interval the engine sends `Status::Device` (output peak,
  largest gain reduction, load) for each effect device and
  `Status::Instrument` (output peak, voices, note starts, load) for each MIDI
  track. The instrument load is the time of the clips and the instrument of
  the track. The extra clock reads did not change the time of the tracks
  benchmark: 8 and 32 tracks stayed inside ±4 % (the noise on this machine).

## Device feedback

- The engine keeps the meter values of each device in the device node: no
  allocation, no lock. The dynamics devices (compressor, gate, glue
  compressor, multiband, limiter) give their gain reduction through
  `Device::gain_reduction`, the built-in instruments give their voices through
  `Instrument::active_voices` (a plugin gives 0).
- The level history (phase 169) is the common way for pictures of the level over the time. A device gives
  a `TracePoint` (seconds, detector level, gain reduction) through `Device::take_trace`, after `Device::set_traced`. The
  device node joins them to points of 5 ms in a fixed array (`sounder_engine::trace`). The engine sends them as
  `Status::Trace` with the meters. `Command::SetTraced` names at most 8 devices (`MAX_TRACED`). A device that is
  not in the list measures nothing. The controller sends the list again to a new engine.
- In the window `gui::history_picture::show` paints the history and asks for its device (`ask`). After all
  panels `send_asked` compares the asked devices with the controller (`Controller::trace_devices`): so the engine
  sends points only for visible pictures. `controller::level_history` keeps the last 12 s: the
  dynamics pictures show 5 s, the time shaper up to two bars. A new dynamics panel needs
  only `take_trace` in its device and this picture.
- A `TracePoint` also has the level and the gain change of 3 bands (`BandLevel`, `TRACE_BANDS`). Only the multiband
  compressor fills them. `history_picture::Part` selects the device or one band for the picture.
- The multiband compressor (`effects::multiband`, phase 170) runs its old formulas while the compression up, Amount, the
  solo and the trace are off (`step::<false>`). `LiftCurve` has the formula of the gain up for the engine and for the picture. The level for the gain up
  holds the peaks (50 ms), so a zero crossing is no quiet sound. The times of a band are parts of the common Attack and Release.
  A moved crossover calculates only its own filter.
- The solo of a band is one state for the distortion and the multiband compressor (`controller::band_solo`).
- The gate gives the level of its detector and its `GateState` in the `TracePoint`. The limiter and the clipper give the peak before
  the cut (`level`) and after it (`output`), both of the same frame (`effects::cut_peaks`). `history_picture::Part` has `Gate` and `Cut` for them.
- `Device::loudness` of a limiter gives values only while the engine traces it: without its panel the meter costs no time. The memory of the
  meter is a part of each limiter, because the audio thread cannot allocate it. `Device::reset_loudness` (`Command::ResetLoudness`) clears the
  values without a change of the sound, also in a rack.
- The saturator and the redux (phase 172) take their old formulas while the new functions are off. The saturator goes frame by frame, with one loop for each curve while the tone and the DC filter are off:
  the block form of the oversampler does not give the same bits. A new curve or a moved point fades in 10 ms (`saturator::shape::Shaper`), so
  the engine calculates the free curve at most once in this time. `saturator::Transfer` is the curve for the pictures.
- The filter and the auto filter (phase 173) share `effects::filter_core`: the types, the slope, the drive (`SoftDrive`, a clip
  with an antiderivative, so it needs no oversampling and has no latency) and the fade of 10 ms from the old filter to a new one. The old types with 12 dB and
  no drive take the old formulas with the same samples. For this reason the auto filter changes these types without a fade.
- The coefficients of the other types move from one step of 8 frames to the next one frame by frame (`filter::Gliding`), so a fast
  LFO makes no steps in the sound. `FilterShape` calculates the curve of the pictures from the coefficients that sound.
- A `TracePoint` has the `Movement` of now: the two cutoffs, the LFO, its phase, the envelope.
  The devices fill it only while the engine traces them.
- The phaser and the auto pan (phase 174) share `effects::side_lfo::SideLfo`: one LFO value for each side, a fade of 10 ms from the old wave to
  a new one, and a smoother for the edges. An `LfoWave` is a shape of `Lfo` or a `DrawnShape`, which has the rules of the
  points of the Mod kit with its lines ready. `effects::swap::Swap` is the fade: the old and the new part run next to each other.
- The voices of the chorus with "Auto" and the sine calculate their delays in each frame, for the same samples as before. The
  others calculate each 16 frames and go in a line between, so 8 voices cost less than the ensemble. Their feedback has the mean of the voices.
- `phaser::Response` is the curve of the phaser and of the flanger for the pictures. A test compares it with sines through the device.
- The grain delay (phase 175) has up to 8 voices that share one phase. Each voice has its own place in the cycle and starts there, where its
  window is 0, so a new number of grains does not click and two grains never start in the same frame. The spray has its own row of random
  values, the pitch, the direction and the pan have a second one: the same export gives the same bytes. A `TracePoint` has the grains of now
  (`Grain`: delay, length, age, speed, pan), at most 8.
- The filter delay (phase 175) has one state-variable filter for each line. The peak of a resonant low-pass or high-pass is split: half of it (in
  dB) goes out of the filter, the other half out of the feedback. Thus one turn of the loop is never louder than the feedback. A new type
  fades in with `Swap` on the same filter state. The `bands` of its `TracePoint` have the levels of the three lines.
- `grain_delay::Response` and `filter_delay::Response` give the repeats and the curves for the pictures. Tests compare them with the sound.
- The pictures of the three delays share `gui::time_grid`: the grid in seconds or in notes, the axis that stays during a drag, and the lanes of both sides.
- Beat repeat and the time shaper (phase 176) tell their state in the `playback` of a `TracePoint`: the place in the interval, the random
  value and the repeats that play (`RepeatState`), or the place in the pattern and the read position (`ReadHead`). `beat_repeat::Plan`
  and `time_shaper::Curves` have the formulas of the engine for the pictures.
- The variation of beat repeat has its own row of random values, so the row of the chance stays. The gate of an old grid cuts a repeat
  hard, as before; with triplets or another length the cut fades in 2 ms. The filter of the repeats is the `LineFilter` of the filter delay.
- The vocoder (phase 177) has its filters in groups of 8 bands (`filter::lanes`), so the compiler uses vector instructions. The samples
  are the ones of the old filters. While a frequency moves, `vocoder::tuning` calculates one group in each frame with a fast tangent,
  and the exact values after the movement: a movement has no peak of the CPU load. A change of the gain or of the width alone needs no
  tangent. A mono carrier runs one side only.
- The gains of the vocoder are 32 points with fixed places between "Low" and "High". A band has the mean of the points that are nearest to it
  (`vocoder::band_gains_db`), so the drawn form stays with another number of bands. The carrier, the number of bands and the type of the consonants
  change while the wet sound is off (`Switch`). The envelopes go over to the new bands.
- The `parts` of a `TracePoint` (`SoundParts`) are the grains of a grain delay or the levels of the bands of a vocoder (`BankLevels`: one byte in
  steps of 0.5 dB for each level), so a point does not get larger.
- `Controller::draw_device` is one undo step for a drag that changes other parameters in each step.
- The dither of the redux has its own seed, apart from the jitter: it does not move the hold clock. `redux::picture` runs the
  real device on a sine for the picture of the steps.
- `effects::gain_curve::GainCurve` has the static curve of the two compressors. The devices and the transfer picture
  use the same `knee_reduction`.
- `effects::detector::Detector` filters the control signal and gives its peak or RMS level. With the default values the
  devices take the old path without a filter and without RMS.
- "Listen" is a value with the index after the last parameter (`compressor::LISTEN`, `glue::LISTEN`, `gate::LISTEN`), like the solo of
  the distortion. Only `Controller::listen_to_side_chain` sends it, to the engine that plays, and
  `compile_graph` adds it to each new graph of this engine. The project does not have it, so an export, a freeze and a preset do not.
- The pad lights of the drum machine: `DrumMachine::trigger` sets a bit for each
  hit that sounds, so the mutes, the solos and the chances apply. After each graph block
  the engine takes the bits (`Instrument::take_pad_hits`) and sends
  `Status::PadHits` only for a track with a hit, with the time of the block and the latency of
  the graph. `Controller::pad_lights` adds the output latency and lights a pad
  for 80 ms. While the transport stops, a hit wakes the window, and the view asks for the frame that ends the light.
- The marks of the pads (`Controller::pad_use`) come from the notes of all clips of
  the track. The view keeps them until the project revision or the open clip changes.
- The pictures of the pad editor (`Controller::pad_picture`, `src/controller/pad_pictures.rs`):
  - `PadSound::render` (`sounder-engine/src/pad_sound.rs`) plays one hit with the velocity 100 through
    a `Rack` with the real `DrumMachine` and the chain of the pad, without plugins, for at most 8 s.
    `PadPicture` (`src/pad_picture.rs`) makes the waveform and the spectrogram from it.
  - One worker thread does this work (`JobQueue`). A new request replaces the request that waits. After each picture
    the worker rests four times as long as the work took, 250 ms at most (`JobQueue::with_rests`). The window
    shows the last picture until the new one is ready, then the worker asks for a frame.
  - The key of a picture is a hash of the content: the parameters of the pad that change its sound, the
    sample, the chain, and the tempo if there is a chain. A cache keeps 64 pictures. The project
    revision tells when to calculate the key again, so a window at rest does no work.
  - `Controller::pad_play_time` gives the time since the last `Status::PadHits` of the pad for the play line.
  - `src/gui/drums/pad_handles.rs` has the handles on the pictures. `Plot` gives the place of a time.
    A `Drag` in the egui memory keeps the length of the time axis and the place of the handle until the
    release. `PadPicture::sample` has the whole sample for the strip with the start and the end.
  - `sounder_dsp::spectrogram` has the log frequency rows for this picture and for the MCP hearing tools.
- The pictures of the synths (phase 186). The numbers come from the synth crates:
  - FM6 (`src/gui/fm_envelopes.rs`): `sounder_fm6::envelope` has the solution of the envelope steps of the
    voice in closed form (the height of a level, the time and the line of a stage), for the output level
    99 and the middle C. Its test runs the real envelope of a voice against it. A stage takes a part of the
    width that is linear in its rate, so all handles stay apart and in the picture.
  - Sketch (`src/gui/sketch_filter.rs`): `sounder_sketch::response` gives the gain of the filter. Its test
    measures the filter of a voice with sines.
  - The lines of both are in a `FrameCache` of egui. The key has the bits of the values, so a line is calculated
    only after a change.
  - Mono: at the end of each process call, `SynthEngine::live_step` goes into one relaxed atomic of
    the instance (`sounder_synths::live_step`). The host reads it through the CLAP extension
    `org.sounder.live-step/1` (`PluginHost::live_step`) only for a panel that shows the steps. A plugin
    process copies it into the shared memory in its main loop, each 10 ms. The parameters, the state
    and the IDs of the synths do not change, and another host does not ask for the extension.
  - MDRC (`src/gui/mdrc_panel.rs`): `sounder_synths::live_view` has a list of `f32` atomics in each instance
    with a counter (odd during a write), so a read has the values of one write and no side waits. A read
    sets a time of 48 000 frames. While it runs, the plugin calls `SynthEngine::live_values` each 480
    frames or more, and `SynthEngine::watch` tells the engine the start and the end. Without a panel the cost
    is one load of an atomic for each block. The host reads the list through the CLAP extension
    `org.sounder.live-view/1` (`PluginHost::live_values`), and `Controller::live_sound` drops values that
    are older than 250 ms. A plugin process does not copy the list.
    In the engine, a probe (`crates/sounder-mdrc/src/probe.rs`) reads the samples of the chip with the newest note:
    192 points of two periods for each voice and for the output, from the start of a period. It only reads:
    a test compares the bits of the sound with and without it. `WavePicture` and `FilterPicture` calculate
    the pictures of the knobs from the tables of the chip.
  - Workstation (`Controller::zone_view`, `src/controller/zone_pictures.rs`): the decoded zones stay until the
    plugin state changes. One worker thread reads each sample one time and keeps 256 pairs of
    the lowest and the highest value. The key of a waveform is a hash of the embedded frames, or of the
    path, the size and the change time of the file. `src/gui/zone_waves.rs` paints it.
- The edits of the lines in the state of a Sounder synth (`Controller::plugin_state_with`): the running plugin loads the
  state with the new line, the project gets the same text with its own parameter values.
  - The wavetable line can have some hundred kB. `sounder_synths::waves` keeps the newest line of the process with its
    patch, so an edit writes the new line one time and reads no line. A plugin saves the line that it loaded.
  - A Workstation reads the samples of all zones at each load. A drag of a zone value (`Controller::drag_zones`,
    `src/controller/zone_loads.rs`) changes the project at each step. The plugin gets the zones after a pause of 100 to
    250 ms, and before each read or other edit of its state. An undo loads the zones of the project.
- The spectrum display: `Command::SetScope(device)` gives one fixed queue
  (`rtrb`, 8192 stereo frames) to one effect device, also in a rack. The device pushes
  its output, a tuner its input (its output can be muted). The engine takes the queue back before an old graph goes to
  the UI thread and gives it to the device in the new graph.
- The controller (`src/controller/feedback.rs`) keeps the last values and the
  samples. `sounder_ui::spectrum` makes the levels with an FFT of 2048 samples
  (Hann window) every 30 ms. The levels fall 48 dB per second.
- The choice of the scope device (`src/gui/scope_choice.rs`): the spectrum analyzer and the tuner ask for it in each frame in
  which their picture is visible, and the device panel offers the first EQ or filter. At the end of the frame the window
  sends the choice. A picture that nobody sees has no queue, no FFT and no texture work.
- The spectrum analyzer (`sounder_ui::analyzer`): one complex FFT for both sides every 1024 frames (at 48 kHz), two curves with an
  average or falling peaks, the highest levels, and a ring of 400 lines with 512 levels of one byte for the spectrogram.
  The texture of the spectrogram is the same ring (`src/gui/analyzer_panel/spectrogram.rs`): a frame writes only its new lines
  (`TextureHandle::set_partial`) and paints the ring as two pictures. All lines go again only for another range, tilt or theme.
- The tuner: `sounder_dsp::pitch::PitchFinder` finds the pitch of the last 85 ms every 30 ms: YIN at a quarter to a half of the sample rate
  down to 27 Hz, then more and more periods of the full signal. The mute (`tools::TUNER_MUTE`) is no parameter: it uses the
  way of the side-chain listening (`src/controller/side_listen.rs`), and `scope_choice::send` ends it when no tuner is visible.
- The utility: the panel traces the device (`TracePoint::parts`, `StereoParts`): the powers of the sides and of their product for the whole
  sound and for 8 bands, and 16 frames of the sound. The bands run only while the engine traces the device. The device with
  the default switches uses the formula of the first versions (`utility::plain`), bit for bit.
- The curves come from the parameters, not from the signal:
  `sounder_dsp::effects::eq::Response` (the coefficients of the engine) and
  `sounder_dsp::effects::filter::response_db` (the analog prototype of the
  state variable filter, exact after the bilinear transform). Tests compare
  them with the measured gain of a sine.
- The EQ (`sounder_dsp::effects::eq`) has 8 places for points. A point with the state None or Off costs
  nothing. While a value or a cross-fade moves (`Switch`, 10 ms), the EQ calculates each frame. Else it runs the
  filters in groups over the block (`biquad::process_series`). The index `eq::LISTEN` is not a
  parameter: `Controller::listen_eq_point` sends it, no project has it, and a change of all parameters
  or a new graph ends it. The panel (`src/gui/eq_panel.rs`) and the large view (`src/gui/large_view.rs`)
  use one function: both take the panel of a device from one table (`src/gui/device_panels.rs`).
  The spectrum before the EQ is the spectrum after it minus the curve. Thus the
  device has no second queue.
- The Distortion (`sounder_dsp::effects::distortion`) divides the signal with Linkwitz-Riley filters of
  the 4th order (`effects::crossover`). A band that a split does not touch goes through the all-pass
  filter of this split. Thus the bands and the dry signal have the same phase. A band runs its curve at the
  double rate (`BlockOversampler2x`: exactly 15 whole frames of delay) or at four times the rate, its filter, its level and its
  pan. Dry paths are exact copies (`FrameDelay`). A band that is clean, off or not in use does not run the
  oversampler. Values move in lines of 32 frames, and a change of a type, a filter, a state or the number
  of bands is a cross-fade. The gain that keeps the level comes from the RMS of a sine through the curve.
  `distortion::Response` gives the picture from the same coefficients and curves.
- The oversampling 4x of the Distortion (`oversample/quarters.rs`, `distortion/fourfold.rs`) adds the two samples between the ones of the
  double rate. One filter of 61 taps gives all four samples. Its even taps are the half-band filter of 2x, so 4x has the same latency
  (15 frames) and the same frequency response. The output is the mean of two sums: the one of 2x and the one of the samples in between.
  A change fills the history of these samples for 32 frames and then moves to the mean in 32 frames. The sound goes on
  without a gap, the engine gets only the value and no new graph, and automation and modulators can use it.
  With 2x the added samples do not run. The feedback loop limits its level at the sample rate: 4x does not change this part.
- `distortion/dynamics.rs` has the gate, the dynamics, the feedback and the width of a band. They are before the
  curve, and only the width is after it. A band with their defaults does not run them. The feedback takes the
  output of the band after the gain that keeps the level, limits it and gives it back after one period
  of the feedback frequency. The period includes the 15 frames of the oversampler. A loop that is shorter than a
  part of 32 frames divides the part. The loop closes 1 s after the input stops and fades in 1 s, so
  each tail ends. `Device::has_echo` tells the engine that a sound waits in a loop: the chain does not sleep then.
- The controller has the solo of a band as long as it is on. Each new graph for the engine gets it in
  `compile_graph` (`RenderGraph::add_device_value`) before the swap, so no block plays without it. An
  export compiles the project and never has it. `check_band_solo` ends the solo in each tick if the device is
  gone or bypassed, or if the band does not run.
- `distortion::SOLO` and `distortion::WATCH` are not parameters. `Controller::solo_band` and
  `watch_distortion_band` send them, and no project has them. The watched band gives its level in
  `Device::display_value`. A new graph can have a new instance, so the controller sends the band again
  if no level comes. `split_distortion_band` and `remove_distortion_band` move the values of
  the bands above to their new number in one undo step (`src/controller/distortion.rs`).
- The Reverb (`sounder_dsp::effects::reverb`) has one structure with four tables (`reverb/shape.rs`) for Room,
  Hall, Plate and Ambience, and the old algorithm (`reverb/classic.rs`) as the type `Classic`. The synths and
  Sounder Patch use `Classic` directly. The way of the sound: pre-delay, 6 early taps for each side, 4 allpass
  filters for each side, a tank of 16 lines with a Hadamard matrix (`reverb/tank.rs`), width, cuts and ducking
  (`crates/sounder-dsp/src/effects/reverb.rs`). Each line has a loss for its length, so all resonances of a band decay together. No two
  lines have a common factor in frames.
- The tank works in parts of 32 frames of its own grid, so each block size gives the same samples. The gains move in lines
  over a part. A new size or pre-delay is a cross-fade of two read positions in 50 ms, not a glide. A new type fades
  the wet sound out, clears the tank and fades in. Freeze sets the gains of the lines to 1, the input to 0 and stops the
  modulation: all reads are whole frames, and the hold has no loss. The gain for a steady level is
  at the input of the tank: a new decay does not change the level of the tail that sounds.
- The grid starts again with the first sound in a silent tank. Thus a skip of the silence gives the same samples.
  `reverb::Response` gives the pictures from the same tables and coefficients.
- The Delay (`sounder_dsp::effects::echo`) has two paths. The *plain path* is the delay of older projects, bit for bit. It
  runs while all new functions are off. The *full path* (`echo/full.rs`) works in parts of 32 frames.
  Both use the same line, filters and glide.
- The way of the loop: read, diffusion, high cut, low cut, feedback, write with the curve of the drive. The first repeat has no
  filter. The level after the curve is in the loop, so a new drive does not make the stored repeats louder. The diffusion
  reads the line earlier by the mean delay of its allpass filters: the middle of each repeat stays on the beat.
- A new time glides in Tape (the pitch bends) and is a cross-fade of two read positions in Digital. Reverse reads windows
  with a cross-fade of 10 ms (`echo/windows.rs`). With Sync their edges are on the note grid of the song. Freeze writes the loop back at
  a delay of whole frames with no filter: the hold has no loss.
- `Echo::has_echo` keeps a track awake while a repeat over -120 dBFS waits in the line, also after a stop of the transport.
  A more quiet rest is cut, as in older versions. `echo::Response`
  gives the pictures from the formulas in `echo/shape.rs`, which the sound uses too. Sounder Patch has only the 7
  parameters of `echo::OLD_PARAMS`.
- The Reverb and the Delay share the read positions with their cross-fade and the allpass filters (`effects/line.rs`) and the ducking (`effects/ducker.rs`).
- The graphs of the devices use the common parts of `sounder-ui`: `graphs::FrequencyPlot`,
  `graphs::TimePlot` (time and level) and
  `handle` (the box of a handle, its text and the drag).
- The wheel on controls (phase 195, `sounder_ui::wheel`): the window calls `watch` at the start of each pass. A movement
  of the wheel (events with pauses under 0.5 s) has one owner until it ends: the panel, or one control. A control gets it
  only if the hand moved the pointer to the control 0.4 s before or earlier. A control that a scroll put under the
  pointer has no such time. The owner takes `smooth_scroll_delta`, so the panel does not scroll. Knobs and sliders use
  the raw events (`turn`, `turn_steps`), the graphs use the smooth movement (`turn_points`). Each new control with the
  wheel must use these functions, not `smooth_scroll_delta`. `take_split` tells the window to end the undo step
  (`Controller::end_edit`) at the start and at the end of a movement.
- Steps and marks (phase 219): each parameter has a row of the table `sounder_dsp::param::Snap`, from its unit and its
  range or explicit (`ParamInfo::snapping`). A parameter of a plugin of another maker has `Snap::Free`. `sounder_ui::snap` is
  the one place that moves a value by hand: `dragged` for knobs, `slide` for sliders and faders, `settle` for a handle at a
  place, `moved` for a drag that adds up, `turned` and `rolled` for the wheel. The hand has a free place from 0 to 1. The
  value is the last step that the place passed. In a zone around a mark the value waits, then it follows at double speed.
  Only the window uses the steps. `ParamInfo::short_text` gives the text with the digits of the step for the window.
  `ParamInfo::format` stays the text for the console, the MCP server and the text field.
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
  each play start. The interpolation of the true peak runs only where the samples can give a higher peak than
  the one of now: the result is the same. `Loudness::steps` counts the steps of 100 ms: the controller makes the history of a meter
  device from it (`src/controller/analyzers/loudness_history.rs`), 10 minutes with all steps and the whole measurement with at most
  2048 points. `Command::ResetLoudness` clears a meter device or the
  master. The mix export measures the written samples (`ExportSummary::loudness`).

## Settings

- `src/settings.rs` reads and writes the settings file (RON) in the user
  configuration folder. Each value has a default (`#[serde(default)]`), so
  an old file loads.
- Command line flags change the settings for one start, not the file.
- The Settings window (`src/gui/settings.rs`, one file for
  each tab in `src/gui/settings/`) applies the values through
  the controller. Each tab scrolls in the window, so the window keeps its size. A change of the output, the sample rate or the threads
  restarts the output with the restart path of a lost device.

- `Settings::accent` changes the selection and the link colors of the egui visuals
  (`theme::visuals`). Each accent gets the luminance of the blue color that it
  replaces, so it keeps its contrast. Blue changes nothing.
- `Settings::line_light` moves the lines between the parts of the window with the
  music (`src/gui/line_light.rs`). In each frame, `Meters::move_lines` (`src/gui/app/meters.rs`) asks
  `Controller::heard` for the audible position: the last block that the output
  plays now (block time + output latency), its tempo and its time signature.
  `LightShow::update` calculates the brightness from this position, not from the
  frames. `line_light::set_color` keeps the color of the frame.
  - Only `line_light::show_panel` (and `show_sized_panel`), `line_light::separator` and `line_light::stroke`
    use this color. The egui style does not change, because egui paints the frames
    of controls, groups, menus and windows with the same style value. Use these
    three functions for a new line between two parts of the window.
  - `LightShow` makes at most three flashes in one second for all modes, tempos,
    loops and jumps. The test `no_mode_flashes_more_than_three_times_in_a_second`
    checks it. Keep this limit when you add a mode.
  - The light asks for frames only during the fade after a stop (0.3 s) and during a
    count-in. The audio thread does no work for it.
- `Settings::synth_looks` changes the skins of the synth panels.
  `synth_skin::shown` gives the skin that a panel paints: the layout (pages, knob
  size, header) of the synth with the colors and the knob style of the look. The
  choice is in the temporary memory of egui, so the panels need no settings.

## Devices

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
    - A `Kernel` has the spectra of an impulse. It never changes, and devices share it (`Arc`).
      `convolution::prepare` cuts, stretches and fades the impulse (`Shape`), then makes the kernel and the
      picture from the same samples. The stretch (`convolution/resample.rs`) filters four frames of both sides together
      and keeps the bits of the formula for one frame. With the default values the impulse goes through with no change.
      `sounder_engine::prepare_impulse` keeps weak references to the kernels by content (`ImpulseKey`): a new
      graph with the same impulse makes no FFT.
    - A change of an impulse value (`convolution::changes_impulse`) goes to the worker thread of
      `Controller::change_impulse`. A new job of a device replaces its job that waits. When the newest impulse is ready,
      `impulse_tick` makes a new graph. The worker rests after each job (`JobQueue::with_rests`), so a drag needs a
      fifth of a core at most. An undo, a load or an export makes a missing kernel on its own thread.
    - After the graph swap the running device stays and takes the kernel of the new one (`take_from`). It keeps the spectra
      of its input, so the new impulse has its full tail at once. The head fades to it over one part, then the
      tail over one of its parts (`Exchange`). A newer impulse waits for the end of the exchange. The old kernels go back with the
      old graph.
    - The shelves, the cuts, the width and the ducking (`Tone`) act on the wet sound. With the default values they do not run.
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
- The drum machine (`sounder_dsp::drums`) has 16 pads with 26 parameters
  each, in one flat list. `pad_param(pad, param)` gives the index and `split_pad_param` the pad and the
  parameter: do not calculate an index with `PAD_PARAMS`. The order is the first 23 parameters of all pads,
  the volume, the mute and the solo of each pad (`mute_param`, `solo_param`), then the end and the pitch
  envelope of each pad. So the older indices stay the same. A hit reads the start, the end and the pitch
  envelope when it starts. A pad with a pitch envelope of 0 has no more work for each frame. `PadMutes` reads them and tells which pads are silent: `trigger` does not
  start a voice of such a pad, and a pad that becomes silent ends its voices with the
  fast release. A mute is a parameter command, not a new graph. `next_frame_pads` gives
  the main output, the output of each pad that plays to its pad chain, and
  the pad sends. The pad sends go to the send outputs of the track, after a
  delay of the track latency.
- `ParamInfo::format` and `ParamInfo::parse` (`sounder-dsp`) make and read the text of each value, for the
  window, the console and MCP. `ParamSpec` of `sounder-synths` has the same rules for other hosts. An amount
  has `Unit::Percent`: the project keeps the part (0.5), only the text is a percent. `percent_scale` is the one
  rule for a typed number: with `%`, or over 1 and over the range, it is a percent, else the stored value. The tests in
  `src/value_texts.rs` read the texts of all parameters back.
- `src/controller/automation_groups.rs` gives the parameters that automation can change, in groups:
  the mixer, the instrument, each device, also in rack chains. "Add automation", the target menu of the
  modulators and the window "Clip envelope" use this one list. `usual_params.rs` has the main parameters of
  each device with a plain word: names, not indices, and a test looks for each name. The parameters of a part
  that a device does not have now are not in the list: `idle_param` of `sounder-engine` names them (a band or a
  split of the Distortion over "Bands", a point that the EQ does not have) and gives the reason. A parameter
  with a lane, a mapping, a macro or a modulator stays, and a control on the switch of the part keeps the full
  part. MCP and the console list all parameters and show the reason. `last_moved` is in memory
  only: `touch_parameter` sets it for a person or a MIDI controller, not for an agent.
- `src/gui/automation_chooser.rs` is the window "Add automation". It belongs to `SounderApp`, not to
  a view. `take_keys` runs before all views and takes the keys, so no letter plays a note; an invisible
  modal area takes the clicks. It draws only the visible rows. `ShowAction::Automation` adds the lane
  if it is missing, unfolds the groups around the track and calls `ArrangementUi::reveal_lane`: the next
  frame scrolls to the lane and marks it for 2 s. `menu_item` is the item of all knob menus.
  The clip envelope editor opens the same window with `Goal::Envelope`: a choice gives
  `ShowAction::ClipEnvelope`. The editor keeps the `TargetInfo` of its one parameter and reads it again only
  after a change of the project revision, because `target_info` reads all parameters of a plugin.
- `src/gui/keyboard.rs` makes the notes of the computer keyboard for the live play, the try of a sound, the
  step input and the recording. `ComputerKeyboard::scale` is set in each frame from the setting `keys_in_scale`,
  `Controller::keys_scale` and `Controller::keys_play_pads`. A held key keeps its note number, so its
  release ends that note after a change of the octave or of the scale.
- `src/gui/chooser.rs` is the frame of the windows with a search and a list: the keys, the place on the
  screen, the rank of the search and the rows. `src/gui/sound_chooser.rs` is the window "Add instrument",
  which also replaces an instrument (`SoundGoal`). Its list comes from the browser catalog. A choice runs
  `Controller::use_item` with `Place::After` or `Place::Replace`. A sound that does not load keeps the
  window open with the message. Space starts a try (see [Try a sound](#try-a-sound)). Then the letters go
  to the computer keyboard (`SoundChooser::note_keys`), not to the search.
- `src/gui/track_name.rs` is the text field that renames a track in its header, for the three views and
  the bands of the groups. The field draws over the header in its own `Ui`: it takes no room and does not
  change the IDs of the controls after it, so the click that closes it reaches them. `keep_lost` keeps the
  text of a field whose header left the window.
- `src/gui/edge_scroll.rs` scrolls a view while a drag is at its edge. `step` gives the scroll of one
  frame from the pointer, the view and the room that is left. `scroll_time` calls it for the views with a
  time axis (the timeline and the clip editor), `show_area` for the scroll areas of the Session and the mixer.
  `drag_axes` of each view with a time axis tells which drags scroll it. The speed depends on the time. The scroll comes
  before the contents and stops in the frame of the release, so the drop uses the picture that the person
  sees. It asks for frames only while the view scrolls. The drags keep ticks and rows, not
  places on the screen, and a dragged item keeps its widget out of the view: without it, the view does not
  see the release. A drag past an edge acts on what the edge shows (`in_view`).
- `SounderApp::step_history` runs each undo and redo of the window. It shows the text of
  `actions::step_history` in the status bar (`StatusNote`) and selects the track that the step added, or
  a neighbour of the selected track that it removed.
- `arrangement::show` is a list of steps. Their order is the order of the layers: a later step
  paints over an earlier one and gets the click where both have a widget. The state has a part for
  each subject. Each drag has its own field in `Drags`, because the end of one drag and the start of
  the next can come in the same frame.
- `src/gui/arrangement/lane_headers.rs` draws the headers of the automation lanes and the strip of
  folded lanes. The names come from `Controller::target_label` (`TargetLabel`: the device and the
  parameter). It also names a lane of a frozen track or of a removed device, and never gives a device
  ID to a person. The answers for agents and the console keep the ID where it is an address. A click on
  a header calls `knob_link::open`, as a target of a modulator does. The fold is a part of the project
  and works as the fold of a group: `set_lanes_folded` makes no undo step, and the undo of another
  edit gives back the fold of that state. Only `SounderApp::show_automation` unfolds lanes, not a
  recording or an agent.
- `src/gui/groups.rs` has the groups for the three views. `Runs` finds the visible tracks
  of each group that stand together, at each depth. The views calculate only the places and
  use the same band, line color (`Palette::group_line`, 3:1 on the panel), background and light
  for a drop. The Arrangement keeps the lines, the names and the notes of the frames
  between the rows (`arrangement/group_frames.rs`): `Frames::extra` is a part of the row
  height, so there is no gap for the pointer between two rows. The header column is wider
  by the rails, so the controls keep their room and their line. The Session makes narrow
  columns for the lines of the frames. The frames do not move with the music.
- A drop of a dragged track is `Controller::drop_track`: the place and the group in one undo
  step. The group is the one that holds the header under the pointer. `Project::group_of`
  tells the group, so the output changes only when the group changes.
  `plan_track_drop` gives the text or the reason before the release.
  `Project::takes_signal_of` finds loops without a copy of the project. `Controller::move_track`
  (console) changes only the place.
- The mixer (`src/gui/mixer.rs`) has three areas: the tracks scroll, the return
  tracks and the master are fixed. `Layout` gives one width and one height for each
  part from the size of the area and the project, so nothing is measured and a scroll
  moves nothing. `mixer/strip.rs` draws the parts at these places,
  `mixer/bars.rs` the sends and the pan, `mixer/routing_rows.rs` the rows of
  "Routing" and the texts of the mark for a changed routing. A strip out of the view
  draws nothing. The bands of the groups come from the places of the tracks.
- `StripSize` is the width that the user wants, and "Fit all". `Columns` makes the
  width of a strip and the three areas from it. `MixerUi` holds the size, and the window
  writes it to the settings after the drag or the turn of the wheel. When the width
  changes, `zoomed_offset` moves the scroll so that the strip under the pointer, or the
  selected strip, stays at its place. `MixerUi::follow` scrolls to a new selection that
  does not come from a click in the mixer. `Rows` has two sets of row heights: for a
  normal and for a low area.
- `TrackSelection` (`src/gui/app/track_selection.rs`) has the selected channel: `track`, or
  `bus` for a return track or the master. With a bus, no track is selected:
  Delete removes nothing. The project view saves only a track. The keys of the mixer
  work only while `edit_key_owner` gives the mixer.
- The step view (`src/gui/drums/step_view.rs`) shows one page of a clip (`Pages`). A step
  belongs to the bar of its start. The page is in the egui memory for each clip. Rows
  out of the view draw nothing, and a row reads only its own notes.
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
- The synth (`sounder_dsp::synth2`, `InstrumentKind::Synth2`) has 267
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
- The synth panel (`src/gui/synth_panel.rs` and `src/gui/synth_panel/`) reads the pictures from
  `synth2::display` (wave cycle, filter response, LFO shape, used matrix
  slots) in the UI thread. The scope and the spectrum of the filter page come
  from the instrument scope queue (`Command::SetInstrumentScope`,
  `EngineHandle::read_instrument_scope`): one track at a time, lock-free.
- Oversampled warps (`synth2::warp_over`, parameter "Warp oversample"): the warps
  with corners (`Warp::has_corners`: PWM, Flip, Mirror, Remap, Phase dist) read
  the wave two times for each frame, and a half-band filter of 55 taps takes
  away the upper octave. The filter runs on the mono, left and right sums of
  the unison copies, not on each copy. The oscillators of such a voice run 13
  frames ahead, and their outputs come from a history: the voice has no
  latency, and the oscillators, the sub, the hard sync and the FM keep their
  phases. A note start reads the first 13 frames at once (27 frames in a voice that
  still sounds). `SynthVoice::over` keeps the mode of the note. The wave reads the
  same band-limited copy as without the switch, so the sound has the same
  harmonics. The histories are in `VoiceMore`, made with the synth (about 4 kB
  for each voice). A phase link from the noise, a filter, the ring modulation or an
  insert into an oscillator is 13 frames later than without the switch.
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
  change (`SynthAction::LinkNodes`, `UnlinkNodes`, `RoutePreset`, `ClearRoute`,
  `FilterResponse`). `src/gui/point_editor.rs` is the point curve editor of
  the drawn filter response and the remap curve.
- The effect chain after the voices is `synth2::fx::Chain`: ten effects (the
  Sounder ensemble, phaser, chorus, echo, reverb, EQ and filter, the older
  drive with more modes and an OTT-style compressor) in the order of the
  parameters "FX chain 1" to "FX chain 10". The chain keeps a list of the
  effects that are on, so an empty chain costs one test for each frame. The
  Mod kit moves the main knobs (`FX_TARGETS`) with the modulation of the
  newest voice, once for each control block.

## Racks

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
- Chain instruments (`InstrumentKind::CHAIN`): the synths, the sampler, a
  Sounder Patch or a plugin. The samples are in the samples of the rack
  instrument: a chain sampler has one index, a patch one index for each of its
  slots (`ChainInstrument::patch_samples`).
- A Sounder Patch in a chain (`sounder-model/src/chain_patch.rs`) has a device
  ID, as a chain plugin has. So `PatchOwner::Device`, `AutomationTarget::Device`,
  `LearnTarget::Device`, `Command::SetDeviceParam` and the device meters work for
  it with no new types. The owner of its presets is `Owner::Chain`. The engine
  part is `sounder-engine/src/chain_patch.rs`: a value change needs no new graph,
  and a new graph takes the voices of a patch by its ID, also after a move of the
  chain. The track and the chain make a patch with the same function: the
  samples are the same (`tests/chain_patch.rs`).

## Try a sound

`src/controller/try_sound.rs` is the one mechanism for the window "Add instrument", its replace mode and the
preview of presets in the browser.

- `try_sound` keeps the project from before the try (`Base`) and puts the sound on a real track with the code
  of `use_item`. The next sound at the same place starts from the same `Base`, thus it gets the same track.
- The undo history is set aside while the sound goes into the project. Thus a try makes no step, and the
  redo steps stay. `keep_try` records one step from `Base`. `drop_try` puts `Base` back with its revision,
  so the unsaved mark is as before.
- `saved_project` gives `Base` during a try. The save, the autosave and the unsaved mark use it.
- `stop_try` ends the try before a save, an export, a render, a recording, a redo and each MCP tool that
  uses the project. `checkpoint` and `in_one_step` keep the try as its own step before another edit of a person.
  The window drops a try whose view is gone (`end_lost_try`).
- `PluginHost` gives a running instance to the next graph. Thus `put_project` retires the plugins of the
  try, and the old plugin starts with its saved state. A preset for the plugin that runs keeps the instance.
- `Phrase` has the notes. `tick` sends them, and `next_due` wakes the window. The phrase of a kit waits until its
  samples have audio, at most 3 s. The end of a try ends its notes.

A sample is a try too, at the places of `sample_place`: a pad of a drum machine, or sample 0 of the Sampler
(`TrySound::Item(BrowserItem::Sample)`).

- `try_sound` starts an import `ImportKind::Try` with a ticket. The project and the last try do not change until
  `finish_try_load` has the audio. A newer request, `keep_try` and `drop_try` forget the ticket, so a late load does
  nothing. Thus one new graph goes to the engine for each sample, and the old sample plays until then.
- A file that streams or does not load gives a text (`take_try_problem`) for the line of the browser.
- The worker measures the new sample, and with the first try also the old one (`preview_level`). `TriedSample` has
  the place, the name of the old sample and the difference in dB.
- A tried sample starts no phrase while the transport plays, and it leaves the keys track as it is.
- A load at the same place (a double-click, a drop) ends the try when its audio is ready (`end_try_of_sample`), so it
  is one step from the project before the try.
- The base of the try is not in the imports of a new sample rate. Thus `drop_try` loads the old sample again if its
  rate is wrong.
- The browser has the state of the hot-swap (`BrowserUi::hot_swap`). `PresetTarget::sample_swap` tells if its place
  takes a sample. Then `hear` starts a try in the place of a preview.

In the engine, a graph with another sample of a pad moves the running drum machine to the new graph
(`DrumMachine::take_samples_from`): the hits of this pad fade out in 3 ms with their old sample (`leaving`), and the
other pads, the pad chains and the notes go on. The Sampler does the same (`Sampler::take_state_from`). The old
samples only change places with those of the graph that goes back to the UI thread. One old sample for each pad stays
until the next graph.

## Browser and preview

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
  `load_kit`, `load_sample` or `load_into_slot`. Each item is one undo step
  (`in_one_step`), and an item that fails leaves no track. An instrument on
  `Place::Track`, `Timeline` or `Slot` adds a track after that track. On
  `Place::Chain` (the console, the MCP tool `device_add`) and on
  `Place::Replace(Instrument)` it replaces the instrument.
- `src/controller/track_place.rs` has the one rule for the place of a new
  track: `place_next_to` gives the index and the group. A new track after a
  member goes into its group, and a new track on a group track is its last
  member. All ways to add a track use it, so no new track splits the frame of
  a group.
- The preview: the importer loads the file off the audio thread
  (`ImportKind::Preview`). The controller sends the buffer with
  `Command::Preview` and keeps its own `Arc`, so the audio thread only
  decrements the count. `Controller::tick` drops the buffers that the engine
  let go. The engine plays the buffer once with a 5 ms fade in and out,
  before the output limiter, with the gain of the command.
- The gain of a preview (`crate::preview_level`): the import thread measures the
  loudest 400 ms (`max_momentary_loudness`) and the peak of the buffer. The gain
  brings the file to -16 LUFS, from -24 to +18 dB, with a peak of at most 0.7. The
  measure takes 0.3 ms for a kick and 50 ms for 30 s of stereo. `SharedBuffers` keeps it
  with the buffer. Without equal loudness the gain is 0.7.
- `src/gui/browser/walk.rs` has the walk with the keys. `Rest` gives a row one time
  when the selection rested on it for 150 ms, and `hear` in `src/gui/browser/preview.rs` is the one
  place that starts the sound of a row (click, Space, rest). `Controller::heard_item`
  gives the item whose sound started last with a count: the browser adds the mark
  "✓" to its key (`Heard`, at most 5000 keys, only in memory). Thus a file that
  streams or does not load has no mark. `mark_cell` paints the marks in fixed cells at the
  right end of a row (`MARK_CELLS`).
- The order of the lists (phase 234): the catalog keeps its order, which the console and MCP show. The scan
  thread also makes the `CatalogOrder` (`src/browser/sort.rs`): the key of each entry and its A to Z
  place, with numbers by their value. `arrange` then sorts a section with these places, the
  rank of the search (`chooser::rank`) and the use counts. It compares only numbers.
- `Uses` (`src/browser/uses.rs`) has the use counts in the settings (`browser_uses`), the newest item first,
  at most 500. `SounderApp::item_added` is the one place that counts, together with the recent list. It
  runs after `SoundAction::Use`, `SoundAction::KeepTry`, an effect of a menu (`added_item`) and an edit that keeps a
  try (`Controller::take_kept_item`). The menu writes `browser_sort` at once. A settings file without counts starts with its recent items.
- `Lists` (`src/gui/browser/lists.rs`) keeps a copy of the counts. A new query, order or catalog
  takes the counts of now. A new favorite, recent item or candidate makes the lists again with the old copy, so a
  use moves no row under the pointer. `BrowserUi::renew_order` drops the copy.
- The candidates (`src/candidates.rs`): the controller has the list of keys
  (`Controller::candidates`), so the window, the console and the MCP tool `candidates`
  change the same one. The window copies a changed list into its settings in each frame
  (`keep_candidates`). `--mcp` and `--console` write each change into the settings file
  (`Candidates::in_file`). An open window does not read the file again.
- `src/gui/browser/candidates.rs` has the section "Candidates", its keys and the compare.
  `Compare` keeps the row from before. The compare has its own scroll place, so the full
  list comes back as it was. `BrowserUi::settle` finds the selected row again when the
  section grows, and keeps the rows of a scrolled list in their place.
- `Lists` has only samples during the hot-swap of a sample (`samples_only`).
- The settings keep `browser_search`, `browser_selected`, `browser_preview` and `candidates`. The
  window writes them one second after a change and at the end. At the start,
  `reveal_section` opens the section of the row.
- The text notes (phase 194, `src/controller/notes.rs`) are in the project file, but not in `Project`: they belong to
  the file, as the MIDI connections do. Thus no undo, no dropped try and no undone agent task can take a note away. A
  note makes no undo step. `DocumentKey` has their revision, so a change sets the unsaved mark. A new project from a
  template has no notes. A note loses its track when no undo step has this track (`notes_after_step`), because a new
  track can get the same number.
- `src/gui/notes.rs` has the button, the field and the window. The keys of the field and of the window come out of the
  input before the shortcuts and the views (`take_field_keys`, `take_window_keys`). The field keeps the widget that
  had the focus and gives the focus back.
- `save_project` writes `last_edits`. A save without a new undo step keeps the old names and time. An autosave has the
  `last_edits` of the last save.
- "Again" (phase 195, `src/gui/again.rs`): `repeat_of` gives the command of an action without its object. The window
  keeps it after the action ran, but not for the window tools of an agent. A new action that removes an object, opens a
  window or moves the song must not be in `repeat_of`. The note commands of the clip editor are values
  (`clip_editor::NoteCommand`), so F4 runs them with the same grid and amounts.
- The desktop takes some keys before the window gets them (Ctrl+Alt with an arrow, L, T, D and more). The test
  `no_shortcut_has_keys_of_the_desktop` refuses them.
- The monitor (phase 196, `crates/sounder-engine/src/monitor.rs`) is the last stage before the outputs 1 and 2: "Dim"
  (a gain), "Mono" and the reference. `Engine::process_at` runs it after the limiter of the output. The meters, the
  loudness meter, the resampler and the peak of the block read the mix before it. An export, the stems, a freeze and
  the render tools make their own `Engine` and never set the monitor, so it changes no sample of them. The outputs 3 and
  4 (cue) have no monitor.
- Each change of the monitor has a ramp: 20 ms for "Dim" and "Mono", 30 ms for "Ref", for a new position, for a new
  file and for the loop at the end of the file, 0.3 s for a new gain of a reference that sounds. A new position or file
  during a fade waits for its end. `Engine::set_monitor` gives the state to a new engine before the stream starts,
  so a change of the device makes no loud block.
- `src/controller/monitor.rs` owns the switches, the reference and the listening time. The import thread reads the file
  into memory and measures its loudness and its overview (`ImportKind::Reference`). The controller keeps each
  buffer until the engine lets it go (`monitor_tick`), so the audio thread frees nothing. A new device
  sample rate loads the file again.
- The gain of the reference is the last short-term loudness of the mix less the integrated loudness of the file, never
  over 0 dB (`reference_gain`). A mix under -50 LUFS does not change the last value.
- A try and a recording call `leave_reference`: they need the song. The settings keep `dim_level`, `reference_files`,
  `reference_match` and `listening_time_after`, not the switches.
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

## MCP server for agents

The MCP server is in [mcp.md](mcp.md).

## Plugin host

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

The plugin folders are in `sounder_plugin::folders`. `PluginFolders` (in the
settings) has one list for each format: the folders of the user (`own`) and the
standard folders that are off (`off`). `StandardFolders` has the folders of
`CLAP_PATH`, `VST3_PATH` and the system. `PluginFolders::search_list` joins
them to `SearchFolder`s: an own folder gives the files of its format only, a
standard folder gives both formats (the behavior of old versions, and an old
settings file has only these folders). `SearchFolder::search` goes through the
sub-folders, the near ones first. It follows a link only to a folder that it did not
visit (by the canonical path), and it stops after 200 000 entries (`MAX_ENTRIES`).
There is no file watch.

`Controller::set_plugin_folders` starts a scan at once. If a scan runs, a flag
stops it and its child process. The cache keeps the files that it read, and the next
scan starts with the new lists. The scan gives a `FolderReport` for each folder:
its state, plugins, duplicates, failed files, files of the other format and
VST2 files. `catalog::cached` leaves out the files that no folder covers, so a removed
folder is also gone at the next start before the scan ends. When the folder of a running
plugin leaves the lists, `use_scan_result` stores the plugin state in the project
and stops the plugin: it is missing after the next compile. A plugin whose file is only
gone or fails in a scan goes on, as before. `main` gives the lists to the controller
before the first scan, for the window, `--console`, `--mcp` and `--export`. The scan
process gets one file and needs no list.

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
CLAP asks for `stop_processing` on the audio thread. A plugin that leaves the graph gets it
there at the swap (`Device::stop_processing`). A plugin process stops its plugin at the end of its
audio thread. If the stream ends and the UI thread frees the engine, no audio thread runs: a short
thread takes its role for the call, and the UI thread waits (`Drop` of `ClapRunner`).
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
   The project has two copies of a value: the parameter list and the plugin
   state. The parameter list has the value that the user set (the base value).
   The state of a running plugin has the value that plays, also when
   automation moved it. `Controller::store_plugin_states` thus asks
   for `PluginHost::base_state`, which puts the base values into the state:
   - A Sounder synth: the lines of its text state (`params::with_values`).
   - Another plugin with a moved value (`KnownValues`): a temporary instance
     loads the state, gets the base values and saves. A plugin process does it itself.

   `live_state` gives the raw state. Use it only to load it into the same
   plugin again. A report of a plugin that repeats a value from Sounder is not
   an edit (`EchoFilter`). At the start, a CLAP plugin gets the values that
   differ from its state before the first block (`flush_values`).

9. Each plugin block gets the transport at its first frame: tempo, song
   position in quarter notes, bar start, time signature and play state.
   The engine tells the devices the transport at the start of each graph
   block and after each jump (`Device::set_transport`). The plugin
   processor moves the position forward to the start of each plugin block.
10. Plugin parameters keep the unit and the section of the plugin
    (`PluginParam::unit` and `module`). The host reads the unit from the
    text of the default value (`440 Hz` gives `Hz`) and the section from the
    CLAP module path. `plugin_params` maps `Hz`, `s` and `dB` to the Sounder
    units, `%` with a range up to 2 to `Unit::Percent` (the value 0.5 is `50 %`, as in the
    Sounder synths), other text to `Unit::Suffix`, and gives a log scale to a range
    with `max / min >= 100`. When a plugin starts with a parameter list
    that has the same IDs but other descriptions (a project of an older
    Sounder), the controller takes the new descriptions
    (`PluginHost::take_param_updates`). The Sounder synths give their
    sections in `SynthDef::GROUPS`.
11. Plugin presets are files (`<plugin ID>/<name>.sounderpreset`, RON) with
    the plugin state. Factory presets are in `presets/` (next to the program,
    in the macOS bundle or in the source tree), user presets in `presets/` in the data folder.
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

Plugin windows (`clap_gui.rs`, `vst3/view.rs`, `run_loop.rs`, `window/`):

- `window` makes the parent window and knows no plugin format: a title, a size
  with a rule (`ResizeRule`), a place, the events (close, size, Space) and the
  scale of the desktop (`Xft.dpi`). `window/x11.rs` uses `x11rb` with one
  connection for each window and never waits for an event. `window/win32.rs` makes a
  Win32 window and `window/cocoa.rs` an `NSWindow`. On other systems `window/unsupported.rs` gives an error text. `run_loop::RunLoop` keeps the
  timers and the file descriptors that a plugin registers.
- `clap_gui` opens the window of a CLAP plugin: `create`, `set_scale`,
  `get_size`, the parent window, `set_parent`, `show`. A plugin without an
  embedded window can float. At the close, `destroy` comes before the end of the parent window.
- On Windows, the event loop of the thread gives the messages to the parent window and to the
  windows of the plugin. In the program this is the loop of `winit`. A plugin process and the
  console have no such loop: they call `window::pump_messages`. The window procedure only
  notes the events, and the host reads them later. Thus it never calls a plugin that is in a
  call to the host. While the user drags the edge of the window, Windows runs a loop of its
  own: the plugin gets the new size at the end of the drag.
- On Windows, the main window owns the windows of the plugins in its process, so they stay
  over it. A window of a plugin process has no owner: an owner in another process connects the
  input of both processes, and a plugin that hangs would stop the main window.
- `window::prepare_process` makes the process DPI-aware before the first plugin loads. The
  size of a window is in real pixels, and the plugin gets the scale of the main window.
- On macOS, all work of a window is on the main thread: `WindowSystem::connect` refuses
  another thread and a process without a window session. The parent window is an `NSWindow`,
  and its content view (`NSView`, y = 0 at the top) is the parent for the plugin (CLAP
  `cocoa`, VST3 `NSView`). The window and its delegate only note the events. The host compares
  the size of the content view at each poll.
- On macOS, sizes are in points and the system scales the content. The host does not call
  `set_scale` (CLAP) or `setContentScaleFactor` (VST3): a plugin would show too large.
- On macOS, the window of a plugin is a child window of the main window, so it stays over it and
  moves with it. `Desktop::main_window` has the window number. Another process does not
  find a window with this number: the window of a plugin process has no parent and opens in the
  middle of the screen.
- On macOS, the event loop of `winit` runs the timers and the calls of the plugins. A plugin process, the
  console and the MCP mode call `window::pump_messages`: it gives the events to the windows and runs
  the run loop of the main thread for about 1 ms. The host has to supply only the timers of the CLAP
  extension `timer-support`. VST3 has no run loop interface on macOS, and Sounder does not
  give the CLAP extension `posix-fd-support` there. While the user drags the edge of the window
  of a plugin process, the system runs a loop of its own: the plugin gets the new size at the end of the drag.
- On macOS, a plugin process makes its application object before the plugin loads
  (`window::prepare_plugin_process`): with the activation policy "accessory", so it shows no
  icon in the Dock. It also asks the system for no power saving, which would delay the audio
  thread while no window shows. Each turn of its main loop has its own autorelease pool.
- `vst3::view` opens the window of a VST3 plugin: `createView`, `setFrame`, the
  scale, `getSize`, the parent window, `attached`, `onSize`. At the close: `removed`,
  `setFrame(null)`, the release of the view, then the end of the parent window.
  The frame (`IPlugFrame`) takes `resizeView`. `window::SizeKeeper` stops a loop of
  sizes between the window and the plugin for both formats.
- `vst3::run_loop` is the `IRunLoop` for the timers and the file descriptors of a plugin.
  The frame and the host context give it. It takes calls only from the main
  thread, and it lets all handlers go before the plugin ends.
- `vst3::link` carries the values between the controller and the processor of a VST3
  plugin, because these two parts do not talk to each other. An edit
  of the window (`beginEdit`, `performEdit`, `endEdit`) goes to the processor through a
  lock-free queue, and to the project as a `ParamEdit`. While the window is open, the
  controller gets the values that the audio thread last sent (`KnownValues`), each
  30 ms. A held control keeps its value.
- The VST3 API has no question for "has a window". The host makes a view and
  releases it, one time for each plugin ID and only with a desktop. A plugin process
  answers later (`Request::FindWindow`), so nothing waits.
- `PluginHost::set_desktop` permits windows. Only the main window of Sounder and
  the console command `window` call it. Thus an agent, an export and a test
  open no window.
- `PluginHost::pump_windows` does the work of the open windows. `src/gui/main_loop.rs`
  wraps the application of `eframe` in the `winit` event loop and calls it before each
  wait. While a window is open, the loop wakes every 4 ms, also when the main window
  is minimized. The main window draws a frame only for news (a value, a closed window).
  Without a plugin window the loop does not change.
- A plugin reports the start, the values and the end of a drag (`ParamEdit`).
  `Controller::keep_plugin_change` makes one undo step for each drag and writes the
  automation. While the user holds a control, `EchoFilter` keeps the values of
  Sounder away from it. `Command::NoteDeviceParam` and `Command::NoteInstrumentParam`
  tell the engine the new base value without sending it back to the plugin.
- `PluginHost::poll` ignores a restart request that comes from the main thread in the
  first 2 s if the latency is the same as at the start (`Age::is_new_latency`). The JUCE
  plugins send it after each activation: before, they started again without an end.
- On macOS, `bundle::Bundle` finds the binary of a CLAP or VST3 bundle with `CFBundle`
  (`CFBundleExecutable` in `Info.plist`). `macho` reads the header of the binary: a plugin
  without code for this processor gives a clear text before the load. `vst3/library_macos.rs` loads a VST3
  bundle, calls `bundleEntry` with the `CFBundleRef`, and calls `bundleExit` before it releases the
  bundle. The code of a CLAP or VST3 plugin stays in the process (`RTLD_NODELETE`), because the
  Objective-C classes that a plugin registers stay too. The scan, the program and the plugin process use the same functions.
- With `RUST_LOG`, the scan process and the plugin process on macOS write their log to the
  error output of Sounder (`plugin_processes_log`). Without it, and on the other systems, the
  error output of these processes goes nowhere.
- The scan cache of version 0.6.0 on macOS has an error for each VST3 plugin.
  `catalog::is_from_0_6_0` finds these errors, and the scan reads the files again.
- On Linux, `open_library` loads a plugin file with `RTLD_NOW`. With lazy binding, a plugin that has
  its own FreeType could call the FreeType of the system, which the graphics driver
  loads later. If a function is missing, the library opens with lazy binding and the log
  has a warning.
- `plugin_command` starts each scan and plugin process in its own process group. Glitch 2
  sends `SIGKILL` to its full group when it finds no X display.
- `ignore_x_errors` replaces the standard error handler of Xlib, which ends the
  process at an X error of a plugin. It keeps a handler that is there already.
- In a plugin process, the child opens the window (`Request::OpenWindow`) on the same
  display. The requests for the window and the copies of the state do not wait for the
  child, so a plugin that hangs does not stop Sounder. The child ends 3 s after
  its input closes, also if the plugin hangs.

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

The UI thread works with a running plugin through the trait `RunningPlugin` (private, in
`host/running.rs`): a CLAP plugin, a VST3 plugin and a plugin process are its three forms. The
audio thread does not use it: it has the processor. The tests in
`crates/sounder-plugin/tests/life.rs` check the order and the thread of the calls that a plugin gets.

## Audio clips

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

## Timeline edits and undo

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
- The edits of the song time are one function, `Project::arrange_time`
  (`crates/sounder-model/src/sections.rs`): it puts time ranges of the song one
  after the other. "Delete time" gives the range before and the range after
  the gap, a section move gives a new order, a copy gives a range two times.
  It changes the clips and take lanes of all tracks, the originals of frozen
  tracks, the automation of the tracks, the return tracks and the master, the
  locators, the tempo points and the time signature changes. Ranges that stay
  together have no cut between them. The automation of session slots stays, because it is
  relative to its clip. A ripple delete or move of clips changes only the
  clips of their tracks.
- A cut (`TimelineClip::part`) reads the tempo map: the content position of an
  audio clip without warp depends on all tempo changes since its start
  (`TimelineClip::mean_tempo`). A new edge gets at most the default fade.
- An automation lane that is cut (`Envelope::arrange`, `Envelope::replace_range`)
  gets a point on each side of the edge. The jump takes the last tick before
  the edge, because one lane cannot have two points at one tick. A stepped
  parameter gets no such point: the model does not know the parameters, so the
  controller gives it a function (`SongTime::holds`).
- A scrub (`Command::Scrub`) plays the transport for 0.12 s after each
  pointer move. The block status does not count it as a play: no loudness,
  no resample recording, no metronome and no MIDI clock start. The controller
  refuses a scrub during an arrangement recording.

## Automation in the engine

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
- The sound of an edit has one rule in `src/controller/edit_sound.rs`: a new step
  (`hear_step`) and a note that the user draws, presses or moves (`hear_edited_note`) are silent
  while the transport runs, also during a count-in. The views send `SampleAction::HearStep` and
  `MidiAction::HearEdit` and do not ask for the transport. A pad, the name of a row and a key
  use `PreviewPad` and `PreviewNote`, which play at all times.

## Modulators in the engine

- A modulator (`DeviceKind::Lfo`, `EnvelopeFollower`, `StepModulator`,
  `RandomModulator`, DSP in `sounder_dsp::modulator`) is a device of the chain
  that lets the audio pass. Each frame it makes an output value, and
  `Device::modulation` gives it (`None` for other devices). The envelope
  follower takes the side-chain input when the device has one.
- `DeviceModel::modulation` keeps the targets: an `AutomationTarget` of the
  same channel and an amount from -1 to 1. Project format 12. The optional
  field `bipolar` is the polarity of the target. A file without it (`None`) uses the polarity
  of the modulator (`Device::modulation_is_bipolar`), so an old project sounds the same. The
  field is not written while it is `None`. A build that does not know the field ignores it.
  `ModulationTarget::shaped` changes the output to the other polarity: (x + 1) / 2 or 2x - 1.
- The compiler (`modulation::compile_mods`) makes one `ModNode` for each
  target of the modulators at the top level of a chain: the graph target, the
  control scale (dB for the volume and the sends, -1 to 1 for the pan, the
  `ParamInfo` scale for a knob) and the sources with their amounts.
- At each automation read, after the lanes, `TrackNode::modulate` sets each
  target to its base value plus the sum of output × amount on the control
  scale, clamped to the range. The base value is the value of the lane that
  plays, else the value of the model (`DeviceChain::param`, the strip and the
  send targets): a knob change by the user moves the base at once. Return
  tracks and the master do the same in `read_channel_automation`.
- The name and the color of a modulator come from its `ModulatorMark`. `mark_modulators` in
  `crates/sounder-model/src/project/modulators.rs` gives the lowest free number of the kind and the lowest free color place of
  the channel (with its racks and pad chains) when a device, a rack or an instrument goes in and when a file opens.
  It never changes a mark that no older modulator has. `DeviceModel::name` gives "LFO 2" to all views.
  `mod_colors::chain` gives the color. `knob_routes::set_marks` gives sources with one color on a knob different rings.
- The on switch of a modulator is its bypass: the audio goes through it anyway. The
  10 ms fade of the bypass multiplies the output (`ModOutput::active`), so the targets do not
  jump. After the fade the modulator does not run (`DeviceChain::has_running_modulator`), and
  `ModNode::update` gives `None`: the engine reads and sets nothing, until the base value changes.
- The LFO and the step modulator can start again at a note (`Retrigger`), and the random modulator can take a
  new value. `TrackNode` calls `DeviceChain::note_start` with the place of the note in the part of the block.
  The modulator keeps the notes as bits (`modulator::notes::NoteStarts`), and `process_frames` splits its
  frames there: the start has the exact frame for each block size. After a note the cycle has the
  tempo, but not the place of the song. Only the notes of the own track count.
- The new values of phase 180 come after the old ones, with neutral defaults. With these the
  modulators run the same code path as before, with the same samples (`modulator/tests/before.rs`). "Soften" needs
  each frame, so it runs only while it is on.
- The drawn shape of the LFO has the same parameters as the one of the auto pan (`effects::drawn_points`).
  The LFO makes its wave again only when a point really changes.
- `ModulatorTrace` in a `TracePoint` has the input and the lowest and the highest output of a part of a block for the
  pictures. The window asks for it while a panel is visible.
- `Command::SetModulation` changes the amount and the polarity of a target in the running graph. Only a new
  target, a removed target and an amount of 0 make a new graph.
- A modulator moves a list or a switch through the same scale: step k of n is at k / (n - 1), and
  `ParamInfo::from_normalized` rounds. `Controller::modulation_target` refuses the
  controls that the engine cannot move and gives the reason.
- The model never changes: no undo step and no
  unsaved mark come from the modulation. The device meter of a modulator
  carries its output to the window (`DeviceStatus::display`) for the rings
  on the knobs.

## Warp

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

## Clip edits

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

## Audio recording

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

## Streaming from disk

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

## Project files

- Versions are in the [archive](#the-archive-of-versions).

- `sounder-model/src/project_file/file_types.rs` has the file data: `ProjectFile`. The
  plain model types (channels, devices, automation, notes, clip settings) use
  `serde` directly. Tracks, clips, slots and instruments have file types,
  because the model keeps audio data there and the file keeps a path.
- A load (`ProjectFile::into_project`) gives clips with placeholder audio: an
  empty buffer that plays silence. The controller imports each file one time
  (`ImportKind::Open`) and puts the audio into all clips and slots of the
  file. The frame values change by the rate ratio if the device sample rate
  is not the rate in the file.
- A factory sound has the path of its file like each other sound: no format version knows the
  installation. If the file is gone, `program_folder::present` looks for the end of the path
  (`demo/…`, `impulses/…`, `presets/…`, `plugins/…`) in the folders of the program that runs.
  `ProjectFile::into_project_with` uses it for clips, samples, zones and impulses, `presets::read`
  and `kit::read_kit` for presets and kits. An installed program gives its folders through the link
  `current`, so a saved path stays correct after an update.
- Unsaved changes: each `&mut` method of `Project` gives the project a new
  revision number (`Project::revision`, from one global counter, so an undo
  copy keeps its number). The check compares a key of the revision, the
  transport, the mappings and the path. The key of the last save gives "no
  changes" at once. A new key compares the file text with the text of the last
  save, at most every 500 ms while the project has changes. Thus each change
  of the model counts, and the window does not make the file text each frame.
- A project file with `NaN` or `inf` outside the strings does not open
  (`ProjectFileError::NotFinite` names the line).
- `migrate` (`project_file/migrate.rs`) has the table `STEPS`: the steps in their order, which is
  not the order of the numbers. Each step is in its own file, `migrate/version_<number>.rs`.
  `migrate` changes a file of an older format version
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
  originals too. A version 15 build cannot open a version 16 file. Up to version 0.6.2, the
  original did not follow a change of the scenes, so it can have a wrong number of slots.
  The load adds empty slots. For clips after the last scene it adds scenes with the name
  "Recovered", and a message tells it (`Project::from_parts`).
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
  projects went from 1.5 MB to 0.33 MB ("Dead Signal" v3) and 0.83 MB
  (`neon_sakura_overdrive.sounder`). A version 22 build cannot open a version
  23 file.
- Version 24 (phase 135) adds the device kinds `Clipper` and `TimeShaper`. A
  version 23 file has neither of them and opens without a change. A version 23
  build cannot open a version 24 file.
- Version 25 (phase 136) adds `offsets` to the notes: the pitch, pan and decay
  change of a drum hit (`NoteOffsets`). A note of an older file has no
  offsets and sounds the same. A version 24 build cannot open a version 25 file.
  Since phase 137, `migrate` turns off the arm of the MIDI tracks of a file of
  version 24 or older: before phase 130 the selection of a MIDI track armed
  it. Audio tracks keep their arm. Templates, autosaves and backups use the same path.
- Version 26 (phase 138) adds a mute and a solo for each drum pad: 32 values
  after the volume in `params` of a drum machine. `migrate` adds them with the value 0 to an
  older file: all pads play. A version 25 build cannot open a version 26 file.
- Version 27 (phase 140) adds `bars` to the scenes: the length of a line that the user set.
  An older file gets none: a line has the length of its longest clip. The launch mode of
  each clip is in the file, so old clips keep it. A version 26 build cannot open a
  version 27 file.
- Version 28 (phase 141) adds `repeats` to the scenes: how many times a line plays in order
  and in the song. An older file gets 1. The scene names do not change. A version 27 build
  cannot open a version 28 file.
- Version 29 (phase 143) adds the target `Send` (track, return track) to the MIDI connections and
  the key mappings. An older file has none and does not change. A version 28 build cannot open a
  version 29 file.
- Version 30 (phase 154) adds `lanes_folded` to the tracks and the return tracks and
  `master_lanes_folded` to the project: the automation lanes show as a thin strip. An older file
  shows all lanes. The fold does not change the sound. A version 29 build cannot open a version 30
  file.
- Version 31 (phase 163) adds the end of the sample, the amount and the time of the pitch envelope of
  each drum pad: 48 values after the mutes and the solos in `params` of a drum machine. `migrate`
  adds them to an older file with the values 1 (the end of the sample), 0 semitones and 0.1 s: the sound does not change.
  A rack chain cannot have a drum machine (`InstrumentKind::CHAIN`), so the tracks and the frozen
  tracks are all places. A version 30 build cannot open a version 31 file. The kit files keep their version: an older kit gets the
  defaults, and an older build ignores the new values.
- Version 32 (phase 164) adds 30 values to `params` of an EQ: type and state of the points 1 to 4, Q of
  the points 1 and 4, and the points 5 to 8. The first 11 values keep their index. An older file gets
  the defaults: four points with the types of the old bands, and no points 5 to 8. The sound does not
  change. The frequencies of the points now go from 20 Hz to 20 kHz. A modulator, a MIDI controller and
  a mapped key move a value as a part of its range, so `migrate` sets `old_ranges` on an EQ if one of them moves a
  frequency: `model_params` then gives the old limits. A version 31 build cannot open a version 32 file.
- Version 33 (phase 165) adds the device `Distortion`. An older file does not change. A version 32
  build cannot open a version 33 file.
- Version 34 (phase 165b) adds the gate, the dynamics, the feedback and the width of each band of the
  `Distortion`: 32 values after the 51 old ones. A Distortion of an older file gets the defaults: all of them are off,
  and the sound does not change. A version 33 build cannot open a version 34 file.
- Version 35 (phase 166) adds the type and 11 values to the `params` of a `Reverb`, after the 5 old ones, which keep
  their index and their range. A Reverb of an older file gets the defaults: the type `Classic`, with the same samples.
  A new Reverb starts with `reverb::start_values` (a Hall). A version 34 build cannot open a version 35 file.
- Version 36 (phase 167) adds 11 values to the `params` of a `Delay`, after the 7 old ones, which keep their index and their
  range. A Delay of an older file gets the defaults: all new functions are off, with the same samples.
  A version 35 build cannot open a version 36 file.
- Version 37 (phase 184) adds `modulator` to the devices: the number and the color place of a modulator
  (`ModulatorMark`). A modulator of an older file gets them in the order of the chain, so "LFO 2" keeps its name and
  "LFO" becomes "LFO 1". The first color of a chain is another one than before. The sound does not change. A version 36
  build cannot open a version 37 file.
- Version 38 (phase 194) adds `notes` (the text notes of the project) and `last_edits` (the names of the last 5 undo
  steps and the time of the save). An older file has no notes and no last edits. The sound does not change. A
  version 37 build cannot open a version 38 file.
- Version 39 (phase 168) adds 13 values to the `params` of a `Convolution`, after the 4 old ones, which keep their
  index and their range: the shape of the impulse (start, length, fades, stretch), the shelves and the cuts, the
  width and the ducking. A Convolution of an older file gets the defaults: all new functions are off, with the same
  samples. A version 38 build cannot open a version 39 file.
- Version 40 (phase 169) adds 4 values to the `params` of a `Compressor` (detector, auto release, side-chain low cut
  and high cut) and of a `Glue` (knee, detector, side-chain low cut and high cut), after the 8 old ones, which keep
  their index and their range. A device of an older file gets the defaults: peak detector, no auto release, the
  fixed 6 dB knee of the older Glue, cuts off, with the same samples. A version 39 build cannot open a version 40 file.
- Version 41 (phase 170) adds 15 values to the `params` of a `Multiband`, after the 14 old ones, which keep their index and
  their range: the part of the attack and of the release, the up threshold and the up ratio of each band, the up limit, the up
  floor and the amount. A Multiband of an older file gets the defaults: no compression up, the common times, 100 %
  amount, with the same samples. A version 40 build cannot open a version 41 file.
- Version 42 (phase 171) adds 2 values to the `params` of a `Gate`, after the 6 old ones, which keep their index and their
  range: the low cut and the high cut of the side-chain. A Gate of an older file gets the defaults: both cuts off, with
  the same samples. A version 41 build cannot open a version 42 file.
- Version 43 (phase 172) adds 11 values to the `params` of a `Saturator` (tone before and after, DC filter, 8 points of the
  free curve) and 3 values to a `Redux` (high cut before and after, dither), after the 4 old ones, which keep their index.
  The curve of the saturator has 4 more steps after the old ones. A device of an older file gets the defaults: all new functions
  are off, with the same samples. `migrate` sets `old_ranges` on a saturator whose curve a modulator, a MIDI controller or a
  mapped key moves: it keeps the range of its 4 old curves. A version 42 build cannot open a version 43 file.
- Version 44 (phase 173) adds 2 values (slope and drive) to the `params` of a `Filter` and of an `AutoFilter`, after the 4 and the 12 old
  ones, which keep their index. The type has 3 more steps after the old ones. A device of an older file gets the defaults: 12 dB
  and no drive, with the same samples. `migrate` sets `old_ranges` on a device whose type a modulator, a MIDI controller or a
  mapped key moves: it keeps the range of its 4 old types. A version 43 build cannot open a version 44 file.
- Version 45 (phase 174) adds values after the old ones, which keep their index: 3 to a `Chorus` (voices, shape, spread), 1 to a `Phaser`
  (shape) and 35 to an `AutoPan` (line, soften, number of points, 16 points). The shape of the auto pan has 1 more step. A device of an
  older file gets the defaults, with the same samples. The new devices fade between modes, stages and shapes, the old ones jumped: `migrate`
  (`project_file::migrate::version_45`) sets `old_ranges` on a device if a lane, a clip envelope, a macro, a modulator, a MIDI controller or a
  mapped key moves such a step. This device keeps its jumps, and an auto pan the range of its 7 shapes. A version 44 build cannot open a version 45 file.
- Version 46 (phase 175) adds values after the old ones, which keep their index: 4 to a `GrainDelay` (number of grains, random pitch,
  reverse, spread) and 6 to a `FilterDelay` (type and quality of the filter of each line). `migrate` changes nothing: a device of
  an older file gets the defaults, with the same samples. A version 45 build cannot open a version 46 file.
- Version 47 (phase 187a) adds the Sounder Patch to the instruments of a rack chain: the kind `Patch`, its device ID, `patch` and
  `patch_samples`. `migrate` changes nothing: no chain of an older file has a patch. A build before version 47 reads these fields
  without an error, the chain is silent and a save loses the patch. For this reason, a version 46 build cannot open a version 47 file.
- Version 48 (phase 176) adds values after the old ones, which keep their index: 6 to a `BeatRepeat` (variation, triplet, hold, and the
  type, the frequency and the Q of a filter) and 68 to a `TimeShaper` (the line after each point, the repeats of the drawn curve, and a
  volume curve with its switch, its repeats and 16 points). `migrate` changes nothing: a device of an older file gets the
  defaults, with the same samples. A version 47 build cannot open a version 48 file.
- Version 49 (phase 185) adds `bipolar` to a target of a modulator: one or both directions. The file has it only for a target with
  its own polarity. `migrate` changes nothing: a target of an older file takes the polarity of its modulator, with the same samples.
  A version 48 build cannot open a version 49 file.
- Version 50 (phase 177) adds 39 values to a `Vocoder` after the 9 old ones: the formant shift, the spread, the consonants (level, type,
  frequency), the gate, the freeze and the 32 points of the band gains. A vocoder of an older file gets the defaults, with the same
  samples. The carrier and the number of bands now change in a fade, and the filters follow "Low" and "High" in another way: `migrate`
  marks a vocoder of an older file in which something moves one of these four values with `old_ranges`, and it keeps its samples
  (`old_jumps`). A version 49 build cannot open a version 50 file.
- Version 51 (phase 180) adds values to the modulators after the old ones, which keep their index: 38 to an `Lfo` (line, soften, retrigger,
  delay, fade in, and a drawn shape with 16 points), 3 to an `EnvelopeFollower` (floor, low cut, high cut), 18 to a `StepModulator`
  (swing, retrigger, steps 17 to 32) and 5 to a `RandomModulator` (new value, chance, low, high, soften). The shape list and the length
  became longer: `migrate` (`project_file::migrate::version_51`) sets `old_ranges` on an LFO whose shape, or a step modulator whose length, a
  modulator, a MIDI controller or a mapped key moves. The other devices of an older file get the defaults, with the same samples.
  A version 50 build cannot open a version 51 file.
- Version 52 (phase 178) adds values after the old ones, which keep their index: 6 to a `Utility` (channels, two polarities, mono bass with its
  frequency, DC filter), 7 to a `Spectrum`, which had none, and 3 to a `Loudness` (peak limit, start with the song, history). `migrate`
  changes nothing: a device of an older file gets the defaults, with the same samples. A version 51 build cannot open a version 52 file.
- Version 53 (phase 179) adds values to the MIDI effects after the old ones, which keep their index: 50 to an `Arpeggiator` (hold, and a
  pattern of 16 steps), 9 to a `Chord` (velocities, voices 4 and 5, strum), 15 to a `Scale` (own keys, notes outside, shift), 3 to a
  `NoteLength` (unit, time, key up), 9 to a `Velocity` (curve) and 2 to a `Random` (interval, late). `migrate` changes nothing: a device of
  an older file gets the defaults, with the same notes. A version 52 build cannot open a version 53 file.
- Version 54 (phase 188b) adds the oversampling (2x or 4x) to a `Distortion` after the 83 old values, which keep their index. `migrate`
  changes nothing: a device of an older file gets the default 2x, with the same samples. A version 53 build cannot open a version 54 file.
- Version 55 (phase 187b) adds the A/B compare: `compare` to an instrument (`InstrumentFile`) and to a chain instrument: the letter (`b`, only
  for B) and the preset state that does not play (`text`, or `data` as Base64 for bytes that are not UTF-8). `migrate` changes
  nothing: an instrument of an older file has no compare, with the same samples. A version 54 build cannot open a version 55
  file.
  - `compare::saved::drop_equal` leaves out a compare with two equal sides. It works on the copy of the project that
    makes the text, on the worker thread for the unsaved mark and the autosave. Thus a swap of equal sides is no change of the project.
  - `sounder_model::compare::in_file` reads each wrong form of the field as a compare without a state.
    `Controller::check_compares` removes such a compare and one whose state the synth cannot read, with a notice.
- Version 56 (phase 232) changes the hold time of a `Gate`: each peak over the closing level (threshold minus Return) starts it
  again. Before, all frames under the closing level used it up, also the zero crossings of a sound between the two levels, so Return had
  nearly no effect on a real sound. `migrate` sets `old_ranges` on each gate of an older file: it keeps the old hold time, with the same
  samples. There is no new field. A version 55 build cannot open a version 56 file.
- Version 57 (phase 233) adds the repeats of a slot clip on the grid of its line (`line` in `SlotFile`: `Fill` or `Times`). `migrate`
  changes nothing: a clip of an older file has none, so it plays one time or in a loop of its own length, with the same samples. A
  version 56 build cannot open a version 57 file.
- Version 58 (phase 236) keeps the source of a MIDI learn connection (`source` in `midi_map`): a controller, a note, an MMC
  command or MIDI Start, Stop or Continue. An older file has `channel` and `controller` in its place: `MidiMapping` reads them as
  a controller, with no step in `migrate`. A version 57 build cannot open a version 58 file.
  - Since phase 237 each instrument in a rack chain has an ID (`id`), before only plugins and patches had one. An older file gets
    the IDs at the load (`Project::from_parts`), with no other change.
  - Since phase 220 the file has the ID of the project (`id`, see
    [The archive of versions](#the-archive-of-versions)). An older file gets none. The paths of the impulse files
    (`impulse`) are relative as the paths of the clips. The full paths of an older file stay correct.
  - The paths of the sample zones in the state become relative as in the state that plays.
- A built-in device or instrument of an older file can have fewer values than now, also in a rack
  chain and in a rack preset. The engine uses the defaults for the missing values. The first write to
  a missing value adds the defaults to the model (`store_value` in `src/controller/devices.rs`).
- Phase 138 repairs the parameters of the drum machine in the engine: before, a knob, MIDI
  learn or an automation lane of a drum parameter had an effect only after the next graph
  build. An old project with such a lane now plays it.
- A track preset (`.soundertrack`, `sounder-model/src/track_preset.rs`) is a
  project file, with the same versions and `migrate`. Its first track is the
  preset. Its other tracks and its return tracks are empty and give only the
  names for the routing and the sends. `Project::add_track_preset` finds the
  tracks by name, gives new IDs (`adopt_track`) and names what it leaves out.

## Offline render and export

1. `project_io::memory_project` makes a copy of the project with all
   arrangement audio in memory at the export sample rate. Streamed files,
   missing files and other sample rates load again. Warped clips get the
   time-stretch for the tempo.
2. `sounder_engine::render` makes its own engine and render graph, plays from
   the range start, stops the transport at the exact range end and renders
   the tail. A block never crosses the range end.
   - The play starts before the range (`offline/pre_roll.rs`) and drops the audio
     up to the range start: 4 seconds, or back to the start of the earliest note that
     sounds at the range start. The live play starts no note in its middle and does
     not change. The cost is the render of this time: about 4 seconds of audio
     for a short range, and for a drone all its bars before the range. A range from
     the song start has no such play.
   - The last second of the tail (half of a shorter tail) waits in memory
     (`offline/tail.rs`). If its last 50 ms have a sample over -70 dBFS, it gets
     a fade out to 0. If not, it keeps its bytes. A render without a tail has no fade.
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
   | "Dead Signal" v3 (111.7 s, mix) | 25.9 s | 19.3 s |
   | `demo/jcore/neon_sakura_overdrive.sounder` (172.7 s, mix) | 53.1 s | 30.8 s |
   | "Dead Signal" v3, 13 stems | 54.3 s | 21.0 s |

   The return tracks, the master chain and a group after its tracks run on
   one thread: they limit the gain of the mix. Phase 124 (Supernova renders
   its voices in slices, the instruments get each slice between two events in
   one call) gives the same bytes. `jcore` takes 29.1 s (was 32.3 s in the
   same run), "Dead Signal" v3 19.0 s, the demo 1.75 s.
4. `sounder_io::export::AudioExport` writes a WAV file (`WavExport`, through
   `hound`) or a FLAC file (`FlacExport`, through `flacenc`, pure Rust,
   Apache-2.0) into a temporary file and renames it at the end. An export
   that stops early leaves no file. FLAC keeps the samples in memory and
   encodes them at the end, with blocks of 4096 frames. `flacenc` puts the
   size of a short last block into the minimum block size of STREAMINFO;
   Sounder sets the minimum to 4096 again, because the format leaves out the
   last block and `symphonia` does not read the stream otherwise. The encoder
   counts the size of a block in 28 bits. Loud noise in 24 bits can overflow
   it, and the block gets many megabytes that no decoder reads (found in phase
   135). Sounder finds a block that is larger than its samples and writes it
   without compression.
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
9. Loudness target (`ExportRequest::target`, `project_io/loudness.rs`): the
   mix renders one time into a temporary file (`Spool`, 32-bit float, next to
   the export, removed at the end, also after a cancel). The gain is the
   smaller one of target minus loudness and limit minus true peak. The file
   gets the samples times this gain. The dither is in the writer, after the
   gain. A loudness can change by more than the gain (the gate of the
   measure), and an encoder adds peaks: Sounder measures the written samples
   or the decoded MP3 and writes again with a corrected gain, at most 5
   passes. For stems, the mix renders first only for the measure, and all
   stems get its gain. An export without a target takes the old path and
   gives the same bytes.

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

## Real-time safety check

In debug builds, the audio callback runs inside `assert_no_alloc`. If the
callback allocates or frees memory, the program stops at once. Thus each
real-time error shows during development. Release builds do not have this
check.

The test `crates/sounder-engine/tests/realtime_safety/` does the same check
for the engine without an audio device. It runs only in debug builds. The CI
job `engine-release` runs the other engine tests in a release build
(`cargo test --release -p sounder-engine`).

## Project structure

The tables name the files by subject. A second name in a cell without a folder is in the folder
of the first name.

### The program

Start, files and settings of the program, in `src/`.

| Path | Contents |
|------|----------|
| `src/main.rs` | Start of the program and log setup |
| `src/cli.rs` | Command line flags |
| `src/cpu.rs` | Check of the CPU level at the start |
| `src/choices.rs`, `src/monitor_choices.rs` | An instrument or effect to add; the monitor choices of the settings |
| `src/midi_io.rs` | MIDI input queue, MIDI ports and the MIDI output thread |
| `src/program_folder.rs` | Finds the folders that come with the program: next to it, in the macOS bundle, in the source tree. Finds a factory sound again after its old folder is gone |
| `src/midi_io/system.rs`, `watch.rs`, `inputs.rs` | The ports of the computer behind a trait, the thread that looks for new ports, the open input ports |
| `src/midi_io/choices.rs`, `activity.rs` | Which input ports open by themselves; the lights of the ports and the notes that are down |
| `src/midi_io/learned.rs` | Which MIDI messages go only to MIDI learn |
| `src/demo.rs` | Finds the demo folder |
| `src/project_io/` | Autosave lock, the archive of versions (`archive.rs`, `archive/`: facts, files, list, thinning rule, worker), the copies of older Sounders (`backups.rs`), collect, memory copy of a project, the packed project (`packed.rs`, `packed/`: facts, private paths, write, read), export (`export.rs`: `Exporter`; jobs, render, request, summary, loudness) |
| `src/project_io.rs` | Data folder, autosave path, templates, recent projects |
| `src/project_io/loudness.rs` | Loudness target of an export: the gain, the passes, the result text, the temporary file of the render |
| `src/importer.rs` | Background import of files and the disk thread |
| `src/overview.rs` | Waveform overviews (peak levels) of clips in memory and of clips that stream from disk, kept in `<cache file>.peaks` |
| `src/settings.rs` | User settings file and platform folders |
| `src/random.rs` | Random numbers of the system: tokens, project IDs |
| `src/project_views.rs` | The view of each project in the state folder: zoom, scroll, tab, selected track |
| `src/presets.rs` | Preset files of plugins and built-in devices: list, read, save, the state text of built-in devices |
| `src/factory_presets.rs`, `src/factory_presets/` | The factory presets of the built-in devices: the test that writes and checks the files, and the tables of the presets |
| `src/browser.rs` | Browser catalog: built-in devices, plugins, presets, kits, samples, user folders, search |
| `src/browser/sort.rs`, `src/browser/uses.rs` | The order of the browser lists and the use counts |
| `src/preview_level.rs` | The loudness, the peak and the gain of a preview |
| `src/views.rs`, `views/` | Text views: session, tracks, notes, mix (mixer and meters), ports, patch |
| `src/fingerprints.rs`, `crates/sounder-engine/tests/fingerprints.rs` | Fingerprints of the sound to compare two builds |
| `src/process_mark.rs` | The mark of a running Sounder in a lock file |
| `src/stop_watch.rs`, `src/stop_watch/windows.rs` | The stop by the system: signals, end of the session, closed console |
| `src/windows_console.rs` | The console window on Windows |
| `src/updates.rs`, `src/updates/request.rs` | The check for a new version: version numbers, the answer, the choices; the request to GitHub |
| `src/audio_edit.rs`, `src/warp_render.rs`, `src/midi_file.rs`, `src/kit.rs` | Edits of audio in a clip, warp renders, MIDI files, drum kits |
| `src/demo.rs` | Finds the demo folder |

### Controller

`src/controller/` owns the project and the engine handle. All edits go through it.

| Path | Contents |
|------|----------|
| `src/controller/mod.rs` | The type `Controller`: its parts and the regular work |
| `src/controller/undo.rs` | `Controller::edit`: a change of the project with its undo step and the new graph. `checkpoint`, undo, redo |
| `src/controller/journal_tests.rs`, `journal_tests/` | The journal: what each edit method does to the project, the undo history and the engine |
| `src/controller/imports.rs`, `notices.rs` | What a finished import does to the project; the messages for the user |
| `src/controller/automation.rs`, `automation_points.rs` | Automation lanes: their targets, the override, the recording; the edits of the points |
| `src/controller/clip_notes.rs`, `clip_moves.rs` | The notes and the controller values of a MIDI clip; moves, copies and deletes of more than one timeline clip |
| `src/controller/edit_sound.rs` | The sound of a new step or an edited note, silent while the transport runs |
| `src/controller/song.rs`, `grooves.rs` | Locators, the tempo map and the time signatures; the groove pool |
| `src/controller/scenes.rs`, `midi.rs`, `devices.rs` | Scenes and slot edits; MIDI tracks and MIDI learn; effect devices |
| `src/controller/audio_output.rs`, `audio_output/stall.rs`, `audio_output/realtime.rs` | The audio output: start, restart, default device, cue; the watch that opens an output again when its audio thread stands still without an error; worker threads and real-time priority |
| `src/controller/status.rs`, `levels.rs` | The reports of the engine; meters, output peak, limiter gain |
| `src/controller/transport.rs`, `channels.rs`, `slots.rs` | Play, tempo, loop; volume, mute, solo, returns, sends; the clip slots and their launch |
| `src/controller/engine_link.rs` | Commands that wait for the engine, "Stop all sound" |
| `src/controller/load.rs` | CPU load of the engine and of each track, the warning levels |
| `src/controller/feedback.rs` | Device meters, MIDI activity and the spectrum of one device |
| `src/controller/plugin_links.rs` | The drags in plugin windows, the automated values of the plugins, the window of a new plugin |
| `src/controller/plugins.rs` | Plugin scan, plugin devices and instruments, plugin windows and callbacks |
| `src/controller/project.rs`, `project/` | Project file state; open and save, unsaved changes, autosave and its lock, versions (`archive.rs`), audio files (missing, relink, collect), the packed project (`packed.rs`), exports |
| `src/controller/track_presets.rs` | Track presets: save, add, the default MIDI track |
| `src/controller/track_place.rs` | The place and the group of a new track |
| `src/controller/try_sound.rs` | A try: hear a sound in the song, then keep it or drop it |
| `src/controller/tracks.rs` | Add, insert, duplicate, rename and color tracks, replace or remove the instrument |
| `src/controller/groups.rs` | Group tracks and track moves |
| `src/controller/mixing.rs` | Track outputs, audio inputs, side-chains, track delay, crossfader |
| `src/controller/racks.rs` | Rack chains, chain settings, chain devices, macro mappings, pad chains |
| `src/controller/impulse_jobs.rs` | The impulses of the convolution reverbs: worker, new graph, pictures |
| `src/controller/pad_pictures.rs`, `src/pad_picture.rs` | The pictures of the drum pads: worker, cache, waveform and spectrogram |
| `src/controller/mix_parts.rs` | One track as the mix hears it, and why the master does not get a track |
| `src/controller/render_project.rs` | Copies of the project for a render: one track, a stem, the rest, one slot |
| `src/controller/renders.rs`, `renders/` | Freeze, flatten, bounce and unfreeze; the queue of the renders, their files, their place in the project, the "heavy project" notice |
| `src/controller/timeline.rs`, `timeline/` | Timeline clip edits; session capture, input monitor, recording, resample, takes, audio slots, warp, warp renders |
| `src/controller/clipboard.rs` | Arrangement clipboard: copy, cut and paste of clips and time ranges, delete, duplicate and insert time |
| `src/controller/sections.rs` | Sections of the song: move, copy, delete |
| `src/controller/shapes.rs` | Automation shapes, scale and stretch of automation points |
| `src/controller/automation_groups.rs`, `usual_params.rs` | The parameters for automation in groups, the main parameters of each device, the parameter that the user moved last |
| `src/controller/lines.rs` | The length of a line and of a slot clip, whole bars for warped loops |
| `src/controller/clip_repeat.rs` | How often the clips of the slots play in their lines |
| `src/controller/arrange_lines.rs` | The lines in order, a part of the grid into the arrangement, a section into the grid |
| `src/controller/play_source.rs` | What plays, the arrangement or the Session grid: the cells that played last, and the start of the grid |
| `src/controller/keys.rs` | The keys track (the MIDI track that the keys play without the arm), its pin, the overdub of one session clip |
| `src/controller/midi_tools.rs` | Note tools and generators of a clip, the clip loop, crop, duplicate loop, insert and delete time, the project scale |
| `src/controller/control.rs` | Key mappings, tap tempo, tempo nudge, steps in the undo history |
| `src/controller/learn_input.rs` | From a message of a MIDI device to the targets of MIDI learn: presses, new connections |
| `src/controller/midi_ports.rs` | The MIDI input ports that open by themselves, the choices of the person, the hint about notes without a track |
| `src/controller/learn_input/values.rs` | The values that MIDI learn gives to a parameter: a controller value, the next value at a press, the slow parameters |
| `src/controller/program_buttons.rs` | The program buttons with a MIDI connection or a key: their mappings and presses |
| `src/controller/monitor.rs` | "Dim", "Mono", the reference and the listening time |
| `src/controller/notes.rs` | The text notes of the project and the names of the last edits |
| `src/controller/browser.rs` | Put a browser item at a place (add, replace, load) and the preview |
| `src/controller/presets.rs` | Load, step and save the presets of a device |
| `src/controller/compare.rs`, `compare/saved.rs`, `crates/sounder-model/src/compare.rs` | The A/B compare, the A/B part of the project file, and the other side in the model |
| `src/controller/mutate.rs` | "Mutate": random steps around the start sound. Each parameter tells how far it may move (`Mutation` in `crates/sounder-dsp/src/param/mutation.rs`: free, gentle or kept), not its name. Only the plugins of others use a list of words. A step over an end of the range turns back, and each click pulls the values to the start |
| `src/controller/modulation_route.rs` | One target of a modulator: polarity, start amount, live value, and why a control takes no modulator |
| `src/controller/band_solo.rs` | The solo of a band of the distortion or of the multiband compressor |
| `src/controller/side_listen.rs` | Listen to the side-chain of a compressor or a gate |
| `src/controller/analyzers.rs`, `analyzers/{tuner,loudness_history}.rs` | What the window shows of the spectrum analyzer, the tuner and the loudness meters |
| `src/controller/zone_loads.rs` | The loads of the zones into a running Workstation: only some steps of a drag, always the last one |
| `src/controller/frame_tables.rs`, `table_edit.rs` | The frame tables of MDRC in the project and in the running plugin; a change of one table in words and numbers, for the console and the MCP server |
| `src/controller/zone_pictures.rs`, `src/gui/zone_waves.rs` | The zones of Workstation for the window: decoded zones, worker and waveforms |

### Console and MCP server

| Path | Contents |
|------|----------|
| `src/console.rs`, `console/` | Console commands. `console.rs`: the trait `Subject`, `Access`, the list of the subjects, `parse`. One file for each subject: its help, commands, `parse`, `run`, `access`. `args.rs`: the arguments. `help.rs`: the help text from the parts. `patch_run.rs`: what the `patch` commands do |
| `src/console_app.rs` | Console mode: the command loop, the notices, a line of the command palette |
| `src/mcp/` | MCP server for AI agents: protocol handler and transports (`server.rs`), `--mcp` mode (`stdio.rs`), companion mode (`companion.rs`), allowed folders (`paths.rs`), common parts of the tools (`args.rs`), rounding (`numbers.rs`) |
| `src/mcp/agent.rs`, `agent/` | The tools on the controller thread: `handle` with the checks and the undo step. `files.rs`: the folders and the catalog. `log.rs`: the calls. `worker.rs`: the renders in worker threads. `console.rs`: the tool `console` |
| `src/mcp/tools.rs`, `tools/`, `tools.snapshot.json` | The table of the tools. One file for each subject: the entries, the input types, the code. `table.rs`: the form of an entry. The snapshot has the schemas |
| `src/mcp/ears.rs`, `ears/` | Renders for the tools: request, stems, render cache, `render`, `render_diff`, `arrangement_map` |
| `src/mcp/hearing.rs`, `hearing/` | The numbers over time (`bands.rs`, `clock.rs`) and their pictures (`plot.rs`, `spectrogram.rs`, `map.rs`) |
| `src/mcp/limits.rs` | The message for values that a tool put to the limit of their range |
| `src/mcp/checks.rs`, `checks/` | `masking`, `sound_check` (`heard.rs`: the pitch of a note, `notes.rs`: the comparison with the written notes), `reference_compare`, `describe_sound`, the preview of a preset |
| `src/mcp/synth.rs`, `synth/` | `synth_patch_read` (`read.rs`), `synth_patch_write` (`plan*.rs` read the input, `write.rs` applies it), `mod_route`, `wavetable_make`, the moves of `timbre_compare` |
| `src/mcp/profile.rs`, `profile/` | Style profiles: measure, store, compare, picture |
| `src/mcp/*.rs` (others) | One check for each file: `analysis.rs`, `audit.rs`, `describe.rs`, `harmony.rs`, `music.rs` (`music/check.rs`: `music_check`), `repetition.rs`, `rhythm.rs` and `timbre.rs` (their numbers: `rhythm/measure.rs`, `timbre/measure.rs`; the moves of `timbre_compare`: `timbre/suggest.rs`), `variants.rs`. `pictures.rs`: the canvas and PNG |

### Window: frame and common parts

`src/gui/`: the main window, its state and the parts that more than one view uses.

| Path | Contents |
|------|----------|
| `src/gui/` | The window: the transport bar, the views, the clip editor, the device panel, the browser, the settings, the menus and the status bar |
| `src/gui/app.rs` | The state of the window (`SounderApp`) and the list of the steps of a frame (`ui`) |
| `src/gui/app/` | The parts of the window application. Steps of a frame: `steps.rs` (follow the engine, the agents, the project), `input.rs` (keys, piano, focus), `panels.rs` (bars, browser, view), `file_drop.rs` (drags and files), `overlays.rs` (windows over the panels), `window_actions.rs` with `window_actions/` (the actions), `frame_times.rs` (next frame). `frame.rs`: what the steps share. State: `track_selection.rs`, `toasts.rs`, `dialogs.rs` with `dialog_files.rs`, `windows.rs`, `rename_window.rs`, `song_window.rs`, `whats_new.rs`, `startup.rs`, `meters.rs`, `key_queue.rs`. Functions by subject: `selection.rs`, `edits.rs`, `edit_keys.rs`, `shortcut_keys.rs`, `playing.rs`, `changes.rs`, `choosers.rs`, `file_flow.rs`, `main_menus.rs`, `saved.rs`, `status_bar.rs`, `tabs_view.rs` |
| `src/gui/main_loop.rs` | The event loop of the window, with the work of the plugin windows |
| `src/gui/actions.rs` | `Action`: what the views ask for, one variant for each subject, and `apply` |
| `src/gui/actions/` | One type of actions for each subject (`ClipAction`, `DeviceAction`, ...) with its `apply`, its "Undo" text and `adds_plugin`. `window.rs`: the actions that only the window runs. `history.rs`: undo and redo with their text. `slot_rows.rs`: the new scenes for a clip under the last one |
| `src/gui/menus.rs` | The shared items of the right-click menus and the track colors |
| `src/gui/menus/` | The menus: `track.rs`, `freeze.rs`, `instrument.rs`, `device.rs`, `routing.rs` |
| `src/gui/shortcuts.rs` | The keys of a shortcut and the Help list |
| `src/gui/shortcut_sheet.rs`, `src/gui/shortcut_sheet/` | The cheat sheet of the keys: the window, the search and the columns. `groups.rs`: the groups and the order of their lines (the texts come from the tables). `key_caps.rs`: the keys as key caps |
| `src/gui/shortcuts/` | The tables: `global.rs` (keys of the window), `local.rs` with `local/panels.rs` and `local/views.rs` (keys and mouse gestures of one view). `command.rs`: `KeyCommand`, the name of a function with keys, and `menu_button`, the menu entry that shows the keys from the tables ("Cmd" on macOS) |
| `src/gui/versions.rs` | The window "Versions" |
| `src/gui/pack_window.rs` | The window "Packed project" |
| `src/gui/work.rs` | `Work`: a task of a view on a worker thread |
| `src/gui/updates.rs` | The question of the first start, the line about a new version, "Check now" |
| `src/gui/info.rs` | Info view and the `Hint` trait (tooltip and info text) |
| `src/gui/again.rs` | "Again": the last command for another clip, track or device |
| `src/gui/chooser.rs` | The frame of the windows with a search and a list: keys, place, rank, rows |
| `src/gui/sound_chooser.rs`, `src/gui/sound_chooser/{goal,sounds,rows,view}.rs` | The window "Add instrument", also "Replace instrument": its state, the goal, the sounds, the rows, the content |
| `src/gui/automation_chooser.rs` | The window "Add automation" with its search, and the item "Add automation" of the knob menus |
| `src/gui/detail.rs` | The detail area: its tabs, heights and the bar of the hidden area |
| `src/gui/project_view.rs` | Saves the view of a project and puts it back |
| `src/gui/file.rs`, `file/export_window.rs` | The File menu, the questions about unsaved changes and the recovery; the export window |
| `src/gui/edge_scroll.rs` | The scroll of a view while a drag is at its edge |
| `src/gui/line_light.rs` | The lines of the window that move with the music |
| `src/gui/text.rs` | The label fonts and the width of a button |
| `src/gui/theme.rs` | The color tokens of the views (`Palette`) for the dark, light and high contrast themes |
| `src/gui/fonts.rs` | The font with the symbols of the buttons (`assets/fonts/SounderSymbols.ttf`), the same on each system |
| `src/gui/time_axis.rs` | The arithmetic of a time axis: ticks, points, zoom and scroll |
| `src/gui/envelope.rs`, `envelope/{paint,menu,points}.rs` | The editor of an automation lane, for the Arrangement view and the clip editor: its drags and its curve; the scale and the labels, the menu, a point |
| `src/gui/track_controls.rs` | The track control kit of the Session, Arrangement and Mixer views: the arm, mute and solo buttons (one hint text, one color set, Ctrl+click solo), the small volume and pan sliders of the Session mixer row |
| `src/gui/track_name.rs` | The text field that renames a track in its header |
| `src/gui/groups.rs`, `src/gui/arrangement/group_frames.rs` | The groups in the three views: bands, frames, the drag of a track into a group |
| `src/gui/layout_lint.rs` | Test: the window sources keep the grid rules |
| `src/gui/settings.rs` | The Settings window: its tabs, the draft and the save |
| `src/gui/settings/` | One file for each tab, and `apply.rs`: the values for the controller and the theme |
| `src/gui/monitor.rs` | The buttons "Dim", "Mono" and "Ref", the listening time and the window "Reference" |
| `src/gui/notes.rs` | The button, the field and the window of the text notes |
| `src/gui/tools.rs` | Windows of the mappings and of the undo history |
| `src/gui/midi_ports.rs` | The light and the hint of a MIDI input port, for the Settings and the MIDI window |
| `src/gui/learn.rs` | MIDI learn on all controls: the menu items, also for a handle with two values, and the mark of a connection |
| `src/gui/program_buttons.rs` | MIDI learn and keys of the program buttons: right-click menus, table in the window "Mappings" |
| `src/gui/agents.rs` | The window side of the MCP server: start and stop, tool calls each frame, agent log, screenshots |
| `src/gui/ui_driver.rs` | The window tools of agents (`ui_find`, `ui_click`, `ui_drag`, `ui_key`): an `egui` plugin that reads the AccessKit tree and adds mouse and key events. `person_only`: the controls that an agent cannot use |
| `src/gui/screenshot.rs` | Window screenshot for checks (`SOUNDER_SCREENSHOT`, `SOUNDER_CLIP`, `SOUNDER_PLAY`, `SOUNDER_SYNTH_PAGE`) |
| `src/gui/frame_stats.rs` | Frame time log of the window (`SOUNDER_FRAME_STATS`) |
| `src/gui/engine_load.rs` | The load warning at the top right, the "Fix…" popup, the CPU cell of a track header |
| `src/gui/open_event.rs` | The project files that macOS asks Sounder to open |

### Window: Session and Arrangement

| Path | Contents |
|------|----------|
| `src/gui/session.rs` | The Session view: its state in parts and the steps of a frame |
| `src/gui/session/requests.rs` | What the window asks of the view: the selected slot, the slot under a drop, the slot to go to |
| `src/gui/session/{selection,presses,places}.rs` | The parts of the state: the selected rectangle of slots, the slots that the user holds down and the double click, the places of the cells and the scroll target |
| `src/gui/session/{grid,group_frames,track_header}.rs` | The rows of the grid, the frames of the groups, the header of a track |
| `src/gui/session/{slot_cell,full_slot,empty_slot,record_slot,slot_drops}.rs` | A slot: its presses, with a clip, without a clip, while it records, the drops |
| `src/gui/session/{scene_cell,line_length,scene_menu,line_items}.rs` | A line: its cell and the free row, its length, its menu, the shared menu items |
| `src/gui/session/{cell_paint,cell_text,clip_info}.rs` | The look and the texts of the cells, the loop and the warp mark of a clip |
| `src/gui/session/{slot_menu,edits,keys}.rs` | The menu of a slot, the edits that the menus and the keys share, the keys |
| `src/gui/session/repeat.rs` | The repeat button of a slot and the choices of the menu "Loop" |
| `src/gui/session/record.rs` | The target of the record button of the transport bar |
| `src/gui/session/{scene_window,launch_window,follow_editor}.rs` | The settings windows of a scene and of a clip launch, the follow action |
| `src/gui/session/{toolbar,hints}.rs` | The toolbar, the hints and the recent projects of an empty project |
| `src/gui/arrangement.rs` | The Arrangement view: its state in parts and the steps of a frame |
| `src/gui/arrangement/requests.rs` | What the window, the menus and the project file ask of the view |
| `src/gui/arrangement/{time_view,snap,selection,start_marker,drags}.rs` | The parts of the state: zoom, scroll and "Follow", the snap grid, the selection, the start marker, the drags that run |
| `src/gui/arrangement/{rows,row_layout,row_input,row_drops}.rs` | The rows of the tracks: heights and places, the layout of a frame, clicks and drags on an empty place, drops |
| `src/gui/arrangement/{clip,clip_content,clip_drag,clip_menu}.rs` | A clip: look and clicks, waveform and notes as meshes, drags, menu |
| `src/gui/arrangement/{automation_lanes,take_lanes,tempo_lane}.rs` | The lanes under the clips and the tempo lane under the ruler |
| `src/gui/arrangement/{headers,track_header}.rs` | The column of the headers, the header of one track |
| `src/gui/arrangement/{overview,ruler,ruler_menu,locators}.rs` | The overview strip, the ruler, its menu and the locators |
| `src/gui/arrangement/{toolbar,clip_controls,groove_menu,keyboard,background}.rs` | The toolbar, the controls of the selected clip, the Groove menu, the keys, the grid, the play head and the notices |
| `src/gui/arrangement/section_bar.rs` | The section bar above the ruler |
| `src/gui/arrangement/lane_headers.rs` | The headers of the automation lanes and the strip of folded lanes |

### Window: clip editor, drums and mixer

| Path | Contents |
|------|----------|
| `src/gui/clip_editor.rs` | The clip editor: its state in parts, the MIDI clip, the audio clip |
| `src/gui/clip_editor/piano_roll.rs` | The places of the parts of the piano roll and the steps of its frame |
| `src/gui/clip_editor/{open_clip,requests}.rs` | The clip of the frame; what the window, the menus and the command palette ask of the editor |
| `src/gui/clip_editor/{note_view,pitch_view,snap,meter,scale_view,drags}.rs` | Parts of the state: zoom, scroll and "Follow", first view and scroll bar, the snap grid, the time signatures, the scale and the fold, the drags that run |
| `src/gui/clip_editor/{note_area,note_widgets,note_drag,note_grid,note_paint}.rs` | The notes: the background with its clicks and boxes, the widget of each note, the drags, the places, the look |
| `src/gui/clip_editor/{pen,draw_mode,step_input}.rs` | New notes: a drag or a long press, the draw mode, the step input |
| `src/gui/clip_editor/{note_commands,edits,again,quantize,shortcuts}.rs` | The commands on the notes, their values for "Again", the quantization, the keys |
| `src/gui/clip_editor/{tools,note_menu,midi_tools,generate}.rs` | The toolbar, the menus, the "Transform" items and clip operations, the "Generate…" window |
| `src/gui/clip_editor/{ruler,keys,note_lane,value_lane,envelopes,ghosts}.rs` | The ruler with the loop brace, the key column, the choice and the edge of the lane, velocities and chances, the clip envelopes, the notes of the other clips |
| `src/gui/clip_editor/{header,length_fields,titles}.rs` | The header strip, its number fields, the names of the clips |
| `src/gui/drums.rs`, `src/gui/drums/pads.rs`, `src/gui/drums/pad_editor.rs` | The drum machine: the grid of the pads, the editor of the selected pad |
| `src/gui/drums/{step_view,step_toolbar,step_grid,step_cell,step_lane,step_paint}.rs` | The step view: the page of the clip, the row of its buttons, the rows of the pads, one step with its clicks and its menu, the lane of the velocity and the chance, the drag that sets steps |
| `src/gui/drums/pad_handles.rs` | The handles on the pictures of the pad: sample part, envelope, cutoff |
| `src/gui/mixer.rs`, `src/gui/mixer/{areas,layout,width,drag}.rs` | The Mixer view: its state and its keys, the three areas, the sizes, the width of the strips with the zoom, the drag of a track |
| `src/gui/mixer/{strip,bars,routing_rows}.rs` | A strip, the sends and the pan, "Routing" |
| `src/gui/browser.rs`, `src/gui/browser/{items,lists,rows,head}.rs` | Browser panel: its state and the steps of a frame, the scan, the sections, the list with its rows, the parts over and under the list |
| `src/gui/browser/{keys,walk,preview,candidates,sort_menu,drops}.rs` | The keys, the walk, the preview and the info box, the candidates with the compare, the sort menu, the drops |

### Window: devices

The device panel and the panels of the devices.

| Path | Contents |
|------|----------|
| `src/gui/devices.rs` | The device panel: its state (channel, selection, scroll) and the steps of a frame |
| `src/gui/devices/{chain,drops,keys}.rs` | The boxes of the shown channel in their order, the drops and the "+", the keys of the selected device |
| `src/gui/devices/{title,channels,chain_strip}.rs` | The title row with the channel menu, the names and colors of the channels, the map of the chain |
| `src/gui/devices/{device_box,title_bar,plugin_box,plugin_menu}.rs` | The box of an effect device, its title bar, the state and the presets of a plugin, the menu of the plugins |
| `src/gui/racks.rs` | Chain list, macro mappings and chain devices of a rack, pad chains |
| `src/gui/params.rs` | The parameters of one device: the sections, the row of a folded box, the types `ParamView`, `ParamTarget` and `Knobs` |
| `src/gui/params/{sections,tabs,knobs,envelope}.rs` | The sections of the parameters, the tabs of a device with many parameters, the look and the rows of the knobs, the envelope graph |
| `src/gui/params/{control,continuous,stepped,switches,cell,step_text}.rs` | One control: its steps, the knob with its text field, the menu and the switches of the steps, the cell, the texts of the steps |
| `src/gui/params/{control_menu,map_modes,effect}.rs` | The right-click menu, the map modes, the rules for a control without an effect |
| `src/gui/device_panels.rs` | The table of the device panels: the panel of each device kind |
| `src/gui/panel_window.rs` | The type of a device panel, the button "Large", the list of the open large windows, the keys of a panel |
| `src/gui/large_view.rs` | The large windows of the device panels |
| `src/gui/synth_window.rs` | The large windows of the synths with a large form (only MDRC): the button "Large" of the preset header and the list of the open windows |
| `src/gui/panel_parts.rs`, `transfer_picture.rs` | Common parts of the device panels: width, height of the pictures, values, knobs, handles, and the picture of a transfer curve |
| `src/gui/picture.rs` | The common parts of the panels of the reverbs and of the delay: handles, live bars and keys |
| `src/gui/shape_picture.rs` | The picture of a curve from -1 to 1 for the distortion and the saturator |
| `src/gui/history_picture.rs`, `src/controller/level_history.rs` | The level and the gain reduction of the last seconds: the picture, and the points from the engine |
| `src/gui/time_grid.rs` | The time grid and the lanes of the three delays |
| `src/gui/curves.rs` | Which device panels have a spectrum behind their curve, and the text of a loudness |
| `src/gui/scope_choice.rs` | The device whose samples come to the window |
| `src/gui/drawn_steps.rs` | Values of steps that a person draws with one drag |
| `src/gui/analyzer_panel.rs`, `analyzer_panel/{curves,spectrogram,pointer}.rs` | The panel of the spectrum analyzer |
| `src/gui/utility_panel.rs`, `utility_panel/paint.rs` | The panel of the utility with the stereo picture and the correlation of the bands |
| `src/gui/tuner_panel.rs`, `src/gui/loudness_panel.rs` | The panels of the tuner and of the loudness meter |
| `src/gui/filter_panel.rs`, `filter_panel/{curve,movement}.rs` | The panel of the filter and of the auto filter with the picture of the frequencies and the picture of the movement |
| `src/gui/lfo_picture.rs` | The picture of an LFO over one cycle: axes, lines of both sides, dots of now, handles. The auto filter uses it too |
| `src/gui/lfo_panel.rs`, `lfo_panel/{chorus,phaser,auto_pan}.rs` | The panels of the chorus, the phaser and the auto pan with their pictures |
| `src/gui/drawn_points.rs` | The points of a drawn LFO shape: handles, grid, menu. The auto pan and the LFO modulator use it |
| `src/gui/modulator_panel.rs`, `modulator_panel/{lfo,follower,steps,random,history}.rs` | The panels of the modulators and the output of the last seconds |
| `src/gui/eq_panel.rs`, `src/controller/eq.rs` | The panel of the EQ with its points, and the functions to add a point and to listen |
| `src/gui/distortion_panel.rs`, `distortion_panel/{places,rate,sound_picture,areas,band_menu,transfer,controls,hints}.rs`, `src/controller/distortion.rs` | The panel of the distortion with its bands, the transfer curve and the switch of the oversampling, and the functions to split, remove, copy and watch a band |
| `src/gui/saturator_panel.rs`, `saturator_panel/{shape,levels}.rs` | The panel of the saturator with the picture of the curve and its points, and the picture of the levels |
| `src/gui/redux_panel.rs`, `redux_panel/{steps,tones}.rs` | The panel of the redux with the picture of the steps and the picture of the frequencies |
| `src/gui/compressor_panel.rs`, `compressor_panel/{places,transfer}.rs` | The panel of the compressor and of the glue compressor with the transfer curve |
| `src/gui/multiband_panel.rs`, `multiband_panel/{bands,hints}.rs` | The panel of the multiband compressor with the bands over the spectrum |
| `src/gui/level_panel.rs`, `level_panel/{places,loudness,clip_curve}.rs` | The panel of the gate, the limiter and the clipper |
| `src/gui/reverb_panel.rs`, `reverb_panel/{types,time_picture,tail,tone_picture,hints}.rs` | The panel of the reverb with the pictures of the time and of the frequency |
| `src/gui/convolution_panel.rs`, `convolution_panel/{time,tone}.rs` | The panel of the convolution reverb with the pictures of the impulse and of its tone |
| `src/gui/delay_panel.rs`, `delay_panel/{note,switches,time_picture,repeats,filter_picture,hints}.rs` | The panel of the delay with the pictures of the repeats and of the loop filter |
| `src/gui/grain_panel.rs`, `grain_panel/{cloud,stereo}.rs` | The panel of the grain delay with the grains over the time and the pitch, and over the pan and the level |
| `src/gui/filter_delay_panel.rs`, `filter_delay_panel/{lines,filter}.rs` | The panel of the filter delay with the repeats of its lines and their filters |
| `src/gui/repeat_panel.rs`, `repeat_panel/{time,filter}.rs` | The panel of beat repeat with its repeats over the interval, the chance and the filter |
| `src/gui/shaper_panel.rs`, `shaper_panel/{curve,points,sound}.rs` | The panel of the time shaper with the time curve, the volume curve, their points and the sound of the last bars |
| `src/gui/vocoder_panel.rs`, `vocoder_panel/{sources,bands}.rs` | The panel of the vocoder with the card of the modulator and the carrier, and the picture of the bands |
| `src/gui/midi_panel.rs`, `src/gui/midi_panel/`, `src/controller/note_history.rs` | The panels of the MIDI effects, the picture of the notes, and the notes from the engine |
| `src/gui/patch_editor.rs`, `patch_editor/{graph,layout,cache,zoom}.rs` | The graph of a Sounder Patch: its state, the painting, the places of the modules and cables, the kept data of the graph, the camera |
| `src/gui/patch_editor/{interact,menus,side,params,keys}.rs` | The pointer and the keys in the graph, the menus, the side panel and one parameter of a module |
| `src/gui/patch_window.rs`, `patch_samples.rs` | The large window of a patch, and the rows of its samples |
| `src/gui/chain_patch.rs`, `src/controller/chain_patch.rs` | A Sounder Patch in a rack chain: its panel, its samples and its values |

### Window: synths and modulation

| Path | Contents |
|------|----------|
| `src/gui/synth_panel.rs`, `src/gui/synth_panel/{osc,filter,env_lfo,matrix,fx,route,scope}.rs` | The panel of Synth v2: the tabs, the rings of the slots, and one file for the pages of each subject |
| `src/gui/instrument.rs`, `instrument/{piano,sample}.rs` | The box of the instrument of a track: the panel of its kind; the piano strip; the sample of a sampler |
| `src/gui/synth_header.rs` | The header of a synth: presets, compare, random |
| `src/gui/synth_layouts.rs`, `src/gui/synth_layouts/layout.rs` | The layouts of the synth plugin panels: the tables, and the types of a page, a block and a display |
| `src/gui/synth_ui.rs`, `src/gui/synth_ui/{tabs,page_view,block_display,table,lfos}.rs` | The panel of a synth plugin from its layout: the tabs, the blocks of a page, the display of a block, the wavetable, the LFOs of the synth |
| `src/gui/synth_displays.rs`, `src/gui/synth_displays/{waves,filter_view}.rs` | The displays of the synth panels: envelope, LFO, wave and filter with their live marks |
| `src/gui/synth_voices.rs`, `src/gui/synth_view.rs` | The notes that sound, for the live marks; the synth that a picture reads |
| `src/gui/table_buttons.rs` | The buttons of the user table of an oscillator |
| `src/gui/synth_skin.rs` | The skins of the synth panels |
| `src/gui/fm_envelopes.rs`, `src/gui/sketch_filter.rs` | The pictures with handles of FM6 (envelopes) and Sketch (filter) |
| `src/gui/mdrc_panel.rs`, `src/gui/mdrc_panel/` | The pages of MDRC: `sound.rs` with `oscillator.rs`, `filter.rs` and `scope.rs`, and `tables.rs` with one table in `tables/editor.rs`, its steps in `tables/waves.rs` and `tables/bars.rs`, its keys in `tables/keys.rs` and the pictures of all tables in `tables/lanes.rs`. `room.rs` selects one of four fixed sizes of the controls from the free room |
| `src/gui/mod_kit.rs`, `src/gui/mod_connect.rs` | The Mod kit of an instrument for its panel; a new route from a source to a knob |
| `src/gui/mod_page.rs`, `src/gui/mod_page/{route_list,lfo_editor,env_editor,lane_editor,editor_parts}.rs` | The Mod page: the route list and the editors of the modulators |
| `src/gui/knob_routes.rs` | The routes on a knob, of the Mod kit and of the chain modulators: the rings, the texts and the edits |
| `src/gui/mod_card.rs`, `src/gui/mod_card/{state,card}.rs` | The rings and the depth mode of a knob; the open card; the modulation card |
| `src/gui/mod_steps.rs` | The bars, the hints and the depth drag of the modulation on lists and switches |
| `src/gui/knob_link.rs` | The link from a target of a modulator to its knob: the halo, and the way to the page and the place of the knob |
| `src/gui/mod_colors.rs` | The colors of the modulation sources: the Mod kit and the chain modulators |

### Shared widgets

| Path | Contents |
|------|----------|
| `crates/sounder-ui/src/graphs.rs` | Frequency plot, time plot and envelope graph |
| `crates/sounder-ui/src/handle.rs` | The handles on the graphs: box, text and drag |
| `crates/sounder-ui/src/wheel.rs` | The mouse wheel on knobs, sliders and graphs |
| `crates/sounder-ui/src/snap.rs` | Steps and marks: the movement of a value with a knob, a slider, a handle and the wheel |
| `crates/sounder-ui/src/cell.rs` | Fixed cells for value texts and value boxes (strict grids) |
| `crates/sounder-ui/src/spectrum.rs` | The spectrum behind the curve of a device (FFT) |
| `crates/sounder-ui/src/analyzer.rs` | The analysis of the spectrum analyzer device: curves, averages, hold and the lines of the spectrogram |

### Model

`crates/sounder-model/` has the project as data, without the engine.

| Path | Contents |
|------|----------|
| `crates/sounder-model/src/project.rs`, `project/` | The project. `project.rs`: the type, its parts, the revision. `ids.rs`, `track.rs`, `channel.rs`, `midi_routes.rs`: IDs, tracks, mixer channels with return tracks and sends, MIDI routes. `tracks.rs`, `groups.rs`, `routing.rs`, `scenes.rs`, `clips.rs`: the changes of each subject. `devices.rs`, `chains.rs`, `racks.rs`, `modulators.rs`, `lanes.rs`: devices, device lists, racks, modulators, automation lanes. `copies.rs`: new IDs for copies. `files.rs`: the files and the plugins of a project |
| `crates/sounder-model/src/project_file.rs`, `project_file/` | The project file. `project_file.rs`: the format version, the list of the versions, the errors. `file_types.rs`: the types of the file. `write.rs`, `read.rs`: from the project to the text and back. `paths.rs`: the paths of the audio files |
| `crates/sounder-model/src/project_file/migrate.rs`, `migrate/` | The changes of older files: the table `STEPS` and a file for each step (`version_<number>.rs`). `old_ranges.rs`, `old_jumps.rs`: the mark of a device that keeps its old ranges. `drum_params.rs`: the old parameter lists of the drum machine |
| `crates/sounder-model/src/midi.rs`, `midi/` | MIDI data: notes (`note.rs`), clips (`clip.rs`), recorded events (`recording.rs`), instruments with samples and zones (`instrument.rs`) |
| `crates/sounder-model/src/mapping.rs`, `midi_source.rs`, `program_button.rs` | Mappings: the targets, the MIDI sources, the program buttons |
| `crates/sounder-model/src/rack.rs` | Rack model: chains, zones, macro mappings |
| `crates/sounder-model/src/routing.rs` | Routing settings of a track, side-chain sources, taps, crossfader assignment |
| `crates/sounder-model/src/transform.rs`, `generate.rs` | Note transformations and note generators (pure functions) |
| `crates/sounder-core/src/file_name.rs` | File names from texts of the user that all systems accept |

### Engine

`crates/sounder-engine/` plays the project.

| Path | Contents |
|------|----------|
| `crates/sounder-engine/src/engine.rs`, `engine/{messages,settings,handle}.rs` | The engine, its commands and statuses, its start values, the side of the UI thread |
| `crates/sounder-engine/src/engine/{process,load,reports}.rs` | An audio block: parts, the load and the worker pool, the statuses |
| `crates/sounder-engine/src/engine/{commands,play,slots,lines,scopes}.rs` | The commands: table, transport and scrub, clip slots, lines of the grid, displays |
| `crates/sounder-engine/src/graph.rs` | The render graph and its nodes (`TrackNode`, `ReturnNode`); the parts are in `graph/` |
| `crates/sounder-engine/src/graph/compile.rs`, `instrument.rs` | From the project model to the graph: chains, routing, levels, track nodes, instruments |
| `crates/sounder-engine/src/graph/process.rs`, `block.rs`, `returns.rs` | The processing of a block: tracks, return tracks, master, MIDI output |
| `crates/sounder-engine/src/graph/track.rs`, `track_{source,midi,lanes,channel,sleep,buffers,wires}.rs` | A track in a block: clips and instrument, MIDI, automation, delays and channel, sleep, buffers, connections |
| `crates/sounder-engine/src/graph/controls.rs`, `session_calls.rs`, `live_input.rs`, `reports.rs` | Values, Session calls, live input, and what the graph gives to the window |
| `crates/sounder-engine/src/graph/take_state.rs`, `channel_lanes.rs`, `modulated.rs` | The state of the old graph after a swap; automation and modulation of return tracks and master |
| `crates/sounder-engine/src/session.rs`, `session/` | The lane of a track: slot players, waiting actions, launches, presses, follow actions, recordings, rounds |
| `crates/sounder-engine/src/devices.rs`, `devices/` | The device chain: parameters and latency of each kind, construction, node, side-chains, processing, meters |
| `crates/sounder-engine/src/rack.rs` | Racks: audio effect racks, instrument racks, drum pad chains |
| `crates/sounder-engine/src/routing.rs` | Play levels and latencies of groups, track outputs, audio inputs and side-chains |
| `crates/sounder-engine/src/workers.rs` | Worker pool for the tracks |
| `crates/sounder-engine/src/level.rs`, `graph/returns.rs` | Tracks of a play level and return tracks as jobs of the worker pool |
| `crates/sounder-engine/src/preview.rs` | Preview voice: plays one file once on top of the mix |
| `crates/sounder-engine/src/offline.rs`, `offline/` | The offline render. `pre_roll.rs`: the play before the range. `tail.rs`: the fade of a tail that still sounds |
| `crates/sounder-engine/src/pad_sound.rs` | The offline render of one drum pad with its chain |
| `crates/sounder-engine/benches/tracks.rs` | Benchmark: one thread against the worker pool, and a rack with 1 and 8 chains |
| `crates/sounder-io/src/midi.rs`, `midi/` | MIDI ports with `midir`: the lists, the connections, what is behind a port (a device, a program or the system) |
| `crates/sounder-io/src/realtime.rs`, `realtime/` | Real-time priority: Linux (kernel, RTKit) with the `SIGXCPU` handler, Windows, macOS |

### Devices and DSP

`crates/sounder-dsp/` has the synths, the effects and the analysis.

| Path | Contents |
|------|----------|
| `crates/sounder-dsp/src/synth2.rs`, `synth2/{params,param_table,targets,classic}.rs` | Synth v2: the device, the parameter numbers, the parameter table, the sources and targets of the matrix, the conversion from the classic synth |
| `crates/sounder-dsp/src/synth2/{voice,voice_control,voice_render,notes,note_values}.rs` | A voice of the synth v2: its state, the control step, the next frame, the start and the end of notes, the values of a note |
| `crates/sounder-dsp/src/synth2/{osc,osc_run,noise,filters}.rs` | The oscillators and their copies, the loops over the copies, the noise, the filters of a voice |
| `crates/sounder-dsp/src/synth2/{frame,plans,tables,refresh,output}.rs` | The values that all voices read in a frame, the plans from the parameters, the wavetables, the update after a change, the output |
| `crates/sounder-dsp/src/drums.rs`, `drums/{params,mutes,voice}.rs` | Drum machine: the device, the parameters of the pads, mute and solo, the voices |
| `crates/sounder-patch/src/runtime/modules.rs`, `modules/{io,sources,filters,modulators,clocks,maths,effects}.rs` | The modules of a patch: the list and the start, then the modules by kind |
| `crates/sounder-patch/src/model.rs`, `model/graph.rs` | A patch as data; the graph of its modules and cables with its edits |
| `crates/sounder-patch/src/factory.rs`, `factory/step_drums.rs` | The factory patches |
| `crates/sounder-dsp/src/effects/filter.rs`, `auto_filter.rs` | Filter, and filter with LFO and envelope follower, tempo sync |
| `crates/sounder-dsp/src/effects/filter_core.rs`, `filter_core/{comb,drive,response}.rs` | The common part of the two filters: types, slope, fade, comb, drive, and the curve for the pictures |
| `crates/sounder-dsp/src/filter/blend.rs` | Filter coefficients that move from one value to the next frame by frame |
| `crates/sounder-dsp/src/effects/auto_pan.rs` | Auto pan, tremolo and gate, tempo sync, drawn shape |
| `crates/sounder-dsp/src/effects/ensemble.rs`, `ensemble/voices.rs` | Chorus, ensemble and vibrato, and their voices |
| `crates/sounder-dsp/src/effects/phaser.rs`, `phaser/response.rs` | Phaser and flanger, tempo sync, and the curve for the pictures |
| `crates/sounder-dsp/src/effects/side_lfo.rs`, `drawn_shape.rs`, `drawn_points.rs`, `swap.rs` | Common parts of the LFO effects: the LFO of both sides, the shape from points and its parameters, the fade to a new part |
| `crates/sounder-dsp/src/modulator.rs`, `modulator/{lfo,follower,steps,random,notes}.rs` | The modulators, and the notes that start them again. `old.rs` has the code before phase 180 for a test |
| `crates/sounder-dsp/src/effects/reverb.rs`, `reverb/{classic,shape,tank,response}.rs` | Reverb: the device, the old algorithm, the tables of the types, the tank, and the numbers of the pictures |
| `crates/sounder-dsp/src/effects/echo.rs`, `echo/{full,shape,movement,blur,windows,response}.rs` | Delay: the device with the plain path, the full path, the formulas, the modulation, the diffusion, the reverse windows, and the numbers of the pictures |
| `crates/sounder-dsp/src/effects/convolution.rs`, `convolution/{kernel,segment,exchange,device,shape,resample,wet,picture}.rs`, `crates/sounder-engine/src/impulse.rs` | Convolution reverb: the parameters, the spectra, the two segments, the exchange of the impulse, the device, the shape, the tone, the picture, and the store of the impulses |
| `crates/sounder-dsp/src/effects/cut.rs` | The cuts of the wet sound of the two reverbs and the cuts of the redux |
| `crates/sounder-dsp/src/effects/line.rs`, `ducker.rs` | Common parts of the reverb and the delay: read positions with a cross-fade, allpass filters, ducking |
| `crates/sounder-dsp/src/effects/redux.rs` | Redux: bit depth and sample rate reduction with two cuts and dither, and the numbers of its picture |
| `crates/sounder-dsp/src/effects/grain_delay.rs`, `grain_delay/response.rs` | Grain delay with up to 8 grains (spray, pitch, reverse, spread), and the repeats for the pictures |
| `crates/sounder-dsp/src/effects/filter_delay.rs`, `filter_delay/{filter,response}.rs` | Three delay lines with four filter types, their filter, and the repeats and curves for the pictures |
| `crates/sounder-dsp/src/effects/time_shaper.rs`, `time_shaper/{curve,reader,tape,volume,drawing}.rs` | Time shaper: reads the last one or two bars along a position curve. The rules of the curves, the pattern in the song, the buffer, the volume curve, and the curves for the pictures |
| `crates/sounder-dsp/src/effects/beat_repeat.rs`, `beat_repeat/plan.rs` | Beat repeat on the transport grid, and its repeats for the picture |
| `crates/sounder-dsp/src/effects/vocoder.rs`, `vocoder/{params,bank,tuning,sources,voice}.rs` | Vocoder with fourth-order bands: the parameters and the rules of the bands, the filters and envelopes, their coefficients, the own carriers, and the gate, the freeze and the consonants |
| `crates/sounder-dsp/src/effects/overdrive.rs` | Overdrive: band-pass, asymmetric curve, tone filter |
| `crates/sounder-dsp/src/effects/distortion.rs`, `distortion/{params,chain,band,response,curve,dynamics,fourfold}.rs` | Distortion with up to 4 bands: the device, the parameters, the chain of the bands, one band, the numbers of the pictures, the curves of its 10 types, the gate and the dynamics, and the change between 2x and 4x |
| `crates/sounder-dsp/src/effects/saturator.rs` | Saturator: the device, 2x oversampling, and the numbers of its pictures |
| `crates/sounder-dsp/src/effects/saturator/shape.rs`, `crates/sounder-dsp/src/effects/free_curve.rs` | The curves of the saturator with their fade, and the curve through 8 points |
| `crates/sounder-dsp/src/effects/tone.rs` | Common tone parts: the tilt and the DC filter of the saturator, the cutoff of the DC filters |
| `crates/sounder-dsp/src/effects/crossover.rs` | Splits a signal into up to 4 bands whose sum is flat |
| `crates/sounder-dsp/src/oversample.rs`, `oversample/quarters.rs` | Oversampling 2x, the dry delays next to it, and the samples in between for 4x |
| `crates/sounder-dsp/src/effects/gate.rs` | Noise gate with hold, hysteresis, side-chain and side-chain filter |
| `crates/sounder-dsp/src/effects/limiter.rs` | Lookahead limiter (window minimum and moving average), with the loudness of its output for the panel |
| `crates/sounder-dsp/src/effects/cut_peaks.rs` | The peaks of the limiter and the clipper before and after the cut, for the level history |
| `crates/sounder-dsp/src/effects/glue.rs` | Bus compressor with fixed steps, auto release and soft clip |
| `crates/sounder-dsp/src/effects/gain_curve.rs`, `detector.rs` | Common parts of the dynamics devices: the transfer curve of the two compressors, and the detector with the side-chain filter and RMS (also of the gate) |
| `crates/sounder-dsp/src/effects/multiband.rs`, `multiband/{params,lift}.rs` | Three-band compressor with Linkwitz-Riley crossovers: compression down and up, times and solo for each band |
| `crates/sounder-dsp/src/effects/clipper.rs` | Clipper: hard to soft knee, 2x or 4x oversampling, ceiling at the sample peak |
| `crates/sounder-dsp/src/trace.rs`, `crates/sounder-engine/src/trace.rs` | The points of the level history |
| `crates/sounder-dsp/src/effects/tools.rs` | Spectrum analyzer, tuner and loudness meter (the signal passes unchanged) |
| `crates/sounder-dsp/src/effects/utility.rs`, `utility/{sides,stereo}.rs` | Utility: the channels, the mono bass, the DC filter, and the measurement for its pictures |
| `crates/sounder-dsp/src/spectrogram.rs` | Spectrogram with a log frequency axis |
| `crates/sounder-dsp/src/pitch.rs` | The pitch of one note for the tuner |

### Plugins and synths

| Path | Contents |
|------|----------|
| `crates/sounder-plugin/src/host.rs`, `host/` | The plugin host. `running.rs`: the trait `RunningPlugin` with its forms `clap_plugin.rs`, `vst3_plugin.rs` and `remote_plugin.rs`. `record.rs`: one instance. `start.rs`: start of instances and stand-ins. `state.rs`: states and presets. `windows.rs`: plugin windows. `clap_calls.rs`, `clap_handlers.rs`: the calls to a CLAP plugin and from it |
| `crates/sounder-plugin/src/isolation.rs`, `isolation/` | The plugin process. `remote.rs`: the side of the UI thread. `inbox.rs`: the lines from the process. `processor.rs`: the side of the audio thread. `child.rs`: the process itself. `protocol.rs`: requests and replies. `shared_block.rs`: the shared memory |
| `crates/sounder-test-plugins/` | CLAP and VST3 test plugins (gain effects, sine instruments, a fault effect). `src/calls.rs` writes the calls that they get, for `crates/sounder-plugin/tests/life.rs` |
| `crates/sounder-synths/` | Shared code of the synth plugins |
| `crates/sounder-sketch/` | The Sketch synth plugin |
| `crates/sounder-mono/` | The Mono synth plugin. `src/`: `params.rs`, `presets.rs`, `kit_presets.rs`, `engine.rs` with `engine/{settings,notes,voice}.rs` (the settings of a block, the notes and the arpeggiator, the voice) |
| `crates/sounder-supernova/` | The Supernova synth plugin. `src/`: `params.rs`, `presets.rs`, `kit_presets.rs`, `engine.rs` with `engine/{notes,control,render,voice}.rs` (the notes and the arpeggiator, the control update, the render of a block, one voice) and `engine/{effects,motion_sets,insert_lines}.rs` (the parts of the engine) |
| `crates/sounder-fm6/` | The FM6 synth plugin (see its `NOTICE`). `src/`: `params.rs`, `state.rs` (the voice formats and the state), `patches.rs`, `designs.rs`, `engine.rs` with `engine/{notes,render,voice,envelopes,lfo,routing}.rs` |
| `crates/sounder-workstation/` | The Workstation synth plugin and its samples (`samples/SOURCES.md`). `src/`: `params.rs`, `programs.rs`, `engine.rs` with `engine/{program,notes,voice,render}.rs` (the settings from the parameters, the start and the end of notes, one voice, the render with the Mod kit) |
| `crates/sounder-mdrc/` | The MDRC synth plugin. `src/`: `params.rs`, `presets.rs` with one module for each category in `presets/` (values, routes and tables in one entry), `frame_tables.rs` with `frame_tables/{steps,text}.rs` (the wave, pitch, pulse and cutoff tables, their steps and their line `frametables 1 …` in the state), `engine.rs` with `engine/{settings,note,player,table_run,held_keys,chip_kit,live_look}.rs` (the settings from the parameters, one note with its glide, vibrato and hard restart, the registers of one chip, the place of a chip in the frame tables, the keys for the pitch table, the Mod kit of each chip, the chip that the window shows), `live.rs` (the live values for the window), `probe.rs` (the pieces of the waves in them), `picture.rs` (the calculated waves and the filter curve), `chip.rs` (one chip with three voices), `oscillator.rs`, `waves.rs`, `noise.rs`, `combined.rs` (the model of the combined waves), `envelope.rs`, `dac.rs` and `tables.rs` (the converters of the two versions), `output.rs` (the registers of the filter and the output, and the way from the voices to the output), `filter.rs`, `cutoff.rs` (the cutoff curves), `volume.rs`, `line.rs` (the noise floor and the output filter of the computer), `model.rs` (all own numbers of the filter and the output), `clock.rs`, `rate_converter.rs`, `bank.rs` (all chips and their rate converter). `tests/presets/` measures all presets. `examples/listening_set/` writes sets of WAV files for a check by ear: the chip, the filter and the presets |
| `scripts/workstation-samples.sh` | Make the Workstation samples again from their sources |
| `presets/` | Factory presets of the synth plugins |

### Tests

| Path | Contents |
|------|----------|
| `src/gui/window_tests.rs`, `src/gui/window_tests/` | Window tests with `egui_kittest`: the real window, clicks, drags and keys. One file for each subject, the shared helpers are in `support.rs` and `synth_support.rs` |
| `tests/mcp/` | An `rmcp` client drives `sounder --mcp --no-audio`: a song, a render with analysis, the safety limits |
| `crates/sounder-test-dir/` | Folders for the tests that remove themselves (`TestDir`). `tests/code_rules.rs` checks the size of the files and functions and the direction of the dependencies, `tests/doc_paths.rs` the paths in the documents |

### Other files

| Path | Contents |
|------|----------|
| `crates/` | Library crates of the workspace |
| `demo/` | The demo project (`demo.sounder`), its audio files (CC0) and their sources (`SOURCES.md`) |
| `Cargo.toml` | Workspace, shared dependencies and lint rules |
| `build.rs` | Icon and version data of the Windows program file |
| `rustfmt.toml` | Format rules |
| `clippy.toml` | Clippy configuration |
| `.github/workflows/` | CI (`ci.yml`) and release packages (`release.yml`) |
| `scripts/package.sh` | Release package (program, plugins, presets, demo, docs, licenses) |
| `scripts/archive.sh` | Packs the package folder: `.zip` for Windows, `.tar.gz` for the other systems |
| `scripts/third-party-licenses.py`, `scripts/licenses/` | The licenses of the crates, fonts and sounds in the package, and the standard license texts |
| `scripts/release.sh` | The steps of the release workflow: tag and notes, checksums, draft release |
| `scripts/macos-app.sh` | Makes `Sounder.app` from the package folder |
| `scripts/install-desktop.sh` | Installs the package for the user (Linux): the copy, the menu entry, the update and the removal |
| `scripts/make-icon.py` | Makes all files of the program icon |
| `scripts/make-symbol-font.py`, `assets/fonts/` | The font with the symbols of the buttons: shapes of the Noto fonts (SIL Open Font License 1.1) |
| `assets/icon/` | The program icon: SVG, PNG, `.ico`, `.icns` |
| `assets/linux/`, `assets/macos/` | Menu entry and file type for Linux, `Info.plist` for macOS |
| `scripts/build-plugins.sh` | Build the synth plugins into `target/<profile>/plugins` |
| `docs/user-guide.md` | The user guide |
| `docs/` | The user guide, the features, the architecture, the MCP server, the development notes and the terms |
| `docs/release-notes/` | The notes of each release |
| `README.md` | The overview of the project |
| `AGENTS.md`, `CLAUDE.md` | The rules for coding agents and developers |
| `.claude/skills/sounder/` | The skill for agents that make music with Sounder |

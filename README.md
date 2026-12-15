# Sounder

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
The model for the workflow is Ableton Live: a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer.

> **Status:** early development. The application plays audio files on
> tracks in time with a transport and a metronome. A mixer with return
> tracks, sends, a master track and meters mixes the tracks. You control it
> in a window with the mouse, or with text commands in the console.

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
cargo run --release                              # the window with the demo project
cargo run --release -- --no-demo                 # the window with an empty project
cargo run --release -- song.sounder              # the window with a project file
cargo run --release -- drums.wav bass.flac       # the window with two files
cargo run --release -- --console                 # text commands in the console
cargo run --release -- song.sounder --export mix.wav   # render to WAV and stop, no audio device
```

## Usage

### Command line flags

| Flag                   | Function                                                   |
|------------------------|------------------------------------------------------------|
| `--list-devices`       | Show the output devices and stop. `*` marks the default device. |
| `--device <ID>`        | Use the output device with this ID, for example `alsa:default`. |
| `--block-size <FRAMES>`| Set the block size (16 to 8192 frames). Without this flag, the driver selects the size. |
| `--cache-dir <PATH>`   | Set the folder for cache files of long audio files. The default is `sounder-cache` in the system temporary folder. |
| `--stream-threshold <SECONDS>` | Audio files longer than this stream from disk. The default is 60 seconds. |
| `--console`            | Use text commands in the console. Without this flag, Sounder opens a window. |
| `<FILE>...`            | Open a project file (`.sounder`) and load audio files into new tracks at the start. Without files, Sounder opens the demo project. |
| `--export <PATH>`      | Render the project (or the demo) to this WAV file and stop. Sounder opens no audio device. |
| `--format <FORMAT>`    | The sample format of the export: `16`, `24` (the default) or `32f` (32-bit float). |
| `--range <RANGE>`      | The range of the export: `all` (the arrangement, the default) or `loop`. |
| `--tail <SECONDS>`     | The time after the range for the end of the reverb and the delay. The default is 2 seconds. |
| `--stems`              | Export one file for each track instead of the mix. |
| `--export-rate <HZ>`   | The sample rate of the export. The default is 48000 Hz. |
| `--no-demo`            | Start with an empty project. |
| `--record-dir <PATH>`  | Set the folder for audio recordings. The default is `Sounder/Recordings` in the home folder. |
| `--input-device <ID>`  | Use this input device for audio recordings. Without this flag, Sounder uses the default input device. |

Example:

```sh
cargo run --release -- --list-devices
cargo run --release -- --device alsa:default --block-size 128
```

### Demo project

When the command line has no files, Sounder loads the demo project:

- 9 audio tracks: drum loops, a bass loop, vocal one-shots and an effect.
- 1 MIDI track ("Chords") with the synth. Its chord clip is in the scenes
  "Groove" and "Full". The track is armed: the computer keyboard plays it.
- Tempo 120 BPM, 4/4, metronome off.
- The transport loop is on: bars 1 to 20 (19 bars).
- One return track (`FX`) with a delay (1/8 dotted) and a reverb. The vocal,
  effect and chord tracks send to it.
- A compressor on the drums and an EQ on the bass.
- The master volume is -6 dB. This gives headroom before the limiter.
- The arrangement has several clips on each track, with a break at bars 11
  and 12. The chord clip is also on the timeline, from bar 9.
- Three scenes in the Session view: "Intro", "Groove" and "Full". The clip
  slots have the same files as the arrangement. Loops repeat until a stop,
  vocals play one time.
- Automation: the filter hats fade in over bars 1 and 2 (a Volume lane).
  The cutoff of the chord synth opens and closes from bar 9 to bar 17
  (a "Synth: Cutoff" lane). The chord clip in the scene "Full" has a clip
  envelope: its cutoff opens and closes with each pass of the clip.

Push Play (or the space bar) to hear the arrangement. Click a scene button
(for example "▶ 2 Groove") to launch the clips of a scene at the next bar. The tracks show "Loading..." until
their files are ready.

- The demo files are in `demo/audio`. `demo/SOURCES.md` gives the origin
  and the license of each file. All files are CC0 (public domain).
- Sounder looks for the `demo` folder next to the program, two folders up
  from the program (for `target/release`) and in the source tree.
- The demo is the project file `demo/demo.sounder`. Its paths to the audio
  files are relative to the `demo` folder.
- The demo opens as a template: it has no file after the load. "Save" asks
  for a new file, so the `demo` folder does not change.
- All loops are whole bars at 120 BPM. Warp is off in the demo: if you change
  the tempo, the loops do not follow it. Turn on warp for a clip (Arrangement
  view, "Warp" with 120 BPM) to make it follow the tempo.
- A load is not an undo step: undo starts with your first edit.

### Projects and export

A project file has the extension `.sounder`. It is RON text: you can read
it in a text editor.

- The file keeps the tracks, the timeline clips, the clip slots, the scenes,
  the MIDI clips, the devices, the automation, the mixer and the transport
  settings (tempo, time signature, loop, metronome, launch grid, warp).
- The file does not keep the audio, the undo history, the play position or
  the MIDI learn connections.
- Each audio clip keeps the path of its file. A file in the project folder
  (or in a folder below it) gets a relative path. Other files get an absolute
  path.
- The first fields are `format: "sounder-project"` and `version: 1`. A newer
  Sounder reads older versions. An older Sounder does not open a newer version.
- Sounder writes a project file into a temporary file first, then renames it.
  A crash during a save never damages the project file.

The File menu (in the window) and the shortcuts:

| Item                | Shortcut     | Function |
|---------------------|--------------|----------|
| New                 | Ctrl+N       | Start a new empty project. |
| Open…               | Ctrl+O       | Open a project file. |
| Open recent         |              | Open one of the last 8 projects. |
| Save                | Ctrl+S       | Save the project. A project without a file asks for a file. |
| Save as…            | Ctrl+Shift+S | Save the project to a new file. |
| Collect and save…   |              | Copy all audio files into the `audio` folder next to the new project file, then save. The source files do not change. |
| Export…             |              | Render the mix or the stems to WAV. |

- The window title shows the project name. `*` shows unsaved changes.
- Before New, Open and the close of the window, Sounder asks about unsaved
  changes: "Save", "Do not save" or "Cancel".
- If a file of the project is missing, the window "Missing files" shows it.
  Its clips are silent. "Relink…" uses another file for all clips of the
  missing file. "Skip" keeps the clips silent; a save keeps their paths.

Autosave and recovery:

- Every 30 seconds, Sounder writes the project into an autosave file if it
  has unsaved changes: `<project>.sounder.autosave` next to the project file,
  or `autosave/untitled.sounder` in the data folder for a project without a
  file. The data folder is `$XDG_DATA_HOME/sounder` or `~/.local/share/sounder`.
- A clean stop deletes the autosave file. After a crash, the next start
  finds it and asks: "Recover" or "Delete the autosave". In the console, type
  `recover` or `discard`.
- A recovered project has unsaved changes until you save it.

Export:

- The export renders the arrangement offline, through its own engine, faster
  than real time (about 20 times for the demo). It does not use the audio
  device and does not stop the playback.
- Range: the arrangement (from bar 1 to the end of the last clip) or the loop
  range. The tail continues after the range, for the end of the reverb and
  the delay. At the range end, the clips stop. Clip slots do not play.
- Formats: 16-bit, 24-bit and 32-bit float WAV. Integer formats clip at full
  scale. The 16-bit export has no dither.
- Stems: one file for each track, `<name>-<NN>-<track>.wav` next to the mix
  file. A stem has its track only, with its effects, its sends and the return
  tracks that it feeds. The master volume and pan apply. The master effects
  and the limiter do not apply. Thus the stems add up to the mix if the master
  has no effects and the limiter does not reduce the level.
- The export loads all audio into memory, also files that stream from disk.

### MIDI

A MIDI track has an instrument: the synth or the sampler. MIDI clips give
notes to the instrument. The armed track also gets the notes from the MIDI
input and from the computer keyboard.

| Control (window)        | Function                                                   |
|-------------------------|------------------------------------------------------------|
| + Synth, + Sampler      | Add a MIDI track with the synth or the sampler. The new track is armed. |
| ● (track header), ● Arm (mixer) | Arm the track. Only one track is armed: it takes the arm from the other tracks. |
| Device panel            | The instrument parameters of a MIDI track, at the bottom of the window (see "Effects"). A double click on a slider sets the default value. |
| Load sample… (sampler)  | Load the sample of the sampler. The root note (default C4) plays it at the original speed. |
| MIDI out (mixer)        | Also send the notes of the track to the MIDI output device. |
| MIDI… (transport bar)   | The MIDI window: input and output devices, computer keyboard, record quantization, MIDI learn connections. |
| L (device panel)        | MIDI learn for this parameter: click, then move a controller. Right-click to remove the connection. |
| Right-click on a fader, a pan control, M or S | MIDI learn for the volume, pan, mute or solo. |

The computer keyboard (on by default, see the MIDI window):

| Keys                            | Function                                  |
|---------------------------------|-------------------------------------------|
| `A S D F G H J K L`             | White keys from C. `A` plays C3 at the start. |
| `W E T Y U O P`                 | Black keys.                               |
| `Z`, `X`                        | One octave down, one octave up.           |
| `C`, `V`                        | Velocity down, velocity up (20 to 127, start 100). |
| `Esc`                           | Stop the wait of MIDI learn.              |

The keys do not play when a text field has the focus. When the window loses
the focus, all held notes end.

Recording into a clip slot:

1. Arm a MIDI track.
2. Click an empty slot of the track ("○ rec"). The recording starts at the
   next grid step. With the transport stopped, the transport and the
   recording start at once.
3. Play notes.
4. Click the slot again. The recording ends at the next grid step.
5. The new clip goes into the slot and continues to play in a loop. The clip
   length is the recording length.

- Record quantization (MIDI window): the note starts move to the nearest
  step of the grid. The default is 1/16. "None" keeps the played timing.
- The slot menu of a MIDI clip has "Put on timeline (bar 1, 4 times)": it
  copies the clip to the timeline of the track.
- A MIDI controller (CC) changes a learned value: volume (value 0 is silence,
  127 is +6 dB), pan, mute and solo (from value 64 on), and the instrument
  parameters on their scale.

Synth parameters: Wave (saw, square, triangle, sine), Detune and level of the
second oscillator, Cutoff, Resonance, Filter env (in octaves), Filter decay,
Filter sustain, Attack, Decay, Sustain, Release, Volume. The synth has 16
voices. A new note in a full synth takes the oldest released voice (or the
oldest voice) after a 3 ms fade.

Sampler parameters: Root, Tune, Attack, Decay, Sustain, Release, Volume. The
sampler has 16 voices. The sample plays one time. A sample longer than the
stream threshold is not accepted.

### Effects

Each track, each return track and the master track has a device chain. The
signal goes through the devices from left to right, before the channel
(volume, pan, mute, solo). On a MIDI track, the instrument comes first.

| Device     | Parameters                                                              |
|------------|-------------------------------------------------------------------------|
| EQ         | Low shelf, two peak bands (frequency, gain, Q), high shelf, output gain. |
| Compressor | Threshold, ratio, attack, release, knee, makeup gain, lookahead, mix.   |
| Delay      | Sync (off, 1/16 to 1 bar), free time, feedback, ping-pong, low cut and high cut in the feedback, mix. |
| Reverb     | Size, damping, width, pre-delay, mix (an algorithmic reverb, Freeverb). |
| Filter     | Type (low-pass, high-pass, band-pass, notch), cutoff, resonance, mix.   |
| Utility    | Gain, pan, stereo width (0 is mono).                                    |

The device panel at the bottom of the window:

| Control            | Function                                                        |
|--------------------|-----------------------------------------------------------------|
| Devices (menu)     | Select the channel: a track, a return track or the master. At the start, the armed track. |
| + Add effect       | Add a device at the end of the chain.                           |
| On                 | Turn the device on or off. Off (bypass) lets the signal go around the device. |
| ◀ ▶                | Move the device in the chain.                                   |
| ✕                  | Remove the device.                                              |
| Slider, menu       | Change a parameter. A double click on a slider sets the default value. |
| L                  | MIDI learn for the parameter.                                   |

- A parameter change moves to the new value in 20 ms, so it has no zipper
  noise. A delay time change glides in 100 ms.
- A bypass change fades in 10 ms. A device that is off continues to process
  its input, so a reverb or delay tail continues when it comes back.
- On a return track, set the mix of a reverb or a delay to 1 (only the
  effect signal). The dry signal comes from the tracks.
- The compressor lookahead delays the signal. The engine compensates the
  delay on all tracks, return tracks and the master. A change of the
  lookahead makes a new render graph.

### CLAP plugins

Sounder hosts CLAP plugins: effects in a device chain and instruments on
MIDI tracks.

- At the start, Sounder searches these folders and their sub-folders for
  `.clap` files: the folders in `CLAP_PATH`, then `~/.clap`,
  `/usr/lib/clap` and `/usr/local/lib/clap` (Linux). On macOS:
  `~/Library/Audio/Plug-Ins/CLAP` and `/Library/Audio/Plug-Ins/CLAP`. On
  Windows: `%COMMONPROGRAMFILES%\CLAP` and `%LOCALAPPDATA%\Programs\Common\CLAP`.
- Each file loads in a separate process during the search. A plugin that
  crashes or hangs (10 s) at load time does not stop Sounder: the file goes
  into the scan errors (`plugins` in the console, a log warning).
- The search keeps its results in `clap-scan.ron` in the cache folder. A file
  with the same size and modification time is not loaded again. "Rescan
  plugins" (or `rescan`) reads all files again.

In the window:

| Control                      | Function                                              |
|------------------------------|-------------------------------------------------------|
| + Add effect → CLAP plugins  | Add a plugin effect at the end of the chain.          |
| + Plugin (Session toolbar)   | Add a MIDI track with a plugin instrument. The new track is armed. |
| Rescan plugins               | Search the plugin folders again (in both menus).      |
| Window                       | Open the plugin window (only for plugins with a window). |
| missing (red)                | The plugin is not installed or did not load. Point to it for the reason. |

- The device panel shows the parameters of a plugin like the parameters of
  a built-in device. Automation and MIDI learn work in the same way.
- The project file keeps the plugin ID, the parameter list and the plugin
  state (CLAP state extension, as Base64 text). A save, an autosave and an
  export take the current state from the plugin.
- A project with a missing plugin opens. The plugin passes the signal
  through (an effect) or is silent (an instrument). A save keeps its state,
  so nothing is lost when the plugin comes back.
- A plugin adds 64 frames of latency (see "Plugin host"). The engine
  compensates it like the compressor lookahead.
- A change of the sample rate or a restart of the audio device starts all
  plugins again with their saved state.

Test plugins: the workspace has two CLAP test plugins (a gain effect with 16
frames of latency and a sine instrument). To try them:

```sh
cargo build -p sounder-test-plugins
mkdir -p /tmp/clap && cp target/debug/libsounder_test_plugins.so /tmp/clap/sounder-test.clap
CLAP_PATH=/tmp/clap cargo run --release
```

### Window

The window has three parts:

1. The transport bar at the top.
2. The view in the middle. "Session", "Arrangement" and "Mixer" at the top of
   the view (or the Tab key) select it:
   - The Session view: a grid of clip slots. See "Session view" below.
   - The Arrangement view: the timeline. See "Arrangement view" below.
   - The mixer: one channel strip for each track, then the return tracks,
     then the master track. Scroll to the side if the strips do not fit.
3. The status bar at the bottom: the audio device, the underruns, the files in
   progress and the last message.

Transport bar, from left to right:

| Control          | Function                                                        |
|------------------|-----------------------------------------------------------------|
| ⏮               | Go to bar 1.                                                    |
| Play             | Start to play. The button is blue while the transport plays.    |
| Stop             | Stop. Click again to go to bar 1.                               |
| Position         | The play position as bar.beat.tick.                             |
| BPM              | The tempo. Drag the value, or double-click and type it.         |
| N / D            | The time signature: beats in one bar, and the note value of a beat. |
| Metronome        | Turn the metronome on or off.                                   |
| Loop             | Turn the loop on or off. "from bar" and "length" set the loop range. |
| Load files…      | Open the file dialog. Each file goes into a new track.          |
| Add return       | Add a return track.                                             |

Channel strip of a track, from top to bottom:

| Control       | Function                                                          |
|---------------|-------------------------------------------------------------------|
| ✕ and name    | Remove the track. Hold the pointer on the name to see the file path. |
| ● Arm         | Arm the track for recording. See "Arrangement view".              |
| Info line     | The number of timeline clips and the storage. For a disk stream, the number of missed samples. |
| r1, r2 ...    | The send level to each return track in dB. "pre" makes the send pre-fader. Double-click: off. |
| Pan           | The pan position. Double-click: center. Type `L50`, `C` or `R25`. |
| M, S          | Mute and solo.                                                    |
| Fader         | The volume from -inf to +12 dB. Double-click: 0 dB.               |
| Meter         | Left and right levels. The bar is RMS, the colored line is the peak, the white line is the peak hold. The gray line is 0 dB. |

The master strip also has the limiter gain reduction (orange bar).

Other actions:

- Drag audio files from a file manager onto the window to load them.
- Press Space to play or stop (when no text field has the focus).
- Press Ctrl+Z to undo the last edit, Ctrl+Shift+Z or Ctrl+Y to redo it. Undo
  works for the timeline, the mixer, the sends, the devices, the instruments,
  the tracks, the scenes and the clip slots. Undo does not change the
  transport (tempo, loop) and the arm state.
- Click "Messages" in the status bar to see all messages. Errors are red.

### Arrangement view

The Arrangement view shows the timeline: a ruler, the track headers on the
left and the clips of each track.

Toolbar, from left to right:

| Control          | Function                                                        |
|------------------|-----------------------------------------------------------------|
| ● Rec            | Start or stop the arrangement recording (see below). Red while it records. |
| Snap             | The grid for edits: Off, 1/16, 1/8, 1/4, 1, 2 or 4 bars.        |
| −, +             | Zoom out and in.                                                |
| Follow           | Scroll with the play head.                                      |
| ↶ Undo, ↷ Redo   | Undo or redo an edit. Hold the pointer on the button to see the edit. |
| Selected clip    | Split, Duplicate, Delete, Loop and Warp for the selected clip.  |

Mouse:

- Click a clip to select it. Drag a clip to move it, also to another track
  of the same kind (audio or MIDI). Drag the left or the right edge of a clip
  to trim it. The positions snap to the grid.
- Click the ruler to go to a position. Drag on the ruler to set the loop range
  in full bars (this turns the loop on).
- Right-click a clip: "Split here", "Duplicate", "Copy", "Delete".
  Right-click an empty part of a track: "Paste here".
- Double-click an empty part of a track to go to that position.
- Drop audio files on an audio track to put them there as new clips.
- Mouse wheel: scroll the tracks. Shift and the wheel: scroll the time.
  Ctrl and the wheel: zoom.

Keys (when no text field has the focus):

| Key             | Function                                                       |
|-----------------|----------------------------------------------------------------|
| Delete, Backspace | Remove the selected clip.                                    |
| Ctrl+D          | Put a copy of the selected clip directly after it.             |
| Ctrl+C, Ctrl+V  | Copy the selected clip. Paste it on the selected track at the play position. |
| Ctrl+E          | Split the selected clip at the play position.                  |
| S               | Split, like Ctrl+E. S works only when the computer keyboard does not play notes. |

Clip loop and warp:

- "Loop" repeats the clip content in the clip length. Drag the right edge to
  set the length.
- "Warp" makes an audio clip follow the tempo. Set the original tempo of the
  file in BPM. A worker thread stretches the audio for the current tempo
  (the pitch does not change). The spinner shows a stretch in progress: until
  it is ready, the clip plays at its original speed. Warp needs a clip in
  memory, not a clip that streams from disk.
- A clip without warp plays at the original speed of the file. If the tempo
  changes, its length in bars changes.

Arrangement recording ("● Rec" or `rec on` in the console):

1. Arm the audio tracks that record the input ("●" in the track header or
   "● Arm" in the mixer).
2. Push "● Rec". If the transport is stopped, it starts.
3. The audio input goes into a WAV file (32-bit float) in the recording
   folder. The session clips that you launch go to the timeline of their tracks.
4. Push "● Rec" again, or stop the transport. Then the recording goes onto
   each armed audio track. It replaces the clips under it.

- The recording goes to the position that was audible when the first frame
  came in: Sounder uses the latency of the input and of the output.
- A session clip becomes a timeline clip from its launch to its stop. The
  timeline content under it goes away.

### Clip editor (piano roll)

The clip editor shows the notes of a MIDI clip. Open it:

- Double-click a MIDI clip in the Arrangement view, or right-click it and
  select "Edit notes…".
- Right-click a clip slot in the Session view and select "Edit clip…". For a
  slot clip, the editor also shows the clip envelopes (see "Automation").

The "Clip" tab returns to the editor. Tab goes to the other views.

Toolbar:

| Control          | Function                                                       |
|------------------|----------------------------------------------------------------|
| Grid             | The grid for positions and lengths: None, 1/16 to 4 bars.      |
| Snap             | Positions and lengths snap to the grid.                        |
| Quantize         | Move the selected notes (or all notes, if none is selected) toward the grid. |
| strength         | The part of the way to the grid: 100 % puts the notes on the grid. |
| ends             | Also move the note ends to the grid.                           |

Mouse:

- Double-click an empty place to add a note of one grid step. Double-click a
  note to remove it.
- Click a note to select it. Shift and a click add a note to the selection or
  remove it. Drag on an empty place to select the notes in a box.
- Drag a note to move the selected notes in time and in pitch. Drag the right
  end of a note to change the length of the selected notes.
- Click a key on the left, or a note, to hear it on the instrument of the track.
- Velocity lane (below the notes): drag a bar up or down to set the velocity
  of its note and of the other selected notes.
- Mouse wheel: scroll the pitches. Shift and the wheel: scroll the time. Ctrl
  and the wheel: zoom.

Keys (when no text field has the focus):

| Key              | Function                                                      |
|------------------|---------------------------------------------------------------|
| Delete, Backspace | Remove the selected notes.                                   |
| Ctrl+A           | Select all notes.                                             |
| Ctrl+C, Ctrl+V   | Copy the selected notes. Paste them at the insert position (the yellow line: the last click). |
| Ctrl+D           | Put a copy of the selected notes after them.                  |
| Up, Down         | Move the selected notes one semitone up or down. With Shift: one octave. |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo. Each edit of the notes is one undo step.      |

### Automation

An automation lane changes one parameter of a track over time: the volume,
the pan, the mute, a send, a parameter of an effect device on the track, or a
parameter of the instrument. A parameter that changes the latency (the
lookahead of the compressor) has no automation.

Arrangement lanes (Arrangement view):

- Click "A" in a track header and select a parameter. The lane shows under
  the clips of the track. "✕" in the lane header removes the lane.
- Double-click a lane to add a point. Drag a point to move it. Double-click a
  point (or right-click it, "Delete point") to remove it. The positions snap
  to the grid of the view.
- Between two points, the value moves in a straight line. The mute and the
  stepped parameters (for example the filter type) hold each value until the
  next point.
- The lanes play while the track plays its arrangement. A session clip that
  plays on the track stops them, "Back to arrangement" starts them again.

Clip envelopes (clip editor of a slot):

- Select the parameter in the "Clip envelope" menu. A "●" marks the
  parameters with points. Edit the points as on an arrangement lane.
- The positions are from the clip start. The envelope repeats with each pass
  of a looped clip.
- While the clip plays, its envelopes replace the arrangement lanes of the track.

Override (as in Ableton Live):

- A manual change of a parameter with an arrangement lane (with the mouse,
  in the console or from a MIDI controller) turns that lane off. The lane is
  gray, with "off".
- "Re-enable automation" in the transport bar turns all these lanes on again.

Automation recording ("● Automation" in the transport bar):

1. Push "● Automation".
2. Play, and change a parameter: move a fader or a slider, or turn a MIDI
   controller that MIDI learn connects to the parameter.
3. The changes write points into the arrangement lane of the track. If a
   session clip plays on the track, they write into the clip envelope of its slot.
4. While you change a parameter, your value plays. 0.4 s after the last
   change, or when the transport stops, the lane plays again.

- The new points replace the old points between two changes. The curve
  before your first change stays.
- All changes of one control in a short time are one undo step.

### Session view

The Session view is a grid. The tracks are the columns, the scenes are the
rows. Each cell is a clip slot. The first column has the scene buttons. The
last row has a stop button (■) for each track.

| Control              | Function                                                     |
|----------------------|--------------------------------------------------------------|
| Launch grid          | The grid for launches and stops: None, 1/16, 1/8, 1/4, 1 bar, 2 bars, 4 bars. The default is 1 bar. |
| ■ Stop all clips     | Stop the session clips of all tracks at the next grid step.  |
| Back to arrangement  | Stop all session clips now and play the arrangement clips again. The button is on only when a track does not play its arrangement. |
| + Scene              | Add a scene at the bottom.                                   |
| Clip slot            | Press to launch the clip (see the launch modes). A press on an empty slot stops the track. On the armed MIDI track, a press on an empty slot records into it. |
| + Synth, + Sampler   | Add a MIDI track (see [MIDI](#midi)).                        |
| Right-click on a slot | The slot menu: launch mode, loop, "Load file…" and "Clear slot". |
| ▶ N Name (scene)     | Launch the clips of all tracks in this row. A track with an empty slot stops. Right-click: remove the scene. |
| ■ (last row)         | Stop the session clip of this track at the next grid step.   |

Colors and marks of a slot:

| Look                    | State                                          |
|-------------------------|------------------------------------------------|
| Gray, ▷                 | Stopped.                                       |
| Blinking yellow, ◌      | Queued: the clip starts at the next grid step. |
| Green, ▶                | Playing.                                       |
| Orange, ■               | Playing. The clip stops at the next grid step. |
| Red, ●                  | Recording.                                     |

Launch modes (the mark after the name: none, [G], [T] or [R]):

| Mode    | Press                         | Release                      |
|---------|-------------------------------|------------------------------|
| Trigger | Launch. A second press launches again from the start. | Nothing.   |
| Gate    | Launch.                       | Stop.                        |
| Toggle  | Launch, or stop if the clip plays. | Nothing.                |
| Repeat  | Launch, and launch again at each grid step while you hold the slot. | Stop. |

Rules:

- One session clip plays on each track at a time. A launch stops the clip
  that plays on the same track.
- A launch and a stop wait for the next grid step. They start exactly on the
  sample of the grid step, the same as the metronome click.
- When the transport is stopped, a launch starts the transport and the clip
  at once.
- A session clip takes the track from the arrangement: the arrangement clip
  of the track fades out. The track name becomes orange. "Back to
  arrangement" gives the track back.
- A stop of the transport stops all session clips and cancels the queued
  launches.
- A looped slot clip repeats until a stop. A slot clip that is not looped
  plays one time.
- Drop an audio file on a clip slot to load it into the slot (looped).
  Files dropped elsewhere make new tracks.

### Console commands

When Sounder starts, the transport is stopped at bar 1. The metronome is on.
The test tone is off. Type these commands in the console.

Transport:

| Command             | Function                                                   |
|---------------------|------------------------------------------------------------|
| `play`              | Start to play from the current position.                   |
| `stop`              | Stop. Type `stop` again to go to the start (bar 1).        |
| `goto <BAR>`        | Go to the start of a bar, for example `goto 5`.            |
| `pos`               | Show the position (bar.beat.tick), the tempo and the loop. |
| `tempo <BPM>`       | Set the tempo (20 to 999 BPM). The default is 120 BPM.     |
| `sig <N>/<D>`       | Set the time signature, for example `sig 6/8`.             |
| `loop <BAR> <BARS>` | Set the loop start and length in bars. This turns the loop on. |
| `loop on`, `loop off` | Turn the loop on or off.                                 |
| `metro on`, `metro off` | Turn the metronome on or off.                          |

Tracks:

| Command                   | Function                                                  |
|---------------------------|-----------------------------------------------------------|
| `load <PATH>`             | Load an audio file into a new track. The clip starts at bar 1. The path can have spaces. |
| `tracks`                  | Show the tracks: number, kind, arm state and number of clips. |
| `remove <TRACK>`          | Remove a track.                                           |

Timeline. `<CLIP>` is a clip ID like `c3` (`clips` shows them). `<POS>` is
`BAR`, `BAR.BEAT` or `BAR.BEAT.TICK`, for example `5` or `5.3`:

| Command                        | Function                                                 |
|--------------------------------|----------------------------------------------------------|
| `clips`                        | Show the timeline clips: ID, track, start, end, length and content. |
| `addclip <TRACK> <POS> <PATH>` | Load an audio file into a new clip on a track. The path can have spaces. |
| `move <CLIP> <POS> [TRACK]`    | Move a clip, also to another track.                      |
| `trim <CLIP> start\|end <POS>` | Move the start or the end of a clip.                     |
| `split <CLIP> <POS>`           | Split a clip in two.                                     |
| `dup <CLIP>`                   | Put a copy of a clip directly after it.                  |
| `copy <CLIP>`, `paste <TRACK> <POS>` | Copy a clip, and put the copy on a track.          |
| `delete <CLIP>`                | Remove a clip.                                           |
| `cliploop <CLIP> <BARS>`, `cliploop <CLIP> off` | Repeat the clip content for a number of bars, or play it one time. |
| `warp <CLIP> <BPM>`, `warp <CLIP> off` | Make an audio clip follow the tempo (BPM is the original tempo of the file), or not. |
| `undo`, `redo`                 | Undo the last edit, or do it again.                      |
| `rec on`, `rec off`            | Start or stop the arrangement recording.                 |

Session. `<SCENE>` is a scene number from 1:

| Command                          | Function                                                    |
|----------------------------------|-------------------------------------------------------------|
| `session`                        | Show the clip slots: `>` plays, `*` is queued, `x` stops at the next grid step, `.` is stopped, `-` is empty. |
| `launch <TRACK> <SCENE>`         | Press a clip slot. The launch mode of the slot gives the effect. |
| `release <TRACK> <SCENE>`        | Release a clip slot (stops gate and repeat slots).          |
| `scene <SCENE>`                  | Launch all clips of a scene.                                |
| `stopclip <TRACK>`, `stopclip all` | Stop the session clip of a track or of all tracks.        |
| `arrangement`                    | Stop all session clips and play the arrangement again.      |
| `quant <Q>`                      | Set the launch grid: `none`, `1/16`, `1/8`, `1/4`, `1`, `2` or `4` (bars). |
| `addscene [NAME]`                | Add a scene at the bottom.                                  |
| `loadslot <TRACK> <SCENE> <PATH>` | Load an audio file into a clip slot (looped). The path can have spaces. |
| `slotmode <TRACK> <SCENE> <MODE>` | Set the launch mode: `trigger`, `gate`, `toggle` or `repeat`. |
| `slotloop <TRACK> <SCENE> on\|off` | Repeat the slot clip until a stop, or play it one time.  |

Mixer. `<CHANNEL>` is a track number (`2`), a return track (`r1`) or `master`:

| Command                          | Function                                           |
|----------------------------------|----------------------------------------------------|
| `mixer`                          | Show all channels: volume, pan, mute, solo, sends and devices. |
| `meters`                         | Show the peak, RMS and peak hold of all channels. The command resets the peak hold. |
| `gain <CHANNEL> <GAIN>`          | Set the volume (0 to 4), or in dB (`gain 2 -6db`, at most +12 dB). |
| `pan <CHANNEL> <PAN>`            | Set the pan: -1 is left, 0 is center, 1 is right.  |
| `mute <CHANNEL> on`, `off`       | Mute or unmute a channel.                          |
| `solo <CHANNEL> on`, `off`       | Solo a track or a return track.                    |
| `addreturn [NAME]`               | Add a return track.                                |
| `removereturn <RETURN>`          | Remove a return track and all sends to it.         |
| `send <TRACK> <RETURN> <GAIN> [pre\|post]` | Set a send level. The default is post-fader. `send 1 r1 0` turns the send off. |

Effects. `<DEVICE>` is a device number such as `d3`. `<KIND>` is `eq`,
`compressor`, `delay`, `reverb`, `filter` or `utility`:

| Command                          | Function                                           |
|----------------------------------|----------------------------------------------------|
| `fx <CHANNEL>`                   | Show the device chain of a channel with all parameters and their numbers. |
| `addfx <CHANNEL> <KIND>`         | Add a device at the end of the chain.              |
| `removefx <DEVICE>`              | Remove a device.                                   |
| `movefx <DEVICE> <POSITION>`     | Move a device to a position in its chain (from 1). |
| `bypass <DEVICE> on`, `off`      | Turn the bypass of a device on or off.             |
| `fxparam <DEVICE> <N> <VALUE>`   | Set parameter N, for example `fxparam d2 1 -24`.   |
| `learnfx <DEVICE> <N>`           | Connect the next MIDI controller to parameter N.   |
| `plugins`                        | Show the found CLAP plugins with their numbers and the files that did not load. |
| `rescan`                         | Search the plugin folders again.                   |
| `addplugin <CHANNEL> <PLUGIN>`   | Add a plugin effect. PLUGIN is a number from `plugins` or a plugin ID. |
| `plugintrack <PLUGIN>`           | Add a MIDI track with a plugin instrument and arm it. |
| `window <DEVICE>`, `window <TRACK>` | Open the window of a plugin effect or of a plugin instrument. |

MIDI:

| Command                          | Function                                                  |
|----------------------------------|-----------------------------------------------------------|
| `miditrack synth\|sampler`       | Add a MIDI track with an instrument and arm it.           |
| `mididevices`                    | Show the MIDI input and output ports with their numbers.  |
| `midiin <N>\|off`                | Use MIDI input port N, or close the input.                |
| `midiout <N>\|off`               | Use MIDI output port N, or close the output.              |
| `arm <TRACK> on\|off`            | Arm a track for recording. A MIDI track takes the arm from the other MIDI tracks. |
| `sendout <TRACK> on\|off`        | Also send the notes of a track to the MIDI output.        |
| `note <PITCH> [VEL]`             | Start a note on the armed track, for example `note 60 100`. |
| `noteoff <PITCH>`                | End a note on the armed track.                            |
| `record <TRACK> <SCENE>`         | Record into an empty slot from the next grid step. `launch <TRACK> <SCENE>` ends the recording. |
| `recquant <Q>`                   | Set the record quantization: `none`, `1/16`, `1/8`, `1/4`, `1`, `2` or `4`. |
| `params <TRACK>`                 | Show the instrument parameters with their numbers and ranges. |
| `param <TRACK> <N> <VALUE>`      | Set instrument parameter N, for example `param 10 4 800` (cutoff 800 Hz). |
| `sample <TRACK> <PATH>`          | Load a sample into the sampler of a track.                |
| `totimeline <TRACK> <SCENE> <BAR> [TIMES]` | Copy the MIDI clip of a slot to the timeline.   |
| `learn <TRACK> <N>`, `learn off` | Connect the next MIDI controller to instrument parameter N, or stop the wait. |
| `learned`                        | Show the MIDI learn connections.                          |

Notes (CLIP is a timeline clip such as `c3`, or a slot `TRACK:SCENE` such as `10:2`.
POS is from the clip start: `1` is the clip start, `1.2` is its second beat):

| Command                              | Function                                         |
|--------------------------------------|--------------------------------------------------|
| `notes <CLIP>`                       | Show the notes of a MIDI clip with their numbers. |
| `addnote <CLIP> <POS> <TICKS> <PITCH> [VEL]` | Add a note. 960 ticks are one quarter note. |
| `delnote <CLIP> <N>`                 | Remove note N.                                   |
| `quantize <CLIP> <Q> [STRENGTH] [ends]` | Move the notes toward the grid Q. STRENGTH is 0 to 100 % (default 100). `ends` also moves the note ends. |

Automation (OWNER is a track such as `3`, or a slot `TRACK:SCENE` for clip envelopes.
TARGET is `volume`, `pan`, `mute`, `send:r1`, `d3:2` (device d3, parameter 2) or `inst:4`
(instrument parameter 4). POS is on the timeline for a track, from the clip start for a slot):

| Command                              | Function                                         |
|--------------------------------------|--------------------------------------------------|
| `auto <OWNER>`                       | Show the lanes and their points.                 |
| `autopoint <OWNER> <TARGET> <POS> <VALUE>` | Add a point. A gain can be in dB (`-6db`). The mute takes `on` or `off`. |
| `autodel <OWNER> <TARGET> <N>`       | Remove point N.                                  |
| `autoclear <OWNER> [TARGET]`         | Remove the points of one lane or of all lanes.   |
| `autorec on`, `autorec off`          | Turn the automation recording on or off.         |
| `reenable`                           | Turn on again the lanes that a manual change turned off. |

Test tone:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `freq <HZ>`    | Set the tone frequency (20 to 20000 Hz).                      |
| `vol <GAIN>`   | Set the tone volume (0 to 1), for example `vol 0.5`. `vol 0` turns the tone off. |
| `vol <DB>db`   | Set the tone volume in dB, for example `vol -12db`.           |

Project:

| Command                    | Function                                                  |
|----------------------------|-----------------------------------------------------------|
| `project`                  | Show the project file and tell if there are unsaved changes. |
| `save`, `save <PATH>`      | Save the project, or save it to a new file. The path can have spaces. |
| `open <PATH>`              | Open a project file.                                      |
| `new`                      | Start a new empty project.                                |
| `collect <PATH>`           | Copy all audio files into the `audio` folder next to PATH, then save to PATH. |
| `export [16\|24\|32f] [all\|loop] [tail=SECONDS] [stems] <PATH>` | Render to WAV. The defaults are 24-bit, all and a tail of 2 seconds. |
| `missing`                  | Show the files that the last load did not find.           |
| `relink <N> <PATH>`        | Use another file for missing file N.                      |
| `skip`                     | Forget the missing files. Their clips stay silent.        |
| `recover`, `discard`       | Open or delete the autosave after a crash.                |

`quit` with unsaved changes gives a warning. A second `quit` stops without a save.

Other:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `peak`         | Show the output peak and the lowest limiter gain since the last `peak` command. |
| `info`         | Show the output device, the stream format and the underruns.  |
| `devices`      | Show the output devices.                                      |
| `help`         | Show the list of commands.                                    |
| `quit`         | Stop Sounder. `Ctrl+D` also stops Sounder.                    |

### Transport behavior

- The metronome clicks on each beat. The first beat of a bar has a higher and
  louder click.
- The beat is the note value of the time signature denominator. In 6/8, the
  metronome clicks on each eighth note.
- A change of the tempo or the time signature does not change the position in
  ticks.
- If the position is after the loop end when you turn the loop on, the
  transport plays on and does not wrap.

### Mixer behavior

- Each track and each return track has a channel: volume, pan, mute and solo.
  The master track has volume, pan and mute.
- The pan is constant power. The center gives 0 dB on both sides. A hard pan
  gives +3 dB on one side and silence on the other side.
- A change of volume, pan, mute, solo or send level has a short ramp
  (5 ms to 20 ms). Thus a change has no click.
- A soloed track silences the tracks without solo. A soloed return track
  silences the return tracks without solo. A track solo does not silence the
  return tracks.
- A post-fader send takes the signal after volume, pan, mute and solo. A
  pre-fader send takes the signal before them. Thus a muted track still feeds
  its pre-fader sends.
- A limiter after the master track protects the output. No sample goes above
  -0.3 dBFS. The master meter shows the level before the limiter.
- The metronome and the test tone go directly to the limiter. The master
  volume does not change them.
- A device with latency (the compressor lookahead) delays its signal. The
  engine compensates on three levels: all tracks get the latency of the
  slowest track chain, all return tracks get the latency of the slowest
  return chain (the direct path of each track gets the same delay), and the
  master chain delays all signals. The clip players read ahead by the sum.
  Thus all tracks stay in time with the transport and the metronome.

### Audio files

- Sounder reads WAV, AIFF, FLAC, MP3, OGG Vorbis, AAC (M4A, MP4) and ALAC files.
- The import converts each file to the sample rate of the audio device. It
  keeps at most two channels.
- A file shorter than the stream threshold stays in memory.
- A longer file goes into a cache file. The disk thread streams it from there.
  A second load of the same file uses the cache file and is fast.
- A clip plays at the original speed of the file. A tempo change does not
  change the speed of the clip. Warp comes in a later version.
- A jump to a far position in a long file (`goto`) can give up to about 10 ms
  of silence. The `tracks` command shows the number of missed samples.
- If the sample rate of the device changes, Sounder loads the files again at
  the new rate. The clip positions do not change.

### Audio device changes

- If the output device stops, Sounder tries to open it again every 2 seconds.
- If you selected a device with `--device` and it is not available, Sounder
  uses the default device.
- If you did not select a device, Sounder follows the default device of the
  system. Sounder checks the default device every 2 seconds.
- After a device change, the transport continues at the same position with
  the same settings.

### Logs

The `RUST_LOG` environment variable sets the log level. The default level is
`info`.

```sh
RUST_LOG=debug cargo run
RUST_LOG=sounder_engine=trace cargo run
```

### Checks

Run these checks before each commit. The CI runs the same checks.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Architecture

### Threads

| Thread       | Task                                                        |
|--------------|-------------------------------------------------------------|
| Audio thread | Makes the output samples for each block. Real-time safe.    |
| UI thread    | Shows the interface. Owns and changes the project model.    |
| Disk thread  | Reads chunks of cache files into the stream caches.         |
| Import threads | Decode and convert audio files. One thread for each file. |
| Dialog thread  | Shows the file dialog. The dialog blocks, so it has its own thread. |
| MIDI input thread | The driver thread of `midir`. Adds a timestamp to each note and puts it into the MIDI input queue. Sends the controller messages (CC) to the UI thread. |
| MIDI output thread | Sends the note messages of the engine to the MIDI output device at their times. |
| Plugin scan thread | Searches the plugin folders. Starts one scan process for each new plugin file. |
| Scan processes | `sounder --clap-scan <FILE>`: loads one plugin file, writes its plugin list and stops. |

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
| `sounder-dsp`    | Built-in devices: instruments and effects.                    |
| `sounder-io`     | Audio driver, MIDI, file import, recording and WAV export.    |
| `sounder-plugin` | CLAP plugin host: plugin scan and catalog, plugin instances, the audio-thread processor. |
| `sounder-test-plugins` | Two CLAP test plugins for the tests and for a check by hand. |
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
- `sounder-ui` has the widgets (fader, pan slider, meters) and the display
  logic (scales, meter ballistics, text formats). It depends only on `egui`
  and `sounder-core`. It has no engine types.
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
- A stopped slot fades out in 4 ms and reads its content during the fade. A
  launch over a clip that plays gives a 4 ms crossfade.
- The arrangement clip of a track has a level ramp (4 ms): 0 while a session
  clip has the track, 1 after "back to arrangement".
- The engine sends `Status::Session(track, LaneStatus)` after each change
  and after each graph swap. The controller keeps the last state of each track.
- A graph swap keeps the session clips that play. The lane finds each slot
  by its audio data, so a new or removed scene does not stop a clip.

### MIDI in the engine

1. All notes for the engine (MIDI device, computer keyboard, console) go
   into one MIDI input queue. Each note has a time from the MIDI clock
   (nanoseconds from the program start). The threads share the producer of
   the queue behind a mutex. The audio thread reads the consumer without a lock.
2. At the start of a block, the engine moves the notes up to "now" into a
   schedule. It plays them one block later, at the same distances in time.
   Thus the timing in the block is exact to the sample and has no jitter.
   The cost is a fixed latency of one block.
3. The notes go to the armed MIDI tracks. A track that records also sends
   each note with its tick position to the UI thread (status queue).
4. The MIDI clip players (timeline and session) give note events at the
   first sample at or after each note tick. A jump, a stop or a loop wrap
   ends all notes, so no note hangs.
5. The note events of a frame go to the instrument. A track with "MIDI out"
   also sends them to the MIDI output queue, with the output time of the frame.
6. A graph swap moves the instrument (with its voices) to the new graph if
   the kind and the sample are the same. Then a structural change does not
   cut the sound. If a clip that played notes is gone, the instrument ends
   its notes.
7. The UI thread makes the clip of a recording from the recorded notes
   (`notes_from_recording`), quantizes it and puts it into the slot. The
   engine plays it from the recording end ("play slot from").

The instrument interface (`sounder_dsp::Instrument`) is small: note on, note
off, release all, set parameter, next frame. Phase 8 puts it into the
general device interface.

### Time model

- The engine counts time in samples.
- The musical time unit is the tick: 960 ticks for each quarter note.
- `TempoMap` (`sounder-core`) converts ticks to samples and samples to ticks.
  Now the map has one tempo. The API uses absolute positions, so tempo
  changes can come later without a change of the API.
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

### Devices

- `sounder_dsp::Device` is the interface of all devices: `process` (one
  stereo frame), `process_block` (a block, for benchmarks), `set_param`,
  `latency`, `set_tempo` and `reset`. `Instrument` adds note events to it.
- The engine processes one frame at a time, because the transport and the
  clip launches are exact to the sample. Thus the chains call `process`.
- The project model keeps each device as plain data (`DeviceModel`): ID,
  kind, parameter values and bypass. That is the saved state of a device.
- `sounder_engine::device_params` gives the parameter list of a device kind.
  The window and the console make their controls from this list.
- Run the benchmarks with `cargo bench -p sounder-dsp` (devices and the warp stretch).
- `Device::instance_key` identifies a plugin instance (0 for built-in
  devices). A graph swap moves a device to the new graph only if the keys
  are the same.

### Plugin host

The crate `sounder-plugin` uses `clack-host` (MIT or Apache-2.0).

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

Crash protection: the scan runs each new file in a child process. A
running plugin is in the Sounder process: a crash of a plugin during play
stops Sounder. The design for a full protection is in `dev_plan.md` (phase 12
notes): a plugin host process with shared-memory audio.

### Audio clips

- A track has a list of timeline clips (`TimelineClip` in `sounder-model`).
  The render graph has one clip player for each audio clip and one MIDI
  player for each MIDI clip. A graph swap keeps the play state of each clip
  by its clip ID.
- A clip is a part of an audio source at a position on the timeline in ticks.
  The source is a buffer in memory or a stream cache. A looped clip can start
  inside its content (`loop_offset`), for example after a split.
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
- `Command::TrackNote` plays a note on the instrument of one track: the
  piano roll uses it to play the notes that the user clicks.

### Warp

- The time-stretch (`sounder_dsp::stretch`) is WSOLA: frames of 40 ms with 50%
  overlap. Near each nominal input position (±10 ms), it uses the input frame
  that matches the previous frame best (cross-correlation). It keeps the pitch.
- The stretch runs in a worker thread, never in the audio thread. The result
  is a new buffer for the current tempo (`Stretched`). The engine plays it as a
  normal clip. The frame values of the clip settings change by the factor
  original tempo / project tempo.

### Audio recording

- `sounder_io::record::AudioRecorder` opens the input device. The input
  callback copies the samples into a lock-free ring buffer (10 s). A writer
  thread writes the WAV file.
- The input callback gives the capture time of the first frame on the engine
  clock (`MidiClock`). Each block status gives the block time, the position
  at the block start and the samples per tick. The output stream gives its
  latency. From these values, the controller finds the tick that was audible
  at the capture time.
- The recorded file then goes through the normal import (sample rate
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

- `sounder-model/src/project_file.rs` has the file data: `ProjectFile`. The
  plain model types (channels, devices, automation, notes, clip settings) use
  `serde` directly. Tracks, clips, slots and instruments have file types,
  because the model keeps audio data there and the file keeps a path.
- A load (`ProjectFile::into_project`) gives clips with placeholder audio: an
  empty buffer that plays silence. The controller imports each file one time
  (`ImportKind::Open`) and puts the audio into all clips and slots of the
  file. The frame values change by the rate ratio if the device sample rate
  is not the rate in the file.
- Unsaved changes: the controller compares the file text of the current
  project with the text of the last save (at most every 500 ms). Thus each
  change of the model counts, without change flags.
- `migrate` in `project_file.rs` is the place for the conversion of older
  format versions.

### Offline render and export

1. `project_io::memory_project` makes a copy of the project with all
   arrangement audio in memory at the export sample rate. Streamed files,
   missing files and other sample rates load again. Warped clips get the
   time-stretch for the tempo.
2. `sounder_engine::render` makes its own engine and render graph, plays from
   the range start, stops the transport at the exact range end and renders
   the tail. A block never crosses the range end.
3. `sounder_io::export::WavExport` writes the WAV file into a temporary file
   and renames it at the end. An export that stops early leaves no file.
4. In the window and the console, the export runs in a worker thread. The
   status bar shows the progress. The headless export (`--export`) runs in
   the main thread without an audio device.

### Real-time safety check

In debug builds, the audio callback runs inside `assert_no_alloc`. If the
callback allocates or frees memory, the program stops at once. Thus each
real-time error shows during development. Release builds do not have this
check.

The test `crates/sounder-engine/tests/realtime_safety.rs` does the same check
for the engine without an audio device.

## Project structure

| Path                  | Contents                                      |
|-----------------------|-----------------------------------------------|
| `src/main.rs`         | Start of the program and log setup            |
| `src/cli.rs`          | Command line flags                            |
| `src/controller/`     | Controller: project, engine handle, audio device changes (`mod.rs`), MIDI tracks, recording and MIDI learn (`midi.rs`), effect devices (`devices.rs`), timeline edits, undo, warp and arrangement recording (`timeline.rs`), note edits, automation lanes, override and automation recording (`automation.rs`), save, open, collect, relink, autosave, recovery and export (`project.rs`) |
| `src/midi_io.rs`      | MIDI input queue, MIDI ports and the MIDI output thread |
| `src/gui/`            | Window: transport bar, Session view, Arrangement view (`arrangement.rs`) with automation lanes, clip editor (`clip_editor.rs`: piano roll, velocity lane, clip envelopes), automation lane editor (`envelope.rs`), mixer, device panel (instrument and effects), MIDI window, computer keyboard, File menu and project windows (`file.rs`), status bar, actions |
| `src/console.rs`      | Console command parser                        |
| `src/console_app.rs`  | Console mode: command loop and output         |
| `src/importer.rs`     | Background import of files and the disk thread |
| `src/project_io.rs`   | Data folder, autosave paths, recent projects, collect, memory copy of a project, export of the mix and the stems |
| `src/demo.rs`         | Finds the demo folder                         |
| `demo/`               | The demo project (`demo.sounder`), its audio files (CC0) and their sources (`SOURCES.md`) |
| `src/views.rs`        | Console views: position, tracks, session, mixer, meters |
| `src/controller/plugins.rs` | Plugin scan, plugin devices and instruments, plugin windows and callbacks |
| `crates/`             | Library crates of the workspace               |
| `crates/sounder-test-plugins/` | CLAP test plugins (gain effect, sine instrument) |
| `.github/workflows/`  | CI configuration                              |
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
| Effect     | A device that changes a signal: EQ, compressor, delay, reverb, filter or utility. |
| Bypass     | The state of a device that is off: the signal goes around it.           |
| Lookahead  | The delay of the compressor audio, so the gain falls before a peak arrives. |
| MIDI track | A track with an instrument. MIDI clips give notes to the instrument.    |
| Instrument | A device that makes sound from notes: the synth or the sampler.         |
| Arm        | The state of a track that records: a MIDI track gets the MIDI input, an audio track gets the audio input. |
| Note       | A MIDI note in a clip: start, length, pitch and velocity.               |
| MIDI learn | A connection from a MIDI controller (CC) to a parameter.               |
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
| Plugin     | An external device in a `.clap` file. A device or an instrument can be a plugin. |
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

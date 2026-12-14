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
cargo run --release -- drums.wav bass.flac       # the window with two files
cargo run --release -- --console                 # text commands in the console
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
| `<FILE>...`            | Load these audio files into new tracks at the start. Without files, Sounder loads the demo project. |
| `--no-demo`            | Start with an empty project. |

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
- Three scenes in the Session view: "Intro", "Groove" and "Full". The clip
  slots have the same files as the arrangement. Loops repeat until a stop,
  vocals play one time.

Push Play (or the space bar) to hear the arrangement. Click a scene button
(for example "▶ 2 Groove") to launch the clips of a scene at the next bar. The tracks show "Loading..." until
their files are ready.

- The demo files are in `demo/audio`. `demo/SOURCES.md` gives the origin
  and the license of each file. All files are CC0 (public domain).
- Sounder looks for the `demo` folder next to the program, two folders up
  from the program (for `target/release`) and in the source tree.
- The demo is defined in `src/demo.rs`. A project file format comes in phase 11.
- All loops are whole bars at 120 BPM, because clips play at their original
  speed. If you change the tempo, the loops do not follow it.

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

### Window

The window has three parts:

1. The transport bar at the top.
2. The view in the middle. "Session" and "Mixer" at the top of the view (or
   the Tab key) select it:
   - The Session view: a grid of clip slots. See "Session view" below.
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
| Bar           | The bar where the clip starts.                                    |
| Loop, bars    | Repeat the clip content for a number of bars.                     |
| Info line     | The clip length and the storage: memory or disk. For a disk stream, the number of missed samples. |
| r1, r2 ...    | The send level to each return track in dB. "pre" makes the send pre-fader. Double-click: off. |
| Pan           | The pan position. Double-click: center. Type `L50`, `C` or `R25`. |
| M, S          | Mute and solo.                                                    |
| Fader         | The volume from -inf to +12 dB. Double-click: 0 dB.               |
| Meter         | Left and right levels. The bar is RMS, the colored line is the peak, the white line is the peak hold. The gray line is 0 dB. |

The master strip also has the limiter gain reduction (orange bar).

Other actions:

- Drag audio files from a file manager onto the window to load them.
- Press Space to play or stop (when no text field has the focus).
- Click "Messages" in the status bar to see all messages. Errors are red.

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
| `tracks`                  | Show the tracks: number, file, clip start, length and storage. |
| `remove <TRACK>`          | Remove a track.                                           |
| `move <TRACK> <BAR>`      | Move the clip of a track to the start of a bar.           |
| `cliploop <TRACK> <BARS>` | Repeat the clip content for a number of bars.             |
| `cliploop <TRACK> off`    | Play the clip content one time.                           |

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

MIDI:

| Command                          | Function                                                  |
|----------------------------------|-----------------------------------------------------------|
| `miditrack synth\|sampler`       | Add a MIDI track with an instrument and arm it.           |
| `mididevices`                    | Show the MIDI input and output ports with their numbers.  |
| `midiin <N>\|off`                | Use MIDI input port N, or close the input.                |
| `midiout <N>\|off`               | Use MIDI output port N, or close the output.              |
| `arm <TRACK> on\|off`            | Arm a MIDI track.                                         |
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

Test tone:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `freq <HZ>`    | Set the tone frequency (20 to 20000 Hz).                      |
| `vol <GAIN>`   | Set the tone volume (0 to 1), for example `vol 0.5`. `vol 0` turns the tone off. |
| `vol <DB>db`   | Set the tone volume in dB, for example `vol -12db`.           |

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
| `sounder-model`  | Project model: tracks, clips, devices, automation.            |
| `sounder-engine` | Real-time engine: render graph, transport, playback, mixer.   |
| `sounder-dsp`    | Built-in devices: instruments and effects.                    |
| `sounder-io`     | Audio driver, MIDI and file I/O.                              |
| `sounder-plugin` | Plugin host. CLAP is the first format.                        |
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
- Run the benchmarks with `cargo bench -p sounder-dsp`.

### Audio clips

- A track has one clip player and a mixer channel.
- A clip is a part of an audio source at a position on the timeline in ticks.
  The source is a buffer in memory or a stream cache.
- The player follows the transport. When the position jumps (play, locate,
  loop wrap), the player fades out the old position and fades in the new
  position in 4 ms. When the transport stops, the player fades out in 4 ms.
  Thus there are no clicks.
- Each clip has a short fade at its start and at its end (4 ms).
- The engine mixes all tracks in stereo. A mono clip plays on both sides.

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
| `src/controller/`     | Controller: project, engine handle, audio device changes (`mod.rs`), MIDI tracks, recording and MIDI learn (`midi.rs`), effect devices (`devices.rs`) |
| `src/midi_io.rs`      | MIDI input queue, MIDI ports and the MIDI output thread |
| `src/gui/`            | Window: transport bar, Session view, mixer, device panel (instrument and effects), MIDI window, computer keyboard, status bar, actions |
| `src/console.rs`      | Console command parser                        |
| `src/console_app.rs`  | Console mode: command loop and output         |
| `src/importer.rs`     | Background import of files and the disk thread |
| `src/demo.rs`         | The demo project: tracks, clip positions, mixer settings |
| `demo/`               | Demo audio files (CC0) and their sources (`SOURCES.md`) |
| `src/views.rs`        | Console views: position, tracks, session, mixer, meters |
| `crates/`             | Library crates of the workspace               |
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
| Device     | A unit that changes or makes a signal: an instrument or an effect.      |
| Track      | A line of clips with one device chain and one mixer channel.            |
| Scene      | A row in the Session view. A scene starts one clip on each track.       |
| Clip slot  | A cell of the Session view. It can hold a clip that the user launches.  |
| Launch grid | The note value or bar count that launches and stops wait for (launch quantization). |
| Launch mode | What a press and a release of a clip slot do: trigger, gate, toggle or repeat. |
| Arrangement clip | The clip of a track on the timeline.                              |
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
| Arm        | The state of the MIDI track that gets the MIDI input and records.        |
| Note       | A MIDI note in a clip: start, length, pitch and velocity.               |
| MIDI learn | A connection from a MIDI controller (CC) to a parameter.               |
| Record quantization | The grid for the note starts of a recording.                   |
| UI thread  | The thread that shows the interface and reads user input.               |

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

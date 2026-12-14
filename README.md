# Sounder

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
The model for the workflow is Ableton Live: a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer.

> **Status:** early development. The application plays a test tone. You
> control it with text commands in the console.

## Goals

- Play audio clips and MIDI clips in time with a global tempo.
- Start and stop clips in a grid (Session view).
- Record and edit clips on a timeline (Arrangement view).
- Send each track through a chain of devices (instruments and effects).
- Mix the tracks to one master output.
- Keep the audio thread real-time safe: no memory allocation, no locks and no
  file access in the audio callback.

## Requirements

- Rust 1.85 or later (edition 2024).
- Linux: ALSA development files. On Debian or Ubuntu, install them with
  `sudo apt install libasound2-dev`.
- Optional: JACK or PipeWire for low latency.

## Build and run

```sh
cargo build --release
cargo run --release
```

## Usage

### Command line flags

| Flag                   | Function                                                   |
|------------------------|------------------------------------------------------------|
| `--list-devices`       | Show the output devices and stop. `*` marks the default device. |
| `--device <ID>`        | Use the output device with this ID, for example `alsa:default`. |
| `--block-size <FRAMES>`| Set the block size (16 to 8192 frames). Without this flag, the driver selects the size. |

Example:

```sh
cargo run --release -- --list-devices
cargo run --release -- --device alsa:default --block-size 128
```

### Console commands

When Sounder starts, it plays a test tone of 440 Hz. Type these commands in
the console:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `freq <HZ>`    | Set the tone frequency (20 to 20000 Hz).                      |
| `vol <GAIN>`   | Set the volume (0 to 1), for example `vol 0.5`.               |
| `vol <DB>db`   | Set the volume in dB, for example `vol -12db`.                |
| `peak`         | Show the peak level since the last `peak` command.            |
| `info`         | Show the output device, the stream format and the underruns.  |
| `devices`      | Show the output devices.                                      |
| `help`         | Show the list of commands.                                    |
| `quit`         | Stop Sounder. `Ctrl+D` also stops Sounder.                    |

### Audio device changes

- If the output device stops, Sounder tries to open it again every 2 seconds.
- If you selected a device with `--device` and it is not available, Sounder
  uses the default device.
- If you did not select a device, Sounder follows the default device of the
  system. Sounder checks the default device every 2 seconds.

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
| Disk thread  | Reads audio files. Streams long files to the engine.        |
| MIDI thread  | Receives MIDI events and adds a timestamp to each event.    |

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
| `src/console.rs`      | Console commands (temporary user interface)   |
| `src/app.rs`          | Control loop and audio device changes         |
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
| Transport  | The global play position, tempo and time signature.                     |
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

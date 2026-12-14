# Sounder

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
The model for the workflow is Ableton Live: a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer.

> **Status:** early development. The application does not make sound yet.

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

## Project structure

| Path                  | Contents                                      |
|-----------------------|-----------------------------------------------|
| `src/`                | Source code of the `sounder` application      |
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

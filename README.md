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

## Project structure

| Path       | Contents                       |
|------------|--------------------------------|
| `src/`     | Source code of the application |
| `README.md`| This file                      |

This section grows with the code.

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
- Send data between the UI thread and the audio thread through lock-free
  queues.

## License

Not selected yet.

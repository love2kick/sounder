# Sounder

## About the project

Sounder is a hobby project. Its goal is a digital audio workstation (DAW) for
beginner sound engineers, for performers and for all people who want to learn
to work with sound.

- **It does not replace a professional DAW.** For professional work, use a
  professional program.
- **It is free for noncommercial use only.** Commercial use needs a separate
  agreement with a royalty. See [License](#license).

## Overview

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
The model for the workflow is Ableton Live: a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer. You control
Sounder in a window, with text commands in a console, or with an AI agent
through the Model Context Protocol (MCP).

> **Status:** all phases of the development plan are complete on Linux. The
> macOS and Windows builds are not tested.

## Key features

- Session view with clips and scenes, Arrangement view with a timeline.
- MIDI and audio clips, recording, a piano roll, a step sequencer and warp
  (time-stretch).
- Built-in instruments: Synth v2, a sampler, a drum machine with kits, and
  five Sounder synths (Sketch, Mono, Supernova, FM6, Workstation). Sounder
  Patch is a modular patch system.
- Built-in effects (EQ, dynamics, distortion, filters, delays, reverbs, a
  vocoder), MIDI effects, modulators and racks.
- CLAP and VST3 plugin host.
- Mixer with sends, return tracks, groups, side-chains and automation.
- Export to WAV, FLAC and MP3, also as stems.
- MCP server for AI agents, with an analysis of the sound for agents that
  cannot hear.
- A real-time safe audio thread: no allocation, no lock and no file access.

The full list is in [docs/features.md](docs/features.md).

## Requirements

- Rust 1.95 or later (edition 2024). The window library `egui` 0.38 needs 1.95.
- An x86-64 build needs a CPU with SSE4.2 (level `x86-64-v2`, about 2009 or
  later). On an older CPU the program stops at the start with a message.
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

The five Sounder synths are part of the program. After `cargo run` they are
in the browser under "Instruments → Sounder synths". No extra build step is
necessary.

At the first start, the window opens the demo project. Press Space to play.
Press F1 for the keyboard shortcuts. More first steps are in
[docs/features.md](docs/features.md#quick-tour).

The release package (`scripts/package.sh`) and the synth plugin files for
other hosts are in [docs/development.md](docs/development.md).

## Demo songs

| Project | Style | Notes |
|---------|-------|-------|
| [`demo/demo.sounder`](demo/demo.sounder) | The start project of the window | The sources and licenses of the demo sounds are in [`demo/SOURCES.md`](demo/SOURCES.md). |
| [`demo/tbm/tbm_v3.sounder`](demo/tbm/tbm_v3.sounder) | "Dead Signal": industrial techno, 140 BPM | An AI agent made it through MCP with [`demo/tbm/build_v3.py`](demo/tbm/build_v3.py). Notes: [`demo/tbm/NOTES_v3.md`](demo/tbm/NOTES_v3.md). |
| [`demo/jcore/neon_sakura_overdrive.sounder`](demo/jcore/neon_sakura_overdrive.sounder) | "Neon Sakura Overdrive": J-Core, 180 BPM | An AI agent made it through MCP with [`demo/jcore/build_jcore.py`](demo/jcore/build_jcore.py). Notes: [`demo/jcore/NOTES.md`](demo/jcore/NOTES.md). |

Open a demo song in the window, or export it:

```sh
cargo run --release -- demo/jcore/neon_sakura_overdrive.sounder --export neon.mp3
```

## AI agents and MCP

AI agents (for example Claude Code) use Sounder through MCP. Start
`sounder --mcp` (no window, standard input and output), or turn on Settings →
Agents → "Allow MCP connections" in the window (HTTP on `127.0.0.1` with a
token). The agent makes tracks, writes notes, programs the synths, mixes,
renders and reads an analysis of the sound.

- How to connect an agent: [user guide, section 17](docs/user-guide.md#17-use-sounder-with-an-ai-agent).
- The skill for agents that make music with Sounder:
  [`.claude/skills/sounder/SKILL.md`](.claude/skills/sounder/SKILL.md).
- How the server works inside: [docs/mcp.md](docs/mcp.md).

## Documentation

| File | Contents |
|------|----------|
| [docs/user-guide.md](docs/user-guide.md) | The user guide: the window, the views, recording, effects and plugins, automation, projects and export, settings, keyboard shortcuts, the console commands, the agents and troubleshooting. |
| [docs/features.md](docs/features.md) | The functions in short, and a quick tour. |
| [docs/manual-tests.md](docs/manual-tests.md) | The tests that need a person (mouse, listening, audio and MIDI hardware, third-party plugins, AI agents, release packages). Each test has a result line and tells which steps the window tests do. |
| [docs/architecture.md](docs/architecture.md) | How Sounder works inside: threads, data flow, crates, engine, devices, plugin host, project files, export, project structure. |
| [docs/mcp.md](docs/mcp.md) | The MCP server for agents: modes, envelope, analysis tools, safety. |
| [docs/development.md](docs/development.md) | Synth plugins, release package, checks, build profiles, window screenshots. |
| [docs/terms.md](docs/terms.md) | The terms of the documentation. |
| [AGENTS.md](AGENTS.md) | The development rules and the commands for developers and coding agents. |

## Contributing

Read [AGENTS.md](AGENTS.md) before a change. It has the development rules,
the workspace layout and the checks. Run the checks before each commit:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

Sounder has the [PolyForm Noncommercial License 1.0.0](LICENSE.md).

- **Noncommercial use is free.** You can use, change and share Sounder for
  personal use, study, hobby projects and research. Schools and charities can
  use it too. Give the license text with each copy.
- **Commercial use needs an agreement with a royalty.** This includes the sale
  of music that you make with Sounder, the sale of Sounder or its parts, and
  paid products and services that use it. Write to the author before you
  start: [odvnagual@gmail.com](mailto:odvnagual@gmail.com).

This text is a summary. The terms in [LICENSE.md](LICENSE.md) apply. The
source code is public, but this is not an open source license, because it
limits commercial use. The libraries and the demo sounds keep their own licenses
(for the sounds, see [`demo/SOURCES.md`](demo/SOURCES.md)).

## Donations

Sounder is free, and donations are welcome. A donation is not a payment for a
commercial license.

| Currency | Network | Address |
|----------|---------|---------|
| BTC | Bitcoin | `<BTC_ADDRESS>` |
| USDT | TRON (TRC-20) | `<USDT_TRC20_ADDRESS>` |
| USDT | Ethereum (ERC-20) | `<USDT_ERC20_ADDRESS>` |
| TON | TON | `<TON_ADDRESS>` |

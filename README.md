# Sounder

<img src="assets/icon/sounder.svg" alt="The Sounder icon: the letter S from five clips" width="96">

## About the project

Sounder is a hobby project, 100% vibe coded. Its goal is a digital audio workstation (DAW) for
beginner sound engineers, for performers and for all people who want to learn
to work with sound.

- **It does not replace a professional DAW.** For professional work, use a
  professional program.
- **It is free for noncommercial use only.** See [License](#license).

*If you find any issues or have any feature requests please file a [bug report](https://github.com/love2kick/sounder/issues/new/choose).* Thank you!

## Overview

Sounder is an audio sequencer and digital audio workstation (DAW) in Rust.
Existing professional tools inspired it. It has a Session view with clips, an
Arrangement view with a timeline, tracks, devices and a mixer. You control
Sounder in a window, with text commands in a console, or with an AI agent
through the Model Context Protocol (MCP).

> **Status:** beta. Linux is the main platform. Windows works, but expect some bugs. On macOS, VST3
> plugins and plugin windows are new: one person tested them with real plugins on Apple silicon.
> See the [known issues](docs/release-notes/0.7.1.md#known-issues) of version 0.7.1.

![The Sounder window: the Arrangement view of a song that plays, with the track list, the clips and the devices](docs/images/readme-main.png)

*The demo song "Neon Sakura Overdrive" plays in the Arrangement view.*

**Download:** the packages for Linux, macOS and Windows are on the page
[Releases](https://github.com/love2kick/sounder/releases). On Linux, extract the package and run
`scripts/install-desktop.sh` in its folder: the script installs Sounder for your user account and
adds it to the application menu. The details for all systems are in the
[user guide, section 1](docs/user-guide.md#1-install). You can also [build Sounder](#build-and-run) from the
source code.

**Network:** Sounder sends no data about you. If you say yes at the first start, it asks GitHub at most one time each
day for the number of the latest version ([user guide](docs/user-guide.md#check-for-a-new-version)).

## Key features

- Session view with clips and scenes, Arrangement view with a timeline.
- MIDI and audio clips, recording, a piano roll, a step sequencer and warp
  (time-stretch).
- Built-in instruments: Synth v2, a sampler, a drum machine with kits, and
  six Sounder synths (Sketch, Mono, MDRC, Supernova, FM6, Workstation).
  Sounder Patch is a modular patch system.
- Built-in effects (EQ, dynamics, distortion, filters, delays, reverbs, a
  vocoder), MIDI effects, modulators and racks.
- CLAP and VST3 plugin host.
- Mixer with sends, return tracks, groups, side-chains and automation.
- Export to WAV, FLAC and MP3, also as stems.
- MCP server for AI agents, with an analysis of the sound for agents that
  cannot hear.
- A real-time safe audio thread: no allocation, no lock and no file access.

![Sounder with the separate window of a VST3 plugin in front of the Arrangement view](docs/images/readme-plugin-window.png)

*A VST3 plugin, here Glitch2, shows its own window while the song plays. Sounder contains no
plugins of other makers: install them yourself.*

| ![The panel of the Supernova synth](docs/images/features-supernova.png) | ![The Mixer view with channel strips](docs/images/features-mixer.png) |
|---|---|
| *Supernova, one of the six Sounder synths.* | *The Mixer view with the meters of the song.* |

The full list, with pictures, is in [docs/features.md](docs/features.md).

## Build requirements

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
git clone https://github.com/love2kick/sounder.git
cd sounder
cargo build --release
cargo run --release                              # the window with the last project (first start: the demo)
cargo run --release -- --no-demo                 # the window without the last project and the demo
cargo run --release -- song.sounder              # the window with a project file
cargo run --release -- drums.wav bass.flac       # the window with two files
cargo run --release -- --console                 # text commands in the console
cargo run --release -- song.sounder --export mix.wav   # render to WAV and stop, no audio device
```

The six Sounder synths are part of the program. After `cargo run` they are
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
| [`demo/synthwave/cartridge_sunset.sounder`](demo/synthwave/cartridge_sunset.sounder) | "Cartridge Sunset": synthwave with a chiptune part, 108 BPM | An AI agent made it through MCP with [`demo/synthwave/build.py`](demo/synthwave/build.py). Notes: [`demo/synthwave/NOTES.md`](demo/synthwave/NOTES.md). |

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
| [docs/features.md](docs/features.md) | The functions in short with pictures, and a quick tour. |
| [docs/architecture.md](docs/architecture.md) | How Sounder works inside: threads, data flow, crates, engine, devices, plugin host, project files, export, project structure. |
| [docs/mcp.md](docs/mcp.md) | The MCP server for agents: modes, envelope, analysis tools, safety. |
| [docs/development.md](docs/development.md) | Synth plugins, release package, checks, build profiles, window screenshots. |
| [docs/terms.md](docs/terms.md) | The terms of the documentation. |
| [AGENTS.md](AGENTS.md) | The development rules and the commands for developers and coding agents. |

## Contributing

Report bugs and request features on the page
[Issues](https://github.com/love2kick/sounder/issues). For a bug, give the version of Sounder, your system and
the steps that show the problem.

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
limits commercial use. The libraries and the demo sounds keep their own licenses:
`THIRD_PARTY_LICENSES.txt` in each package has them (for the sounds, see
[`demo/SOURCES.md`](demo/SOURCES.md)).

## Donations

Sounder is free, and donations are welcome. A donation is not a payment for a
commercial license.

| Currency | Network | Address |
|----------|---------|---------|
| BTC | Bitcoin | `bc1q5h0slxlsvdjxk7rtq4fme0cgn58l2kxec2jceg` |
| USDT | TRON (TRC-20) | `TYP7VY1r4msdWEMGnh9ofGxc5xZiSvVc3o` |
| USDT | Ethereum (ERC-20) | `0xdbAC62baa771BfAD94e4e50Cd7097094d0Dde856` |
| TON | TON | `UQC3Ly7fWSH_vWCVell3wKyaJWdy16NlBTIciiOzWj3X9OE7` |

# Sounder features

This file lists the functions of Sounder in short. The user guide
([user-guide.md](user-guide.md)) tells how to use each function. The
architecture ([architecture.md](architecture.md)) tells how each function
works inside.

## Goals

- Play audio clips and MIDI clips in time with a global tempo.
- Start and stop clips in a grid (Session view). The grid plays without the arrangement.
- Record and edit clips on a timeline (Arrangement view).
- Send each track through a chain of devices (instruments and effects).
- Mix the tracks to one master output.
- Keep the audio thread real-time safe: no memory allocation, no locks and no
  file access in the audio callback.

## Functions

- **Session view**: a grid of clip slots and scenes. Launch modes, launch
  grids, follow actions, legato, scene tempo and time signature. Each line has a length:
  new clips get it, and a recording ends by itself and loops. The lines play in order with their
  repeats, and one click makes the song from them. A section of the song can become a line again.
- **Arrangement view**: a timeline with clips, time selection, split, trim,
  ripple edits, locators, a section bar for the song form, tempo points, loop, scrub and an overview strip.
  Arrangement recording of the audio input and of the session clips.
- **Clip editor**: a piano roll with note tools, transformations and
  generators, a step view for drum clips with velocity, pitch, pan and decay for
  each step, clip envelopes, warp markers and
  audio edits.
- **Instruments**: Synth v2, the classic synth, the sampler with zones, the
  drum machine with a step sequencer, kits and pads that light for each clip, the external instrument, and
  six Sounder synths (Sketch, Mono, MDRC, Supernova, FM6, Workstation) with the
  Mod kit and pictures with handles for envelopes and filters. Sounder Patch is a modular patch system for instruments and
  effects, with a graph that zooms.
- **Effects**: EQ with up to 8 points on a picture, compressor and glue compressor with a transfer curve and a level history (peak or RMS, auto release, side-chain filter), multiband compressor with its bands over the spectrum (compression down and up, times and solo for each band),
  limiter with its cut peaks and the loudness, gate with its state over the time and a side-chain filter, clipper with a transfer curve, saturator with 7 curves and one that you draw (tone before and after, DC filter), overdrive,
  distortion with up to 4 bands on a picture (each with a gate, dynamics and feedback) and 2x or 4x oversampling, redux with a picture of its steps (two cuts, dither), filter and auto filter with the live movement on pictures (12 or 24 dB, combs, vowels, drive), auto pan and tremolo
  with a shape that you draw, chorus and ensemble with up to 8 voices on a picture, phaser and flanger with the moving notches on a picture, delay with a picture of its repeats (two times, tape drive, diffusion, reverse, freeze), grain delay with up to 8 grains that play on a picture (random pitch, reverse, stereo spread), filter delay with three lines on a time grid (four filter types each),
  beat repeat with its repeats on a picture (chance, variation, triplets, hold, a filter), time shaper with a time curve and a volume curve that you draw over the sound of the last bars, reverb with five types on two pictures (decay time, damping, ducking, freeze), convolution reverb with a picture of the impulse (start, length, fades, stretch, tone), vocoder with up to 32 bands that you draw (formant shift, consonants, gate, freeze, spread), spectrum analyzer with averages, hold, tilt and a spectrogram, tuner with large letters, a history and a mute,
  loudness meter with its history and a target, and utility with a stereo picture (mid and side, polarity, mono bass). MIDI effects with live pictures of the notes that go in and come out: arpeggiator with a pattern of 16 steps that you draw (velocity, transpose, ties, hold), chord with 5 voices and a strum, scale with your own keys, note length, velocity curve, random pitch. Modulators with live pictures: LFO with a shape that you draw, envelope follower with its input and output,
  32 steps that you draw with one drag, random values with a range; notes can start them again.
- **Racks**: audio effect racks, MIDI effect racks, instrument racks (with synths, Sounder Patches, samplers and plugins) and drum
  pad chains, with macros.
- **Mixer**: channel strips with a width that you set, or all channels in
  view, each with its effects, sends, meter and held peak; volume, pan, mute, solo, sends, return tracks,
  group tracks with a frame in each view (drag a track into a group or out of it),
  side-chains, track delay, crossfader, freeze, flatten and bounce, also of a
  time range in place.
- **Automation**: automation lanes (a search finds each parameter, each knob can add its lane, a click on a lane shows its knob, the lanes of a track fold), shapes, scale and stretch of points,
  automation recording, clip envelopes.
- **Plugins**: CLAP and VST3 plugins with presets. Both show their own
  windows (Linux with X11, Windows). A plugin can run in a process of its own, so its crash does not stop Sounder.
- **Audio**: import of WAV, FLAC, MP3, AAC, AIFF and ALAC files, warp
  (time-stretch) with modes, streaming of long files from disk, audio
  recording with takes.
- **MIDI**: MIDI input and output, a new keyboard connects by itself, MIDI learn, computer key mappings, MIDI
  clock, MIDI file import and export, Mackie Control and Launchpad control
  surfaces.
- **Projects**: project files with versions and migration, autosave and
  recovery, an archive of versions (at each save and close, while you work, before large steps),
  templates, track presets, collect, a packed project (one file with the project and its audio) to send to other people.
- **Export**: WAV, FLAC and MP3, with dither, bar ranges, stems, session
  clips and a loudness target with a true peak limit. An offline render with the worker pool.
- **Window**: three themes (Dark, Light, High contrast), lines that move with
  the music (pulse, breathing or strobe), interface size, a
  browser with search and preview, an info view, an undo history, a command
  palette.
- **Console**: all functions as text commands (`sounder --console`).
- **AI agents**: an MCP server with tools for each function and an analysis
  of the sound for agents that cannot hear (see [mcp.md](mcp.md)).
- **Real time**: no allocation, no lock and no file access on the audio
  thread. A worker pool for the tracks. A warning with fixes when the engine
  is overloaded.

## Pictures

All pictures show Sounder with its demo songs. The analysis pictures for agents are in
[mcp.md](mcp.md#what-the-agent-gets).

### Views and clips

| ![The Session view with clips in a grid](images/features-session.png) | ![The Arrangement view with clips on a timeline](images/features-arrangement.png) |
|---|---|
| *The Session view: clips, scenes and the playing line.* | *The Arrangement view: the section bar, the clips and the playhead.* |

| ![A MIDI clip in the piano roll](images/features-piano-roll.png) | ![A drum clip in the step view](images/features-step-view.png) |
|---|---|
| *The piano roll with the notes and their velocity.* | *The step view of a drum clip, with the velocity of each step.* |

| ![Automation lanes under a track](images/features-automation.png) | ![An audio clip in the clip editor](images/features-warp.png) |
|---|---|
| *Automation lanes under a track.* | *The clip editor of an audio clip with the warp settings.* |

### Instruments

| ![The panel of Synth v2](images/features-synth-v2.png) | ![The Supernova synth with green frames around its knobs](images/features-supernova.png) |
|---|---|
| *Synth v2: three oscillators, and the modulation sources at the left.* | *Supernova with the Mod kit. The green frames mark the controls that LFO 1 can move.* |

| ![The drum machine with its pads](images/features-drum-machine.png) | ![A patch of modules and cables in Sounder Patch](images/features-patch.png) |
|---|---|
| *The drum machine with a kit on its pads.* | *Sounder Patch: modules and cables.* |

### Effects and racks

| ![The EQ with its curve and the spectrum](images/features-eq.png) | ![The distortion with its bands](images/features-distortion.png) |
|---|---|
| *The EQ: the points, the curve and the spectrum of the song.* | *The distortion with one curve for each band.* |

| ![The reverb with its two pictures](images/features-reverb.png) | ![The delay with a picture of its repeats](images/features-delay.png) |
|---|---|
| *The reverb: the decay and the damping as pictures.* | *The delay with a picture of its repeats.* |

![An audio effect rack with two chains](images/features-racks.png)

*An audio effect rack: macros, and the chains "Dry" and "Squash".*

### Mixer, plugins and export

| ![The Mixer view with channel strips](images/features-mixer.png) | ![The Export window](images/features-export.png) |
|---|---|
| *The Mixer view with the meters, the sends and the groups.* | *The Export window.* |

![Sounder with the separate window of a VST3 plugin](images/readme-plugin-window.png)

*A VST3 plugin with its own window, here Glitch2. It is not part of Sounder.*

### Window and agents

| ![The browser with a search](images/features-browser.png) | ![The command palette with a search](images/features-palette.png) |
|---|---|
| *The browser with a search.* | *The command palette.* |

| ![The Notes window](images/features-notes.png) | ![The Reference window with the overview of a song](images/features-monitor.png) |
|---|---|
| *Notes: ideas with their bar and track.* | *Monitor: the window "Reference" plays another song at the loudness of the mix.* |

![The same window in three themes](images/features-themes.png)

*The themes Dark, Light and High contrast.*

![The agent panel with a list of calls](images/mcp-agent-panel.png)

*The agent panel: the last tool calls, with "Undo to here".*

## Quick tour

- `cargo run --release` opens the window with the demo project at the first
  start, then with the last project. Press Space to play and to pause. Shift+Space
  goes to the start of the section, a second press to the start of the song. Press F1 for the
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
  "Clipboard: …" in the status bar shows the copy. Ctrl+drag copies clips, Z
  zooms to the time selection.
- A drag from an empty slot, Shift+drag or Shift+click selects a rectangle of
  slots in the Session view. A drag of a selected slot moves all of them.
- Each cell of the Session names its content ("MIDI", "Audio", "Empty"). "●" in the transport
  bar records into the selected cell.
- Each project opens with the zoom, the tab and the selected track of its last use.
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

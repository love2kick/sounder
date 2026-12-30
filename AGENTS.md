# AGENTS.md

This file is for developers and coding agents that change Sounder. It has the
development rules, the workspace layout and the commands. It is the one
source of these rules: other files link here.

- An agent that **uses** Sounder to make music (through MCP or the console)
  reads the skill [`.claude/skills/sounder/SKILL.md`](.claude/skills/sounder/SKILL.md).
- The architecture is in [docs/architecture.md](docs/architecture.md), the MCP
  server in [docs/mcp.md](docs/mcp.md), the build details in
  [docs/development.md](docs/development.md), the terms in
  [docs/terms.md](docs/terms.md).

## Project

Sounder is a DAW in Rust with a Session view, an Arrangement view, tracks,
devices and a mixer. It has an `egui`/`eframe` 0.38 window, a
console mode, a real-time audio engine, its own synths, a CLAP and VST3
plugin host and an MCP server for AI agents. Linux is the main
platform. Windows and macOS have less manual testing. On macOS, VST3 plugins and
plugin windows are new: one person tested them with real plugins on Apple silicon.

## Workspace layout

The root crate `sounder` is the program. The library crates are in `crates/`.

| Crate | Role |
|-------|------|
| `sounder-core` | Shared types: time, tempo map, sample buffers, IDs, errors, wavetable makers (`wavedit`). |
| `sounder-model` | Project model and project file (RON): tracks, clips, devices, automation, racks, routing, note transforms and generators. `FORMAT_VERSION` is in `src/project_file.rs`, the migration steps are in `src/project_file/migrate/`. |
| `sounder-engine` | Real-time engine: render graph, transport, playback, mixer, racks, routing, worker pool, offline render. |
| `sounder-dsp` | Built-in devices: synths, sampler, drum machine, effects, filters, wavetables, analysis (loudness, onsets, pitch). |
| `sounder-modkit` | Mod kit: the modulation system of the Sounder synths. |
| `sounder-patch` | Sounder Patch: the modular patch system (interpreter, no JIT). |
| `sounder-io` | Audio driver (`cpal`), MIDI, file import, recording, WAV, FLAC and MP3 export, real-time priority. |
| `sounder-plugin` | CLAP (`clack-host`) and VST3 host: scan, catalog, instances, plugin processes. |
| `sounder-ui` | Shared widgets: knobs, graphs, spectrum. |
| `sounder-synths` | Shared code of the Sounder synths: CLAP glue, parameters, state, voices, test harness (`testing`). |
| `sounder-sketch`, `sounder-mono`, `sounder-supernova`, `sounder-fm6`, `sounder-workstation` | The Sounder synths (libraries). The program links them as built-in plugins. |
| `sounder-mdrc` | MDRC: a synth with the sound of a home computer chip. It has the chip and the instrument. The program links it as a built-in plugin. |
| `sounder-<synth>-clap` | The `.clap` file of each synth for other hosts. Only `export_synth!`. |
| `sounder-test-dir` | Folders for the tests that remove themselves (`TestDir`), and the tests of the code structure (`tests/code_rules.rs`) and of the paths in the documents (`tests/doc_paths.rs`). Only a dev-dependency. |
| `sounder-test-plugins` | CLAP and VST3 test plugins for the tests. |

`sounder-engine` and `sounder-dsp` must not depend on `sounder-ui`.

Modules of the program (`src/`):

| Path | Role |
|------|------|
| `main.rs`, `cli.rs`, `cpu.rs` | Start, command line flags (`clap`), check of the CPU level. |
| `controller/` | Owns the project and the engine handle. All edits go through it: tracks, devices, clips, timeline, automation, mixing, racks, presets, plugins, undo, project load and save, export. The window, the console and MCP call the same functions. |
| `gui/` | The window: views, device panels, synth panels, browser, settings, agent panel. Window tests in `gui/window_tests/`, one file for each subject. |
| `mcp/` | MCP server: tools, envelope, render analysis, synth tools, companion mode, path checks. |
| `console/`, `console_app.rs`, `views/` | Console commands: one module for each subject with its help, `parse`, `run` and `access` (what an agent needs). Command loop. Text views. |
| `project_io.rs`, `importer.rs`, `overview.rs` | Data folders, autosave, templates, packed projects, export jobs, background import, waveform overviews. |
| `browser.rs`, `presets.rs`, `factory_presets.rs`, `kit.rs` | Browser catalog, preset files, factory presets, drum kits. |
| `program_folder.rs` | Finds the folders that come with the program (demo, presets, impulses, plugins). |
| `process_mark.rs`, `stop_watch.rs`, `windows_console.rs` | Lock files, the stop by the system, the console window on Windows. |
| `random.rs` | Random numbers of the system for tokens and project IDs. |
| `updates.rs` | The check for a new version: version numbers, the request to GitHub. |
| `settings.rs`, `midi_io.rs`, `midi_file.rs`, `warp_render.rs`, `audio_edit.rs` | Settings file, MIDI ports, MIDI files, warp renders, audio edits. |

Other folders: `presets/` (factory presets), `demo/` (demo songs and their
MCP build scripts), `impulses/` (reverb impulses), `assets/` (program icon,
menu entry for Linux, `Info.plist` for macOS), `scripts/` (package, licenses,
release, plugin builds, icon), `tests/mcp/` (MCP end-to-end tests),
`tests/packaging.rs` (package scripts), `tests/install.rs` (installation on Linux), `tests/docs_images.rs` (picture
links), `docs/`, `patches/` (our replacement of a library crate).

The full file tables are in [docs/architecture.md](docs/architecture.md#project-structure).

## Commands

Toolchain: Rust 1.95 or later (MSRV 1.95 in `Cargo.toml` and `clippy.toml`),
edition 2024. On Linux, install `libasound2-dev` and `libwayland-dev`. The
x86-64 builds need a CPU with SSE4.2 (`.cargo/config.toml`, see
[docs/development.md](docs/development.md#cpu-level)).

The full check before a commit:

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -q -- -D warnings && cargo test --workspace --no-fail-fast && cargo build --release -q && scripts/package.sh
```

The CI (`.github/workflows/ci.yml`) runs format, clippy and
`cargo test --workspace`, and the engine tests in a release build
(`cargo test --release -p sounder-engine`).

| Task | Command |
|------|---------|
| Fast local release build | `cargo build --profile fast` (makes `target/fast/sounder`) |
| Release package | `scripts/package.sh` (profile `dist`) |
| Release on GitHub | A tag `v<version>`, see [docs/development.md](docs/development.md#make-a-release) |
| Window tests only | `cargo test window_tests` |
| Size and direction of the modules | `cargo test -p sounder-test-dir --test code_rules` |
| Paths in the documents | `cargo test -p sounder-test-dir --test doc_paths` |
| Frame budget (timing, ignored) | `cargo test --release -- --ignored frame_budget --nocapture` |
| MCP end-to-end tests | `cargo test --test mcp` |
| Benchmarks (`criterion`) | `cargo bench -p sounder-engine`, `cargo bench -p sounder-supernova` (also `sounder-dsp`, `-fm6`, `-mdrc`, `-mono`, `-sketch`, `-workstation`, `-patch`) |
| Write the MCP schema snapshot | `SOUNDER_UPDATE_SNAPSHOT=1 cargo test tool_schemas_match_snapshot` |
| Write the factory presets | `SOUNDER_WRITE_PRESETS=1 cargo test --bin sounder factory`, or `SOUNDER_WRITE_PRESETS=1 cargo test -p <synth crate>` |
| Synth plugin files for other hosts | `scripts/build-plugins.sh release` |

`cargo test --workspace` takes about 6 minutes on 4 cores. The dependencies
and the audio crates (engine, DSP, synths) build with `opt-level = 2` in the dev
profile. The `fast` profile program is
about 12 % slower than `--release`: use `--release` or `dist` for
measurements. Details are in [docs/development.md](docs/development.md#checks).

## Development rules

- Run the full check before each commit. All checks must pass with no
  warning.
- Each fix and each new function has a test.
- Tests make folders only with `sounder_test_dir::TestDir`, which removes them,
  or in its `process_dir()` for shared data. A test checks this.
- Each public item has a doc comment. The lint `missing_docs` checks it.
- Do not use `unwrap` outside tests (clippy `unwrap_used`). No `dbg!`, no
  `todo!`. `unsafe_op_in_unsafe_fn` is an error.
- Add each new dependency to `[workspace.dependencies]` in the root
  `Cargo.toml`. Crates use it with `name.workspace = true`. Its license goes into the
  package: `scripts/third-party-licenses.py` stops if the crate has no license data.
- Keep the output the same when you make code faster: compare the export of
  the demo songs before and after (the same bytes, or name the difference).
- Format: `rustfmt.toml` (style edition 2024, line width 100).

### Structure of the code

These rules are for new code and for each change of old code.

- One module has one responsibility. Aim at 500 lines of code in a file at
  most. The limit is 800. Empty lines and comments do not count. The tests of a
  module go into their own file (`<module>/tests.rs`), 1000 lines at most.
- Keep fields private and the public interface small. Use `pub(super)` or
  `pub(crate)` only where another module needs the item. A type keeps its own
  rules correct: other code cannot put it in a wrong state.
- Make a large type from parts with a name and their own state, for example the
  drag, the zoom and the selection of a view. Do not use `Deref` as inheritance.
- Use a trait when there are two or more real forms, in place of the same
  long `match` in more than one file. Do not make a trait for one form. The audio
  thread keeps static calls where the speed needs them.
- Dependencies go in one direction: model, engine, controller, then the window,
  the console and the MCP server. These three change the project and the engine
  only through the controller. They can read the types of the model, the engine
  and the DSP.
- Aim at 60 lines and 5 parameters in a function at most. Put more parameters
  into a type with a name.
- A new edit method of the controller makes its undo step with `Controller::edit(Step, change)`
  (`src/controller/undo.rs`), after all checks. Give the method an entry in
  `src/controller/journal_tests/`. Then write the journal again
  (`SOUNDER_UPDATE_SNAPSHOT=1 cargo test edits_do_what_the_journal_tells`) and read its difference.
- A change of the structure has its own commits, without a change of the behavior:
  first a commit that only moves code, then a commit that changes it.

The tests in `crates/sounder-test-dir/tests/code_rules.rs` check the sizes and the
directions. A file has 800 lines at most, a function 150. The lists of the exceptions
give a reason for each entry. Do not add an entry: split the file or the function. Only a
file with data and no logic, or a function that gets slower in parts, can be an exception.
Run them alone with `cargo test -p sounder-test-dir --test code_rules`.

The test `crates/sounder-test-dir/tests/doc_paths.rs` checks that the paths in backticks in
this file, [docs/architecture.md](docs/architecture.md), [docs/mcp.md](docs/mcp.md) and
[docs/development.md](docs/development.md) exist. When you move a file, correct its row in
the file tables of the architecture.

### Real-time rules

- Do not allocate or free memory, lock a mutex or read files on the audio
  thread. Do not write logs from the audio thread.
- Send data between the UI thread and the audio thread through lock-free
  queues (`rtrb`). The UI thread compiles the render graph and sends it to
  the audio thread. The audio thread sends the old graph back, so it never
  frees memory.
- In debug builds the audio callback runs inside `assert_no_alloc`: an
  allocation stops the program. The tests `crates/sounder-engine/tests/realtime_safety/`,
  `crates/sounder-patch/tests/realtime.rs` and the plugin tests do the same
  check without an audio device.
- Worker threads process tracks with the audio thread. Do the slow work
  (import, warp renders, band-limited tables, plugin scans, exports) on the
  controller thread or on worker threads, and give the audio thread the
  result through a queue or a lock-free mailbox (`sounder_synths::mailbox`).
- Synths render blocks (`Instrument::next_frames`). A change of the render
  code must keep the output within the tolerance of the render tests.

### Project file format

- The current format is **58** (`FORMAT_VERSION` in
  `crates/sounder-model/src/project_file.rs`). A file of a newer version gives
  an error. Files of all older versions open.
- A change of the saved data needs a new format version:
  1. Increase `FORMAT_VERSION`.
  2. Give the new fields a `serde` default. If an old file needs a change, add
     a step: the file `project_file/migrate/version_<number>.rs` and a line at the
     end of the table `STEPS` in `migrate.rs`. Do not change the order of the old steps.
  3. Add a test that loads a file of the old version and checks the default
     (for example `track_heights_round_trip_and_version_21_files_have_the_default`).
     It goes into `project_file/tests/version_<number>.rs`.
  4. Add a migration note to "Project files" in
     [docs/architecture.md](docs/architecture.md#project-files): what the
     version adds, what an old file gets, and "A version N-1 build cannot open
     a version N file".
- A change of a wavetable maker that changes the samples needs a new
  `RECIPE_VERSION`.
- Project files keep relative paths for the files next to the project.

### MCP rules

- Each tool answers with the envelope `{"summary", "result", "messages"}`
  (`mcp::envelope`). The summary is always there. A list goes into
  `result.items`.
- One table has all tools: `SUBJECTS` in `src/mcp/tools.rs`. Each module in
  `src/mcp/tools/` has the tools of one subject: the entries (`tools()`), the input
  types with `schemars` and the code. To add a tool, add a `Tool` entry to the
  module of its subject (`src/mcp/tools/table.rs` tells each field). The entry
  has the main fields of `result` (`answer`), what takes the transport
  (`transport`), the arguments with a path (`paths`) and what the call can
  change (`effect`). A new tool does not compile without these fields.
- An argument with a path has the type `AgentPath`. Its text comes only out of
  `Files::path`, which checks it with `mcp::paths::Roots`. A path in a JSON part
  (sample zones) goes through a check of `Files` too. Add a case with a path
  outside the folders to `path_cases` in `src/mcp/agent/tests/limits.rs`: a test
  compares the cases with the table.
- After a planned change of a schema, write the snapshot again
  (`SOUNDER_UPDATE_SNAPSHOT=1 cargo test tool_schemas_match_snapshot`) and
  commit `src/mcp/tools.snapshot.json`.
- Tools call the same controller functions as the window and the console.
  One tool call is one undo step ("Agent: <tool>").
- Check each path with `mcp::paths::Roots`. Keep the limits (bars, render
  length, notes for each call, file size) and the HTTP rules (loopback
  only, bearer token, no `Origin` header).
- Add tests: unit tests in `src/mcp/`, end-to-end tests in `tests/mcp/`
  (an `rmcp` client drives `sounder --mcp --no-audio` with its own HOME).
- Update the tool table in [docs/user-guide.md](docs/user-guide.md#17-use-sounder-with-an-ai-agent)
  and the skill in `.claude/skills/sounder/` when a tool changes.

### GUI rules

- Test window changes with `egui_kittest` in `src/gui/window_tests/`: the
  real window, no display, no audio device, clicks, drags and keys. Wait with
  `wait_for` (frames and time), not with a fixed frame count.
- Take colors from the theme tokens (`Palette::of` in `src/gui/theme.rs`),
  not from literals. Text tokens keep a contrast of 4.5:1 in the dark, light
  and high contrast themes, also weak text (the `hint` token). Weak text is only
  for hints. Quiet lines and marks use `sounder_ui::widgets::dim_color`.
- The synth panels take their colors from their skin (`src/gui/synth_skin.rs`).
- The arm, mute and solo buttons and the small track sliders come from
  `src/gui/track_controls.rs` in all views.
- Use the text styles and the label fonts of `src/gui/text.rs`
  (`label_font`), not fixed font sizes. The interface size must scale all
  text.
- Give each control a hint (the `Hint` trait in `src/gui/info.rs`) for the
  tooltip and the info view.
- Strict grids: a value that changes must not move a control. Put a value
  text in a row into a fixed cell of `sounder_ui::cell` (`value_text`,
  `small_value_text`, `fixed_label`). A slider in a panel hides the egui
  value box (`slider_cell`). A slider or a drag value that keeps its value box
  gets a fixed width (`slider_box`, `drag_box`). Values use the monospace
  font. The lint test `window_sources_keep_the_grid_rules`
  (`src/gui/layout_lint.rs`) and the window test
  `controls_keep_their_rects_while_values_change` check these rules.
- Put new keyboard shortcuts in the tables of `src/gui/shortcuts/` (`global.rs`,
  or `local/` for the keys of one view), so the Help list shows them.
- A menu entry with keys is a `shortcuts::menu_button` with its `KeyCommand`. Do not write the
  keys into the text: the lint test `menus_take_their_keys_from_the_table` finds them. Show keys
  only if they do the same as the entry (`src/gui/window_tests/menu_keys.rs`).
- Put a new action into the type of its subject in `src/gui/actions/`. An action that
  only the window runs goes into `actions/window.rs`.
- For a screenshot of the window, use `SOUNDER_SCREENSHOT` (the window saves
  its own content). Do not capture the X11 screen: other windows can be in
  the picture. The variables are in [docs/development.md](docs/development.md#checks).
- When a change makes a picture in `docs/images` wrong, make it again with
  `scripts/docs-pictures.sh <name>` (see
  [docs/development.md](docs/development.md#pictures-of-the-documentation)).

### Documentation rules

- Write all documentation in ASD-STE100 Simplified Technical English: short
  sentences, active voice, one term for one thing (see
  [docs/terms.md](docs/terms.md)), no filler words.
- Use the common terms of software projects, also in headings: "Known issues", "Features",
  "Platform support", "manual testing". Do not make new names for them.
- Write all code comments in English.
- Doc comments: the first line is one sentence that tells what the item does.
  Then the details, and `# Errors` and `# Panics` sections where they apply.
  A comment in a function body tells why, not what.
- Update the docs with the code:
  - A change that users see: [docs/user-guide.md](docs/user-guide.md). The
    MCP server gives this file to agents as the resource `sounder://user-guide`.
  - A change inside: [docs/architecture.md](docs/architecture.md) or
    [docs/mcp.md](docs/mcp.md).

## Safety rules for agents

- Act on processes only by their PID: the PID that you started. Do not use
  `pkill`, `killall` or `pgrep` with a name: the user can run Sounder too.
- In automated runs, give Sounder its own HOME and XDG folders (for example
  under a scratch folder): `HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`,
  `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `XDG_RUNTIME_DIR`. Thus the settings,
  the recent projects and the autosaves of the user do not change.
- Do not use the real sound server in automated runs: use `--no-audio` and
  set `PULSE_SERVER` and `PIPEWIRE_REMOTE` to paths in the scratch folder.
- Do not download third-party plugins. Use the test plugins of
  `sounder-test-plugins`.
- Do not commit `.idea/`, `synthesizers.txt`, `dev_plan.md`, renders
  (`*.wav`, `*.mp3` of the demo songs), `Agent/` folders or other local
  files. Commit only when the user asks.
- `dev_plan.md` is an internal file (git-ignored). Do not link to it from
  the public docs.
- `target/` can grow large. `cargo clean --profile dev` removes the debug
  build.

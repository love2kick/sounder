# Sounder development

This file has the details of the development work: the synth plugins, the
release package, the checks, the build profiles and the window screenshots.
The rules for each change and the short list of commands are in
[AGENTS.md](../AGENTS.md). The architecture is in [architecture.md](architecture.md).

## Synth plugins

The synths of Sounder are CLAP plugins in the workspace. Each synth has two
crates: `sounder-<name>` (a library with the sound, on `sounder-synths`) and
`sounder-<name>-clap` (a `cdylib` with only `export_synth!`, the plugin file
for other hosts). The Sounder program links the libraries and registers them
as built-in plugins (`register_builtin_synths` in `src/controller/plugins.rs`):
it does not load their `.clap` files. Two `clap_entry` symbols in one program
do not link, so the libraries must not call `export_synth!`.

1. Write the parameter list (`ParamSpec`, stable IDs) and the sound
   (`SynthEngine`: `note_on`, `note_off`, `set_param`, `render`).
2. Describe the plugin (`SynthDef`). Call `export_synth!` in the `-clap` crate,
   and add the synth to `register_builtin_synths`.
3. The shared code does the CLAP part: parameters and their text, the state
   (UTF-8 text, `sounder-synth 1` and one `ID value` line for each
   parameter), events at the exact frame, the sustain pedal, the transport.
   A synth can also save an extra state (`SynthDef::EXTRA_STATE`, lines
   `x <index> <value>`), for example the motion recordings of Supernova or
   the voice name of FM6. A synth with the Mod kit (`SynthDef::KIT`) keeps
   its routes in the line `kit 1 <RON>`, a synth with user wavetables
   (`SynthDef::WAVES`, Supernova) keeps its tables in the line `waves <N>
   <RON>`. The main thread makes the band-limited tables, and the audio
   thread gets the kit and the tables through a lock-free mailbox
   (`sounder_synths::mailbox`). A synth that has data files next to its plugin
   file (the samples of Workstation) gets the plugin path from
   `SynthDef::set_bundle_path`. The MIDI channel of a note goes to
   `SynthEngine::note_on_channel` and `note_off_channel`.
4. Test the engine with `sounder_synths::testing` (offline render, pitch,
   aliasing, bad samples) and through the CLAP host (`sounder-plugin`
   tests). Add a `criterion` benchmark.

Build the plugin files for other hosts:

```sh
scripts/build-plugins.sh release    # target/release/plugins/<Name>.clap
```

Sounder does not scan the `plugins` folder next to the program. A `.clap`
file of a Sounder synth in a CLAP folder is "Not used" (Settings → Plugins):
the built-in synth plays. The factory presets are files in `presets/<plugin ID>/`.
A test of each synth compares them with the presets in the code. Run
`SOUNDER_WRITE_PRESETS=1 cargo test -p <crate>` to write them again. Each preset needs a
description in `presets/descriptions.json`: write it by hand, or let an ignored test add the
missing ones from the sound (`src/mcp/describe.rs`). It does not change a text that is there.

The presets of MDRC have tests of their numbers (`crates/sounder-mdrc/tests/presets/`): loudness,
true peak, pitch, constant part, note end and the distance between two presets. The first command
prints these numbers, the second one the CPU time, the third one writes WAV files for a check by ear:

```sh
cargo test -p sounder-mdrc --test presets -- --ignored --nocapture the_table
cargo test --release -p sounder-mdrc --test presets -- --ignored --nocapture cpu
cargo run --release -p sounder-mdrc --example listening_set -- presets <folder>
```

The built-in devices use the same preset files in `presets/builtin.<kind>/`.
Their state is a text with one `<parameter name> = <value>` line for each
parameter. A missing name gets the default value. The table of the factory
presets is in `src/factory_presets/`: run
`SOUNDER_WRITE_PRESETS=1 cargo test --bin sounder factory` to write the files.

## Release package

```sh
scripts/package.sh          # target/package/sounder-<version>-<os>-<arch>.tar.gz (Windows: .zip)
```

The package has the program (built with the `dist` profile: thin LTO, one
codegen unit, no symbols), the synth plugin files for other hosts and the Workstation samples (`plugins/`), the factory
presets (`presets/`), the `demo` folder, `README.md`, the documents of `docs/` and the license files.
Extract it and start `./sounder` in the extracted folder.

- **Licenses:** `scripts/third-party-licenses.py` writes `THIRD_PARTY_LICENSES.txt`: each crate that
  `cargo tree` links for this system, with its license, its source and the license texts, and the origin
  of the fonts and sounds. `--target <triple>` gives the list of another system. The script
  stops if a crate has no license data. A crate without a license file gets the standard text from
  `scripts/licenses/`. `THIRD_PARTY_LICENSES_RUST.html` comes from the Rust toolchain.
- **No paths of the build computer:** `package.sh` sets `SOUNDER_PACKAGE`, so the program does not have
  the path of the source tree. `--remap-path-prefix` gives other names to the folders in panic messages.
  The script adds these flags with `--config`, so the flags of `.cargo/config.toml` stay.
- **Archive:** `scripts/archive.sh` makes the `.zip` file with 7-Zip: the Git Bash of Windows has no `zip`.

- **Linux:** the package also has `scripts/install-desktop.sh`. It copies the package into the
  data folder of the user and adds the menu entry, the icons and the file type `.sounder`
  (`assets/linux/`). `package.txt` in the package has the version and the names of the parts to copy.
  `--link` copies nothing: the menu entry starts `target/release/sounder` (or the program that you
  name) at its place. For a test, set `HOME` and `XDG_DATA_HOME` to a scratch folder.
  The tests are in `tests/install.rs`.
  - The folder `sounder/app` has one folder for each version and the link `current`. A new version
    gets the name `partial.*` until it is complete. Then the script changes the link in one step.
  - A version that still runs stays: a plugin process starts from the same program file.
  - The script changes only a folder with the file `INSTALLED_BY_SOUNDER.txt`.
- **macOS:** `scripts/macos-app.sh` makes `Sounder.app` from the package folder,
  with `assets/macos/Info.plist`. The folders of the program are in
  `Contents/Resources`. The bundle has no signature. The script uses no macOS
  tools, so you can check its result on Linux.
- **Windows:** `build.rs` puts the icon and the version data into
  `sounder.exe` (crate `winresource`). It needs the resource compiler of the
  Windows SDK. Without it, the program builds without the icon and Cargo gives
  a warning. On other target systems `build.rs` does nothing. A build for Windows on
  another system uses `llvm-rc` (or the program in `RC_PATH`) and gives no
  warning if it fails.

`src/program_folder.rs` finds the folders `demo`, `presets`, `impulses` and
`plugins` for each of these forms.

The workflow `.github/workflows/release.yml` builds the packages for Linux,
macOS and Windows on GitHub, with the file `SHA256SUMS.txt`. Start it by hand (it makes only
the artifacts) or with a version tag (`v*`, it also makes a draft release).

## Make a release

1. Set the version in `Cargo.toml` and run `cargo check`, which changes `Cargo.lock`. Set the version and the
   date in the first line of `src/gui/whats_new.txt`: a test compares the version. The factory track presets
   have the version too: `SOUNDER_WRITE_PRESETS=1 cargo test --bin sounder factory_track_files`.
2. Write the release notes in `docs/release-notes/<version>.md`. The workflow and a test stop if
   the file is missing. Use the sections of the last notes: Features, Downloads,
   Platform support, Known issues, License. Update the status and its link in `README.md`.
3. Make the pictures with the version again: `scripts/docs-pictures.sh guide-help,guide-window-whats-new`.
   Update the text blocks in section 1 of the user guide from a real package.
4. Run the full check (see [AGENTS.md](../AGENTS.md#commands)). Commit, and merge into `master`.
5. Optional: start the workflow by hand and test the artifacts:
   `gh workflow run release.yml --ref master`.
6. Make and push the tag. It must be `v` and the version of `Cargo.toml`:

   ```sh
   git tag -a v<version> -m "Sounder <version>"
   git push origin v<version>
   ```

7. Wait for the workflow. It checks the tag, runs the tests on the three systems, makes the packages and a
   draft release. Only the last job can write to the repository.
8. Look at the draft on the page "Releases": three packages, `SHA256SUMS.txt` and the notes. Download the
   package of your system, check its checksum and start it. The step "Show the glibc version" of the Linux job
   tells the glibc version that the package needs: it must not be later than the version in the user guide.
9. Publish the draft by hand.

- A second run for the same tag uploads the files to the draft again and keeps its notes. It fails if the
  release is published: make a new version.
- `scripts/release.sh` has the steps of the workflow. `tests/packaging.rs` runs them with a false `gh`.
- The Linux package is made on `ubuntu-22.04`, because a program needs the glibc of its build system or
  an older one (22.04: 2.35). GitHub stops this image in April 2027. Then change the image in
  `release.yml` and the glibc version in the user guide.

### Licenses of the libraries

`patches/wayland-protocols-plasma` replaces the crate of the same name (`[patch.crates-io]` in the root
`Cargo.toml`). `winit` needs it for the blur of KDE windows, and the original makes its code from a file with the
license LGPL-2.1-or-later. Sounder uses no blur, so the replacement is empty and the program has no code
with that license. A test in `tests/packaging.rs` fails if a new `winit` brings the original back. When you add
a dependency, read the new entries of `THIRD_PARTY_LICENSES.txt` in the package.

## Symbol font

The program has its own font for the symbols of the buttons, `assets/fonts/SounderSymbols.ttf`. The fonts of
`egui` do not have these symbols, and the fonts of a system can miss them. If you use a new symbol, the test
`each_symbol_of_the_window_has_a_glyph` names it. Then add it to the table `GLYPHS` in
`scripts/make-symbol-font.py` and run the script. It needs the Python package `fonttools` and the Noto fonts.

## Program icon

The script `scripts/make-icon.py` makes all files in `assets/icon/` from one
list of shapes: `sounder.svg`, the PNG files (16 to 512 pixels), `sounder.ico`
and `sounder.icns`. It needs only Python 3.

```sh
scripts/make-icon.py            # write the files
scripts/make-icon.py --check    # fail if a file differs from the shapes
```

- Change the shapes in the script, not the files. The table `SMALL` puts the
  edges on full pixels for 16, 24 and 32 pixels.
- The same version of Python writes the same bytes. Another version of its `zlib` can
  compress the PNG files in another way: then `--check` fails with the same picture.
- The window has `sounder-256.png` in the program (`window_state::builder`).
- The app ID `sounder` (`window_state::APP_ID`) is the Wayland app ID and the
  class of the X11 windows. It must be the name of the `.desktop` file and
  its `StartupWMClass`: a test checks it.

## Other systems

Linux is the main platform. The release workflow also runs the tests on Windows
and macOS. Check the types for these systems on Linux, without a linker:

```sh
rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin
cargo check --locked --workspace --target x86_64-pc-windows-msvc
cargo check --locked --workspace --target aarch64-apple-darwin
```

- With `--tests`, `cargo` also builds `alloca` (from `criterion`), which needs a C
  compiler for the other system.
- A test that needs Unix functions (links, file rights, shell scripts) has
  `#[cfg(unix)]`. A test that needs Linux has `#[cfg(target_os = "linux")]`.
- The enums of the `vst3` crate are `i32` on Windows and `u32` on the other
  systems. Use `signed` and `flags` of `sounder-plugin/src/vst3/mod.rs`, not `as`.
- The CI job `other-systems` builds and tests on macOS and Windows. It runs only
  when you start the workflow by hand: `gh workflow run ci.yml --ref <branch>`.
  The release workflow runs the same tests before it makes the packages.
- The workflow `macos-plugins.yml` runs only the tests of `sounder-plugin` on macOS. It starts
  by hand (`gh workflow run macos-plugins.yml --ref <branch>`) or with a push of a branch
  `mac_tests*`. GitHub permits the start by hand only when the file is on the default branch.
  The CI does not run for these branches. The artifact `macos-plugins` has the output with the
  debug log, pictures of the plugin windows, and pictures of the screen with the windows of the plugin
  processes.

## CPU level

`.cargo/config.toml` builds for the CPU level `x86-64-v2` on x86-64 (SSE4.2 and
older instruction sets, about 2009 or later). `floor`, `round` and `fract` are
then one instruction, not a library call: most synth renders are 3 to
15 % faster, with the same samples. The other targets (for example macOS on ARM) do not change.

- The level has no FMA. A fused operation rounds once, not twice: it would
  change the samples. Do not use `x86-64-v3` or `target-cpu=native`.
- The flags are for all profiles. One set of flags is one rule: the tests run
  the same instructions as the release.
- `RUSTFLAGS` in the environment replaces these flags. The CI and the scripts do
  not set it.
- Cargo reads the file only if the current folder is in the repository.
- `src/cpu.rs` checks the CPU before all other code of the program. An older CPU
  gives a message and the exit code 1. The `.clap` files for other hosts have no
  check: an old CPU stops the host with "Illegal instruction".

## Checks

Run these checks before each commit. The CI runs the same checks.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The window tests (`src/gui/window_tests/`) are part of `cargo test`. They start the
real window with `egui_kittest`, without a display and without an audio device, and
click, drag and press keys like a person. `cargo test window_tests` runs only them.
`cargo test window_tests -- --ignored` runs the tests of known defects, which fail
until their fix.

Tests make their folders only with the crate `sounder-test-dir`:

- `let dir = TestDir::new("name");` makes a new empty folder. Its drop removes the
  folder, also when the test panics. Make it before the things that write into it:
  Rust drops the last value first. A helper gives the `TestDir` itself, or it puts it
  next to its value with `WithDir`.
- `process_dir()` gives one folder for the test process, for statics and caches. The
  end of the process removes it. A process that a signal kills leaves its folders.

Build profiles for development (phase 122, i5-1145G7, 4 cores):

- `cargo build --profile fast` makes `target/fast/sounder`: a release build with
  incremental builds and 16 codegen units. After a one-line change in
  `src/gui/session.rs` it takes 40 s, `cargo build --release` takes 76 s. The first
  fast build takes 6 min. The fast program is about 12 % slower (the export of
  "Dead Signal" v3: 20.0 s against 17.8 s, the same bytes). Use `--release` or
  `--profile dist` for measurements and packages.
- The tests build the dependencies with `opt-level = 2` (`[profile.dev.package."*"]`).
  `cargo test --workspace` runs in 347 s instead of 393 s, the build after a one-line
  change takes about 6 s with both settings. The first build of the dependencies
  takes 6.5 min instead of about 1 min. The window tests wait for a worker at least
  400 frames and at least 20 s (`WAIT_TIME`): the frames are faster with optimized
  dependencies, and 400 frames can end before an export of the unoptimized engine.
- The dev profile also builds the audio crates (engine, DSP, synths) with
  `opt-level = 2`. Without it, a big song needs more than one core in a debug
  build. The debug assertions and the allocation check stay on.

The frame budget test measures the time of the Sounder code of one frame (the
mean of 200 frames) with the demo in each view (budget 1.5 ms) and with the
device panel of each synth (budget 2.5 ms), and prints a table. It is a timing
test and does not run with the other tests:

```sh
cargo test --release -- --ignored frame_budget --nocapture
```

On Windows, the tests of the plugin windows (`crates/sounder-plugin/tests/windows_win32.rs`)
make a hidden desktop. They open no window on the screen and need no setup.

On macOS, the tests of the plugin windows (`crates/sounder-plugin/tests/windows_cocoa/`) have
their own `main`, because windows work only on the main thread. They open short windows on
the screen. Without a window session they print `SKIPPED` and pass, and a test that hangs
ends after 120 s with an error. `SOUNDER_WINDOW_PICTURES=<folder>` saves pictures.

On Linux, the tests of the plugin windows (`crates/sounder-plugin/tests/windows.rs` and the
tests `windows::` of `crates/sounder-plugin/tests/life.rs`) need an
X server of their own. Without it they print `SKIPPED` and pass. They never use
the display in `DISPLAY`:

```sh
Xvfb :98 -noreset &        # or: Xephyr :98 -noreset &
SOUNDER_TEST_DISPLAY=:98 cargo test -p sounder-plugin --test windows --test life
```

Screenshot of the window for a check (no X11 capture, so other windows are
never in the picture):

```sh
SOUNDER_SCREENSHOT=/tmp/shot.png SOUNDER_SCREENSHOT_DELAY=4 SOUNDER_SCREENSHOT_EXIT=1 \
    cargo run --release
```

The window saves its own content as a PNG file after the delay (default 3 s)
and closes if `SOUNDER_SCREENSHOT_EXIT` is set. With unsaved changes the
window asks for a save first. `SOUNDER_SCREENSHOT_EXIT=discard` closes without
the question and loses the changes. `SOUNDER_VIEW=arrangement`
(or `mixer`) selects the view at the start. `SOUNDER_VIEW=clip` with
`SOUNDER_CLIP` opens that clip as a view tab. `SOUNDER_WINDOWS=mappings,history`
opens these windows at the start. The window names are `mappings`, `history`,
`help`, `shortcuts` (the cheat sheet of the keys), `whats_new`, `palette`, `settings`, `agent` (the agent panel),
`notes`, `reference` and `messages`. `settings:plugins` opens the Settings window with this tab (the tab
names are in lower case). `large:3` opens the large view of device 3.
`SOUNDER_WINDOW_SIZE=1920x1080` sets the start size of the window in points
(each side 320 to 8000), for screenshots of other sizes. It wins over the
saved window state: the window is not maximized, and Sounder does not save the
window state of this run.
`SOUNDER_FRAME_STATS=5` logs the frame times of the window every 5 s (frames,
frame rate, mean, 95th percentile and maximum of the Sounder code time and of
the full frame CPU time). It also shows the frame rate in the info view, like
the setting "Frame times".
`SOUNDER_BROWSE` is the text in the browser search at the start. The first
result is selected, as Enter in the search does. `air pad:try` also starts its preview.
`SOUNDER_BROWSE=kick:compare` starts the compare of the candidates of the settings file.
`SOUNDER_SWAP_PAD=3:1` starts the hot-swap of pad 1 of the track with the ID 3. With `SOUNDER_BROWSE=kick:try`, the first
result goes on the pad as a try.
`SOUNDER_AGAIN=1` with `SOUNDER_CLIP=timeline` runs "Again" with "Octave up" on this clip, for its status text and its
row in the palette.
`SOUNDER_MONITOR=72:/songs/a.wav` turns "Dim" on, sets the listening time to 72 minutes and loads this reference
file. The file is optional.
`SOUNDER_AUTOMATION=3:cutoff` opens "Add automation" for the third track with this text
in the search, in the Arrangement view. `3:cutoff:add` adds the first result.
`SOUNDER_ADD_INSTRUMENT=3:pad` opens "Add instrument" for the third track with this text
in the search. `3:pad:try` also lets you hear the first result.
`SOUNDER_PALETTE` is the text in the command
palette at the start. With `SOUNDER_SCREENSHOT`, the "What's new" window opens
only if `SOUNDER_WINDOWS` names it.

### CPU spikes

The test `spikes_of_each_action` (`src/gui/window_tests/spikes.rs`) measures what a person
does while a song plays: drags of values, changes of devices, undo, launches, edits, files
and changes of the view. It runs the real window, controller and engine without an audio
device, on Linux only. A thread calls the engine in the rhythm of a device, and the worker
threads run as in the program. The songs are copies of `demo/jcore` and `demo/tbm`, and a
made song with each kind of device that has work in the background. The first line of the
result has the names of the columns, then each action has one line.

```sh
cargo test --release --bin sounder -- --ignored spikes_of_each_action --nocapture
```

| Variable | Use |
|----------|-----|
| `SOUNDER_SPIKES_SONG` | `jcore`, `tbm` or `made`, with commas between them. Default: all. |
| `SOUNDER_SPIKES_ACTION` | Parts of the names of the actions, for example `play,reverb`. Default: all. |
| `SOUNDER_SPIKES_BLOCK` | The block sizes in frames. Default: `128,256`. |
| `SOUNDER_SPIKES_REPEATS` | The number of runs of each action. Default: 3. |

The block times are percent of the block length at 48 kHz: 100 is an underrun. Compare each
action with the lines `play` and `play-again` of the same song. To compare two builds, run
them one after the other on a quiet computer, save each result in a file and compare the
lines. Use more runs when the range of the highest block (`low-top`) is wide: other programs
also make high blocks. The column `cpu` has only the time of the audio thread itself. In a
virtual machine it can also have time that the host computer takes.

### Fingerprints

The fingerprints show that a change of the audio code keeps each sample. Each line has a
hash, the highest sample and a name:

- `src/fingerprints.rs`: each effect, MIDI effect, modulator and instrument with its
  default values and with all its factory presets. `src/fingerprints/swaps.rs` does the same
  with new render graphs while the notes sound: `swaps` with the same and with other values,
  `lanes` also with automation. The same file has the test that a new graph of the same project
  changes no sample. Its form with all factory presets is ignored: run it after a change of a device
  (`cargo test --release --bin sounder no_sample_of_a_preset -- --ignored`).
- `crates/sounder-engine/tests/fingerprints.rs`: a script with the Session (launches,
  scenes, follow actions), recordings, live MIDI, the mixer, automation, routing and
  changes of the graph. Its hashes also contain the statuses and the MIDI output.

```sh
cargo test --release -p sounder -p sounder-engine --bin sounder --test fingerprints -- \
    fingerprints --include-ignored --nocapture | grep -E '^[0-9a-f]{16} ' | sort -k3 > new.txt
```

Run the command before and after the change and compare the two files with `diff`. Use the
same computer and the same Rust version for both: the last bits of a sample can be different
on another computer. Thus no hash is in the repository. The run takes about 2 min after the
build. An external instrument has no sound here, because it needs an input device.

## Pictures of the documentation

The pictures of `README.md` and `docs/` are in `docs/images`. Two scripts make them again on Linux:

```sh
scripts/docs-pictures.sh                 # all pictures of the window and of the MCP session
scripts/docs-pictures.sh mixer,mcp       # only the names with these parts
scripts/docs-plugin-picture.py           # only readme-plugin-window.png
```

`docs-pictures.sh` runs the ignored test `docs_pictures`. It opens the real window with
`egui_kittest` without a display, and draws it with `wgpu`. The engine plays into the ALSA
device `null`, so the meters move and no sound plays. The script gives the test a home folder of
its own (`target/docs-pictures`). It needs a Vulkan driver. The software driver of Mesa is enough.
The meters and the times differ a little in each run: commit only the pictures that you want to change.

The usual test run does not make pictures and needs no graphics driver. The dev-only feature
`wgpu` of `egui_kittest` and `egui_system_font_provider` add no new crate to `Cargo.lock`: the
window uses them too. The first build after this change builds the window crates again.

To compare the panels of the devices and the synths of two versions, make the pictures of the
panels at rest:

```sh
scripts/docs-pictures.sh --rest /tmp/before               # before the change
scripts/docs-pictures.sh --rest /tmp/after                # after the change
diff -rq /tmp/before /tmp/after
```

The ignored test `rest_pictures` (`src/gui/window_tests/pictures/rest.rs`) makes them: each device
folded, in the device panel and in the large window, with the default values and with one preset.
It also makes each page of each synth (`rest/synths.rs`) in a wide and in a narrow window, with the
default values, with one preset and with routes of the Mod kit. The names of these pictures start with
`synth-`: add `synth-` to the command to make only them.
Nothing plays, so two runs of the same code on the same computer give the same bytes.

To add a picture:

1. Add a `Picture` to a list `PICTURES`: in `src/gui/window_tests/pictures/features.rs`, or in
   `src/gui/window_tests/pictures/guide/` for the user guide. `all()` in
   `src/gui/window_tests/pictures.rs` names the lists. A picture has a
   name (`<area>-<name>`), a song, a window size in points, a view, and a function with the steps. The
   function gives the area of the window to keep. `with_pointer` keeps the pointer in the window, for a
   drag or a tooltip.
2. Run `scripts/docs-pictures.sh <name>` and look at the file. It must have no cut text, no
   tooltip and no data of a person. The tool stops when a label shows a path in a home folder.
3. Link the file in a document. The test `tests/docs_images.rs` fails for a link without a file and for
   a file without a link. In the user guide, put the caption `*One sentence.*` on the line after the
   link: the MCP resource `sounder://user-guide` leaves out both lines.

`docs-plugin-picture.py` makes the picture with the window of a plugin, which is an X11 window
of its own. It starts Sounder and a VST3 plugin on a second X server, and takes the picture of that
server only. The picture in the repository shows Glitch2: use `--plugin <folder>/glitch2.vst3` with
your own copy. Without `--plugin`, the script uses the test plugin of this repository. It needs `xwd`, `metacity`, and `Xvfb` or `Xephyr`. `Xephyr` shows one window on your
desktop for about 30 seconds.

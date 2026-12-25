# Handoff: Sounder on Windows

For the Claude Code session on the Windows computer. The main session runs on Linux and has no Windows.

## State (2026-12-25)

- Repository: private, branch `master` = `a752048`, version 0.6.0, project format 38. No tag and no release exists yet.
- Read `AGENTS.md` first: development rules, checks, safety rules. `dev_plan.md` is a local file of the Linux computer,
 so its open items are copied below.
- The user speaks Russian: answer in Russian, short and plain. Documentation is in ASD-STE100 English, code comments in English.
- Commit and push only when the user asks. Never commit `dev_plan.md`, this file, `.idea/` or renders.
- No names of other DAWs in files of the repository. Do not download third-party plugins: use those that the user has.
- Do not touch a Sounder that the user runs, its settings or its projects. Stop only processes that you started, by PID.
- Do not make the tag `v0.6.0` or a release. The user decides that after the repairs.

## Work here (needs Windows)

Branch `dev_202_win` from `master`. RR-1 and RR-7 first, then RR-8 and RR-4. Phase 203 only when the user says so.

1. Reproduce a defect in the real window and write down the display scale of Windows and the interface size of Sounder.
2. Find the cause, write a test that fails without the repair (window tests: `src/gui/window_tests/`), then repair it.
3. Run format, clippy and `cargo test --workspace --no-fail-fast`. The Linux session runs the full check with the
  export comparison after the merge.

## Work on Linux (do not do it here)

RR-3 (Space), RR-5 (drum machine without the small keyboard), RR-6 (longer MIDI clips), the GitHub release.

## Open items, copied from dev_plan.md

### Phase 202: Release repairs (open)

- [ ] **RR-1 (reported by the user on 2026-12-25, Windows build):** while the Sounder window has the
 focus, the section "Browser" gets wider to the right all the time and pushes the other parts away.
 - Place: `egui::Panel::left("browser")` in `src/gui/mod.rs` (resizable, `line_light::show_panel`), content in
   `browser::show`.
 - Idea, not checked: the content is a little wider than the panel, for example through rounding at a display
   scale of 125 % or 150 %, and the panel takes the content width in each frame. The focus gives more frames.
 - Ask the user: the display scale of Windows, the interface size of Sounder, and if it stops at a width.
 - Test: the window with the scales 1.0, 1.25, 1.5 and 1.75 for many frames, the width must stay the same. Check
   the other resizable panels (devices, agent, info) in the same way.
- [ ] **RR-2 (trial build on GitHub):** the exact test of the delay fails on macOS
 (`a_delay_without_the_new_functions_gives_the_samples_of_the_old_one`): the hash with moving values is now
 only for Linux. Wait for the results of Windows and of all test crates on macOS.

- [ ] **RR-3 Space pauses (user request, 2026-12-25), Arrangement view:**
 - Space stops the song at its place, and the next Space continues from the same place. Today this is
   Settings → General → "Space starts at" → "Play position". Make it the default, also for settings files with
   the old default.
 - After a click on an empty part, on a clip or a time selection, the next Space plays from there. If nothing was
   clicked after the stop, it continues.
 - Shift+Space (today: continue from the stop position) goes to the start of the section with the play head. A second
   press at that place goes to the start of the song. Without sections it goes to the start of the song. A song that
   plays goes on from there, a song that is stopped stays stopped. Home stays "start of the song".
 - Decide in the phase: the start marker "▶" (what it shows now), "Play" with Shift+click, Space after a recording
   (now: plays the take from its start), the Session view and the Mixer (no change planned for the Session).
 - Change with it: `src/gui/shortcuts.rs`, Help, "What's new", the user guide ("Start marker", "Keys"),
   docs/features.md, the pictures with this text, window tests.
- [ ] **RR-4 (trial build on GitHub, Windows):** `browser_walk::a_favorite_does_not_send_the_walk_back` fails with "the
 window does not show the preview" (1555 other tests of the program pass). Run 2 (51823747715) shows if it comes
 again: a slow computer, or a true defect of the walk with a favorite sample on Windows.
 - The user tested it by hand on Windows (2026-12-25): Up and Down play the next and the previous sample of the
   favorites. So the wait time of the test is the first suspect.
- [ ] **RR-5 Drum machine without the small keyboard (user request, 2026-12-25):** the pads show the same. Remove
 `piano` (`src/gui/instrument.rs`) from the device header of the drum machine only, all other instruments keep it.
 - The keyboard is the tallest part of the row with the MIDI routes, "Load kit…" and "Save kit…". Without it the row is
   as high as its buttons. If the window is wide enough, put this row into the header row: the panel then moves up by a
   full row.
 - Check: the pads show each played note, also from the computer keys, a MIDI port and a clip, and a note
   without a pad does not get lost silently (the keyboard showed it).
 - Test: the height of the panel before and after, at the detail sizes S, M and L. Then the pictures with the drum
   machine again (guide-window-hot-swap, features and others) and the text of the guide.
- [ ] **RR-6 Drag the right edge of a MIDI clip to make it longer (user request, 2026-12-25), Arrangement view:** today
 the edge stops at the end of the content if "Loop" is off (`TimelineClip::trim_end`: `length.min(content - offset)`), so
 a new clip can only get shorter.
 - "Loop" off: the clip gets longer with empty bars, and the piano roll shows them as room for notes. "Loop" on: the
   content repeats, as today. Audio clips stay limited by their file.
 - The notes stay. A drag back hides notes but does not delete them. One drag is one undo step.
 - It holds for new, recorded and old clips, for MCP and the console (the same function), and for F4 where trim is used.
   The preview during the drag must show the same end as the result.
 - Tests: longer, shorter and longer again (all notes there), snap to the grid, a clip with an offset, a looped clip,
   undo, a window test with the drag. Change the guide ("Mouse") and "What's new".
- [ ] **RR-7 The "+" of the device chain is very wrong on Windows (user report, 2026-12-25):** the large "+" at the end of
 the chain (`src/gui/devices.rs`, `ADD_SIZE`) and its menu "Add effect". Details are open: a screenshot of the user. Check if it has
 the same cause as RR-1 (a size that changes in each frame, display scale).
- [ ] **RR-8 VST3 and CLAP plugins on Windows (user report, 2026-12-25):** errors in the window, the plugin panels are not
 right. Same plugins as on Linux. Details are open: the text of the messages.
 - Known: the plugin windows are made only for Linux (X11). `vst3/view.rs` gives no window on other systems, `clap_gui.rs`
   opens only floating CLAP windows there. The guide says so.
 - In 202: a clear state in place of errors ("no window on this system, use the knobs"), and the panel with the knobs is right.
- [ ] More findings of the user from the Windows build: the user looks for them now.

### Phase 203: Plugin windows on Windows (open, proposal)

- [ ] A Win32 parent window for the plugin (`window/`), VST3 `IPlugView` with the platform type `HWND`, CLAP GUI with the
 API `win32`, resize, display scale, the title, open and close with the project, plugin processes, the timer and message loop.
- [ ] Tests with `sounder-test-plugins` on the Windows computers of GitHub. The user tests real plugins by hand: this
 computer has no Windows.
- [ ] Order: the user decides if 0.6.0 waits for it.


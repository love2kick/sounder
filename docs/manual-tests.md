# Sounder manual tests

This file lists the tests that only a person can do: tests with the mouse, tests by ear,
and tests with audio or MIDI hardware, third-party plugins, AI agents and release packages.
The automatic tests (`cargo test --workspace`) cannot do these tests.

Each test has an ID, the source phase in `dev_plan.md`, the steps, the expected result and
a result line. Write the date, "pass" or "fail" and a note on the result line. Each section
starts with the functions that people use most.

If a test fails, write what you did and what you saw in the note. The next development
phase starts from the failed tests.

The line "Done by" under each test tells who does it:

- "a person": only a person can do the test.
- "automatic in part": the window tests do the named steps in `cargo test`. The test names
  are in `src/gui/window_tests.rs`. A person does the other steps. A test that is "off until
  phase N" shows a known defect: it runs with `cargo test window_tests -- --ignored`.
  (2026-12-17: phase 61 fixed all known defects, no window test is off.)

The window tests start the real Sounder window without a display and without an audio
device, then click, drag and press keys like a person. Run only them with
`cargo test window_tests`.

## Contents

- [Start](#start)
- [W: Window and mouse](#w-window-and-mouse)
- [K: Keyboard](#k-keyboard)
- [L: Listening](#l-listening)
- [A: Audio hardware](#a-audio-hardware)
- [M: MIDI hardware](#m-midi-hardware)
- [P: Plugins](#p-plugins)
- [G: AI agents (MCP)](#g-ai-agents-mcp)
- [R: Release packages](#r-release-packages)

## Start

1. Build and start Sounder from the source code: `cargo run --release`. The synths of
   Sounder (Sketch, Mono, Supernova, FM6 and Workstation) are part of the program.
2. The window opens with the demo project. Most tests use it. A save asks for a new file,
   so the demo folder does not change.
3. For a test that needs an empty project, start with `cargo run --release -- --no-demo`.
4. Keep your test projects and renders in one folder, for example `~/sounder-tests`.
5. To render a project without the window, run
   `cargo run --release -- song.sounder --export ~/sounder-tests/song.wav`.
6. In the window, File → Export writes WAV or FLAC files. Ctrl+Shift+P opens the command
   palette, F1 opens the help with all keys.
7. The log is on the standard error output of the terminal. Keep the terminal open: a
   failed test often has a line in it.

Result line format: `Result: date ____ · pass / fail · note ____`.

## W: Window and mouse

### W-001 Track, instrument and effect edits during play

Source: phases 14, 23.

Done by: a person.

1. Start the playback of the demo.
2. In the Session, Arrangement and Mixer views, add an audio track and a MIDI track with
   the right-click menu of a track header.
3. Add an instrument and two effects to the MIDI track. Remove one effect.
4. Remove the new tracks.
5. Undo each action with Ctrl+Z, then redo it with Ctrl+Shift+Z.

Expected: each action works in each view, the playback does not stop, and undo and redo
give back the same state.

Result: date ____ · pass / fail · note ____

### W-002 Device panel and knobs

Source: phases 23, 24, 48, 57.

Done by: a person.

1. Select a track with an instrument and effects. Open the "Devices" tab.
2. Drag a knob up and down. Drag it again with Shift. Double-click it.
3. Right-click a knob and type a value with a unit, for example `800 Hz`.
4. Collapse a device box. Save the project, open it again.
5. Click a device box, then press Delete, Ctrl+D, Ctrl+C and Ctrl+V.
6. Drag a device to a new place in the chain. Drag it with Ctrl to another track header.
7. Mark a parameter as a favorite. Open the section menu of a plugin with sections.
8. Make a chain of six effects. Collapse all boxes. Turn a knob in a collapsed box.
9. Click a box of the chain strip under the title row. Drag a strip box onto another one.
10. Scroll the chain to the right. Select another track, then the first track again.

Expected: Shift gives fine steps, a double-click sets the default, typed values use the
unit, the collapse state stays after the load, and a Ctrl drag copies the device. A
collapsed box shows one row of main knobs, and the six collapsed devices fit without a
scroll at 1400 points. A strip click selects the device and scrolls to it, a strip drag
moves it. Each channel keeps its own scroll position.

Result: date ____ · pass / fail · note ____

### W-003 Browser

Source: phases 26, 40, 54, 55, 56, 61.

Done by: automatic in part. `browser_drag_of_an_effect_to_a_track_header_adds_it` (step 3,
the track header), `browser_search_shows_the_result_count_or_tags` (step 14),
`browser_click_selects_a_row` (step 8, D17),
`browser_sample_folders_have_one_header_each_and_open` (step 17, D13),
`browser_samples_show_no_text_over_text` (step 19, D12). A person does the other steps.

1. Show the browser (Ctrl+Alt+B). Press Ctrl+F and type `reverb`.
2. Double-click an effect: it goes to the selected track.
3. Drag items to a track header, to a mixer strip, to a device chain, to an empty slot, to a
   drum pad, to a rack chain and to the "+ Effect" button of a pad chain.
4. Drag an effect from the browser onto the instrument box and onto a knob of the synth.
5. Drag a device from the chain onto the instrument box and onto a drum pad.
6. Drag an instrument onto an instrument box (hot-swap).
7. Drag an effect and drop it on an empty place of the browser, then on the transport bar.
8. Turn on "Preview". Click an audio file, then a synth preset of "Synth · Pad".
9. Drag an EQ slowly over the window. Look at the frames and the label next to the pointer.
   Hold it between two device boxes.
10. Drag an Arpeggiator onto the header of an audio track. Release it there.
11. Drag a device from the chain to the line "User presets: drop a device here" at the top of
    the browser. Type a name.
12. After a drop, click "Undo" in the message.
13. Drag a device from the chain onto a clip slot of another track in the Session view.
14. Type `zzzz` in the search. Then type `kick`.
15. Hold the pointer on the `kick` sample for 1 s, then on a synth preset.
16. Keyboard only: press Ctrl+F, type `supernova`, press Enter, press Enter again. Then press
    Ctrl+F, type `kick`, press Enter, press Down to the `kick` sample, press Space, press
    Enter. Press Esc, then Space.
17. Collapse and open some folders, search for `bass`, clear the search.
18. Click "Window" at the top of the browser. Double-click an item there. Click "Dock".
19. Open "Samples" and each of its folders (the demo has `audio` and `audio/drums`). Click a
    sample. Use a release build (`cargo run --release`) and a debug build (`cargo run`).

Expected: each drop puts the item at the drop place. During a drag, all places that take
the item have a thin frame, the place under the pointer has a strong frame, and the label
tells the result ("Add EQ to the end of 3 Bass"). Between two device boxes, the boxes move
apart. The Arpeggiator on the audio track shows a red frame and the reason, and the drop
shows the same reason. After each drop, a message names the result and has "Undo". Undo
removes the change. The new device is selected. The device drop on the browser saves a user
preset with the typed name. An effect on the instrument or on a
knob goes into the chain at the drop line. A device or an effect on a pad goes into the pad
chain. A drop on the browser does nothing. A drop on the transport bar shows the message
"Nothing takes the drop here". The hot-swap keeps the track, and the preview plays the file
and the preset (a chord for pad presets). `zzzz` shows "No item for 'zzzz'. Try a tag: …",
`kick` shows "2 results". The card of the sample shows its length, rate, tempo guess and a
waveform. The card of the preset shows the device and the tags. With the keyboard only,
Supernova goes to the selected track (or a new track), the `kick` sample plays on Space and
goes to the track on Enter, and the line at the bottom of the browser says what Enter does.
After Esc, Space plays the transport. The folders stay as you left them after the search. The
browser window shows the same list, and "Dock" puts it back. In step 19 each folder shows one
time ("audio (9)", "audio/drums (8)"), a click opens only that folder, and no text is on top
of another text (no red "widget ID" warnings in the debug build). A click on a sample selects
it, and the line at the bottom shows its length, rate and waveform.

Result: date ____ · pass / fail · note ____

### W-004 Session view launches

Source: phases 6, 15, 65.

Done by: a person.

1. Click slots and scene buttons to start and stop clips.
2. Set a clip to "Gate" and hold the mouse button on it. Set it to "Repeat" and hold.
3. Drag an audio file from the file manager onto an empty slot.
4. Drag a clip to another slot. Drag it with Ctrl. Drag a scene.
5. Open the launch settings window of a clip and the settings window of a scene.
6. Open the demo. Launch scene 3 ("Full"). While it plays, set 140 BPM in the BPM field.
   Press Ctrl+Z.

Expected: clips start on the launch grid, "Gate" plays only while you hold, Ctrl copies,
and the windows change the clip and the scene. In step 6, the loops (with "W" before the
name) play faster at once and stay on the beat of the metronome, with no click and no
gap when the new render comes. Ctrl+Z sets 120 BPM again in one step.

Result: date ____ · pass / fail · note ____

### W-005 Make and record MIDI clips

Source: phases 37, 47.

Done by: a person.

1. Add a MIDI track. Click "+ clip" in an empty slot (the text shows under the pointer).
2. In the Arrangement view, double-click an empty place of the MIDI track.
3. Turn on Draw mode and drag on an empty place of the MIDI track.
4. Arm the track. Open "Record ⏷" and set count-in to 1 bar. Stop the transport.
5. Click "● rec" in an empty slot of the armed track. Play notes with the computer keyboard.
6. On an unarmed track that plays a clip, click "+ clip" in an empty slot.

Expected: each "+ clip" click and each double-click makes a clip and opens it in the "Clip" tab. The slot shows
"3…" during the count-in and "● N bars" during the recording. In step 6, the playing clip
does not stop.

Result: date ____ · pass / fail · note ____

### W-006 Detail area and clip header

Source: phases 34, 36, 51, 57.

Done by: a person.

1. Click a MIDI clip. Press Shift+Tab to switch "Devices" and "Clip".
2. Change the clip name, the color, the length and the launch settings in the header.
3. Drag the start, the middle and the end of the loop brace. Type a value in "Loop from".
4. Play the clip and wait 30 seconds.
5. Make the window wider than 1600 points.
6. Drag the border between the devices and the editor. Close Sounder and start it again.
7. Make the window narrower again. Click "S", "L", then "M" in the title row. Drag the top
   edge of the detail area, then double-click it.
8. Open the "Devices" tab of a MIDI track and click "✎ Notes" in the instrument box. Do it
   again on a track without a clip.

Expected: the header changes the clip, the brace moves the loop, the green play line
follows the playback, and the panel keeps its height. A wide window shows the devices and
the editor side by side, and the dragged part stays after the start. The title row names
the channel or the clip and has the tabs on the right. "S", "M" and "L" give 240, 360 and
520 points, and a double-click on the edge gives 360. "✎ Notes" opens a clip of the track,
or a message says that the track has no clip.

Result: date ____ · pass / fail · note ____

### W-007 Piano roll gestures

Source: phases 35, 36.

Done by: a person.

1. Open a MIDI clip. Double-click to add a note. Ctrl+Alt+click to add a note off the grid.
2. Drag a note. Drag its right end and its left end.
3. Drag a note with Ctrl (copy) and with Shift (only time or only pitch).
4. Alt+drag on a note (velocity). Alt+click a note (mute).
5. Press Ctrl+Shift and turn the mouse wheel (row height). Turn the wheel with Ctrl (zoom).
6. Turn on "Clips of other tracks". Click a grey or purple note.

Expected: each gesture does its edit as one undo step, a muted note is grey with a line,
and a click on a note of another clip opens that clip.

Result: date ____ · pass / fail · note ____

### W-008 Piano roll lanes

Source: phases 16, 35, 47.

Done by: a person.

1. In the velocity lane, drag a line over several notes.
2. Select the "Chance" lane and drag a line.
3. Select a CC lane. Click to add points. Shift+drag on an empty place (ramp).
4. Drag the top edge of the lane.
5. Select "Key pressure" with a key in a clip that has no pressure data.

Expected: the line sets each value along the drag, the ramp has one point for each 1/64
note, the lane height stays after a restart, and the pressure lane opens.

Result: date ____ · pass / fail · note ____

### W-009 Piano roll menus and tools

Source: phases 35, 36.

Done by: a person.

1. Right-click a note. Use Quantize, Velocity, Chance, Length ×2 and Octave.
2. Right-click an empty place. Use "Paste here" and "Quantize all".
3. Open "Transform" and use strum, arpeggiate, chop and humanize.
4. Open "Generate…" and make an Euclid rhythm, a chord progression and a bass line.
5. Open the quantize settings (Ctrl+Shift+U) and change the strength.
6. Click the scale button in the transport bar and set A minor. Turn on "Snap new notes to
   the scale".

Expected: each function changes the notes as the user guide says, and the toolbar shows
the chord name of the selected notes.

Result: date ____ · pass / fail · note ____

### W-010 Step view and drum pads

Source: phases 17, 38, 47, 51.

Done by: a person.

1. Click a drum clip. Click pads, then click steps.
2. Alt+drag a step (velocity). Drag a line in the velocity lane.
3. Right-click a row name and use copy, paste, shift, fill, Random and Euclid.
4. Use "Pattern ⏷": double, halve, clear.
5. Drag the step count handle at the right end of the grid.
6. Set a choke group for two pads and a separate output for one pad.
7. Look at the slot of the clip in the Session view.

Expected: pads light when they play, the green frame follows the playing step, the slot
shows the steps under the name without overlap, and the choke stops the other pad.

Result: date ____ · pass / fail · note ____

### W-011 Synth panel

Source: phases 40, 48.

Done by: a person.

1. Add a MIDI track with the Synth. Open each page: Osc, Mix, Filter, Env, LFO, Matrix, FX,
   Voice.
2. Drag on a wave picture. Drag the filter curve handle. Drag the envelope handles.
3. Drag the badge "LFO 1" onto the Cutoff knob. Right-click a knob → "Modulate with…".
4. On the Matrix page, add a slot, change the amount, turn the slot off, remove the slot.
5. Put the synth into an instrument rack (Ctrl+G) and look at the macro row.

Expected: each drag changes the parameter, the knobs show modulation rings, the slot
switch stops its modulation, and the rack shows its 8 macros above the synth.

Result: date ____ · pass / fail · note ____

### W-012 Preset header

Source: phases 26, 40.

Done by: a person.

1. On the Synth, open the preset menu and select a category and a preset.
2. Click ◀ and ▶.
3. Change a knob: a dot shows after the name. Click "A/B", change a knob, click "A/B" again.
4. Click "A→B", "Init" and "Random".
5. Click "Save as…", type a name and tags, and save. Search the tag in the browser.

Expected: the presets load, A/B gives back each state, and the browser finds the new
preset by its tag.

Result: date ____ · pass / fail · note ____

### W-013 Racks

Source: phases 27, 48.

Done by: a person.

1. Add an "Instrument rack". Add two chains with a key split.
2. Set chain 1 to the Synth, chain 2 to "Sampler" and "Load sample…". Set a third chain
   to a CLAP plugin.
3. Map a parameter to macro 1. Change the macro name. Turn the macro.
4. Drag a device into a chain, out of it, and with Ctrl into another chain.
5. Add a drum pad chain. Select a device and press Ctrl+G.

Expected: each chain plays in its key range, the macro moves the parameter, and a rack
cannot go into its own chain.

Result: date ____ · pass / fail · note ____

### W-014 Visual feedback of devices

Source: phases 25, 48.

Done by: a person.

1. Play the demo. Look at the meters, the gain reduction of the compressor and the CPU
   value of each device.
2. Drag the handles of the EQ curve. Turn the wheel on handle 1 and Alt+drag handle 2.
3. Look at the spectrum and the envelope graphs.
4. Add an auto filter with a slow LFO.

Expected: the meters move with the sound, the Q changes with the wheel and the Alt drag,
and the auto filter curve moves with the LFO.

Result: date ____ · pass / fail · note ____

### W-015 Audio clip edits and warp markers

Source: phases 29, 51.

Done by: a person.

1. In the Arrangement view, use the clip bar controls: gain, transpose, reverse, fades.
2. Double-click an audio clip. In the warp view, double-click to add a marker, drag it,
   right-click it.
3. Play the clip and look at the play line in the warp view.
4. Drag two clips so that they overlap (crossfade).
5. Record two takes in a loop. Open the take lanes and drag over a part of take 1.

Expected: each control changes the sound, the markers move the audio, and the comp plays
the selected parts.

Result: date ____ · pass / fail · note ____

### W-016 Arrangement, tempo and automation

Source: phases 30, 48, 54, 56, 61, 62, 64, 71.

Done by: automatic in part. `ctrl_click_selects_two_clips_and_ctrl_d_duplicates_both` (step
4 with Ctrl+D and Ctrl+Z), `copy_and_paste_puts_the_copy_after_the_clicked_clip` (step 6),
`duplicate_button_duplicates_all_selected_clips` (step 15, D16),
`automation_lanes_show_the_target_and_the_values` (steps 16 and 17, D14 and D15). The
controller tests of phase 64 check the result of steps 19 to 22
(`manual_changes_override_return_master_and_crossfader_lanes`,
`automation_record_writes_master_and_return_lanes`, `a_touch_end_holds_the_last_value`,
`insert_time_moves_automation_and_takes`, `freeze_save_and_unfreeze_keep_the_sidechain`). The
tests of phase 71 do steps 24 and 26 in the window
(`a_drag_on_the_overview_moves_the_arrangement_view`,
`alt_arrow_keys_nudge_the_selected_clip`), and the controller and engine tests check the
result of steps 25, 27 and 28 (`a_scrub_plays_the_audio_at_the_pointer_and_stops_again`,
`delete_time_closes_the_gap_on_all_tracks_in_one_step`,
`ripple_delete_closes_the_gap_of_each_track`). A person does the other steps.

1. Right-click the ruler: add a locator and a tempo point. Drag the locator.
2. In the tempo lane, add a ramp and a time signature change.
3. In an automation lane, draw points (draw mode), select points with a box, bend a curve.
4. Ctrl+click two clips and change both.
5. Open the groove menu of a MIDI clip and select a groove of the pool.
6. Put the transport at bar 1. Click a clip at bar 1. Press Ctrl+C, then Ctrl+V twice.
7. Click an empty place of a row at bar 9. Press Ctrl+V. Use Edit → Paste in the menu bar.
8. Without the user guide: copy two clips of two tracks (Ctrl+click, Ctrl+C). Click an empty
   place of another track at bar 9 and press Ctrl+V. Press Ctrl+Z.
9. Drag on an empty place of a track from bar 2 to bar 4, with Shift over two tracks.
   Press Ctrl+D, then Delete, then Ctrl+Z. Press Ctrl+X and paste the range at bar 12.
10. Ctrl+drag a box over three clips. Shift+click the first and the last clip of a track.
11. Copy a MIDI clip and press Ctrl+V with an audio track selected.
12. Press Shift+Insert with the insert marker at bar 5. Press Insert on a MIDI track.
13. Copy a text in another program first, then copy a clip in Sounder and press Ctrl+V.
    Start Sounder with an empty system clipboard and do the same.
14. Click "?" next to the view buttons.
15. Ctrl+click two clips. Click "Duplicate" in the toolbar, then "Delete".
16. Set the fader of a track to -9 dB in the mixer. Click "A" on the track header and select
    "Volume". Do the same for a parameter of a device.
17. Hold the pointer on the line of a lane, then on a point. Drag the point. Open a session
    clip and select a clip envelope.
18. Play the demo in the Arrangement view. Hold a chord on the computer keyboard. Drag the
    BPM field from 120 to 140 and back (D19).
19. Add a volume lane to the master and a pan lane to a return track, each with two points.
    Play. Move the master fader and the pan knob of the return track. Click "Re-enable
    automation".
20. Turn on the automation recording (● Automation). Play. Move the master fader and the
    crossfader for two seconds each. Stop. Then move the fader of a track over a lane with a
    point later in the song, and let go of the fader.
21. Put a volume point at bar 3 on a track with a take lane. Press Shift+Insert with the
    insert marker at bar 2.
22. Put a compressor on track B with the side-chain from track A. Freeze track A. Save,
    close and open the project. Unfreeze track A.
23. Turn on the automation recording. Click "Touch": it changes to "Latch". Play over a
    pan lane with points later in the song. Move the pan knob of the track for one second
    and let go. Stop after two more bars.
24. Look at the overview strip above the ruler. Drag its frame to the right, then drag the
    right edge of the frame to the left. Click outside the frame. Right-click the strip and
    hide it, then show it again from the ruler menu.
25. Stop the transport. Hold Shift and drag slowly on the ruler over a drum loop, then
    fast. Let go. Play, and Shift+drag on the ruler again.
26. Select a clip. Press Alt+Right three times, then Alt+Shift+Left. Press Ctrl+Z.
27. Select a time range from bar 3 to bar 5 on one track. Press Ctrl+Delete. Press Ctrl+Z.
28. Turn on "Ripple". Delete a clip in the middle of a track. Drag a clip of a track one
    bar to the right.

Expected: the tempo and the meter change at the points, the curves play as drawn, and the
clip plays with the groove while the notes in the editor do not change. Each paste puts a
copy after the selected clip or at the clicked place, selects it, and shows "Pasted at bar
N". A thin line in the row and a triangle in the ruler show the place of the next paste.
In step 8 the two clips land on the clicked track and the track below it with the same
distance, and one Ctrl+Z removes both. In step 9 the range is a light box on two tracks,
Ctrl+D puts a copy after it, Delete clears it (the clips over its edges are cut).
"Clipboard: …" in the status bar names the copied clips. Step 11 shows "A MIDI clip needs a
MIDI track. Select a MIDI track and paste again." Step 12 moves the later clips one bar
and puts a new MIDI clip. Ctrl+C and Ctrl+V work in both cases of step 13. Step 14 opens
the Help window at the keys of the view. In step 15 the toolbar shows "… + 1 more", and both
buttons act on the two clips. In step 16 the new lane is a flat line at -9 dB (or at the knob
value), and its header shows the name of the target and the value at the play position.
The left edge of the lane shows the top, middle and bottom values. In step 17 a label next to
the pointer shows the time and the value ("5.3.400 · -9.0 dB"), also while the point moves.
An empty clip envelope shows the track value as a dashed line, and the header shows the
value. In step 18 the tempo changes smoothly: the loops follow the tempo at once, with no
jump and no click, no loop changes its pitch (also during the drag), and the held chord
does not restart (D50). In step 19 each manual change turns
off its lane (a notice names the lane), and "Re-enable automation" turns all of them on
again. In step 20 the master lane and the crossfader lane get the written points. After you
let go of the track fader, its last value stays for a short time and then the line goes to
the old point. In step 21 the volume point and the take clips move one bar later. In step 22
the compressor of track B keeps the side-chain from track A after the freeze, the save, the
open and the unfreeze. In step 23 the pan stays at its last value after you let go, until
the stop: the lane has a flat line from the release to the stop position, and the old
points after the stop stay. In step 24 the strip shows the clips of all tracks and a frame
for the visible part. The frame drag moves the view, the edge drag zooms, and the click
shows the clicked place. In step 25 the audio under the pointer plays while the pointer
moves (a slow drag plays on, a fast drag jumps), with no click and no metronome, and the
sound stops when the pointer stops or the button goes up. The play button does not light.
While the song plays, the drag moves the play position. In step 26 the clip moves three
quarter notes to the right, then one bar to the left (not before bar 1), and one Ctrl+Z
puts it back. In step 27 the range goes on all tracks, and all later clips, lanes, locators
and tempo points move two bars earlier. In step 28 the gap closes on that track only, and
the drag moves the later clips of the track with the clip.

Result: date ____ · pass / fail · note ____

### W-017 Mixer, groups and routing

Source: phases 5, 28, 71.

Done by: a person. `ctrl_click_on_solo_solos_one_track_only` does step 6 in the
Arrangement view, and `a_solo_safe_return_plays_while_another_return_is_soloed` checks the
sound of step 7 in the engine.

1. Move each control of a mixer channel: volume, pan, sends, mute, solo, arm.
2. Group two tracks. Open the routing menu and send a track to a return.
3. Set a side-chain on a compressor from another track.
4. Set the crossfader A and B and move it.
5. Drag a track to a new place.
6. Solo two tracks. Ctrl+click "S" of a third track, then Ctrl+click it again.
7. Make two return tracks with sends. Right-click "S" of return B and turn on "Solo safe".
   Solo return A.

Expected: each control changes the sound, the group sums its tracks, and the side-chain
moves the gain reduction. In step 6 only the third track has the solo after the first
Ctrl+click, and no track after the second. In step 7 the button of return B shows
"S safe", and return B plays while return A is soloed.

Result: date ____ · pass / fail · note ____

### W-018 File dialogs and drops from a file manager

Source: phases 5, 9, 11.

Done by: a person.

1. Use File → Open, File → Save as and File → Export. Use the system dialogs.
2. Drag an audio file and a MIDI file from the file manager onto a timeline track.
3. Drag a folder onto the browser.

Expected: the dialogs open and give the path to Sounder, the files go to the drop place.

Result: date ____ · pass / fail · note ____

### W-019 Export window

Source: phases 11, 32, 51.

Done by: a person.

1. Open File → Export. Set a bar range, FLAC, 16 bit with dither.
2. Export. Then export the session clips.
3. Start a long export and click "Cancel".
4. Export the mix of the demo. Then click "MIDI file…" and save `song.mid`.

Expected: the files have the set range and format, and a cancelled export leaves no file
and shows a message, not an error. After step 4 the notice and the export window give the
integrated loudness in LUFS and the true peak in dBTP of the mix (in orange above -1
dBTP). `song.mid` opens in another program with one track for each MIDI track and the
tempo of the project.

Result: date ____ · pass / fail · note ____

### W-020 Help, palette, info view and history

Source: phases 32, 41, 59.

Done by: automatic in part. `f1_opens_the_help_and_ctrl_shift_p_the_palette` (the help and
the palette open), `whats_new_fits_in_the_window_and_escape_closes_it` (step 11). A person
does the other steps.

1. Press Ctrl+Shift+P. Type `export midi` and run it. Type `> tracks` and run it.
2. Press F1. Open each tab. Search a key. Click a key in the table.
3. Press F2 and move the mouse over controls.
4. Press Ctrl+H. Click an old step.
5. Do an action that gives a message. Click the toast.
6. With an empty clipboard, right-click an empty place of an arrangement row. Hold the
   pointer on the grey "Paste here" item.
7. Click the Session view, select nothing, and press Ctrl+V, Ctrl+C and Delete.
8. Click a button that gives an error, for example "Halve" on a pattern of one step if
   it is not grey, or a console command with a wrong track number in the palette.
9. Delete a track with its menu. Click "Undo" in the toast.
10. Open "Messages". Do the same failing action two times. Select "Errors only".
11. Press F1 and click "What's new". Scroll the list. Press Escape.
12. Open the demo and change the tempo to 140 BPM. Look at the status bar.

Expected: the palette runs the command and shows the answer, the help key runs its action,
the info view describes each control, and the history goes back to the clicked step. A
grey item tells why it does nothing. Each key of step 7 shows a yellow status bar text for
2 seconds. An error from a button shows next to the button with a red frame. The delete
toast names the track, and "Undo" gives it back. The Messages window shows the repeated
error once with "(×2)", and the filter hides the other messages. The "What's new" window
fits in the window, its list scrolls, and Escape closes it. After the tempo change, the
status bar shows "Render… N" with a spinner for a short time, then the text goes away. No
action fails without a text.

Result: date ____ · pass / fail · note ____

### W-021 Layout at 1400 × 860 points

Source: phases 34, 41, 51.

Done by: automatic in part. `views_show_no_text_over_text_at_1400_by_860` (no text on top of
another text in the Session, Arrangement and Mixer views). A person looks at the cut texts,
the editors and the windows.

1. Set the window size to 1400 × 860 points.
2. Look at the Session, Arrangement and Mixer views, the "Clip" tab with the piano roll
   and the step view, the "Devices" tab with the Synth, Settings, the palette and the help.
3. Select a clip and look at the status bar.

Expected: no text is cut in a way that hides its meaning, no element covers another, and
all buttons of the status bar are visible.

Result: date ____ · pass / fail · note ____

### W-022 Versions of a project

Source: phase 70.

Done by: automatic in part. `each_save_makes_a_version_that_opens_as_a_copy` and
`twenty_five_saves_keep_twenty_versions_and_other_files` do the saves and the open in
`cargo test`. A person does the steps with the menu.

1. Save a project as `song.sounder`. Add a track and press Ctrl+S. Add one more track and
   press Ctrl+S.
2. Open File → "Versions…".
3. Click "Open as copy" on the second line.
4. Look at the folder `song.sounder.backups` next to the project file.

Expected: the window lists three versions with their UTC times, the newest first. Step 3
asks about unsaved changes if there are changes, then opens the project with one track
less. The title has the name "song (date UTC)" and no file: Ctrl+S asks for a new path.
The file `song.sounder` does not change. The folder has the three versions, at most 20 after
many saves.

Result: date ____ · pass / fail · note ____

### W-023 Sampler zones, track MIDI input and impulse drops

Source: phase 72.

Done by: automatic in part. `a_folder_of_samples_maps_the_notes_in_one_undo_step`,
`a_track_plays_the_midi_of_another_track_after_its_midi_effects` and
`an_impulse_file_belongs_to_a_convolution_reverb` do the edits in `cargo test`. A person
does the dialogs, the drops and the hover texts.

1. Make a folder with samples named by their notes, for example `piano_C3.wav`,
   `piano_E3_v60.wav`, `piano_E3_v127.wav`, `piano_G3_1.wav`, `piano_G3_2.wav`.
2. Add a Sampler to a MIDI track. Click "Load folder…" and select the folder. Also drop
   the folder from the file manager on the sample zone of a second sampler.
3. Point at each block of the zone map. Play C3, E3 soft and hard, and G3 four times.
4. Add a second MIDI track with a synth. In its MIDI input menu ("In") select the first
   track. Play the computer keyboard on the first track.
5. In the menu of the first track, select the second track as the MIDI input.
6. Add a "Convolution reverb" to a track. Open "Samples → impulses" in the browser and
   drag "Room.wav" on the impulse row of the reverb. Click "Use the factory space".

Expected: step 2 shows "Sampler: 5 zones" and a map with one block for each zone, the
white line at the root. The hover names the file, the keys, the root and the velocities.
G3 plays the two files in turn. In step 4 both tracks play: the second track plays the
notes of the first one after its MIDI effects. Step 5 shows an error about a cycle and
changes nothing. In step 6 the row shows "Impulse: Room.wav", then "Factory space: …".

Result: date ____ · pass / fail · note ____

### W-024 Drops of samples and their warp

Source: phase 73 (D54, D55, D56, D57).

Done by: automatic in part. `a_sample_dropped_on_a_lane_lands_on_the_timeline_at_the_pointer`,
`a_sample_dropped_on_a_lane_lands_with_a_high_detail_area`,
`a_sample_dropped_on_the_free_session_area_makes_a_track`,
`agent_drag_of_the_last_visible_browser_row_starts`,
`vocals_and_fx_sounds_get_no_loop_tempo` and `imported_loop_gets_warp` do the drops and
the tempo guesses in `cargo test`. A person listens and checks the pointer.

1. Set the project tempo to 100 BPM. Open "Samples → audio" in the browser.
2. Drag `vocal_count_in`, `fx_alien_shot` and a loop with no tempo in its name (copy
   `drums_main_120.wav` to `drums.wav` in one of your sample folders) on a track lane of
   the Arrangement view at bar 5, on an empty slot, and on the free area of the Session
   view under the clips.
3. Look at the label next to the pointer before each drop.
4. Play each new clip.
5. Scroll the browser list so that the last row is only half visible. Drag it by its
   visible part.
6. Click "L" in the title row of the detail area. Drag a sample to the lane of the lowest
   visible track in the Arrangement view (phase 74).

Expected: on a lane the label says "Put … on <track> at bar 5", and the clip starts at bar
5 on that track. On the free Session area each drop makes a new track. The loop plays at
100 BPM in time with the metronome and has a "W". The vocal and the FX sound play at their
own speed and have no "W". In step 5 the drag starts and the drop works. In step 6 the
views do not move during the drag, and the clip lands at the bar under the pointer.

Result: date ____ · pass / fail · note ____

### W-025 Duplicate a track with a modulator

Source: phase 74 (D61).

Done by: automatic in part. `a_duplicated_track_keeps_its_modulation_on_its_own_devices`
and `a_duplicated_track_keeps_its_modulation_on_a_device_in_a_rack` check the model in
`cargo test`. A person checks the window and listens.

1. Make a MIDI track with "Synth (classic)" and a "Filter". Add an "LFO" and map it to the
   cutoff of the filter ("Map", then a click on the cutoff knob).
2. Right-click the track and select "Duplicate".
3. Play a held chord on the copy.
4. Turn the LFO of the copy off (bypass).

Expected: the LFO of the copy shows the target "Filter · Cutoff", not "(gone)". The cutoff
of the copy moves with its own LFO. In step 4 the cutoff of the copy stops moving, and the
original still moves.

Result: date ____ · pass / fail · note ____

### W-026 Audio clip panel and warp at a glance

Source: phase 75.

Done by: automatic in part. `ctrl_shift_w_shows_the_labelled_panel_of_an_audio_clip`,
`w_turns_warp_of_the_selected_clip_off_and_on` and
`the_menu_and_the_hover_of_an_audio_clip_tell_the_warp` check the window in `cargo test`.
A person checks the mouse work and the look.

1. Open the demo. In the Arrangement view, click the clip "drums_main_120.wav".
2. Read the toolbar. Click the warp text ("W 120.0 Beats").
3. In the Clip tab, read the panel at the left. Change "Original" with ÷2, then ×2. Change
   "Gain" with a drag, then press Ctrl+Z one time.
4. Drag a warp marker in the warp view with "Snap" on.
5. Put the pointer on the clip in the Arrangement view, then on an audio slot in the
   Session view.
6. Right-click the clip. Select "Warp off", then right-click again and select "Warp on".
7. Press Ctrl+Shift+K (piano off), then W two times. Press Ctrl+Shift+W.
8. Click an audio slot in the Session view and look at the Clip tab.

Expected: in step 2 the Clip tab opens with the panel of the clip. In step 3 the rows have
labels (Warp, Original, Mode, Gain, Transpose, Reverse, Fade in, Fade out, Loop, Quantize),
the clip becomes two times as long and back, and one Ctrl+Z takes back the full drag. In
step 4 the marker lands on a 1/16 line of the bar ruler. In step 5 the hover text gives the
warp ("Warp 120.0 BPM, Beats" or "No warp: plays at its own speed"). In step 6 the "W" of
the clip goes and comes back. In step 7 the first W turns warp off, the second turns it on,
and Ctrl+Shift+W shows the Clip tab. In step 8 the same panel shows the slot clip, without
the Quantize row.

Result: date ____ · pass / fail · note ____

### W-027 Layout that fits the window

Source: phase 76.

Done by: automatic in part. `the_bars_of_each_view_fit_the_window`,
`the_arrangement_toolbar_is_one_row_with_a_selected_clip`,
`the_mixer_strips_fit_the_view_with_the_detail_area`,
`a_long_device_chain_scrolls_to_the_clicked_device_and_folds`,
`escape_closes_the_floating_window_with_the_focus`,
`the_devices_tab_follows_the_track_of_the_selected_clip`, `a_toast_shows_above_the_status_bar`,
`the_browser_list_takes_the_full_height` and `a_settings_change_applies_at_once` check the
window at 1400 × 860 points in `cargo test`. A person checks the look, the mouse work and
the second Sounder.

1. Start Sounder with a window of 1400 × 860 points and the demo. Look at the browser, the
   status bar and each view.
2. In the Arrangement view, click a clip. Click the clip name in the toolbar.
3. Show the Mixer view. Click "M", then "S" in the title row of the detail area. Open
   "▸ Routing and sends" of one strip.
4. Add five effects to one track. Click the last box of the chain strip. Click the name of
   an effect in its box.
5. With no track selected, click a slot clip in the Session view. Click the "Devices" tab.
6. Press F1, then open "History". Press Escape two times. Open Help again, click in the
   Session view and press Escape.
7. Open Settings and select "Light". Drag "Threads".
8. Save the demo as a project file. Start a second Sounder with the same file.

Expected: in step 1 the browser goes from the transport bar to the status bar, its list has
many rows and its bottom line is one line. The status bar shows "48 kHz · 240" with the
device in the hover text, and no text is cut. In step 2 the toolbar is one row, and the
menu has Split, Duplicate, Delete, Loop and Fit selection. In step 3 the faders are not cut:
at "M" the strips show the fold, at "S" all parts. In step 4 the chain scrolls to the last
device, a scroll bar shows at the bottom of the chain, and the click on the name folds the
box. In step 5 the Devices tab shows the track of the clip. In step 6 the first Escape
closes History, the second closes Help, and after the click in the view Escape does not
close Help. In step 7 the theme changes at once without "Apply", and the threads change
at the end of the drag. In step 8 the second Sounder asks "The project is open in another
Sounder" with "Open a copy" and "Open it here too", not "Recover the project?".

Result: date ____ · pass / fail · note ____

### W-028 Loop user: sampler warp, clip envelopes, scene tempo, cue output

Source: phase 77.

Done by: automatic in part. `the_sampler_turns_loop_follows_the_tempo_on`,
`a_timeline_clip_shows_its_clip_envelopes`, `a_scene_button_shows_its_tempo_and_meter`
and `the_cue_output_takes_the_preview_on_channels_3_and_4` check the window and the
engine in `cargo test`. A person checks the mouse work and the output device.

1. Add a MIDI track with the sampler. Drop a drum loop with a tempo in its name (for
   example `break_92.wav`) on the sampler box. Click "Loop follows the tempo".
2. Click "÷2", then "×2". Select another warp mode.
3. In the Arrangement view, double-click a clip. Click "Envelope" in the clip header.
   Select "Volume" and draw a ramp.
4. Right-click a scene in the Session view and open its settings. Set "Tempo" to 128 and
   the time signature to 3/4.
5. Open Settings. Turn "Cue output" on. Look at the master strip in the Mixer view.

Expected: in step 1 the BPM field shows 92 and a notice names the tempo of the file name. In
step 2 the BPM field shows 46, then 92, and a spinner shows while the render runs. In step 3
the envelope editor shows under the notes or the warp view. In step 4 the scene button shows
"1 128 3/4 ·" before the name. In step 5 the master strip shows "Cue" with a volume in dB, and the hover
text tells if the device has fewer than 4 channels.

Result: date ____ · pass / fail · note ____

### W-029 Click to hear: pads, step rows, zones, presets, warp markers

Source: phase 79 (D71, D73, D85).

Done by: automatic in part. `a_pad_click_plays_on_a_track_that_is_not_armed`,
`a_press_on_a_drum_pad_plays_it_and_the_release_ends_it`,
`a_click_gives_a_press_and_then_a_release`, `a_preset_of_another_instrument_gets_a_new_track`
and `a_drag_of_a_warp_marker_moves_it` check the engine and the window in `cargo test`. A
person checks the mouse work and the sound.

1. Make a new project. Drag "Drum machine" from the browser to the Session view. Do not
   arm the track. Click pad 1 near its top edge, then near its bottom edge.
2. Turn note repeat on (1/16). Hold pad 1 for one second, then release it.
3. Double-click a slot of the drum track. On the "Steps" page, click the name of row 1.
   Turn "Play steps" on and click a step cell.
4. Add a sampler track and load a folder of samples with "Load folder…". Click a zone in the
   zone map.
5. Select an audio track. Click the preset "Kick" of the drum machine in the browser. Then
   double-click it.
6. Open an audio clip with warp in the Clip tab. Turn "Snap" off and drag a warp marker.

Expected: in step 1 each click plays the pad: the top click is loud, the bottom click is
soft. In step 2 the pad repeats while you hold it and stops at the release. In step 3 the
row name and the step cell each play the pad one time. In step 4 the root key of the zone
plays while you hold the mouse button. In step 5 the click shows "Kick is a Drum machine
preset…" and the double-click makes a new drum machine track with the preset. The track
of step 5 keeps its instrument. In step 6 the marker stays where you release it.

Result: date ____ · pass / fail · note ____

### W-030 The first ten minutes: a beat from an empty project

Source: phase 84 (the beat walk of the v5.6 review).

Done by: automatic in part. `a_new_track_selects_itself_and_gets_the_keys`,
`the_session_grid_scrolls_to_the_selected_track`, `the_clip_tab_shows_a_clip_of_the_selected_track`,
`a_stop_with_follow_and_fit_show_the_start`, `the_scene_menu_copies_its_clips_to_the_arrangement`,
`export_writes_the_default_file_in_the_project_folder`,
`the_mixer_strip_has_no_remove_button_and_the_menu_deletes`, `a_new_device_scrolls_into_view`
and `whats_new_waits_for_the_second_start_and_is_short` check the window in `cargo test`. An
agent did the walk on 2026-12-18 through the MCP window tools (see the times below). A person
does the walk with a clock and writes the time of each step. Do not open the Help window.

1. Press Ctrl+N and click "Do not save". The Session view has one scene.
2. Double-click "Drum machine" in the browser.
3. Double-click the empty slot of the new track ("○ rec · 2×: new clip").
4. On the "Steps" page, click the steps of a kick, a snare and a hat pattern.
5. Press Space. Then click ▶ of scene 1. Press Space to stop.
6. Double-click "Synth" in the browser. Double-click its empty slot, turn on "Draw" and click
   four notes in the piano roll.
7. Press Home. Right-click the scene button "1" and click "Copy to the arrangement at the play
   head". Press Tab.
8. Press Ctrl+Shift+R and click "Export". Then click "Show in folder".

Expected: after step 2 the track is selected, its pads show in the Devices tab and "Keys"
names the track. In step 5, Space without arrangement clips shows "The arrangement has no
clips. Click ▶ of a scene or a slot to play the session clips.", and the scene plays the
pattern. In step 6 a new track comes: the drum track keeps its drum machine. In step 7 the
message says "Copied 2 clips to the arrangement at bar 1", and the Arrangement view shows the
two clips at bar 1. In step 8 the window shows "File: <project name>.wav", the file is in the
project folder (a project without a file: `Sounder/Recordings` in the home folder), and the
file manager opens at it.

Times of the agent walk (release build, `--device alsa:null`, about one second of wait after
each step, so the times are the work of the window, not of a person):

| Step | Time | Note |
|------|------|------|
| 1. New project | 1.1 s | One scene. |
| 2. Drum machine | 1.2 s | The pads show at once. |
| 3 and 4. Slot and pattern | 3.5 s | 14 steps. |
| 5. Hear it | 1.3 s | The message for Space, then ▶ of the scene. |
| 6. Bass | 3 s | Before the fix of phase 84 the double-click replaced the drum machine. |
| 7. Arrange | 3.1 s | Home, scene menu, Tab. |
| 8. Export | 4 s | "Untitled.wav" in `Sounder/Recordings`, 35x real time. |

Result: date ____ · total time ____ · pass / fail · note ____

### W-031 Ask the agent in the window

Source: phase 90.

Done by: automatic in part (`ask_the_agent_from_the_track_menu_puts_a_task_in_the_queue`,
`the_palette_asks_the_agent_about_the_project`, `the_proposal_bar_listens_keeps_and_throws_away`).
A person checks the look and the other menus.

1. Right-click a track header, a clip, a slot, a device title, the master strip, a
   sample in the browser and the ruler with a time selection. Each menu has "Ask the
   agent…" (the ruler: "Ask the agent about the selection…").
2. Click one of them. Choose a template, change the level, and click "Ask" with no
   agent connected.

Expected:
- Step 1: the agent panel opens with the scope of the thing that you clicked.
- Step 2: the template fills the text and the level. The task shows "waits", and the
  panel tells how to connect an agent. "Stop" removes the waiting task.

Result: date ____ · pass / fail · note ____

### W-032 Session view with free rows and one slot look

Source: phase 101.

Done by: automatic in part (`a_project_without_scenes_shows_free_rows_and_plus_clip_makes_a_scene`,
`full_and_empty_slots_have_one_size`, `a_sample_dropped_on_a_free_row_slot_makes_the_scene`).
A person checks the look.

1. Open a copy of `demo/tbm/tbm_v2.sounder` (no scenes). Show the Session view (Ctrl+1).
2. Move the pointer over the empty slots of a MIDI track and of an audio track.
3. Click "+ clip" in row 3 of a MIDI track. Press Ctrl+Z two times.
4. Arm a MIDI track. Click "● rec" in an empty slot, then click the slot again.
5. Drag a sample from the browser onto a slot of a free row of an audio track.
6. Click ■ in an empty slot of a track that plays a clip.
7. Open the demo project. Compare the full and the empty slots, the scene buttons, the
   track headers and the "Stop clip" row.
8. Make a new project with no tracks (Ctrl+N, then remove the tracks).

Expected:
- Step 1: a grid of 8 rows under each track. The scene buttons of the free rows show
  only the row numbers. The project has no scenes yet: a right-click on a row number
  opens no scene menu.
- Step 2: "+ clip" (MIDI) or "+ file…" (audio) shows in the slot under the pointer. Each
  empty slot shows a dim ■ on the left.
- Step 3: rows 1 to 3 become scenes, the clip editor opens the new clip. The first
  Ctrl+Z removes the clip, the second removes the three scenes.
- Step 4: the slot shows the count-in or "◌ Record at grid", then "● N bars". The
  second click ends the recording.
- Step 5: the rows down to the slot become scenes and the slot gets the clip.
- Step 6: the clip of the track stops at the next grid step.
- Step 7: all slots have the same size, corner radius and launch area. The rows and the
  columns line up. The toolbar has groups with separators.
- Step 8: the hint with the keys shows in the middle of the grid area.

Result: date ____ · pass / fail · note ____

### W-046 Synth step menus, knob rows and instrument labels

Source: D105 and D107 (phase 111).

Done by: automatic in part. The window tests
`a_click_opens_the_step_menus_of_each_synth` (W-046),
`the_synth_pages_show_full_step_names_and_all_knob_rows` and
`the_track_headers_show_the_instrument` (W-047) check the steps. A person checks the look.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` in a 1400 × 860 window.
   Select the track with Supernova. The detail area is at "M".
2. On the page "Osc", click the menu "Wave" of Osc 1 one time. Click "Saw" one time.
3. Right-click the same menu.
4. Look at the step menus of each page of Supernova, Synth v2, Mono, FM6, Workstation
   and Sketch.
5. Open the page "Insert" of Supernova.
6. Look at the track headers in the Session view. Point at the small line under a track
   name. Do the same in the Arrangement view and the Mixer.

Expected:
- Step 2: the list opens with the first click. The second click sets "Saw" and closes
  the list.
- Step 3: the knob menu shows "Default value" and MIDI learn.
- Step 4: no menu text ends with "…". Long names ("Supersaw", "Osc 1 and 2") show in
  full. The second knob row of the page "Osc" is in the detail area with its values.
- Step 5: the knobs of "Insert 1" and "Insert 2" show, also in this older project.
- Step 6: each Session header shows the instrument under the name ("Supernova",
  "Synth", "Drum machine", "Audio"). The hover text gives the full instrument name and
  the preset. The Arrangement header shows the instrument after a short name, the
  Mixer strip shows it in its instrument line.

Result: date ____ · pass / fail · note ____

### W-048 The source rail of the Mod kit

Source: D106 (phase 112).

Done by: automatic in part. The window tests
`the_source_rail_arms_a_source_and_a_click_on_a_knob_makes_the_route` (W-048),
`a_drag_from_the_source_rail_makes_a_route` and
`each_kit_synth_shows_the_rail_and_makes_a_route_with_clicks` check the steps 3 to 6
in all synths with the Mod kit. A person checks the look and the meters.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` in a 1400 × 860 window.
   Select the track with Supernova. The detail area is at "M".
2. Look at the "Sources" rail at the left of the page "Osc". Point at "LFO 1".
3. Click "LFO 1". Open the page "Filter" and click the knob "Cutoff".
4. Click "Amp env", then press Esc.
5. Drag "LFO 2" onto the knob "Resonance". Right-click "LFO 2" in the rail.
6. Click "◂" at the top of the rail. Click "▸".
7. Add a kit LFO on the "Mod" page with a route to "Cutoff". Play a held note.
8. Do the steps 3 and 5 with Synth v2, Mono, FM6 and Workstation.

Expected:
- Step 2: the groups have their colors and icons and a thin line between them. The
  hover text names the routes and the clicks.
- Step 3: the knobs that take a route get a halo in green. The click on "Cutoff" makes
  a route with 50 %: the knob shows a ring, "LFO 1" shows "1", the halos go.
- Step 4: the halos show in orange. Esc removes them. The value of "Cutoff" stays.
- Step 5: the drag makes a route. The menu shows the route with its amount,
  "Remove all routes" and "Edit...".
- Step 6: the rail folds to a strip of color dots. The knobs keep their size. "▸"
  opens it again.
- Step 7: the meter of the kit LFO moves while the note sounds and stops after it.
- Step 8: the same in each synth. The rail and the widest page fit in the panel.

Result: date ____ · pass / fail · note ____

### W-049 The skin of each synth

Source: phase 113 (the Fable review "synth identities").

Done by: automatic in part. The window tests
`each_synth_has_its_skin_and_a_cap_knob_turns` (W-049, both themes),
`the_sketch_panel_fits_700_by_160` and the unit test
`each_skin_keeps_the_contrast_in_both_themes` check the fills, the knob sizes, the
drag of a `Cap` knob, the Sketch page and the contrast. A person checks the look.

1. Open a project with one track of each synth: Synth, Supernova, Mono, FM6,
   Workstation, Sketch, Synth (classic) and Sounder Patch. Use a 1400 × 860 window
   and the dark theme.
2. Select each track and look at its device panel.
3. On Synth, click the tabs "Osc", "Filter", "Env" and "FX".
4. On Synth (classic), drag a knob up. Double-click it.
5. On Sketch, look at the panel and the header.
6. Select the light theme in the settings. Do the step 2 again.

Expected:
- Step 2: each synth has its own accent color on the knob arcs, the selected tab and
  the display lines. Mono has a warm panel and filled knobs with the names under
  them. FM6 has a navy panel and thin knobs. Supernova has a violet line along the
  top. Synth (classic) has filled knobs in sand.
- Step 3: the tabs are in four groups with separators. The signal path at the right
  lights "Osc", "Filter", "Amp" and "FX".
- Step 4: the knob turns and goes back to the default, as a ring knob does.
- Step 5: Sketch has one page without tabs. All knobs are in two rows. A small wave
  shows next to the knobs of Osc and LFO. The header has no "Random" and no "Mutate".
- Step 6: the same accents are darker, the text and the lines are easy to read.

Result: date ____ · pass / fail · note ____

### W-050 The instrument badge in the track headers

Source: D107 follow-up (phase 113).

Done by: automatic in part. The window test `the_track_headers_show_the_instrument_badge`
(W-050) checks the badges in the three views. A person checks the look.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` in a 1400 × 860 window.
2. Look at the track headers in the Session view.
3. Look at the Arrangement view and the Mixer.

Expected:
- Step 2: each header shows a small badge at the end of the instrument line: "SN" in
  violet for Supernova, "S2" in blue for Synth, "DR" in gray for the drum machine,
  "AU" for an audio track. A long instrument name gets "…", the badge stays.
- Step 3: the Arrangement header shows the badge after the name. The mixer strip shows
  it in front of the instrument name.

Result: date ____ · pass / fail · note ____

### W-051 to W-054 The home views of the synths

Source: phase 114.

Done by: automatic in part. The window tests `supernova_opens_on_the_unison_spread`
(W-051), `mono_opens_on_one_page_with_switches_and_the_sequencer` (W-052),
`fm6_opens_on_the_routing_with_the_selected_operator` (W-053) and
`workstation_opens_on_the_rompler` (W-054) check that each home view shows, that a
click in it changes a value, and that the Mod page and the preset header work. A
person checks the look and the use.

1. Open a 1400 × 860 window. Add a MIDI track with Supernova, one with Mono, one with
   FM6 and one with Workstation. Open the Devices tab of each.
2. Supernova: drag in the unison spread.
3. Mono: click a switch (for example "On" of Legato). Click a step box of the
   sequencer row. Click "SEQ ▸".
4. FM6: click an operator box in the graph, then the number 5.
5. Workstation: click a preset in the program list. Drag the level bar of T2.
6. Do steps 2 to 5 again in the light theme.

Expected:
- Step 2: the lines spread and grow with the pointer. The knobs "Control 1" and
  "Control 2" turn.
- Step 3: the switch lights. The box changes between a note and a rest. The full
  sequencer opens, "SEQ ▾" folds it again.
- Step 4: the box has a frame, the readout shows "OP n", the knobs of the page change
  that operator.
- Step 5: the LCD shows the preset name. The bar of T2 follows the pointer.
- Step 6: all texts and lines are easy to read.

Result: date ____ · pass / fail · note ____

### W-055 The full track name in the Session header

Source: phase 113 note (the names got "…").

Done by: automatic in part (`the_session_header_shows_the_full_track_name`). A person
checks the look.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` in a 1400 × 860 window.
2. Look at the Session track headers.

Expected:
- Step 2: the first line shows the track number and the name without "…" for a name
  of about 10 letters. The second line shows the instrument, the badge, and on a
  MIDI track the arm button and the activity mark.

Result: date ____ · pass / fail · note ____

### W-056 Window size, full screen, interface size and the last project

Source: phase 118 (U-1, U-2, U-6).

Done by: automatic in part
(`interface_size_150_makes_the_session_header_larger_and_the_tabs_fit`,
`interface_size_keys_change_the_zoom_and_keep_the_timeline_keys`,
`f11_sends_the_full_screen_command`, `a_recent_project_button_opens_the_project` and
the unit tests of `window_state` and `settings`). A person checks the real window
manager and a second monitor.

1. Remove `window:` from the settings file (or use a new user). Start Sounder.
2. Press F11 two times. Open View → Full screen, then press F11.
3. Press Ctrl+Alt+= three times, then Ctrl+Alt+0. Open Settings → Window and set
   "Interface size" to 150 % and "Larger text" on.
4. Make the window not maximized, give it a small size, move it. Close Sounder and
   start it again.
5. Move the window to a second monitor, close Sounder, remove the second monitor and
   start Sounder again.
6. Save a project, close Sounder and start it with no file.
7. Make a new project (Ctrl+N). Look at the Session view.

Expected:
- Step 1: the window opens maximized (with the title bar).
- Step 2: full screen goes on and off. The title bar goes away in full screen.
- Step 3: the controls and texts get larger in steps of 10 %, Ctrl+Alt+0 gives 100 %.
  150 % with larger text gives large text, and the view tabs fit the window.
- Step 4: the window opens with the size and the place of step 4, and with the
  interface size of step 3.
- Step 5: the window opens inside the remaining monitor.
- Step 6: the project of step 6 opens, and a toast names it.
- Step 7: the hint shows "Recent projects" with up to three buttons. A click opens
  the project.

Result: date ____ · pass / fail · note ____

## K: Keyboard

### W-034 View tabs like a web browser

Source: phase 102.

Done by: automatic in part (`a_click_on_each_main_tab_shows_its_view`,
`ctrl_tab_cycles_the_tabs_and_ctrl_numbers_pick_one`, `a_clip_editor_tab_opens_and_closes`,
`the_tab_order_survives_a_restart_of_the_window_layout`,
`the_tab_menu_moves_and_closes_tabs_and_agent_tabs_have_the_mark`,
`a_narrow_window_puts_the_last_tabs_into_the_overflow_menu`). A person checks the look
and the feel.

1. Open the demo project. Look at the tab bar at the top of the view.
2. Click "Arrangement", then "Mixer". Press Ctrl+Tab three times, then Ctrl+Shift+Tab.
   Press Ctrl+1, Ctrl+9 and Tab.
3. In the Session view, right-click a clip and click "Open as a tab".
4. Edit some notes in the tab. Look at the detail area at the bottom.
5. Right-click the header of a track and click "Open the devices as a tab".
6. Drag the device tab to the left of "Session". Right-click it and click "Move to the
   right".
7. Click in the browser search field and press Ctrl+W. Then click the clip tab and press
   Ctrl+W. Middle-click the device tab.
8. Open a clip tab again. Make the window narrow until "»" shows. Click "»".
9. Close Sounder and start it again with the same project.

Expected:
- Step 1: "Session", "Arrangement" and "Mixer" have icons and round top corners. The
  active tab has the color of the view and no line under it. "☰ Browser" and "?" are at
  the right end.
- Step 2: each click and key shows the view of the tab. Tab goes from Session to
  Arrangement to Mixer.
- Step 3: the tab "✎ <clip name>" with × opens and shows the clip editor in the large
  area.
- Step 4: the edits play. The detail area shows the devices and "The clip editor is in
  its tab".
- Step 5: the tab "<track name> devices" opens. The detail area shows the clip editor.
- Step 6: the order changes during the drag and with the menu item.
- Step 7: Ctrl+W in the search field closes no tab. The other Ctrl+W and the
  middle-click close the tabs. The last main view shows again.
- Step 8: the tabs get narrower, then "»" lists the tabs that do not fit.
- Step 9: the tabs open in the same order. The Session view is active.

Result: date ____ · pass / fail · note ____

### K-001 Computer keyboard piano

Source: phases 7, 23.

Done by: a person.

1. Arm a MIDI track. Press Ctrl+Shift+K.
2. Play notes on the keys A to K. Change the octave and the velocity.
3. Press Ctrl+Shift+K again and type in a text field.

Expected: the armed track plays, the status bar shows the octave and the velocity, and the
keys type text when the piano is off.

Result: date ____ · pass / fail · note ____

### K-002 Global shortcuts

Source: phases 13, 41, 61.

Done by: automatic in part. `window_opens_with_the_demo_and_tab_changes_the_view`,
`f1_opens_the_help_and_ctrl_shift_p_the_palette`, `tab_goes_through_all_views` (D18). A
person does the other keys.

1. Press F1 and open the "Global" tab.
2. Use each key of the table once: Space, Tab, Ctrl+Z, Ctrl+S, Ctrl+K, Ctrl+Shift+C,
   Ctrl+Alt+B, Ctrl+Shift+M, Ctrl+H, Ctrl+Shift+G and the others.

Expected: each key does the action of the table. Tab goes through all three views again and
again, and no button gets a focus frame.

Result: date ____ · pass / fail · note ____

### K-003 Clip editor keys

Source: phases 34, 35, 36, 54.

Done by: a person.

1. Double-click a timeline clip. Press Ctrl+C and Ctrl+V. Look at "Edit keys" in the status
   bar.
2. Click in the piano roll. Select a note.
3. Use Up, Down, Left, Right, Shift+Left, Shift+Right, Alt+Left and Alt+Right.
4. Use Tab, Shift+Tab, 1 to 9, 0, B and Esc.
5. Use Ctrl+A, Ctrl+C, Ctrl+V, Ctrl+D, Delete, Ctrl+U, Ctrl+Shift+U, Ctrl+E and Ctrl+L.

Expected: in step 1 the clip is copied (not the notes) and "Edit keys: Arrangement" shows.
After the click in step 2 it shows "Edit keys: clip editor". Each key does the edit of the
user guide (section 7), and the Session and Arrangement views do not get the keys while the
editor has the focus.

Result: date ____ · pass / fail · note ____

### K-004 Step input

Source: phases 36, 37, 47.

Done by: a person.

1. Arm the track of a MIDI clip and stop the transport. Press Ctrl+Shift+E.
2. Play notes and chords on the computer keyboard.
3. Press Right (rest), Left (back) and Backspace (back and remove).
4. Arm another track and play notes into the open clip.

Expected: the yellow band moves one grid step for each note or chord, and notes from the
other armed track go into the clip.

Result: date ____ · pass / fail · note ____

### K-005 Key map

Source: phase 32.

Done by: a person.

1. Right-click a scene button → map a key. Right-click a knob → map a key.
2. Open Ctrl+Shift+M and look at the list.
3. Press the mapped keys.

Expected: the keys launch the scene and change the knob, and the list shows each map.

Result: date ____ · pass / fail · note ____

## L: Listening

Use headphones or good speakers. Listen for clicks, noise, wrong timing and wrong levels.

### L-001 Export against live playback

Source: phase 11.

Done by: a person.

1. Play the demo and listen.
2. Export the demo to WAV and play the file in another program.

Expected: the file sounds the same as the live playback.

Result: date ____ · pass / fail · note ____

### L-002 Session launches and scenes

Source: phases 6, 15.

Done by: a person.

1. Turn on the metronome. Launch clips and scenes on the grid. Stop and switch them.
2. Make a short song with follow actions and scene tempos. Use legato launches.

Expected: the clips start on the grid with the metronome, the tempo changes on the launch
grid, and no launch, stop or switch makes a click.

Result: date ____ · pass / fail · note ____

### L-003 Synth presets

Source: phases 7, 39, 48.

Done by: a person.

1. Play each preset category of the Synth: bass, lead, pad, keys, pluck, arp, FX, drums.
2. Play chords of 17 or more notes with Synth (classic).
3. Play glide and mono presets.

Expected: no click, no crackle and no sudden level change. Voice stealing makes no click.

Result: date ____ · pass / fail · note ____

### L-004 Sampler and drum machine

Source: phases 7, 17, 38.

Done by: a person.

1. Play a sample at different pitches with the sampler.
2. Play a drum pattern against the metronome. Add swing. Use a choke group.
3. Turn on "Note repeat 1/16" and hold a pad.

Expected: the pitch is correct, the timing is on the grid, the choke makes no click, and
the synthesized drum voices sound clean.

Result: date ____ · pass / fail · note ____

### L-005 MIDI effects

Source: phases 16, 47.

Done by: a person.

1. Add an arpeggiator to a synth track. Launch the clip on the grid.
2. Set Swing to 50 % and Retrigger to Note.
3. Set the gate of the Note length effect to 50 % and 150 %.

Expected: the arpeggio starts on the grid, every second step comes late with swing, and the
gate changes the note length.

Result: date ____ · pass / fail · note ____

### L-006 Device parameters and bypass

Source: phases 8, 31, 48.

Done by: a person.

1. Turn each knob of each built-in effect fast while a drum loop plays.
2. Turn bypass on and off during the playback.
3. Change the chain after a reverb while the reverb tail plays.
4. Play each effect of phase 31 on a drum loop and on a pad. Use beat repeat on the grid
   with pitch decay.
5. Use the vocoder with a synth side-chain and with the "Pitch" carrier. Play a note into
   the tuner.

Expected: no zipper noise, no click on bypass, the reverb tail does not stop with a click,
and the tuner shows the played note.

Result: date ____ · pass / fail · note ____

### L-007 Racks

Source: phase 27.

Done by: a person.

1. Switch the chains of a rack with the chain selector while it plays.
2. Turn the macros fast.
3. Play pad chains of the drum machine.

Expected: the chain switch fades in 10 ms with no click, and the macros have no zipper
noise.

Result: date ____ · pass / fail · note ____

### L-008 Automation

Source: phases 10, 30.

Done by: a person.

1. Automate the volume, the pan, a filter cutoff and a send with fast curves.
2. Play the arrangement and export it.

Expected: no click and no zipper noise. The export sounds like the live playback.

Result: date ____ · pass / fail · note ____

### L-009 Warp and audio clips

Source: phases 9, 29, 46, 62, 67.

Done by: a person. `warped_demo_loops_follow_the_tempo_in_an_offline_render` checks the
timing of step 1 in an offline render. `warped_clip_keeps_its_pitch_before_the_render`
and `a_warped_slot_loop_keeps_its_pitch_before_the_render` check the pitch of a sine.

1. Set the tempo to 90 BPM, then 140 BPM, while the demo loops play. Then drag the BPM
   field slowly from 120 to 140 BPM. Import a loop with a tempo in its name (for example
   `drums_120.wav`) and a one-shot.
2. Play a loop in each warp mode: Beats, Tones, Texture, Re-Pitch, Complex.
3. Move warp markers. Listen to the loop seam fade, the clip crossfades and a transpose.
4. Play a warped loop over a tempo change and over a 3/4 bar.
5. Start Sounder with `--stream-threshold 1`, so all clips stream from disk. Play the demo
   and set 140 BPM.

Expected: in step 1 the loops follow the tempo at once, with no jump and no click, and no
loop changes its pitch, also during the drag (D50). For a moment the sound is a little
grainy, then it gets the quality of the warp mode. In step 5 the "W" of the loops is grey,
one notice says that warped clips stream from disk, and the loops keep their pitch and stay
on the grid with the grainy sound (D51). The imported loop gets warp with
its tempo ("Warp new loops" in Settings), the one-shot keeps its speed. The stretch quality
is good for the material of each mode, the seam and the crossfades have no click, and the
loop stays on the grid after the tempo change.

Result: date ____ · pass / fail · note ____

### L-010 Tempo map, tap and nudge

Source: phases 30, 32, 46, 62.

Done by: a person.

1. Play the arrangement over tempo changes and ramps. Export it.
2. Use Capture MIDI after you play a part.
3. Tap a tempo. Hold the nudge buttons while a warped clip plays with a drum track.

Expected: the tempo follows the map in the playback and in the export, and the capture
keeps the timing. While a nudge button is held, all tracks play about 3 % faster or slower
and the warped clip stays on the grid with the same pitch (D50). The press and the
release give no jump (D20).

Result: date ____ · pass / fail · note ____

### L-011 Groove

Source: phases 30, 48.

Done by: a person.

1. Apply a groove of the pool to a MIDI clip.
2. Set a live groove on another clip.

Expected: both clips play with the groove timing and velocities.

Result: date ____ · pass / fail · note ____

### L-012 Sounder synth plugins

Source: phases 19, 20, 21, 22.

Done by: a person.

1. Play the presets of Sketch, Mono, Supernova, FM6 and Workstation.
2. Load a SysEx bank into FM6 (`importsyx`) if you have one.
3. Compare with recordings of the reference hardware if you have them.

Expected: no click, no crackle and no aliasing that you can hear. Write what sounds
different from the reference.

Result: date ____ · pass / fail · note ____

### L-013 Graph changes during playback

Source: phases 4, 12.

Done by: a person.

1. Play the demo. Add a return track, remove a track, add and remove a plugin.

Expected: no click when the graph changes.

Result: date ____ · pass / fail · note ____

### L-014 Metronome and loops over time

Source: phases 2, 3.

Done by: a person.

1. Play the metronome at 60, 120 and 174 BPM against an external metronome for 10 minutes.
2. Play several loops against the metronome for 10 minutes.

Expected: no drift against the external metronome, and no click at the loop wrap.

Result: date ____ · pass / fail · note ____

### L-015 Modulators

Source: phase 69.

Done by: automatic in part. `map_mode_of_a_modulator_connects_the_clicked_knob` (window test)
does the map gesture of step 2 on a filter. `an_lfo_moves_the_cutoff_of_a_synth` and
`an_envelope_follower_on_the_drums_ducks_the_bass` in
`crates/sounder-engine/tests/modulation.rs` render the setups of steps 2 and 5 offline. A
person does the other steps and listens.

1. Make a MIDI track with "Synth (classic)" and a clip with long notes. Add an LFO from the
   browser (Audio effects → LFO) to the track. Set Sync to 1/4.
2. In the LFO box, click "Map", then click the Cutoff knob of the synth. Play the clip.
3. Move the amount slider of the target from 50 % to -50 % and back. Press Ctrl+Z.
4. Make an audio track with a bass loop and an audio track with a drum loop. Add an
   envelope follower to the bass track. Right-click its title → Side-chain → the drum track.
5. Click "+ Target" → Volume in the follower box. Set the amount to -60 %. Play both.
6. Turn the follower off with its power button. Remove the drum track.

Expected:

- Step 2: the knobs of the track get a frame in the color of the LFO, and the Cutoff knob
  gets a ring in the same color with a dot that moves with the LFO. The filter opens and
  closes on each quarter note. The Cutoff value of the knob does not move.
- Step 3: a negative amount moves the filter the other way. One Ctrl+Z takes back the
  whole drag of the slider.
- Step 5: the bass gets quieter on each drum hit and comes back after it (a side-chain
  without a compressor). No click at the start or the end of a duck.
- Step 6: the bass plays at its fader level. With the drum track gone, the follower follows
  the bass itself.
- The project does not get the unsaved mark while the transport plays and nothing changes.

Result: date ____ · pass / fail · note ____

### L-016 Loudness meter and mastering chain

Source: phase 70.

Done by: automatic in part. The meter tests in `crates/sounder-dsp/src/loudness.rs` use
the EBU test signals. A person compares with another meter and listens.

1. Play the demo in the Arrangement view from the start. Look at the master strip in the
   Mixer view: "… LUFS … dBTP".
2. Add a loudness meter (Audio effects → Loudness meter) to the master. Play to the end.
3. Click the master loudness text and the "Reset" button of the meter while it plays.
4. Load the rack preset "Mastering chain" (Audio effect rack) on the master. Turn the
   macro "Loudness" until the integrated value is near -14 LUFS. Export the mix.
5. Measure the exported file with another loudness meter (for example `ffmpeg -i mix.wav
   -af ebur128=peak=true -f null -`).

Expected: the master strip and the meter show the same integrated value and true peak
within 0.2. The bar moves with the music, the line marks the momentary value and the
mark the target. A reset starts the integrated value, the range and the true peak again,
and a new play start clears the master values. The mastering chain makes the song louder
without a clear distortion, and the true peak stays near -1 dBTP. The values of the
export and of the other meter are within 0.3 LU and 0.3 dB.

Result: date ____ · pass / fail · note ____

### L-017 Convolution reverb and sampler zones

Source: phase 72.

Done by: a person. `the_output_is_the_direct_convolution_one_block_later` checks the
math and `zones_of_one_group_take_turns` the turns.

1. Put a "Convolution reverb" on a return track. Send a drum track and a vocal to it.
   Select each factory space (Room, Plate, Hall) with the Space knob while the demo plays.
2. Turn Pre-delay from 0 to 100 ms, and Wet from 0 to 1.
3. Drag `impulses/Hall.wav`, then an impulse file of your own, on the impulse row.
4. Play a sampler with a folder of velocity layers and round-robin files.

Expected: each space sounds like its name, the tail is smooth and has no clicks or
metallic ringing. A change of the space gives a short gap (the device starts again). The
pre-delay moves the start of the tail, the wet knob has no zipper noise. The dry signal
stays in time with the other tracks (the latency of 512 frames is compensated). The
sampler changes the sample with the velocity, the round-robin files alternate, and the
pitch follows the root of each zone.

Result: date ____ · pass / fail · note ____

### L-018 Warp on a sample with no beat

Source: phase 73 (D54, D58).

Done by: automatic in part. `warp_on_a_pad_with_no_beat_gives_two_bars_at_the_project_tempo`,
`the_length_rule_gives_the_tempo_nearest_to_the_project` and
`a_clip_that_streams_from_disk_gets_warp` check the tempo. A person listens.

1. Set the project tempo to 128 BPM. Put a pad sound of 3.75 s with no beat and no tempo
   in its name on a track.
2. Select the clip and turn "Warp" on.
3. Click "÷2", then "×2".
4. Put a file longer than one minute with a tempo in its name (`song_96.wav`) on a track.
   Change the project tempo.

Expected: step 2 shows the notice "Warp on: 2 bars at 128.0 BPM …" and the clip is 2
bars long. "÷2" makes the clip 4 bars long and "×2" makes it 2 bars again, with the same
pitch. In step 4 the long file has a grey "W" and follows the tempo with the same pitch.

Result: date ____ · pass / fail · note ____

### L-019 Convolution reverb: new space, round robin sets

Source: phase 74 (D59, D60).

Done by: automatic in part. `a_new_space_after_a_swap_gives_the_tail_of_the_new_space`,
`a_reverb_sounds_after_its_impulse_file_loads` and
`each_round_robin_set_takes_its_own_turns` check the audio in `cargo test`. A person
listens.

1. Put a "Convolution reverb" on a track with "Space" at Room. Play a held chord.
2. While the chord plays, set "Space" to Hall.
3. Save the project with an impulse file on the reverb (drop a WAV file from the browser on
   the impulse row). Close and open the project. Play the track.
4. Load a folder with two round robin samples for each of two notes into a Sampler (for
   example `piano_C3_1.wav`, `piano_C3_2.wav`, `piano_C4_1.wav`, `piano_C4_2.wav`). Play
   C3, C4, C3, C4.

Expected: in step 2 the tail becomes long like a hall. In step 3 the reverb sounds after
the open, with the tail of the impulse file. In step 4 each note plays its first sample,
then its second sample.

Result: date ____ · pass / fail · note ____

### L-020 Quantize audio of a loose drum loop

Source: phase 75.

Done by: automatic in part. `quantize_audio_puts_loose_clicks_on_the_grid` and
`quantize_audio_at_half_strength_moves_the_clicks_half_way` check a render in
`cargo test`. A person listens.

1. Record or import a drum loop that is not on the beat (a live take). Put it on the
   timeline at a bar line. Turn the metronome on and play it.
2. Right-click the clip, select "Quantize audio", keep "Strength" at 100 % and select
   "To 1/16". Play the clip.
3. Press Ctrl+Z. Set "Strength" to 50 % and quantize again. Play the clip.

Expected: in step 2 the hits play on the clicks of the metronome, with no doubled or lost
hits, and the sound of the drums does not change. A notice tells the number of hits. In
step 3 the hits are half way between the take and the grid.

Result: date ____ · pass / fail · note ____

### L-021 Loop user: sampler warp, clip envelopes, scene tempo, cue output

Source: phase 77.

Done by: automatic in part. `a_warped_sampler_sample_plays_its_render_at_the_same_pitch`,
`warp_on_takes_the_name_tempo_and_renders_for_the_project_tempo` and
`timeline_clip_envelope_plays_with_the_clip_and_replaces_the_track_lane` check the render
in `cargo test`. A person listens. Step 5 needs an output device with 4 or more channels
and headphones on the outputs 3 and 4.

1. Load a drum loop into the sampler and turn on "Loop follows the tempo". Hold C3 (the root)
   while the transport plays with the metronome.
2. Change the project tempo from 120 to 100 BPM, then to 140 BPM. Hold C3 again. Play C4.
3. Draw a volume ramp in the clip envelope of a timeline clip. Play over the clip and past its
   end.
4. Give a scene a tempo of 140 BPM and launch it while another scene plays at 120 BPM.
5. Turn "Cue output" on in Settings. Click a sample in the browser while the song plays.

Expected: in step 1 the loop plays in time with the metronome. In step 2 the loop follows each
tempo with no change of pitch. C4 plays the loop one octave higher. In step 3 the volume follows
the ramp while the clip plays, and the track volume (or its automation) is back after the clip.
In step 4 the tempo changes on the launch grid step and the warped loops follow it. In step 5
the preview plays only in the headphones (outputs 3 and 4), not in the speakers.

Result: date ____ · pass / fail · note ____

### L-022 Two Sounders on one project, a stop by SIGTERM

Source: phase 79 (D72, D83).

Done by: automatic in part. `a_stop_by_sigterm_keeps_the_autosave_of_unsaved_changes` and
`file_open_of_a_project_of_another_sounder_asks_and_keeps_its_autosave` check the
controller in `cargo test`. A person checks the windows.

1. Save a project as `song.sounder`. Change it (add a track), then wait 30 seconds.
2. Start a second Sounder. Open `song.sounder` with File → Open.
3. Answer "Open a copy". Close the second Sounder.
4. In a terminal, stop the first Sounder with `kill -TERM <its PID>`.
5. Start Sounder again with `song.sounder`.

Expected: in step 2 the second Sounder asks "The project is open in another Sounder". In
step 3 the autosave of the first Sounder stays. In step 4 the window closes without a
question. In step 5 Sounder offers to recover the unsaved changes of step 1.

Result: date ____ · pass / fail · note ____

## A: Audio hardware

### A-001 Real-time priority and worker threads

Source: phases 13, 52, 54, 56, 62, 80, 81.

Done by: a person.

1. Start Sounder on a real audio device. Type `info` in the console (`--console`) or in the
   palette (`> info`).
2. Play a project with many tracks while another program uses the CPU.
3. Set Settings → Worker threads to 3. Play again.
4. Start with `SOUNDER_FRAME_STATS=5` and look at the frame times in the log.
5. Stop the transport. Select a MIDI track with the synth, so its panel shows. Do nothing
   for 10 s and look at Sounder in `top`.
6. Play the demo in the Arrangement view for 10 s and look at Sounder in `top -H`. Set
   Settings → Play frame rate to 60 fps and do it again.
7. Start Sounder with no input device (or Settings → Input: none). Arm an audio track and
   play (D26).
8. Play the demo, stop it during a loud part and listen for 10 s. Then click a pad of the
   drum machine and play again (phase 80).
9. Start Sounder with a new settings file (or move the old one away). Look at Settings →
   Worker threads and at the CPU text of the status bar while the demo plays and after the
   stop. Put a convolution reverb with the Hall space on a return track and play the demo
   with the block size 64 (phase 81).

Expected: `info` shows "Real-time: on". No dropout in steps 2 and 3. Write which worker
setting gives fewer dropouts. The frame time stays under 16 ms. In step 5 the log shows
about 4 frames per second, and Sounder uses less than 3 % of a core plus the audio thread
(the "CPU" figure of the status bar). In step 6 the window thread uses about half of the
CPU at 30 fps than at 60 fps, and the play head moves without jumps. In step 7 the audio
does not stop and the armed track is silent. In step 8 the reverb and the delay tails ring
out to the end, the "CPU" figure of the status bar falls to about 1 % after the tails, the
pad plays at once and the play start has no click. In step 9 the worker threads are the
physical cores less one (3 on a 4-core processor), the status bar shows "CPU x % · workers
3 × y %" while the demo plays and "CPU idle" a moment after the stop, and the reverb gives
no dropout.

Result: date ____ · pass / fail · note ____

### A-002 Input monitoring and recording

Source: phases 9, 29, 46.

Done by: a person.

1. Connect a microphone or an instrument. Set the input channels of an audio track.
2. Set Monitor to "In", then to "Auto". Arm the track and play.
3. Record with the monitoring on, with count-in, and with punch in and punch out.
4. Record two tracks at the same time from two inputs.
5. Record for 10 minutes and listen to the end.

Expected: the monitoring has a short and constant delay, the recording is on the grid, and
there is no click or drift after 10 minutes.

Result: date ____ · pass / fail · note ____

### A-003 Resample recording

Source: phase 46.

Done by: a person.

1. Set the audio input of an armed track to "Resampling (master output)". Record while the
   transport plays.
2. Set the input of another track to a track. Record.

Expected: the new clips have the sound of the master and of the track, at the same time
position.

Result: date ____ · pass / fail · note ____

### A-004 Recording placement with a loopback cable

Source: phase 9.

Done by: a person.

1. Connect the output to the input with a cable.
2. Record the metronome on an audio track.

Expected: the recorded click is on the metronome click, ±1 ms.

Result: date ____ · pass / fail · note ____

### A-005 Device and sample rate changes

Source: phases 3, 11.

Done by: a person.

1. Change the device from 48 kHz to 44.1 kHz and back in Settings while a project plays.
2. Open the demo on a 44.1 kHz device.

Expected: the tracks load again and play at the correct speed and pitch.

Result: date ____ · pass / fail · note ____

### A-006 Lost device

Source: phase 1.

Done by: a person.

1. Disconnect a USB audio interface while Sounder plays.
2. Connect it again.

Expected: Sounder does not stop. It shows a message and can use the device again.

Result: date ____ · pass / fail · note ____

### A-007 Audio hosts

Source: phase 1.

Done by: a person.

1. Run Sounder with JACK and with the native PipeWire host (build with the `cpal`
   features `jack` and `pipewire`).

Expected: Sounder plays and records with each host.

Result: date ____ · pass / fail · note ____

### A-008 Slow disk

Source: phase 3.

Done by: a person.

1. Put 8 long audio files on a USB stick. Play them on 8 tracks.

Expected: no dropout. The streaming reads the files in time.

Result: date ____ · pass / fail · note ____

### A-009 Window cost while playing

Source: phases 59, 68.

Done by: a person.

1. Start Sounder with `SOUNDER_FRAME_STATS=5` on a real audio device. Open the demo.
2. Play the demo for 15 s in the Session view, then in the Arrangement view, then in the
   Mixer. Keep the pointer out of the window.
3. In each view, read the last "Frame times" line of the log, and the window thread of
   Sounder in `top -H` (the thread with the name `sounder`).
4. Zoom in and out in the Arrangement view while the demo plays. Scroll the Mixer to its
   right end.

Expected: the log shows about 30 frames per second ("Play frame rate" 30). The window
thread uses less than 8 % of a core in each view. The waveforms, the meters and the strips
look the same as before phase 68, also after the zoom and the scroll.

Result: date ____ · pass / fail · note ____

### A-010 External instrument with a loopback cable

Source: phase 72.

Done by: automatic in part. `the_measure_of_an_external_instrument_finds_the_delay_of_a_cable`
measures a delay line in the graph. A person uses a real cable and a hardware synth.

1. Connect the audio output 1 and 2 to the input 1 and 2 with a cable. Start Sounder on
   this device.
2. Add a MIDI track with "External instrument". Set Input 1, Channels Stereo. Click
   "Measure". Turn the output down before the click if a speaker is on the output.
3. Remove the cable. Connect a hardware synth: MIDI out of the computer to the synth, the
   audio of the synth to input 1 and 2. Set the MIDI output ("Out") of the track to the
   port of the synth.
4. Record a MIDI clip on the track and play it with a drum loop.

Expected: step 2 shows "Latency of the instrument: … ms" and the Latency knob takes the
value, the round trip of the device (often 5 to 30 ms). Without the cable the message
says that no click came back. In step 4 the synth plays in time with the drums, also in
an export.

Result: date ____ · pass / fail · note ____

### A-011 Control surfaces: Mackie Control and Launchpad

Source: phase 78.

Done by: automatic in part. The tests in `src/controller/surfaces.rs` and
`crates/sounder-io/src/surface.rs` send the bytes of a surface through a fake port and
check each byte that goes out. A person uses a real surface.

1. Connect a Mackie Control surface (or a surface in its MCU mode). In Settings →
   Controllers click "+ Add a controller", select "Mackie Control", its "In" and "Out"
   ports. Click "Test".
2. Open the demo. Move fader 1, turn V-Pot 1, press Mute and Solo of strip 1.
3. Move the volume of track 1 with the mouse.
4. Press Bank ▶, then Bank ◀. Press Play, Stop, Cycle.
5. Connect a Launchpad X, Mini MK3 or Pro MK3. Add it with its protocol and ports.
6. In the Session view, press a pad with a clip, a pad of an empty slot, and a scene
   button. Press ▼ and ▶ of the top row.

Expected: step 1 lights all lights for two seconds, then the surface shows the tracks.
In step 2 the volume, pan, mute and solo of track 1 change in the window, and the lights
follow. In step 3 the motor fader moves. Step 4 shows tracks 9 to 11 on the display,
then tracks 1 to 8, and the transport follows. In step 6 the pad flashes green, then
pulses green while the clip plays. The empty slot stops the track, the scene button
launches the scene, and the arrows move the grid. No light flickers, and the meters move
without delay.

Result: date ____ · pass / fail · note ____

### A-012 Window cost while stopped and while playing

Source: phases 68, 82.

Done by: automatic in part. `a_stopped_engine_wakes_the_window_only_for_news` and
`a_wake_asks_the_window_for_a_frame` check the wake signal. A person checks the window
on a real audio device.

1. Start Sounder with `SOUNDER_FRAME_STATS=5` on a real audio device. Open the demo. Keep
   the pointer out of the window.
2. Wait 20 s in the Session view, the Arrangement view and the Mixer with the transport
   stopped. Read the "Frame times" lines of the log and the window thread of Sounder in
   `top -H` (the thread with the name `sounder`).
3. Play the demo for 15 s in each view and read the same values.
4. Stop the transport. Watch the meters of the Mixer.
5. With the transport stopped, play notes on a MIDI keyboard or click a drum pad. Move a
   mapped MIDI controller. Let an agent call a tool.
6. Open the stress project of the v5.6 review (64 tracks, 192 clips) and do steps 2 and 3.

Expected: in step 2 the log shows 0.5 frames a second (one frame each 2 s) and the window
thread uses 0.1 % of a core or less. In step 3 the log shows about 30 frames a second. In
step 4 the meters fall to zero in about 1.5 s, then the frames stop. In step 5 the
instrument light, the meters, the mapped knob and the agent panel react at once (within
0.1 s). Step 6 gives the same frame rates.

Result: date ____ · pass / fail · note ____

### A-013 A big project

Source: phase 83.

Done by: automatic in part. `big_project_costs` and `big_project_frames` (ignored
tests, run with `SOUNDER_STRESS=<file>`) measure the text, the load and the frames.
`the_texts_of_the_check_and_the_autosave_come_from_a_worker`,
`a_play_an_edit_and_a_save_while_the_audio_loads_keep_the_clips` and
`slots_with_the_same_loop_share_one_render` check the behaviour. A person checks the
feel on a real audio device.

1. Open a project with 64 tracks and 16 scenes full of loops (the stress project of
   phase 83, made by `scenes.py` from the stress project of the v5.6 review).
2. Look at the window while the project opens. Play at once, add a track and save.
3. Scroll and zoom the Arrangement view fast. Scroll the Session grid.
4. Move a fader for 10 s. Wait for the autosave (30 s).
5. Read the memory of Sounder in `top`.

Expected: in step 2 the window shows the project at once, the audio clips are grey with
"loading…" for a moment, and the play, the edit and the save work. Steps 3 and 4 give
no stop of the window. In step 5 the memory is under 600 MB (one render for each loop
and tempo, not one for each slot).

Result: date ____ · pass / fail · note ____

### A-014 CPU of a project with many synths

Source: phase 85 (D86).

Done by: automatic in part. `workers_park_at_once_after_the_block_ends`,
`a_light_project_plays_on_the_audio_thread_only`, `a_heavy_project_uses_the_workers`
and `a_track_with_a_drive_sleeps_after_its_tail` check the causes. A person checks the
load on a real audio device.

1. Open `tbm/tbm.sounder` (the song of the MCP test, 9 MIDI tracks with Synth version 2),
   or another project with 8 or more synth tracks and drive effects.
2. Play the song for 30 s. Read the CPU of Sounder in `top` (all threads together).
3. Stop. Wait 15 s. Read the CPU again.
4. Read the status bar: "CPU x % · workers n × y %".

Expected: in step 2 Sounder uses less than one core (the program measured 54 % with
`alsa:null`, before phase 85 the user saw 200 %). In step 3 Sounder uses under 5 %. In
step 4 the workers show 0 % while the song is light, and a load when the block load goes
over half of the block.

Result: date ____ · pass / fail · note ____

### A-015 Freeze and convert a heavy project

Source: phase 86.

Done by: automatic in part. `freeze_renders_clips_and_slots_and_keeps_the_mixer_lanes`,
`freeze_all_is_one_undo_step`, `a_frozen_track_stays_frozen_after_a_save_and_a_load`,
`convert_to_audio_has_no_original`, `a_heavy_project_names_the_costly_tracks_once`,
`the_arrangement_track_menu_freezes_one_midi_track`,
`the_edit_menu_freezes_all_midi_tracks_and_shows_the_progress` and
the MCP test `an_agent_freezes_and_unfreezes_a_midi_track` check the steps. A person
checks the sound and the load on a real audio device.

1. Open a copy of `tbm/tbm.sounder`. Play it and read the CPU of the mixer strips.
2. Choose Edit → **Freeze all MIDI tracks**. The status bar shows "Freezing tracks: …
   done" and the track headers show "Rendering…". Wait until the status bar shows no
   render (the program measured 12 to 14 s for the 9 tracks).
3. Play the song again. Listen: it sounds the same as in step 1. Read the CPU.
4. Press Ctrl+Z once: all tracks are MIDI tracks again.
5. Press Ctrl+Shift+Z. Save, close and open the project: the tracks are still frozen.
6. Right-click one track header in the Arrangement view → **Back to MIDI…** →
   **Back to MIDI**: the instrument is back.
7. Right-click the header of another MIDI track in the Arrangement view → **Freeze to
   audio**: only that track becomes a frozen audio track.

Expected: in step 3 Sounder uses much less CPU (the program measured 79 % of one core
before and 16 % after the freeze with `alsa:null`). The sound is the same.

Result: date ____ · pass / fail · note ____

### W-032 Freeze a MIDI clip to audio in its place

Source: phase 93.

Done by: automatic in part. `a_freeze_puts_one_audio_clip_in_the_place_of_each_midi_clip`,
`a_frozen_clip_can_be_cut_and_the_unfreeze_gives_the_midi_back`,
`the_clip_menu_freezes_the_track_and_back_to_midi_restores_it` and the MCP test
`an_agent_freezes_and_unfreezes_a_midi_track` check the steps. A person checks the
look, the sound and the edits.

1. Open a copy of `tbm/tbm.sounder`. In the Arrangement view, right-click a MIDI clip
   of the Bass track → **Freeze track to audio**.
2. Wait until the status bar shows no render. Look at the Bass track.
3. Play the song. Listen to the bass.
4. Split one bass audio clip (S), move a part, add an effect to the Bass track.
5. Right-click the Bass track header → **Back to MIDI…**. Read the text, then click
   **Back to MIDI**.

Expected: in step 2 the Bass track is an audio track with one audio clip at the start
of each former MIDI clip, a little longer than the MIDI clip (the tail), and no audio
over the bars without clips. In step 3 the bass sounds the same as before. In step 4
the audio clips act like other audio. In step 5 the MIDI clips, the synth and the
effects are back, and the edits of step 4 are gone.

Result: date ____ · pass / fail · note ____

### A-016 Export and freeze of a late MIDI clip

Source: phase 87 (D89).

Done by: automatic in part. `a_late_midi_clip_plays_its_first_note_at_each_tempo` and
the player tests `a_clip_that_starts_between_two_frames_plays_its_first_note` and
`a_launch_between_two_frames_plays_the_first_note` check the renders. A person
listens.

1. Make a new project at 140 BPM. Add a MIDI track with Synth.
2. Put a one-bar clip with one note at its start at bar 5. No clip at bar 1.
3. Export the mix. Freeze the track.
4. Play the frozen track from bar 1.

Expected: the export and the frozen track have the note at bar 5. Before phase 87 the
note was lost in an export, a freeze or a play with no read-ahead, when the clip start
was not on a sample.

Result: date ____ · pass / fail · note ____

### A-017 Playback cost of a MIDI song

Source: phase 92 (D93).

Done by: automatic in part. `a_track_that_sleeps_between_clips_sounds_the_same`,
`a_mono_input_gives_the_samples_of_the_two_channel_path`,
`polyphase_form_gives_the_direct_filter` and
`the_reverb_sleeps_after_its_tail_and_wakes_for_a_note` check that the sound stays the
same. A person checks the load on a real audio device and listens.

1. Open `tbm/tbm.sounder` on the normal audio device. Show the Arrangement view.
2. Play the song from bar 1 to the end. Read the CPU of Sounder in `top` (all threads
   together) in the intro, in a drop and in the break.
3. Read the status bar: "CPU x % · workers n × y %".
4. Listen to the drops and the break: the drive of the kick, the bass and the shout,
   the reverb tails of the clap, the lead and the drone, the first note after the
   break.

Expected: in step 2 Sounder uses about half of the CPU of phase 91 (the program measured
40 to 51 % of a core for the process with `alsa:null`, phase 91 measured 87 to 96 %),
and the intro and the break cost less than a drop. In step 4 the sound is the same as
before: no click when a track starts after a silence, no cut reverb tail.

Result: date ____ · pass / fail · note ____

### L-023 True-peak limiter

Source: phase 87.

Done by: automatic in part. `the_true_peak_mode_keeps_the_true_peak_under_the_ceiling`
checks a sine at a quarter of the sample rate and a square wave. A person listens.

1. Open a copy of `tbm/tbm.sounder`. On the master limiter set **True peak** to On.
   The ceiling shows "dBTP".
2. Export the mix. Read the true peak of the export in the export window.

Expected: the true peak of the export is at or under the ceiling. The sound has no new
distortion. The latency of the limiter is 6 frames longer.

Result: date ____ · pass / fail · note ____

### L-024 MP3 export, gapless

Source: phase 103.

Done by: automatic in part. `mp3_is_gapless_and_keeps_the_level_and_the_tags`,
`each_bit_rate_gives_a_file_of_the_range_length`,
`an_mp3_export_has_the_length_and_the_loudness_of_the_wav_export` and
`reads_mp3_export_options` check the length, the level, the tags and the console words.
A person listens and checks the players.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder`. Open File → Export. Set
   the file type to MP3, the bit rate to 320 and the sample rate to 44.1 kHz. Type an
   artist and an album. Click "Export".
2. Export the same song to WAV. Play the WAV and the MP3 in turn.
3. In the console, type `export mp3 320 "<folder>/song-console.mp3"`. Wait for the
   message.
4. Ask an agent (MCP `console`) for `export mp3 v0 stems "<folder>/stems.mp3"`.
5. Export bars 1 to 8 as `a.mp3` and bars 9 to 16 as `b.mp3` with a tail of 0. Do the
   same as `a.wav` and `b.wav`. Put each pair in a playlist of a gapless player
   (foobar2000, mpv with `--gapless-audio=yes` or Rhythmbox) and play it in sequence.
6. Look at the tags of the file of step 1 in the file manager or the player.

Expected:
- Steps 1 to 4: the notice gives the file names, the length and the loudness (of the
  mix). The export window and the agent answer only when the file is done.
- Step 2: the MP3 sounds like the WAV. No click at the start or the end, no "swish" or
  "metal" sound on the cymbals.
- Step 5: the change from `a.mp3` to `b.mp3` sounds the same as the change from
  `a.wav` to `b.wav`: no added gap and no added click.
- Step 6: the title is the project name. The artist and the album are the typed
  values. The BPM is the project tempo. The key is the project scale.

Result: date ____ · pass / fail · note ____

### L-025 Mod kit routes of Synth v2

Source: phase 104 (part 1).

Done by: automatic in part. `a_slot_and_the_same_route_of_the_kit_sound_the_same`,
`a_drawn_lfo_of_the_kit_moves_the_pitch`, `an_envelope_and_a_lane_of_the_kit_play`,
`an_audio_rate_route_makes_a_smooth_tremolo`, `routes_change_with_undo_steps_and_edits`
and the preset null test (`presets_null_against_reference`) check the sound. A person
listens and checks the old projects.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2 (`miditrack synth` in the console). Note its track
   number N. Play a held chord on the computer keyboard.
3. Type `mod N add "LFO 1" "Filter 1 cutoff" 0.5`. Play the chord again.
4. Type `mod N set 1 amount=-0.5 curve=0.6`, then `mod N set 1 off`, then
   `mod N set 1 on`. Play the chord after each line.
5. Type `mod N add "Mod wheel" "Amp level" -0.8`. Move the mod wheel (or type
   `cc 1 127` and `cc 1 0`) while the chord plays. Then type
   `mod N add "Mod wheel" "Osc 1 wave" 0.5`.
6. Press Ctrl+Z three times. Type `mod N`.
7. Save the project, close it and open it again. Type `mod N`.
8. Ask an agent (MCP `console`) for `mod N add Velocity "Osc 2 fine" 0.3`.

Expected:
- Step 1: the songs sound as before phase 104.
- Step 3: the filter opens and closes at the rate of LFO 1. The answer lists
  `1: LFO 1 → Filter 1 cutoff +50 %`.
- Step 4: the movement goes the other way and has a curve. "off" stops the movement
  and keeps the route in the list. No click at each change.
- Step 5: the level follows the mod wheel smoothly, without steps or clicks. The
  route on "Osc 1 wave" gives a message: the wave has steps and no modulation.
- Step 6: each undo removes one change. The list shows the routes before the changes.
- Step 7: the routes are the same after the load.
- Step 8: the agent gets the route list. Velocity changes the tune of oscillator 2.

Result: date ____ · pass / fail · note ____

### L-026 Mod kit in the window, Supernova and Mono

Source: phase 104 (part 2).

Done by: automatic in part. `a_kit_lfo_on_the_cutoff_moves_the_brightness` (Supernova
and Mono), `the_release_velocity_reaches_the_kit`,
`kit_routes_load_with_the_state_and_play_without_allocation`,
`supernova_keeps_its_routes_in_the_plugin_state`, `a_synth2_preset_keeps_its_routes`
and the preset null tests of Supernova and Mono check the sound and the state. A person
drags, listens and checks the old projects.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2. Open the Filter page. Drag the source "LFO 3" from
   the "Sources" rail at the left of the page onto the knob "Cutoff" of filter 1. Play a
   held chord.
3. Right-click the knob. Move the amount of the LFO 3 ring to -30 %, set "±" off and on,
   set "On" off and on.
4. Open the "Mod" page. Select the tab "LFO 3". Set "Snap 8". Drag the second point down,
   double-click to add a point, Shift+click a point, Alt+drag a line up. Play the chord.
5. Click "+ Lane", draw steps, right-click a step. Change the route source to "Lane 1" in
   the route list. Play the chord.
6. Save the Synth v2 sound as a user preset. Add a second Synth v2 track and load the
   preset there. Open the "Mod" page.
7. Add a MIDI track with Supernova and one with Mono. Open "Mod kit" below their knobs.
   Drag "LFO 3" onto "Cutoff" of each. Play a held note. Save a preset of each, load it
   on a new track of the same plugin.
8. Press Ctrl+Z, then Ctrl+Shift+Z, on the Supernova track.
9. Add an instrument rack with a Synth v2 chain. Drag "Env 4" onto a knob of the chain
   instrument.
10. With a MIDI keyboard that sends the release velocity: add a route "Release velocity"
    → "Filter env amount" (Supernova). Release keys fast and slow.

Expected:
- Step 1: the song sounds as before phase 104.
- Step 2: the knob shows a green ring to both sides of the dial. The filter opens and
  closes at 2 Hz.
- Step 3: the ring follows the amount. A pale ring when "On" is off, and no movement.
- Step 4: the points jump to the grid. The shape and the sound follow the edits.
- Step 5: the lane steps move the cutoff in time.
- Step 6: the second track has the same routes, LFO and lane.
- Step 7: rings on the knobs, the filter moves, the presets keep the routes.
- Step 8: the route goes away and comes back, the sound follows.
- Step 9: the chain instrument knob shows a ring and the sound follows.
- Step 10: the filter envelope of the release changes with the release speed.

Result: date ____ · pass / fail · note ____

### L-027 Wavetables and warps of Synth v2

Source: phase 105 (part 1).

Done by: automatic in part. `a_sweep_to_10_khz_has_no_aliasing_above_minus_90_db`,
`smooth_warps_keep_the_band_limit_and_corners_get_corrections`,
`frames_of_each_size_import`, `a_sample_is_cut_into_frames_at_its_pitch`,
`reads_samples_and_the_clm_size`, `a_wav_file_becomes_the_table_of_an_oscillator_with_undo`,
`an_audio_clip_becomes_a_table_cut_at_its_pitch`, `a_route_sweeps_the_position_and_a_warp_amount`,
`the_wave_page_shows_the_tables_and_the_warps` and the preset null test check the sound
and the data. A person listens and checks the old projects.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2. Open the "Wave" page. Click "Import…" above
   oscillator 1 and select a WAV wavetable (frames of 2048 samples, or a file of
   Serum with a `clm` chunk).
3. Play a held chord in the middle of the keyboard. Drag the "Shape" knob of
   oscillator 1 from 0 % to 100 %.
4. Drag the source "LFO 1" from the "Sources" rail onto "Shape" of oscillator 1. Play the chord.
5. Set "Warp 1" to "Bend +" and "Depth 1" to 50 %. Then set "Warp 2" to
   "Spectral LP" with 30 %. Play notes from C1 to C7.
6. Set "Warp 1" to "FM", "Source" to "Osc 2", "Depth 1" to 40 %. Set the level of
   oscillator 2 to 0 %.
7. On the Mix page set "Unison voices" to 16, "Warp spread" to 100 %, "Phase random"
   to 100 %. Play single notes.
8. Set "Noise type" to "Wind", "Noise level" to 50 %, "Noise key track" to 100 %.
   Play C2 and C5. Set "Sub wave" to "Saw" and "Sub octave" to "-2".
9. Import an audio clip (a sung note or a bass note) into an audio track. On the
   Wave page of the synth click "Clip" above oscillator 2 and select the clip.
10. Press Ctrl+Z, then Ctrl+Shift+Z. Save the project, close it, open it again.
11. Save the sound as a user preset. Load it on a new Synth v2 track.
12. Ask an agent (MCP `console`) for `wavetable N 3 import "<path>" cut=32`.

Expected:
- Step 1: the songs sound as before phase 105.
- Step 2: the row shows the file name and the frames. The picture shows the first
  frame. The table step shows "User".
- Step 3: the sound and the picture move through the frames without clicks.
- Step 4: the timbre moves with the LFO.
- Step 5: the warps change the sound. No metallic tones that go down when the
  note goes up (no aliasing), also on the high notes.
- Step 6: oscillator 1 sounds like FM, although oscillator 2 has level 0.
- Step 7: a wide, thick sound. Each note starts in another way.
- Step 8: the wind noise goes up three octaves with the key. A deep saw sub.
- Step 9: oscillator 2 sounds like the clip, with 64 frames.
- Step 10: undo removes the table, redo puts it back. The tables are the same after
  the load.
- Step 11: the new track has the same tables and warps.
- Step 12: the agent gets the table list with 32 frames on oscillator 3.

Result: date ____ · pass / fail · note ____

### L-028 Wavetable editor, 3D view and factory tables

Source: phase 105 (part 2).

Done by: automatic in part. `evaluates_operators_with_their_priorities`,
`errors_tell_the_place`, `morph_fills_the_frames_between_the_keys`,
`normalize_and_remove_dc_work_on_each_frame`, `each_editor_edit_is_one_undo_step`,
`all_factory_tables_load_with_full_level_and_no_dc`,
`the_wavetable_editor_draws_morphs_and_undoes` (W-036) and the preset null test check
the data and the window. A person listens and looks.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2. Open the "Wave" page. Look at the 3D view and the
   cycle of each oscillator. Drag left and right on the 3D view of oscillator 1.
3. Click "Edit…" above oscillator 1. Keep the formula of the window and click "New
   table". Play a held note and drag the "Shape" knob from 0 % to 100 %.
4. Select frame 1. Select "Line" and drag on the canvas from the left to the right.
   Select "Draw" and draw a wave by hand. Drag on the harmonic bars (level and phase).
5. Select "Key frame" on frame 1. Go to frame 64, select "Key frame". Select
   "Spectral" and click "Morph". Play a held note and drag the shape.
6. Type `sin(2*pi*x` into the formula field. Then type `)` at the end.
7. Click "Factory" and select "Vowels AEIOU". Drag the source "LFO 1" from the "Sources" rail onto "Shape" of
   oscillator 1. Play a held chord.
8. Set "Warp 1" to "Remap" with a depth of 100 %. Drag on the empty remap square of the
   editor to add two points. Right-click one point.
9. Set the stretch to 1 and click "Apply". Drag the shape.
10. Press Ctrl+Z several times, then Ctrl+Shift+Z. Save the project, close it, open it
    again.
11. In the browser open "Wavetables" and double-click "FM Sweep" while the synth
    track is selected.
12. Ask an agent (MCP `console`) for `wavetable N 2 formula "sin(2*pi*x + 4*y*sin(2*pi*x))"`
    and `wavetable N 2 morph crossfade keys=1,64 frames=16`.

Expected:
- Step 1: the songs sound as before phase 105.
- Step 2: the 3D view shows the frames one behind the other. The bright line moves with
  the drag. The cycle shows the warps.
- Step 3: a table "Formula" with 64 frames: the sound goes from a sine to a saw.
- Step 4: the canvas follows the mouse. The table changes when the mouse button goes up.
  Each drag is one undo step.
- Step 5: the frames between the keys morph. No dip in the level in the middle.
- Step 6: the window shows an error with its place. The buttons are off. The error goes
  away with the `)`.
- Step 7: the timbre moves through the vowels with the LFO.
- Step 8: the curve shows the points. The sound changes with each point.
- Step 9: the harmonics spread apart over the table: a saw becomes hollow.
- Step 10: each edit undoes alone. The tables are the same after the load.
- Step 11: oscillator 1 plays the FM sweep.
- Step 12: the agent gets the table list with 16 frames on oscillator 2.

Result: date ____ · pass / fail · note ____

### L-029 Voice route, insert effects and new filter types of Synth v2

Source: phase 106 (part 1).

Done by: automatic in part. `the_classic_links_sound_like_the_fixed_flow`,
`a_drawn_route_plays_filters_and_inserts_in_series_and_in_parallel`,
`a_loud_feedback_loop_and_phase_links_stay_finite`,
`each_new_filter_type_plays_and_stays_finite`, `a_swap_to_a_new_route_has_no_click`,
`a_graph_swap_moves_a_new_voice_route_into_the_running_synth`, the insert and filter
tests, the real-time test and the preset null test check the data and the audio. A person
listens.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2 (track N). Open the console (or ask an agent for MCP
   `console`). Type `route N`.
3. Type these lines (the stop condition of phase 106):
   `route N preset serial`, `route N unlink osc2 filter1`, `route N unlink filter1 filter2`,
   `route N link filter1 fx1`, `route N link fx1 filter2`, `route N link osc2 fx2`,
   `route N link fx2 out`, `param N 199 4` (FX 1 type: Fold), `param N 200 0.8`,
   `param N 205 6` (FX 2 type: Comb), `param N 209 0.9` (FX 2 feedback). Then `route N`.
4. Play held notes and chords on the computer keyboard while you type
   `param N 200 0.2` and `param N 200 1`.
5. While a chord plays, type `route N link filter2 filter1 0.5`, then
   `route N link filter2 filter1 1.5`.
6. Set filter 1 to each new type with `param N 36 <STEP>` (9 SVF morph, 10 Diode,
   11 Sallen-Key, 12 Comb +, 13 Comb -, 14 Phaser, 15 Vowel, 16 Drawn). For each type play
   a note and drag "Filter 1 cutoff", "Filter 1 resonance" and "Filter 1 morph" on the
   Filter page or with `param`.
7. Type `route N response 1 0:0.5,0.45:1,0.55:0,1:0.5` with filter 1 on "Drawn".
8. Drag the source "LFO 1" from the "Sources" rail onto a knob, or type `mod N add "LFO 1" "FX 1 amount" 0.5`.
9. Type `route N preset fx` and `route N preset parallel`. Press Ctrl+Z several times.
10. Save the project, close it and open it again. Save a user preset of the synth and load
    it on a new Synth v2 track.

Expected:
- Step 1: the songs sound as before phase 106.
- Step 2: the console shows the links of the fixed flow and the order "Filter 1,
  Filter 2, Out".
- Step 3: the order is "Filter 1, FX 1, Filter 2, FX 2, Out" (or with FX 2 earlier). The
  sound is oscillator 1 folded between the filters next to a metallic comb on
  oscillator 2.
- Step 4: more fold gives more high harmonics. No click while you type.
- Step 5: the console marks the link from filter 2 to filter 1 as "(frame before)". The
  loop adds a ring but stays in range. A change of the links gives a short dip (5 ms),
  no click.
- Step 6: each type plays. Diode and Sallen-Key scream at a high resonance. The combs
  ring at the cutoff. The phaser makes notches. Vowel speaks with the morph.
- Step 7: the drawn filter boosts below the cutoff and cuts above it.
- Step 8: the fold moves with the LFO.
- Step 9: each preset changes the sound. Each step undoes alone.
- Step 10: the route and the inserts come back after the load and with the preset.

Result: date ____ · pass / fail · note ____

### L-030 Route page, effect chain and drawn filter curve of Synth v2

Source: phase 106 (part 2).

Done by: automatic in part. `the_route_page_draws_links_with_levels_and_undoes`,
`the_fx_page_orders_the_chain_and_a_b_keeps_the_route`,
`the_drawn_filter_curve_is_drawn_with_the_mouse` (window tests W-037 to W-039), the
effect chain tests (`synth2::fx`), `a_kit_route_moves_a_knob_of_the_effect_chain`,
`the_diode_resonance_peaks_at_the_cutoff_and_the_knee_is_near_it` and the preset null
test check the data and the audio. A person listens.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with Synth v2. Open its panel and the "Route" page.
3. Draw the stop condition: drag from the output dot of Osc 1 to Filter 1, Filter 1 to
   FX 1, FX 1 to Filter 2, Osc 2 to FX 2 and FX 2 to Out. Right-click the level of each
   other link of the fixed flow (Osc 2, Osc 3, Sub, Noise and Ring into Filter 1, Filter
   1 into Filter 2) and click "Remove link". Click FX 1 and set its type to "Fold", click
   FX 2 and set its type to "Comb".
4. Play held notes and chords. Drag the level of the link FX 1 → Filter 2 up and down.
   Right-click it and click "Level 50%".
5. Drag from Filter 2 to Filter 1 (a feedback loop).
6. Open the "FX" page. Turn on "Compressor" and "Hyper". Drag the
   "Compressor" chip onto the "Hyper" chip. Play notes. Turn up "Up" of the
   compressor and the "Dimension" of hyper.
7. Drag the source "LFO 1" from the "Sources" rail onto "Cutoff" of the filter effect (turn the filter on first).
8. Click "B", remove a link on the Route page and turn off the compressor. Click "A",
   then "B" again.
9. Set filter 1 to "Drawn" on the Filter page. Draw a curve: a peak below the cutoff and
   a cut above it. Click "Default".
10. Set filter 1 to "Diode". Play a note and turn up the resonance.
11. Press Ctrl+Z several times. Save the project, close it and open it again. Save a user
    preset and load it on a new Synth v2 track.

Expected:
- Step 1: the songs sound as before phase 106.
- Step 3: the graph shows the links of the stop condition. The sound is oscillator 1
  folded between the filters next to a metallic comb on oscillator 2.
- Step 4: the level changes the sound without a click. The menu sets 50 %.
- Step 5: the new link is orange (feedback).
- Step 6: the compressor makes quiet parts loud and the hyper effect makes the sound
  wide. The new order changes the sound a little.
- Step 7: the filter effect moves with the LFO.
- Step 8: "A" brings back the link and the compressor, "B" removes them again.
- Step 9: the filter plot follows the drawn curve. The sound follows it.
- Step 10: the resonance peaks at the cutoff and sings at a high resonance.
- Step 11: each change undoes alone. The route, the curve and the chain come back after
  the load and with the preset.

Result: date ____ · pass / fail · note ____

### L-031 Sounder Patch: build an instrument and an effect from modules

Source: phase 107 (part 1).

Done by: automatic in part. The tests of `sounder-patch` check each module against a
reference, the compiler (voices, rates, loops, sub-patches, errors), the Core language,
the swap and the files. `sounder_patches_play_and_swap_without_allocation` (engine),
`patch_lines_build_an_instrument_and_an_effect` (console) and
`patches_round_trip_and_version_20_files_have_none` (project file) check the rest. A
person listens.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. In the console (or the MCP `console` tool), type `miditrack patch`. Play notes on the
   computer keyboard.
3. Type `patch <TRACK> load "factory:Classic subtractive"`. Play held notes and chords.
   Move the mod wheel (`cc 1 100`). Turn "Knob 1" (Cutoff) and "Knob 2" (Resonance) in
   the device panel while a note plays.
4. Build the small synth of the user guide ("Build a patch in the console") on a new
   track. Before the last cable, look at the answer: the patch does not compile yet.
5. Type `patch <TRACK> add lfo`, then connect the oscillator output into the LFO rate.
6. While a note plays, type `patch <TRACK> set 2 Wave 1`, then
   `patch <TRACK> add noise` and connect it into the output.
7. Type `addfx <TRACK> patchfx`, then `patch d<ID> load "factory:Dub delay"` (`fx
   <TRACK>` shows the device ID). Play short notes. Turn the four knobs.
8. Add a `core` module with `patch d<ID> add core` and set its code with a typo, for
   example `patch d<ID> code 15 "in x; out y; y = x * gian;"`.
9. Type `patch <TRACK> save test.sounderpatch`, then `patch <TRACK> clear`, then
   `patch <TRACK> load test.sounderpatch`.
10. Press Ctrl+Z several times. Save the project, close it and open it again. Save a user
    preset of the patch effect and load it on a new `patchfx` device.

Expected:
- Step 1: the songs sound as before phase 107.
- Step 3: a warm, classic synth sound. The mod wheel gives a vibrato. The knobs change
  the sound without clicks.
- Step 4: the answer names the missing parts. After the last cable it says "The patch
  compiles".
- Step 5: an error: an audio signal into a control input, with the hint `tocontrol`.
- Step 6: the held note changes to a square without a click and plays on. The noise
  fades in.
- Step 7: echoes alternate left and right, get darker and warm, and do not run away at
  full feedback.
- Step 8: the error names the line and the column of `gian`. The sound stays.
- Step 9: the patch comes back.
- Step 10: each change undoes alone. The patches come back after the load and with the
  preset.

Result: date ____ · pass / fail · note ____

### L-032 Sounder Patch: graph editor, panel, browser and factory patches

Source: phase 107 (part 2).

Done by: automatic in part. `the_patch_graph_edits_with_the_mouse_and_undoes` and
`the_patch_panel_and_the_browser_category_work` (window tests W-040 and W-041), the
tests of `sounder-patch` (the operator, the grains, the spectral module, the factory
patches, the analysis, the panel, the probes, real-time safety) and the console test
`patch_lines_build_an_instrument_and_an_effect` check the edits and the data. A person
listens and looks.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with "Sounder Patch". In the device, click "Graph". Click "Open as
   a tab".
3. Build the stop condition in the graph: right-click the empty graph and add "Voice
   in", "FM operator" twice, "ADSR", "Multiply", "Knob" and "Audio out" (type in the
   search field). Drag cables: Voice Pitch into the Pitch of both operators, Voice Gate
   into ADSR Gate, operator 1 Out into PM of operator 2, operator 2 Out into Multiply A,
   ADSR Out into Multiply B, Multiply Out into Audio out L and R, Knob Out into Amp of
   operator 1. Select the knob module and set "Max" to 5.
4. Before the last cable, look at the line above the graph and the red boxes. Drag the
   ADSR output into the "Rate" input of an LFO (add one), then remove that cable.
5. Select two boxes with a drag on the empty graph. Press Ctrl+C, move the pointer and
   press Ctrl+V. Press Delete. Click "Arrange".
6. Add a "Sub-patch", double-click it, add a "Sub-patch input" and a "Sub-patch
   output" inside, click "↑".
7. Add a "Core code" module and type `in x; out y; y = tanh(x * 3);` into its code box
   with a typo first. Click "Apply code".
8. Click "Edit panel". Add "+ Knob" → Knob 1, "+ Scope" → the output of operator 2,
   "+ Text". Drag the items, size the scope with its corner. Right-click the knob and
   name it "Index". Click "Panel" and play notes while you turn "Index".
9. Click "Save patch…", type the name "My FM" and the tags "keys, fm". Search "my fm"
   in the browser. Open the category "Patches". Drag "My FM" onto an empty part of the
   track list, then double-click "Spectral smear" with the new track selected.
10. Load each factory patch from the "Patches" category on new tracks: "FM keys",
    "Granular cloud" (load an audio file into sample 1, then "From clip" with an audio
    clip), "Step drums" (hold one key with the transport playing and stopped),
    "Spectral smear" (on a track with a synth: turn "Freeze" on and off, turn "Shift").
11. Press Ctrl+Z several times. Save the project, close it and open it again.

Expected:
- Step 1: the songs sound as before phase 107.
- Step 2: the graph opens in its own tab with the room of the window.
- Step 3: orange solid cables carry audio of each voice, blue dashed cables one control
  signal for all voices. The patch says "✔ Plays" and sounds like a bell or an
  electric piano. The knob makes it brighter.
- Step 4: the boxes and the cable of an error are red, the hover text tells the error
  with the hint `tocontrol`. The error goes with the cable.
- Step 5: the copies come at the pointer with their cable. Delete removes them.
  "Arrange" puts the modules in columns from left to right.
- Step 6: the path shows "Patch › Sub-patch N" and "↑" goes back. The sub-patch box gets
  its ports.
- Step 7: the error of the typo shows below the code box with its line and column. After
  "Apply code" the box gets the ports x and y.
- Step 8: the panel shows the items where you put them. The scope moves with the notes.
  The knob is the device parameter "Knob 1": MIDI learn and automation work on it.
- Step 9: the patch is in the group "Instruments · Keys". The drag adds a new track with
  the patch, the double-click puts the effect on the selected track.
- Step 10: FM keys: a bright electric piano. Granular cloud: a slow, wide pad, then the
  sample in grains at the pitch of the notes. Step drums: a four-on-the-floor beat in
  time with the song while the key is down. Spectral smear: a smeared, shimmering echo of
  the synth. Freeze holds the sound.
- Step 11: each change undoes alone. The patches, the panels and the samples come back
  after the load.

Result: date ____ · pass / fail · note ____

### L-033 Synth window style, synth header, A/B, Mutate and the new presets

Source: phase 108.

Done by: automatic in part. `the_synth_header_browses_marks_and_mutates_presets` and
`supernova_shows_the_shared_synth_pages` (window tests W-042 and W-043), the layout
test `layouts_name_each_parameter_one_time`, the tests of `synth_ui`, `compare` and
`feedback` (voice dots, Mutate, voice times) and the factory preset tests check the
widgets and the data. The ignored test `check_factory_synth_presets` checks the sound
of the presets. A person listens and looks.

1. Open a copy of `demo/tbm/tbm_v2.sounder` and play it. Then open a copy of
   `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with "Synth". Click the preset name with "⏷". Type `table`. Click
   the chip "Pad". Click "Choir table pad" and play a chord. Click "Harmonic drift pad"
   and play the chord again. Click outside the browser.
3. Open the browser again. Click the star of "Choir table pad". Click "★ Favourites".
4. Click "B", turn the cutoff on the Filter page, click "A", then "B". Click "A→B".
5. Set the Mutate slider to about 30 %. Click "Mutate" three times and play after each
   click. Press Ctrl+Z three times.
6. Hold a chord of three notes and look at the pages Osc, Filter, Env and LFO. Release
   the chord. Then stop the transport and wait 10 seconds.
7. Add a MIDI track with "Supernova". Go through its tabs. Drag the filter handle. Hold
   a note on the Env page. Drag the source "LFO 3" from the "Sources" rail onto the cutoff knob, then open the
   page "Mod". Load "Kit Wobble Bass" from the browser in the header.
8. Add a MIDI track with each of Mono, FM6, Workstation and Sketch. Go through their
   tabs. Point at a knob, Shift+drag it, double-click it.
9. Load these new presets and play notes: "Ladder acid bass", "Talk box lead", "Comb
   pluck", "Fold kick", "Noise riser" (Synth), "Kit Trance Pluck" (Supernova), "Kit
   Acid Bass" (Mono).
10. Save the project, close it and open it again.

Expected:
- Step 1: the songs sound as before phase 108.
- Step 2: the list shows only the presets with "table" in the name, the tags or the
  description, then only the pads among them. A click loads the preset at once, and
  the browser stays open.
- Step 3: the star is full, the filter shows only the favourites. After a restart of
  Sounder the star is still there (the settings keep it).
- Step 4: B starts as a copy of A. The change of the cutoff stays on B. "A→B" copies the
  state that plays to the other side.
- Step 5: each click changes the sound a little: the pitch and the volume stay. Each
  Ctrl+Z takes one Mutate back.
- Step 6: a dot for each held note runs along the envelopes and stays on the sustain
  part. After the release the dots run down the release part and go. The filter page
  shows a thin second curve that moves with the filter envelope. The Osc page shows the
  output behind the cycle. After the release the window stops to draw (the CPU load of
  the window goes down).
- Step 7: Supernova has the tabs Osc, Filter, Env, LFO, Voice, Arp, FX and Mod, the
  displays and the knobs of Synth v2. The drop adds a route with a ring on the knob.
- Step 8: each synth has tabs and knobs of one size and style, with a value tooltip,
  fine drag and the default on a double-click.
- Step 9: the presets sound clean (no clicks, no clipping), in tune, at a similar
  loudness.
- Step 10: the presets, the routes, the tables and the A/B state of the sound come back
  (the B side of the compare does not: it lives until Sounder stops).

Result: date ____ · pass / fail · note ____

### L-034 Supernova wavetables and inserts, FM6 matrix of eight operators

Source: phase 110 (part 1).

Done by: automatic in part. The null tests `presets_null_against_reference` of
Supernova and FM6 (with the voices of the `.syx` bank), the unit tests of the table
oscillator, the inserts, the matrix and the operator waves, the plugin tests (no
allocation) and the MCP tests check the data and the old sound. A person listens and
looks.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with "Supernova". Open the tab "Wave". Turn "Table mix" to 100 %
   and play a note. Turn "Table position". Set "Table unison" to 16 and turn "Table
   detune".
3. Click "Factory" and select "Vowels AEIOU". Play a note and drag left and right on
   the 3D view. Click "Edit…", draw on a frame, close the editor. Press Ctrl+Z.
4. Open the tab "Insert". Set "Insert 1 type" to "Fold" and turn "Insert 1 amount".
   Set "Insert 2 type" to "Comb" and turn "Insert 2 feedback".
5. Drag the source "LFO 3" from the "Sources" rail onto "Table position". Play a held note.
6. Load "Table Glass Pad", "Hyper Table Saw" and "Fold Table Bass" and play chords.
7. Add a MIDI track with "FM6". Load "Tine Piano". Open the tab "Routing". Click "Edit
   as matrix". Play a note. Drag the cell in row 1, column 8 up and the cell in row 8,
   column "Out" up. On the tab "Op 8" set "Op 8 output level" to 80.
8. Set "Op 1 wave" to "Pulse" and turn "Op 1 shape".
9. Load "Matrix Bell 8", "Table Organ FM" and "Kit FM Growl" and play notes.
10. Import `presets/org.sounder.fm6/FM6 Factory.syx` and play some voices.
11. Save the project, close it and open it again.

Expected:
- Step 1: the song sounds as before phase 110.
- Step 2: the table sound comes in. The position changes the timbre. 16 copies give a
  wide, thick sound at the same loudness.
- Step 3: "Table" goes to "User", the 3D view shows the vowel frames and its name. The
  bright line follows the drag. Ctrl+Z takes the drawn frame back.
- Step 4: the fold adds harmonics, the comb rings at the note pitch. No clicks.
- Step 5: the timbre moves with the LFO without steps or zipper noise.
- Step 6: the presets sound clean and in tune.
- Step 7: "Edit as matrix" keeps the sound. The graph shows operator 8 above operator 1
  and the second carrier 8. The new cells change the sound.
- Step 8: the operator gets more harmonics.
- Step 9: each preset sounds clean, "Kit FM Growl" wobbles.
- Step 10: the voices sound as before phase 110.
- Step 11: the user table of Supernova, the matrix and the waves of FM6 come back.

Result: date ____ · pass / fail · note ____

### L-035 Mono note sequencer and filter 2, Workstation sample zones

Source: phase 110 (part 2).

Done by: automatic in part. The null tests `presets_null_against_reference` of Mono,
Workstation and Synth v2, the unit tests of the sequencer, filter 2, the zones and the
filter types, the plugin tests (no allocation), the MCP tests and the window test W-045
check the data and the old sound. A person listens and looks.

1. Open a copy of `demo/jcore/neon_sakura_overdrive.sounder` and play it.
2. Add a MIDI track with "Mono". Open the tab "Seq" and click "Add a note lane". Start
   the transport and hold C2. Drag some notes up and down, click some gates for rests,
   click "S" on a step and "A" on another step.
3. Switch "On the bars" off and on. Stop the transport and hold a key again. Set "Seq
   hold" to "On" and start the transport without a key.
4. Open the tab "Filter 2". Set "Filter 2 type" to "Diode" and turn "Filter 2 cutoff".
   Set "Filter routing" to "Parallel" and turn "Filter balance".
5. Load "Seq Acid Line", "Seq Vowel Pulse" and "Dual Filter Lead" and play them with
   the transport on.
6. Add a MIDI track with "Workstation". Open the tab "Zones". Drop the 8 files of
   `demo/audio/drums` from the file manager on the map at C2. Drop a sample from the
   browser on the map. Click "Clip" and select an audio clip of the project.
7. Click a zone. Drag its right edge and drag the zone. Set "Group" of a second zone on
   the same key to 1. Set the velocity ranges of two zones on one key to 1-80 and
   81-127. Press Ctrl+Z.
8. Set "Filter type" to "Comb +" and turn "Filter morph". Drag the source "LFO 2" from the "Sources" rail onto
   "Cutoff" and play a held note.
9. Load "Demo Drum Kit" and "Vocal Chop Keys" and play notes. Hit D2 (38) a few times.
10. Save the project in a new folder next to `demo`, close it and open it again. Open
    the project file in a text editor.

Expected:
- Step 1: the song sounds as before phase 110.
- Step 2: the sequence plays on the bars of the song in the key of the held key. The
  slide glides into the next note, the accent is louder and brighter. Rests are silent.
- Step 3: without "On the bars" the first key starts step 1. With hold the sequence
  plays without a key and stops with the transport.
- Step 4: the second filter changes the sound. "Off" gives the old sound.
- Step 5: the presets sound clean and in tune.
- Step 6: a zone comes in for each file, one key each, and "Osc 1 sample" goes to
  "User". The browser sample and the clip become zones and play.
- Step 7: the map follows the drag. Round robin: the two zones play one after the
  other. Velocity layers: soft and loud notes play their zones. Ctrl+Z takes the last
  change back.
- Step 8: the filter rings, the LFO moves the cutoff without steps.
- Step 9: the drums play. The snare alternates between two sounds.
- Step 10: the zones come back. The file has the sample paths relative to its folder
  (`../audio/...`), the clip zone has its audio in the file.

Result: date ____ · pass / fail · note ____

## M: MIDI hardware

### M-001 MIDI keyboard

Source: phases 7, 16.

Done by: a person.

1. Connect a MIDI keyboard. Play notes on the Synth, the sampler and a plugin.
2. Use pitch bend, the mod wheel, the sustain pedal and aftertouch.
3. Record a clip with these controllers. Play it back.

Expected: the instruments follow each controller, and the clip plays the same performance.

Result: date ____ · pass / fail · note ____

### M-002 MIDI learn and map mode

Source: phases 8, 10, 15, 47.

Done by: a person.

1. Right-click a device knob → MIDI learn. Move a controller knob.
2. Map a scene button to a controller button.
3. Turn on "Map mode" in the MIDI window. Click knobs and move controllers.
4. Turn on "● Automation" and record automation with a controller.

Expected: each mapped control follows the controller, and the automation lane has the
recorded moves.

Result: date ____ · pass / fail · note ____

### M-003 Recording from a MIDI keyboard

Source: phases 30, 36, 37, 38.

Done by: a person.

1. Record into a slot with count-in and quantize on input.
2. Play a part without recording, then use Capture MIDI.
3. Use step input from the MIDI keyboard.
4. Use note repeat on the drum pads with the keyboard.

Expected: the notes are on the grid, the capture has the played part, and the repeats are
in the clip.

Result: date ____ · pass / fail · note ____

### M-004 MIDI ports and channels

Source: phase 16.

Done by: a person.

1. Connect two MIDI devices. Set different input ports and channels for two tracks.
2. Set the output channel of a track to an external synth.

Expected: each track gets only its port and channel, and the external synth plays on the
set channel.

Result: date ____ · pass / fail · note ____

### M-005 MIDI output timing

Source: phase 7.

Done by: a person.

1. Send a clip to an external synth or a MIDI monitor while the metronome plays.

Expected: the notes come on time with the audio, with a constant delay.

Result: date ____ · pass / fail · note ____

### M-006 MIDI clock

Source: phases 16, 47.

Done by: a person.

1. Send clock, start and stop to an external device.
2. Follow an external clock. Change its tempo while Sounder plays.

Expected: the external device follows Sounder. Sounder follows the tempo and the beat of
the external clock.

Result: date ____ · pass / fail · note ____

### M-007 MPE

Source: phases 36, 47.

Done by: a person.

1. Connect an MPE controller. Set the track input to "MPE".
2. Play the Synth with per-note bend, slide and pressure. Record a clip.
3. Play a CLAP or VST3 plugin with MPE.
4. Set a track output to MPE and play an external MPE synth.

Expected: each note bends alone, the slide and the pressure change the sound, and the
recorded clip plays the same expression.

Result: date ____ · pass / fail · note ____

## P: Plugins

Put third-party plugins in a folder of `CLAP_PATH` or `VST3_PATH`, or in the standard
folders. Good candidates: Surge XT, Vital, LSP plugins, Airwindows Consolidated, Dexed,
TAL-NoiseMaker.

### P-001 Scan and add

Source: phases 12, 33, 35, 44.

Done by: a person.

1. Start Sounder. Look at the browser and at Settings → Plugins.
2. Put a broken file into the plugin folder. Click "Scan again" next to it.
3. Add each plugin as an effect or an instrument. Play notes.

Expected: the plugins show in the browser with "CLAP" or "VST3", the broken file shows
with a reason, and each plugin plays.

Result: date ____ · pass / fail · note ____

### P-002 Parameters, automation and state

Source: phases 12, 35, 43, 49.

Done by: a person.

1. Change parameters on the device panel. Open "Parameters…" for a large plugin and search.
2. Automate one parameter in the arrangement.
3. Save the project, close Sounder and open the project again.

Expected: the parameters show units and sections, the automation plays, and the sound and
the parameters are the same after the load.

Result: date ____ · pass / fail · note ____

### P-003 Plugin windows

Source: phases 12, 33.

Done by: a person.

1. Open the floating window of a plugin. Change a value in the window.

Expected: the knob in Sounder moves. If the plugin has no window, write it in the note.

Result: date ____ · pass / fail · note ____

### P-004 Sample rate and block size

Source: phase 12.

Done by: a person.

1. Change the sample rate and the block size in Settings while plugins play.

Expected: the plugins play again with the correct pitch.

Result: date ____ · pass / fail · note ____

### P-005 Own process, crash and restart

Source: phases 33, 49.

Done by: a person.

1. Right-click a plugin → "Run in own process". Play for one minute. Type `dropouts <DEVICE>`.
2. Compare the sound with the plugin in the Sounder process.
3. If a plugin crashes, click "Restart", then "Restart with defaults".

Expected: the sound is the same, the device box shows no dropouts after the start, and the
restart brings the plugin back while Sounder plays on.

Result: date ____ · pass / fail · note ____

### P-006 VST3 presets, side-chain and MPE

Source: phases 35, 43, 49.

Done by: a person.

1. Type `vst3` in the browser search.
2. Click "Save .vstpreset…", change a parameter, click "Load .vstpreset…". Do it again
   with "Run in own process" on.
3. Load a `.vstpreset` file from the plugin vendor.
4. Set a side-chain on a VST3 effect with a side-chain input.
5. Play a VST3 instrument with MPE (test M-007).

Expected: the presets load the saved values, the side-chain changes the effect, and each
note bends alone.

Result: date ____ · pass / fail · note ____

### P-007 Plugins in racks

Source: phase 48.

Done by: a person.

1. Set a chain of an instrument rack to a third-party instrument plugin. Open its window
   and "Parameters…".
2. Copy the track. Save and open the project.

Expected: the chain plays the plugin, and the copy and the loaded project have the same
sound.

Result: date ____ · pass / fail · note ____

### P-008 Listening with plugins

Source: phase 12.

Done by: a person.

1. Play a plugin effect and a plugin instrument. Turn bypass on and off.
2. Add and remove tracks while they play.

Expected: no click on bypass and on graph changes.

Result: date ____ · pass / fail · note ____

### P-009 Sounder synths in another host

Source: phase 45.

Done by: a person.

1. Run `scripts/build-plugins.sh release`.
2. Load `target/release/plugins/*.clap` in another CLAP host.

Expected: each synth plays in the other host. The Workstation finds its samples.

Result: date ____ · pass / fail · note ____

## G: AI agents (MCP)

### G-001 Claude Code without the window

Source: phases 42, 50.

Done by: a person.

Do the steps of the user guide, section 17, "Test Sounder with Claude Code".

Expected: the agent makes a 4-bar song, renders it, tells the loudness, and the saved
project plays in the Sounder window. Write the agent version in the note.

Result: date ____ · pass / fail · note ____

### G-002 Agent in the open window

Source: phases 42, 44.

Done by: automatic in part. `agent_window_tools_find_click_press_and_drag` (the window tools
`ui_find`, `ui_click`, `ui_drag` and `ui_key`). A person does steps 1 to 3 with a real
agent.

1. Open Settings → Agents. Select "Allow MCP connections". Click "Test connection".
2. Click "Copy the command for Claude Code" and run the command.
3. Ask the agent to add a drum track and a clip.

Expected: the test passes, the status bar shows "● Agent", and the new track shows in the
window.

Result: date ____ · pass / fail · note ____

### G-003 Agent panel and undo

Source: phases 44, 50.

Done by: a person.

1. Press Ctrl+Shift+G while an agent works.
2. Select "Pause agent". Ask the agent for a change. Clear "Pause agent".
3. Click "Undo to here" on a log line.
4. Open the undo history (Ctrl+H).

Expected: a paused agent gets an error, "Undo to here" goes back to the state before that
call, and the history shows the agent calls as one group line.

Result: date ____ · pass / fail · note ____

### G-004 Render progress and cancel

Source: phase 50.

Done by: a person.

1. Ask the agent to render a long range.
2. Cancel the request in the agent.

Expected: the agent shows progress, the cancel stops the render, and no unfinished file
stays.

Result: date ____ · pass / fail · note ____

### G-005 Agent file limits

Source: phases 42 and 63.

Done by: a person. The path checks, the number limits and the render file limit
are also automatic (`relative_project_path_refuses_other_files`,
`console_paths_are_the_checked_paths`, `huge_and_negative_numbers_are_refused`,
`old_renders_are_removed_and_other_files_stay`).

1. Ask the agent to open or write a file outside the project folder and the allowed
   folders.
2. Add the folder in Settings → Agents → "Allow". Ask again.
3. In a terminal, go to the project folder and start `sounder --mcp song.sounder` (a
   relative path). Ask the agent to analyze `/etc/hostname`.
4. Ask the agent to export the MIDI of a clip to `notes` with the `console` tool.
5. Ask the agent for 21 short renders.

Expected: the first request fails with a message, the second works. Step 3 fails
with "does not let agents use". In step 4, `notes.mid` is in the project folder,
not in the folder of the terminal. After step 5, the `Renders` folder has 20 render
files.

Result: date ____ · pass / fail · note ____

### G-006 Agent window tools

Source: phase 60.

Done by: a person.

1. Do steps 1 and 2 of G-002.
2. Ask the agent: "Use `ui_find` to find the Arrangement button, click it with `ui_click`,
   then take a screenshot."
3. Ask the agent to drag the EQ from the browser to the header of track 1 with `ui_drag`.
4. Ask the agent to press Ctrl+Shift+P with `ui_key` and type `mixer`.

Expected: the window changes like after a click, a drag and the keys of a person. The
Arrangement view shows, the EQ goes to the end of the chain of track 1, and the palette
shows the mixer commands. The agent log in the agent panel has one line for each tool.

Result: date ____ · pass / fail · note ____

### G-007 Agent rules in the window

Source: phase 87.

Done by: automatic in part. `an_agent_does_not_take_the_transport_while_the_person_plays`,
`agent_calls_mark_what_they_change`,
`an_agent_render_goes_to_the_agent_folder_and_changes_nothing_in_the_window` and
`an_agent_render_thread_has_a_low_priority` check the rules. A person checks the
window.

1. Do steps 1 and 2 of G-002. Save the project in a folder.
2. Ask the agent to add a track with a clip and an EQ.
3. Look at the track header, the clip and the EQ box. Then rename any track.
4. Press Space to play. Ask the agent to stop the transport.
5. Ask the agent to render the song while it plays.

Expected:
- Step 3: a violet dot marks the new track, the clip and the EQ. After your rename the
  dots go away.
- Step 4: the agent gets the answer "The person plays or records now" and the play
  goes on.
- Step 5: the status bar shows "Agent renders… 1". The play does not stutter, and the
  render goes to `Agent/Renders` in the project folder.

Result: date ____ · pass / fail · note ____

### G-008 Hearing aids for agents

Source: phase 88.

Done by: automatic in part. `agent_makes_renders_and_hears_a_song` (tests/mcp.rs),
`render_diff_of_a_bypassed_device_gives_its_change_and_keeps_the_project`,
`the_song_map_names_the_tracks_of_each_bar_and_draws_them`,
`stems_add_up_and_a_track_render_plays_only_that_track` and the tests of
`mcp::hearing` check the tools. A person checks that the pictures help an agent.

1. Do steps 1 and 2 of G-002 with a song of at least 16 bars and two locators.
2. Ask the agent: "Render the song with images and detail, and tell me what you see."
3. Open the two newest files in `Agent/Pictures` of the project folder.
4. Ask the agent: "Render the stems and tell me which track is the loudest."
5. Ask the agent to change the EQ of the bass, then: "Compare the sound with the
   state before your edit."
6. Ask the agent for the map of the song.

Expected:
- Step 3: the spectrogram shows the frequencies up and the time to the right, with the
  bar numbers and the locator names. The second picture shows the waveform and the
  loudness curve. The agent describes the parts of the song that the pictures show.
- Step 4: the agent names the track with the largest share of the mix.
- Step 5: the agent names the change in dB and the band.
- Step 6: the agent gives the tracks of each bar and the sections. Nothing in the
  window changes during steps 2 to 6 (solo, mute, view, play position).

Result: date ____ · pass / fail · note ____

### G-009 Music checks and preset previews for agents

Source: phase 89.

Done by: automatic in part. `music_check_and_pattern_view_read_the_parts_of_the_song`,
`sound_check_masking_and_presets_answer_without_a_change`,
`reference_compare_gives_the_difference_and_two_curves`, `agent_makes_renders_and_hears_a_song`
(tests/mcp.rs), the tests of `mcp::music`, `mcp::checks` and
`every_factory_preset_has_a_description_and_tags` check the tools. A person checks
that the answers help an agent.

1. Do steps 1 and 2 of G-002 with a song that has drums, a bass, a lead and a pad.
2. Ask the agent: "Check the harmony of bars 1 to 8 and show me the drum pattern."
3. Ask the agent: "Which parts mask each other, and does the bass duck on the kick?"
4. Ask the agent: "Does the bass sound the notes that it plays?"
5. Put a reference track (a WAV file) in the project folder. Ask the agent: "Compare
   my song with reference.wav."
6. Ask the agent: "Find a bright pluck preset and describe three of them before you
   add one."

Expected:
- Step 2: the agent names the chord of each bar and shows a drum grid with the hits.
- Step 3: the agent names pairs of tracks and a band, and the side-chain result.
- Step 4: the agent names octave errors or a long release when they are there.
- Step 5: the agent gives the loudness difference and the bands with more or less
  energy, and the picture of both tone curves is in `Agent/Pictures`.
- Step 6: the agent compares the presets by their words and numbers. Nothing in the
  window changes during steps 2 to 6.

Result: date ____ · pass / fail · note ____

### G-010 Companion mode with an external agent

Source: phase 90.

Done by: automatic in part. `an_external_agent_takes_a_task_over_http_and_the_person_keeps_the_proposal`
(an HTTP client plays the agent), the tests of `mcp::companion`,
`ask_the_agent_from_the_track_menu_puts_a_task_in_the_queue`,
`the_palette_asks_the_agent_about_the_project` and
`the_proposal_bar_listens_keeps_and_throws_away` check the parts. A person checks the
flow with a real agent.

1. Open a song. Turn on "Allow MCP connections" in Settings → Agents.
2. Start Claude Code (or another MCP client) with the address and the token of
   Settings → Agents. Tell it: "Work as the Sounder companion: call task_next and do
   the tasks that I ask."
3. Right-click the master strip, click "Ask the agent…", choose the template
   "Master", keep the level "Suggest", and click "Ask".
4. Play the song while the agent works.
5. When the proposal bar shows, click "A Original" and "B Proposal" while the song
   plays. Then click "Keep".
6. Ask a second task with the level "Read only" (the template "Fix the mix").
7. Ask a third task on one track with the level "Apply", and click "Stop" while the
   agent works.

Expected:
- Step 2: the panel says "The agent waits for your task." Before it, the panel tells
  how to connect.
- Step 4: the playback does not stop or jump. The status bar shows "Agent renders…"
  while the agent renders.
- Step 5: A and B switch at once. After "Keep", Ctrl+Z takes the whole proposal back
  in one step.
- Step 6: the project does not change. The report has numbers and pictures.
- Step 7: the edits of the agent for the task are undone, and the agent gets a
  message that you stopped it.

Result: date ____ · pass / fail · note ____

### G-011 Mix audit and variants for agents

Source: phase 95.

Done by: automatic in part. `render_variants_compares_values_without_a_change`,
`mix_audit_tells_if_each_part_is_heard`, `stems_of_unchanged_tracks_come_from_the_render_cache`,
`render_diff_of_a_bypassed_device_gives_its_change_and_keeps_the_project`,
`live_tracks_are_the_tracks_that_a_change_can_reach` and the tests of `mcp::audit` check
the tools. A person checks that the answers help an agent.

1. Do steps 1 and 2 of G-002 with a song that has drums, a bass, an arpeggio and a pad.
2. Ask the agent: "Can the arpeggio be heard?"
3. Ask the agent: "Which of these three cutoff values of the bass works best: 400 Hz,
   1 kHz, 3 kHz?"
4. Open the newest picture in `Agent/Pictures` of the project folder.
5. Ask the agent to change the EQ of the bass, then: "Compare the sound with the state
   before your edit."

Expected:
- Step 2: the agent answers from one `mix_audit` call with the mark of the arpeggio, the
  band where it drowns and the track that covers it.
- Step 3: the agent answers from one `render_variants` call. The cutoff of the bass in
  the window does not move, and the undo history does not change.
- Step 4: the picture has one spectrogram for each cutoff value, on one color scale.
- Step 5: the agent gets a difference picture: orange where the sound is louder now,
  blue where it is quieter.

Result: date ____ · pass / fail · note ____

### G-012 Rhythm and repetition for agents

Source: phase 96.

Done by: automatic in part. `rhythm_check_times_the_hits_of_a_drum_part`,
`repetition_check_finds_the_changes_of_the_song`,
`the_song_map_names_the_tracks_of_each_bar_and_draws_them` and the tests of `mcp::rhythm`
and `mcp::repetition` check the tools. A person checks that the answers help an agent.

1. Do steps 1 and 2 of G-002 with a song of at least 32 bars that has drums, a bass with a
   side-chain on the kick, and sections with locators.
2. Ask the agent: "Is the beat tight? Does the snare have punch?"
3. Move the notes of the snare 30 ms late, then ask the same question again.
4. Ask the agent: "Where does the song repeat too long without a change?"
5. Ask the agent for the song map. Open the two newest pictures in `Agent/Pictures` of the
   project folder.

Expected:
- Step 2: the agent answers from one `rhythm_check` call with the timing of each drum part
  in ms, the punch of each part and the side-chain depth of the bass.
- Step 3: the agent says that the beat drags and that the snare is late.
- Step 4: the agent answers from one `repetition_check` call with the bars that repeat and
  the longest stretch without a change, for example "nothing changes for 16 bars".
- Step 5: the song map has a punch row and a novelty row under the loudness. The
  repetition picture has the same bar columns as the song map.
- The undo history does not change in steps 2, 4 and 5.

Result: date ____ · pass / fail · note ____

### G-013 Pictures that show more

Source: phase 97.

Done by: automatic in part. `agent_makes_renders_and_hears_a_song` (tests/mcp.rs),
`the_spectrogram_has_a_color_scale_with_db_values`, `the_low_end_tells_a_kick_from_a_bass`,
`the_stem_panel_shows_where_each_stem_plays` and the tests of `mcp::pictures` check the
pictures. A person checks that the pictures help an agent.

1. Do steps 1 and 2 of G-002 with a copy of `tbm/tbm_v2.sounder`.
2. Ask the agent: "Render bars 17 to 24 with the views spectrogram, low_end and
   stem_panel, and tell me which track sits where." The agent calls `render` with
   `{"range": "17-24", "views": ["spectrogram", "low_end", "stem_panel"]}`.
3. Open the three newest files in `Agent/Pictures` of the project folder.
4. Ask the agent: "Can you tell the kick from the bass?"

Expected:
- Step 3: each spectrogram has a color bar with dB values at the right. The low-end
  picture shows 20 to 300 Hz with a linear axis and note names (C1, A1, E2) at the right.
  The stem panel has one strip for each track with its name, on the bar numbers of the
  mix. The text has capital and small letters. Each file is smaller than 400 KB.
- Step 2 and 4: the agent names the tracks that play in each range of bars and their
  frequency range. It tells the kick (short marks on each beat) from the bass (a line
  on its note).
- The undo history does not change.

Result: date ____ · pass / fail · note ____

### G-014 Sound against notes, and timbre

Source: phase 98.

Done by: automatic in part. `music_check_and_pattern_view_read_the_parts_of_the_song`,
`timbre_compare_measures_a_track_and_a_preset_against_a_sample`,
`a_formant_bass_sounds_as_written` and the tests of `mcp::harmony` and `mcp::timbre`
check the tools. A person checks that the answers help an agent.

1. Do steps 1 and 2 of G-002 with a copy of `tbm/tbm_v2.sounder`. Put a short sample of a
   lead sound (a WAV file) in an allowed folder.
2. Ask the agent: "Do the chords of the audio match the notes in bars 17 to 24?" The agent
   calls `music_check` with `{"range": "17-24"}`.
3. Set `Osc 1 semi`, `Osc 2 semi` and `Osc 3 semi` of the instrument of Lead sync to +2 st.
   Ask the same question again.
4. Ask the agent: "Does Bass grit play the right notes?"
5. Ask the agent: "Make Lead sync sound like this sample." The agent calls
   `timbre_compare` with `{"path": "<the sample>", "track": 10, "range": "17-24"}`.
6. Open the newest picture in `Agent/Pictures` of the project folder.

Expected:
- Step 2: the audio plays the chords of the notes in all 8 bars.
- Step 3: the agent says that Lead sync sounds 2 semitones higher than its notes, and
  names the bars where the audio chord differs.
- Step 4: the agent does not report off-pitch notes. It says that the notes have no
  single clear pitch (two oscillators a fifth apart).
- Step 5: the agent says in words how the lead differs from the sample (for example
  darker and softer), gives the MFCC distance, and names parameters to change (for
  example "raise Filter 1 cutoff"). It tries them with `render_variants` and calls
  `timbre_compare` again: the gaps become smaller.
- Step 6: the picture has two tone curves: the sample in grey, the lead in orange.
- The undo history changes only in step 3 and by the edits of the agent in step 5.

Result: date ____ · pass / fail · note ____

### G-015 Genre profile from the references of the user

Source: phase 99.

Done by: automatic in part. `a_profile_of_references_in_an_allowed_folder_measures_the_song`
and the tests of `mcp::profile` check the tools. A person checks that the list helps an
agent.

1. Do steps 1 and 2 of G-002 with a copy of `tbm/tbm_v2.sounder`. Put 3 to 10 tracks of
   the style that you want (WAV, FLAC or MP3) in a folder, and allow the folder in
   Settings → Agents.
2. Ask the agent: "Make a profile `dead signal` from the references in <folder>." The
   agent calls `profile_build` with `{"name": "dead signal", "folder": "<folder>"}`.
3. Open `agent/Profiles/dead signal.json` in the Sounder data folder.
4. Ask the agent: "Make the song sound more like the references." The agent calls
   `profile_compare` with `{"profile": "dead signal"}`.
5. Open the newest picture in `Agent/Pictures` of the project folder.
6. Ask the agent to make a profile from 2 files, and from a file outside the allowed
   folders.

Expected:
- Step 2: the agent tells the tempo range, the loudness range and the sections (intro,
  drop, break, outro) that the references have. It takes about 10 s for each
  5-minute file.
- Step 3: the file is smaller than 64 KB. It has numbers and file names, no audio and no
  full paths. The folder of the references does not change.
- Step 4: the agent gives a list of measured differences, the biggest first, with the
  section ("Drop: quieter by 2.3 LU than the mean of the references"), and tells what
  it can change for each. It tries changes with `render_variants` and calls
  `profile_compare` again: the list becomes shorter.
- Step 5: the top panel shows the loudness of each bar of the song (orange) on a box for
  each section with the range of the references. Each panel under it has the tone of
  one section: the references in grey with their range, the song in orange.
- Step 6: Sounder refuses both calls with a clear message.
- The undo history changes only by the edits of the agent in step 4.

Result: date ____ · pass / fail · note ____

### G-016 The J-Core demo song with the agent tools

Source: phase 100 (D96 to D104).

Done by: automatic in part. The tests of phase 100 check each defect. A person checks the
song on another computer and the answers with a real agent.

1. Copy the folders `demo/audio`, `demo/drums.sounderkit` and `demo/jcore` to another
   computer (or to another folder), with the same layout. Open
   `jcore/neon_sakura_overdrive.sounder` there.
2. Save the project as a new file in the `jcore` folder. Open the new file in a text
   editor and search for `.wav`.
3. Do steps 1 and 2 of G-002 with the copy. Ask the agent: "Add a track with the
   Supernova preset Rave Stack, and set its voice mode to Legato. Render bars 25-28 of
   that track."
4. Ask the agent: "Render the song with the stem panel, then check the tempo, the key of
   bars 25-40, the sound of Vox chop and Hook saw, and the rhythm."
5. Ask the agent: "Compare the volume of the bass at -6 dB and 0 dB in bars 97-100, and
   the Decay of pad 4 of Beat at 100 ms and 400 ms."
6. Ask the agent: "Export the song to `test.wav` with the console." Close the agent
   client at once after the answer.

Expected:
- Step 1: the Beat and the Amen play their samples. No "missing file" message.
- Step 2: each sample path starts with `../audio/`. No path has the name of a user folder.
- Step 3: the track plays (not silent). The agent gets no "the plugin does not run" error.
- Step 4: the Riser row of the stem panel is at bars 17-24 and 73-80. The tempo is
  180 BPM, with 90 and 180 as candidates. The key is A major (the project scale), with C#
  minor as the best fit. `sound_check` of Hook saw checks most notes; Vox chop has no
  pitch moves of 1900 to 2400 cents. `rhythm_check` gives no flams and no Amen hits off
  the grid.
- Step 5: the bass variants differ (the bass has volume automation). The Decay variants
  come with the note "Pad 4 Decay has no effect".
- Step 6: the answer comes when the file is done. The folder has `test.wav` and no
  `.tmp` file.

Result: date ____ · pass / fail · note ____

### G-017 An agent programs the synths

Source: phase 109.

Done by: automatic in part. The tests of `mcp::synth` check the four synth tools and
the measured loop (`a_measured_loop_brings_a_dark_lead_closer_to_a_bright_sample`).
`a_synth_proposal_is_one_a_b_step_with_its_changes` checks the proposal. A person
checks the sound and the agent panel with a real agent.

1. Do steps 1 and 2 of G-002 with a copy of `demo/jcore/neon_sakura_overdrive.sounder`.
   Put a short WAV sample of a pad or a lead in an allowed folder.
2. Ask the agent: "Read the Supernova of the Hook saw track and the Synth v2 of the
   bass." The agent calls `synth_patch_read` with `{"track": N}`.
3. In the agent panel, select the template "Reese bass", set the level to "Suggest" and
   click "Ask". Wait for the report.
4. Click "A Original" and "B Proposal" while the song plays. Hold the pointer on
   "N synth changes".
5. Click "Keep". Open the device panel of the new track.
6. Right-click the sample in the browser, click "Ask the agent…", select the template
   "Pad like a sample" and click "Ask".
7. Undo two times.

Expected:
- Step 2: the answer has the parameters with texts and units, the Mod kit routes by
  names, and for Synth v2 the effect chain, the wavetables and the voice route.
- Step 3: the agent makes a new Synth v2 track and uses `synth_patch_write`, `mod_route`
  and `wavetable_make`. The report has numbers from `sound_check` or `render`.
- Step 4: A plays the song without the new track, B with it. The list shows the
  changes, for example `Unison voices 1 → 7`.
- Step 5: the device panel shows the wavetable on an oscillator and a modulation ring
  on the knob of the target of the LFO.
- Step 6: the report gives the MFCC distance before and after. The distance after is
  lower.
- Step 7: each undo removes one proposal of the agent, not one tool call.

Result: date ____ · pass / fail · note ____

### G-018 The MCP and console calls of the demo upgrades

Source: phase 115 (D108, D109, D111 to D115, D122, D125, D126, D128).

Done by: automatic in part. Unit tests check each fix. A person checks the calls with a
real agent and the console.

1. Do steps 1 and 2 of G-002 with a copy of `demo/tbm/tbm_v3.sounder`.
2. Ask the agent to add the Supernova preset "Tri Mod Bell" to the Synth v2 track
   "Bass table" with `device_add`.
3. Ask the agent for `browser_search` with the category `kits`.
4. Ask the agent to read the synth of "Bass table" with `synth_patch_read`, then to send
   the LFO 3 object of the answer back as `settings` of `mod_route`.
5. Add a Sounder Patch effect to a track. In the console, type
   `patch d<N> load factory:Spectral smear` without quotes. Ask the agent for
   `params_read` of the device.
6. Ask the agent for `project_info` and for an `automation_write` point of
   `"200 Hz"` on the filter cutoff of "Bass table".
7. In the console, type `patch <T> sample 1 <FILE>` on a Sounder Patch instrument,
   `exportsong "<PATH> with space.mid"` and `export wav 24 48k x.wav`.
8. Ask the agent for `render_variants` with `change: "volume"` and the values
   `"-3 dB change"` and `"+2 dB change"`.

Expected:
- Step 2: the answer names the new track and Supernova, with the changed parameters and
  a `note`.
- Step 3: each kit shows one time.
- Step 4: the call succeeds. The LFO does not change.
- Step 5: the patch loads. The answer gives the five knobs Blur, Shift, Freeze,
  Whisper and Mix.
- Step 6: "Drum bus" has `kind: "group"`. The point has the value 200.
- Step 7: the console shows "Sample 1 is ready" when the import is done. The MIDI file
  has the name without quotes. The export error tells that WAV uses the engine rate.
- Step 8: the labels give the change and the new level, for example
  `volume -3 dB: -5 dB`.

Result: date ____ · pass / fail · note ____

### G-019 The analysis of one-shots, sequencers, FX hits and MP3 files

Source: phase 116 (D110, D116, D117, D118, D123, D124, D127, D129).

Done by: automatic in part. Unit tests check each fix. A person checks the answers with a
real agent and the console.

1. Do steps 1 and 2 of G-002 with copies of `demo/tbm/tbm_v3.sounder` and
   `demo/jcore/neon_sakura_overdrive.sounder`, and a copy of `demo/audio`.
2. Ask the agent for `analyze_file` of `audio/drums/kicks/kick_tight.wav`.
3. Ask the agent for `sound_check` of "Acid seq" (TBM) and "Mono arp" (J-Core).
4. Ask the agent for `music_check` of both songs.
5. Ask the agent for `rhythm_check` of "FX hits", "Kick" and "Snare" in both songs.
6. In the console, type `export mp3 320 <PATH>.mp3`, then the same with `margin=0.7`.
7. On a new Sounder Patch track, type `patch <T> load factory:Granular cloud`, then
   `patch <T> sample 1 <demo/audio/vocal_word_up.wav>`.

Expected:
- Step 2: `loudness_lufs` is -70, `momentary_max_lufs` is about -21 LUFS, and
  `loudness_note` tells to use it and the peak.
- Step 3: the answer reads the notes of the sequencer steps and tells it in `notices`.
  No note "moves 700 cents". The notes at the ends of a slide are not judged.
- Step 4: the unisons count the notes of the steps, not the held F3. J-Core: "Vox
  shots", "Cloud" and "Riser" are in `unpitched_parts`, with no clashes.
- Step 5: the impacts and the reverse cymbals are `fx_hits`. No flams, no hits off the
  grid in "FX hits".
- Step 6: the message gives the true peak of the decoded MP3 (TBM about -0.6 dBTP) and
  the true peak before the encoder, with a warning and a margin. With `margin=0.7` the
  true peak is under -1 dBTP and the message has no warning. `analyze_file` of each MP3
  gives the same true peak as the message.
- Step 7: the console shows a warning: the sample has sound in only 44 % of its length.

Result: date ____ · pass / fail · note ____

### G-020 Drum kits as presets and the speed of the agent tools

Source: phase 117 (D119, D120, D121).

Done by: automatic in part. Unit tests check each fix. A person checks the presets in
the window and the speed with a real agent.

1. Add a drum machine track. Load the presets "Industrial kit", "Hardcore kit",
   "Electro kit" and "Acoustic-ish kit" one after the other. Play the pads.
2. Save the drum machine as the user preset "My kit". Load "Tight", then "My kit".
3. Run `demo/tbm/build_v3.py` on a copy of `demo/tbm` and measure the time.
4. Open a copy of `demo/tbm/tbm_v3.sounder` with the agent. Call `project_info`,
   `track_set` and `param_set` and measure the time of each call.
5. Save the copy to a new file. Look at the zone paths of "Metal keys" in the file.

Expected:
- Step 1: each preset loads the samples of its kit in `demo/kits`. The pads play.
- Step 2: "Tight" keeps the samples. "My kit" gives back the samples of step 1.
- Step 3: the build takes less than 15 seconds (before phase 117: about 3.5 minutes).
- Step 4: each call answers in less than 50 ms.
- Step 5: the zones have paths relative to the project folder (`../audio/drums/...`).

Result: date ____ · pass / fail · note ____

## R: Release packages

### R-001 Linux package

Source: phases 13, 45.

Done by: a person.

1. Run `scripts/package.sh`. Extract the package from `target/package` into a new folder.
2. Start `./sounder` from that folder.

Expected: the demo opens, the five Sounder synths are in the browser, and the Workstation
plays its samples.

Result: date ____ · pass / fail · note ____

### R-002 macOS and Windows builds

Source: phases 13, 18, 45.

Done by: a person.

1. Run `.github/workflows/release.yml` (only when you decide to run it).
2. Start the packages on macOS and on Windows.
3. On Windows, run `sounder --mcp` with an MCP client.

Expected: the program starts and plays the demo, the plugin bundles load in another host,
and the MCP server answers on Windows.

Result: date ____ · pass / fail · note ____

### W-033 Frozen and long clips show their waveform

Source: D94 (phase 94).

Done by: automatic in part. `frozen_and_streamed_clips_draw_a_waveform`,
`a_frozen_clip_has_its_own_file_in_memory_and_an_overview_with_its_peaks` and
`a_streamed_file_gets_an_overview_and_a_reopen_uses_the_kept_one` check the steps. A
person checks the look.

1. Open a copy of `tbm/tbm_v2.sounder`. Choose Edit → **Freeze all MIDI tracks**.
2. Wait until the status bar shows no render. Look at the clips in the Arrangement view.
3. Double-click a frozen clip. Look at the clip editor.
4. Drag an audio file of more than 60 seconds onto the Arrangement view.
5. Move the pointer over the long clip. Read the hover text.
6. Save, close and open the project again. Look at the long clip.

Expected: in step 2 each frozen clip shows its waveform, not a plain bar. In step 3
the clip editor shows the waveform and the warp markers. In step 4 the long clip
shows its waveform after a short time. In step 5 the hover text says "The clip
streams from disk". The clip shows no such text. In step 6 the waveform shows at
once.

Result: date ____ · pass / fail · note ____

### W-057 Fast export and the plugin scan after the window opens

Source: phase 119 (P-1, P-2).

Done by: automatic in part
(`the_worker_threads_do_not_change_the_bytes_of_the_mix_and_the_stems`,
`workers_give_the_same_bytes`, `the_start_takes_the_cache_and_the_scan_runs_in_the_background`,
`the_status_bar_shows_the_plugin_scan`,
`a_plugin_waits_for_the_scan_and_loads_with_the_new_catalog`). A person checks real
plugin folders and the export window.

1. Open `demo/jcore/neon_sakura_overdrive.sounder`. Open File → Export… and look at the
   line over the buttons. Export the mix. Then export the stems.
2. Put a new CLAP plugin into `~/.clap`. Close Sounder. Remove `clap-scan.ron` from the
   cache folder and start Sounder with a project that uses the plugin.
3. Look at the status bar and at the device of the plugin while the scan runs.

Expected:
- Step 1: the window shows "The export uses 4 threads." (the physical cores). The
  notice gives the thread count. The mix takes about 31 s on a 4-core i5-1145G7
  (53 s before phase 119), the stems take less time than the mix times the track count.
- Step 2: the window opens before the scan ends.
- Step 3: the status bar shows "Plugins: N of M scanned". The device shows "waiting for
  the scan", then the plugin loads when the scan ends. No "does not run" notice comes.

Result: date ____ · pass / fail · note ____

### W-058 Session view with the keys, and the track buttons

Source: phase 120 (U-3, U-4).

Done by: automatic in part (`session_header_solo_ctrl_click_and_mute`,
`the_three_views_give_the_same_mute_hint`,
`the_mixer_row_keeps_the_columns_and_sets_the_volume`,
`arrow_keys_move_the_slot_and_enter_launches_it`,
`a_block_of_slots_clears_as_one_undo_step_and_pastes`,
`blocks_of_slots_copy_paste_duplicate_and_clear`). A person checks the look and the
sound.

1. Open the demo. In the Session view, click "S" in the header of track 1. Ctrl+click
   "S" of track 2. Click "M" of track 3. Look at the same tracks in the Arrangement view
   and in the Mixer.
2. Click "Mixer row" in the Session toolbar. Drag the volume and the pan slider of a
   column while the demo plays.
3. Click an empty part of the grid. Push Right two times, then Enter. Push Down, then
   Enter. Push Left until no slot has a frame, then Enter.
4. Push Right, then Shift+Right and Shift+Down. Push Ctrl+C, Delete, then Ctrl+Z.
   Push Down two times and Ctrl+V. Push Ctrl+Z, then Ctrl+D.
5. Make the window narrow. Push Right until the selected slot is out of view.

Expected:
- Step 1: "S" is blue, "M" is amber, "●" is red when on, in all three views. After the
  Ctrl+click only track 2 has the solo. The hover text of "M" and of "S" is the same in
  the three views.
- Step 2: the columns keep their width. The track volume and pan change, and the mixer
  strip shows the same values.
- Step 3: the first Enter launches the slot of track 2, scene 1. Down selects scene 2
  (the scene name is highlighted), Enter launches the slot of track 2 in scene 2. The
  last Enter launches scene 2.
- Step 4: a 2 × 2 frame shows. Delete empties the four slots, one Ctrl+Z gives them
  back. Ctrl+V puts the four clips two rows lower: the free rows become scenes. Ctrl+D
  puts a copy under the selected slots.
- Step 5: the grid scrolls, the selected slot stays in view.

Result: date ____ · pass / fail · note ____

### W-059 Arrangement navigation: loop this, track heights, drags between the views

Source: phase 121 (U-5, U-7, U-9).

Done by: automatic in part (`ctrl_shift_l_loops_the_time_selection_and_the_slot_clip`,
`a_drag_on_the_bottom_edge_of_a_track_header_changes_its_height`,
`fit_tracks_with_12_tracks_fills_the_timeline_height`,
`a_drag_that_rests_on_a_tab_activates_it`,
`clips_go_between_the_arrangement_and_the_session_by_a_drag`,
`track_heights_scale_and_fit_in_the_limits`,
`track_heights_round_trip_and_version_21_files_have_the_default`,
`a_timeline_clip_at_the_play_head_goes_into_a_slot`). A person checks the look, the
mouse cursor and the wheel.

1. Open the demo. In the Arrangement view, drag on an empty part of a track from bar 3
   to bar 5. Push Ctrl+Shift+L. Push Ctrl+L two times.
2. Right-click a clip and click "Loop this". Right-click the time selection and click
   "Loop this".
3. Move the pointer to the bottom edge of a track header. Drag it down by about 40
   points, then drag it up as far as it goes.
4. Hold Alt and turn the mouse wheel over the tracks, up and then down.
5. Click "↕ Fit". Save the project, close it and open it again.
6. Drag a MIDI clip from the timeline to the "Session" tab. Hold it there for a short
   time. Drop it on an empty slot of a MIDI track.
7. Drag the new slot to the "Arrangement" tab, hold it there, and drop it on a MIDI
   track at bar 9. Drop an audio slot on a MIDI track in the same way.

Expected:
- Step 1: the loop band on the ruler is blue from bar 3 to bar 5. Ctrl+L turns the loop
  off and on again.
- Step 2: the loop band covers the clip on the grid, then the time selection.
- Step 3: the pointer is a vertical arrow on the edge. The track and its automation
  lanes get higher during the drag. At the smallest height (24 points) the header shows
  only the name and the instrument (no buttons).
- Step 4: all tracks get higher, then lower, in small steps.
- Step 5: the tracks fill the view (when they fit at 24 points or more). After the
  open, the heights are the same.
- Step 6: after about 0.4 s the Session view shows. The slots that take the clip have a
  light frame, the slot under the pointer a strong frame and a label. The slot gets a
  copy. The clip on the timeline stays.
- Step 7: the Arrangement view shows. The copy lands at bar 9. The audio slot shows a
  red frame and a reason, and the drop does nothing.

Result: date ____ · pass / fail · note ____

### W-060 Frame budget of the views and the synth windows

Source: phase 122 (P-4).

Done by: a person (`frame_budget`, an ignored timing test: the times depend on the computer
and its load).

1. Close other programs that use the CPU.
2. Run `cargo test --release -- --ignored frame_budget --nocapture`.

Expected:
- The test passes. The table shows the mean `ui` time of 200 frames with the demo in the
  Session, Arrangement and Mixer views (budget 1.5 ms each) and with the device panel of
  each synth (Synth v2, Synth classic, Supernova, Mono, FM6, Workstation, Sketch; budget
  2.5 ms each).
- 2026-12-21 on an i5-1145G7: views 0.79 to 1.08 ms, synths 1.16 to 1.83 ms (Mono the
  highest).

Result: date ____ · pass / fail · note ____

### W-061 The three themes

Source: phase 123 (U-8).

Done by: a person (the look on a real screen).

1. Start Sounder with the demo. Open Settings → Interface and processing → Theme.
2. Select "Light". Look at the Session, Arrangement and Mixer views, the clip editor of a
   MIDI clip, the steps of a drum clip and the device panel of a synth.
3. Select "High contrast" and look at the same places.
4. Select "Dark" and look at the same places.

Expected:
- Light: no dark cells on the light panels. The slots, the drum pads, the steps, the
  velocity lane and the meters are light, with black text. The grid lines of the
  Arrangement and the clip editor are visible.
- High contrast: a black background, white text, frames on all buttons, lines of 1.5
  points. The hint texts are light grey and easy to read.
- Dark: the same look as before phase 123.
- In each theme: the instrument label under each Session track name has the text
  color, not grey. Each synth keeps its own accent color, and its texts are easy to read.
- The theme stays after a restart.

Result: date ____ · pass / fail · note ____

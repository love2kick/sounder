//! The table of the shortcuts of the views, for the Help list.

/// The shortcuts of the views, for the Help list only: (place, keys, function).
pub const LOCAL: &[(&str, &str, &str)] = &[
    (
        "Browser list",
        "Up, Down",
        "Select the row before or after. With \"Preview\" on, the row plays",
    ),
    (
        "Browser list",
        "Ctrl+Up, Ctrl+Down",
        "Go to the next row without a ✓: a sound that you did not hear in this run",
    ),
    (
        "Browser list",
        "Enter, Space, Esc",
        "Add the selected item, play it, give the keys back to the views",
    ),
    (
        "Browser list",
        "Right, Left",
        "Add the selected row to the candidates (◆), remove it",
    ),
    (
        "Browser list",
        "Shift+Right",
        "Compare: show only the candidates, or the full list again",
    ),
    (
        "Browser list, compare",
        "Up, Down, Left",
        "Hear the next or the last candidate (the walk goes around), remove the selected one",
    ),
    (
        "Browser list, compare",
        "Enter, Esc",
        "Use the row, end the compare. During a try, the first Esc brings the old sound back",
    ),
    (
        "Browser list, hot-swap of a sample",
        "Enter, Space, Esc",
        "Keep the sample, try it in its place, go back one step: the old sample, then the end of \
         the compare, of the hot-swap, of the keys",
    ),
    (
        "Device panel",
        "Delete",
        "Remove the selected device (click a device box to select it)",
    ),
    (
        "Device panel",
        "Arrows, Page Up, Page Down, Enter, Delete (pointer on an EQ)",
        "Frequency and gain, Q, on or off and remove the selected point (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Distortion)",
        "Select a band, then its level, drive, on or bypass, and remove it (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Reverb)",
        "Decay, mix, pre-delay and freeze (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Convolution reverb)",
        "Length of the impulse, wet level and pre-delay (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Compressor or a Glue compressor)",
        "Threshold, ratio, makeup and listen to the side-chain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Gate)",
        "Return, threshold, range and listen to the side-chain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Up, Down, Page Up, Page Down, Enter (pointer on a Limiter)",
        "Ceiling, gain and start the loudness again (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Clipper)",
        "Knee, ceiling and gain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Saturator)",
        "Curve, output, drive and the DC filter (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Redux)",
        "Rate, bits and dither (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter or an Auto filter)",
        "Cutoff, resonance, drive and the slope (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Chorus-ensemble)",
        "Delay, amount, rate and the mode (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Phaser-flanger)",
        "Center, feedback, speed and the mode (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an Auto pan)",
        "Phase, amount, speed, pan or tremolo, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Multiband dynamics)",
        "Band, its threshold, its gain and its solo (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Delay)",
        "Note value or time, mix, feedback and freeze (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Grain delay)",
        "Note value or time, pitch, feedback and the number of grains (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter delay)",
        "Note value or time, volume and feedback of the selected line, and the next line (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Beat repeat)",
        "Grid, gate and chance, and Hold on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Time shaper)",
        "Pattern, mix and gate width, the time or the volume curve, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Vocoder)",
        "Formant, gain and width, and Freeze on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Utility)",
        "Pan, width and gain, and mono or stereo (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Spectrum)",
        "Tilt, range and average, and Freeze on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Up, Down, Enter (pointer on a Tuner)",
        "Reference pitch, and Mute on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Loudness)",
        "Time of the history, target and peak limit, and start the measurement again (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Insert, Delete (pointer on the steps of MDRC)",
        "Select a step, then its value, its moves or its octave, its kind, add a step and remove it \
         (Shift: fine steps). In the wave table: select a button, and Enter switches it",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an LFO)",
        "Phase, softening, speed, draw this shape, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Envelope follower)",
        "Attack, gain and release (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Step modulator)",
        "Move the pattern, value of the step under the pointer, speed (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Random modulator)",
        "Chance, softening, speed, Hold or Glide (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Arpeggiator)",
        "Move the pattern, value of the step under the pointer, rate (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Chord)",
        "Interval and velocity of the selected voice, select a voice (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Scale)",
        "Root, shift and scale",
    ),
    (
        "Device panel",
        "Left, Right, Page Up, Page Down (pointer on a Note length)",
        "Gate or time, and note value (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Velocity)",
        "Curve louder or softer, the point under the pointer, random (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Random)",
        "Range, chance and interval (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Ctrl+D, Ctrl+C, Ctrl+V",
        "Duplicate, copy the selected device, paste the copy after it",
    ),
    (
        "Device panel",
        "Ctrl+G",
        "Put the selected device into a new rack",
    ),
    (
        "Device panel",
        "Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D (pointer on a patch graph)",
        "Remove, select all, copy, cut, paste at the pointer and duplicate the modules of a Sounder Patch",
    ),
    (
        "Device panel",
        "Ctrl+wheel, Ctrl+=, Ctrl+-, Ctrl+0, Ctrl+Shift+0 (pointer on a patch graph)",
        "Zoom at the pointer, larger, smaller, show all modules, show the selected modules",
    ),
    (
        "Device panel",
        "Drag, Shift+drag (on the empty patch graph)",
        "Move the view, select the modules in a rectangle",
    ),
    (
        "Session, Mixer",
        "Delete",
        "Delete the selected track (click a track header to select it)",
    ),
    ("Mixer", "Left, Right", "Select the channel before or after"),
    (
        "Mixer",
        "Up, Down",
        "Volume of the selected channel: 1 dB, with Shift 0.1 dB",
    ),
    (
        "Mixer",
        "Wheel, Shift+wheel",
        "Scroll the tracks to the side",
    ),
    ("Mixer", "Ctrl+wheel", "Width of the strips"),
    (
        "Session",
        "N, R",
        "In the selected empty slot: new clip, record. R on a MIDI clip: overdub",
    ),
    (
        "Session",
        "Click Empty, + 4 bars, + file…, ■",
        "In an empty slot: only select it, make a MIDI clip with the length of the line, load a file, stop the track. A free row under the last scene becomes a scene",
    ),
    (
        "Session",
        "Left, Right, Up, Down",
        "Move the selected slot. The scene follows. Left of the first track: the scene column",
    ),
    (
        "Session",
        "Shift+Left, Right, Up, Down",
        "Select a rectangle of slots",
    ),
    (
        "Session",
        "Drag from an empty slot, Shift+drag",
        "Select a rectangle of slots with the mouse (Shift: also from a full slot)",
    ),
    (
        "Session",
        "Shift+click",
        "Select the rectangle from the selected slot to this slot",
    ),
    (
        "Session",
        "Drag a selected slot (Ctrl: copy)",
        "Move all selected slots",
    ),
    (
        "Session",
        "Enter",
        "Launch the selected slot, or the selected scene in the scene column",
    ),
    (
        "Session",
        "Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D",
        "Copy, cut, paste or duplicate the selected slots (the duplicate goes to the next free lines)",
    ),
    (
        "Session",
        "Delete",
        "Clear the selected slots (one undo step), or cancel a recording",
    ),
    (
        "Session",
        "Ctrl+click on S",
        "Solo this track only (the other tracks lose the solo)",
    ),
    (
        "Arrangement",
        "Delete",
        "Delete the selected clip, or the selected track if no clip is selected",
    ),
    (
        "Arrangement",
        "Ctrl+D",
        "Duplicate the selected clips or the time selection",
    ),
    (
        "Arrangement",
        "Ctrl+click",
        "Add a clip to the selection. Drag, Delete and Ctrl+D act on all selected clips",
    ),
    (
        "Arrangement",
        "Ctrl+drag a clip",
        "Copy the selected clips. Press or release Ctrl during the drag: copy or move",
    ),
    (
        "Arrangement",
        "Z (piano off)",
        "Zoom to the time selection or the selected clips",
    ),
    (
        "Automation lane",
        "Ctrl+click, Shift+drag",
        "Select points, select the points in a range. Delete removes them",
    ),
    (
        "Automation lane",
        "Alt+drag",
        "Bend the segment under the pointer",
    ),
    (
        "Arrangement",
        "Ctrl+C, Ctrl+X, Ctrl+V",
        "Copy or cut the selected clips or the time selection, paste at the insert marker",
    ),
    (
        "Arrangement",
        "Drag on an empty place",
        "Select a time range (Shift: over more tracks). Delete, Ctrl+C, Ctrl+X and Ctrl+D act on it",
    ),
    (
        "Arrangement",
        "Ctrl+drag on an empty place",
        "Select the clips in a box",
    ),
    (
        "Arrangement",
        "Shift+click",
        "Select the clips from the selected clip to this clip on one track",
    ),
    (
        "Arrangement",
        "Insert, Shift+Insert",
        "Insert a MIDI clip at the insert marker, insert silence (the time selection or one bar)",
    ),
    ("Arrangement", "Esc", "Clear the selection"),
    (
        "Arrangement",
        "Ctrl+E or S",
        "Split the clip at the play head (S without the piano)",
    ),
    (
        "Arrangement",
        "Ctrl+J",
        "Consolidate the clips in the range of the selected clip",
    ),
    (
        "Arrangement",
        "W (piano off)",
        "Warp on or off for the selected audio clips",
    ),
    (
        "Session",
        "W (piano off)",
        "Warp on or off for the audio clip of the selected slot",
    ),
    ("Arrangement", "Ctrl+wheel", "Zoom"),
    (
        "Arrangement",
        "Alt+Left, Alt+Right (Shift: one bar)",
        "Move the selected clips by one grid step",
    ),
    (
        "Arrangement",
        "Ctrl+Delete",
        "Delete the time selection on all tracks and close the gap",
    ),
    (
        "Arrangement",
        "Alt+drag the right edge of a clip",
        "Stretch the clip with its notes or its audio. It holds at × 0.5, 0.667, 0.75, 1.5 and 2",
    ),
    (
        "Arrangement",
        "Drag a section above the ruler",
        "Move the section with all tracks, automation and tempo points (Ctrl: copy). Double-click loops it, Delete removes it with its time",
    ),
    (
        "Arrangement, Clip editor",
        "Shift+drag on an automation lane, right-click",
        "Write a shape into the range (ramp, saw, triangle, sine, square, pump), scale or stretch its points",
    ),
    (
        "Arrangement",
        "Shift+drag on the ruler",
        "Scrub: hear the audio under the pointer",
    ),
    (
        "Arrangement",
        "Drag on the overview",
        "Move the view. A drag of a frame edge zooms",
    ),
    (
        "Arrangement",
        "Ctrl+click on S",
        "Solo this track only, also in the Session view and the Mixer (the other tracks lose the solo)",
    ),
    (
        "Arrangement",
        "Drag ⠿ of a track",
        "Move the track, into a group or out of it, also in the Session view and the Mixer. A group takes its tracks along",
    ),
    (
        "Arrangement",
        "Drag the bottom edge of a track header",
        "Change the height of the track (24 to 200 points). Below 48 points the header shows only the name",
    ),
    (
        "Arrangement",
        "Alt+wheel, ↕ Fit",
        "Change the height of all tracks, give all tracks the height that fills the view",
    ),
    (
        "Arrangement",
        "Right-click a clip or the time selection: Loop this",
        "Set the loop to the clips or the time selection on the grid (Ctrl+Shift+L)",
    ),
    (
        "All views",
        "Double-click the top border of the detail area",
        "Hide the detail area. A click on its bar shows it again (Ctrl+Shift+D)",
    ),
    (
        "All views",
        "Drag an item and hold it on a tab for 0.4 s",
        "The tab becomes active. A clip from the Arrangement goes into a slot as a copy, a slot goes onto a track row",
    ),
    (
        "Clip editor",
        "Click",
        "Give the keys to the editor (a click in the Session or Arrangement view gives them back)",
    ),
    ("Clip editor", "Delete", "Delete the selected notes"),
    ("Clip editor", "Ctrl+A", "Select all notes"),
    (
        "Clip editor",
        "Ctrl+C, Ctrl+V, Ctrl+D",
        "Copy, paste, duplicate notes",
    ),
    (
        "Clip editor",
        "Up, Down (Shift: octave)",
        "Move the selected notes",
    ),
    (
        "Clip editor",
        "Left, Right (Shift: one bar)",
        "Move the selected notes by one grid step",
    ),
    (
        "Clip editor",
        "Tab, Shift+Tab",
        "Select the next or the previous note",
    ),
    (
        "Clip editor",
        "Alt+Left, Alt+Right",
        "Make the selected notes shorter or longer by one grid step",
    ),
    (
        "Clip editor",
        "Ctrl+U",
        "Quantize the selected notes or all notes",
    ),
    (
        "Clip editor",
        "Ctrl+Shift+U",
        "Quantize settings (grid, strength, swing, record quantization)",
    ),
    (
        "Clip editor",
        "Ctrl+E",
        "Split the notes at the insert marker",
    ),
    (
        "Clip editor",
        "Ctrl+Shift+E",
        "Step input on or off (Right: rest, Left: back, Backspace: back and remove)",
    ),
    (
        "Clip editor",
        "1 to 9, 0",
        "Set the velocity of the selected notes (12 to 108, 0: 127)",
    ),
    ("Clip editor", "B (piano off)", "Draw mode on or off"),
    ("Clip editor", "Esc", "Clear the selection"),
    (
        "Clip editor",
        "Alt+drag",
        "Change the velocity of the selected notes",
    ),
    (
        "Clip editor",
        "Ctrl+drag, Shift+drag on a note",
        "Copy the notes, move on one axis only",
    ),
    (
        "Clip editor",
        "Drag on a free place",
        "Draw a note, the drag sets its length (Draw mode: a note on each grid step). Esc cancels it",
    ),
    (
        "Clip editor",
        "Ctrl+drag, Shift+drag on a free place",
        "Select the notes in a box, add a box to the selection",
    ),
    (
        "Clip editor",
        "Drag on the steps of a drum clip",
        "Set the steps of a row. From a set step: clear them",
    ),
    (
        "Clip editor",
        "Ctrl+Alt+click, Ctrl+Alt+drag",
        "Add or draw a note without snap",
    ),
    (
        "Clip editor",
        "Wheel, drag on the keys",
        "Scroll the pitches. Shift+wheel scrolls the time",
    ),
    (
        "Clip editor",
        "Ctrl+wheel, Ctrl+Shift+wheel",
        "Zoom the time, change the row height",
    ),
    (
        "Piano",
        "A to L, W E T Y U O P",
        "Play the selected MIDI track and the armed tracks (Ctrl+Shift+K: keyboard on or off)",
    ),
    (
        "Field for a note (Ctrl+Shift+N)",
        "Enter, Ctrl+Enter, Esc",
        "Save the note, save it without a place, close the field without a note",
    ),
    (
        "Notes",
        "Up, Down, Space, Enter",
        "Select a note, set it to done or open, go to its place",
    ),
    (
        "Notes",
        "Shift+Enter or double-click, Delete",
        "Edit the text of the selected note, remove the note",
    ),
    (
        "Devices",
        "Shift+drag, Ctrl+drag on a knob, a slider or a handle",
        "Fine steps without marks, only from mark to mark",
    ),
    (
        "Devices",
        "Alt+drag on a knob",
        "Change the depth of the newest modulation of the knob",
    ),
    (
        "Device panel",
        "Click on a ring",
        "Show the modulation card of the knob: depth, direction, on, remove",
    ),
    (
        "Piano",
        "A to L, Q to P",
        "With \"Keys in scale\" (Ctrl+Alt+K): the notes of the project scale from its root, and the same notes one octave higher",
    ),
    ("Piano", "Z, X", "Octave down, up"),
    ("Piano", "C, V", "Velocity down, up"),
    (
        "MIDI learn, key map",
        "Esc",
        "Cancel the wait for a controller or a key",
    ),
];

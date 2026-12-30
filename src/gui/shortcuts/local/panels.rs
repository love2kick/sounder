//! The keys of the browser and the device panel.

use super::super::KeyCommand;
use super::{ViewKeys, named, row, short};

/// The keys of the browser and the device panel.
pub(super) const KEYS: &[ViewKeys] = &[
    short(
        "Browser list",
        "Next, previous sound",
        "Up, Down",
        "Select the row before or after. With \"Preview\" on, the row plays",
    ),
    short(
        "Browser list",
        "Next sound not heard yet",
        "Ctrl+Up, Ctrl+Down",
        "Go to the next row without a ✓: a sound that you did not hear in this run",
    ),
    named(
        KeyCommand::UseItem,
        "Browser list",
        "Add",
        "Enter",
        "Add the selected item",
    ),
    named(
        KeyCommand::PreviewItem,
        "Browser list",
        "Preview",
        "Space",
        "Play the selected item",
    ),
    named(
        KeyCommand::AddCandidate,
        "Browser list",
        "Add to candidates",
        "Right",
        "Add the selected row to the candidates (◆)",
    ),
    named(
        KeyCommand::RemoveCandidate,
        "Browser list",
        "Remove from candidates",
        "Left",
        "Remove the selected row from the candidates",
    ),
    row("Browser list", "Esc", "Give the keys back to the views"),
    short(
        "Browser list",
        "Compare the candidates",
        "Shift+Right",
        "Compare: show only the candidates, or the full list again",
    ),
    row(
        "Browser list, compare",
        "Up, Down, Left",
        "Hear the next or the last candidate (the walk goes around), remove the selected one",
    ),
    row(
        "Browser list, compare",
        "Enter, Esc",
        "Use the row, end the compare. During a try, the first Esc brings the old sound back",
    ),
    row(
        "Browser list, hot-swap of a sample",
        "Enter, Space, Esc",
        "Keep the sample, try it in its place, go back one step: the old sample, then the end of \
         the compare, of the hot-swap, of the keys",
    ),
    named(
        KeyCommand::PanelSwitch,
        "Device panel",
        "Main switch",
        "Enter",
        "With the pointer on a picture: the main switch of the device, for example Freeze, Solo or On",
    ),
    named(
        KeyCommand::AddStep,
        "Device panel",
        "Add a step",
        "Insert",
        "With the pointer on the steps of MDRC: add a step after the selected step",
    ),
    named(
        KeyCommand::AddPoint,
        "Device panel",
        "Add a point",
        "Double-click",
        "On a free place of a picture: add a point, or split a band",
    ),
    row(
        "Device panel",
        "Delete",
        "Remove the selected device (click a device box to select it)",
    ),
    row(
        "Device panel",
        "Arrows, Page Up, Page Down, Enter, Delete (pointer on an EQ)",
        "Frequency and gain, Q, on or off and remove the selected point (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Distortion)",
        "Select a band, then its level, drive, on or bypass, and remove it (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Reverb)",
        "Decay, mix, pre-delay and freeze (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Convolution reverb)",
        "Length of the impulse, wet level and pre-delay (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Compressor or a Glue compressor)",
        "Threshold, ratio, makeup and listen to the side-chain (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Gate)",
        "Return, threshold, range and listen to the side-chain (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Up, Down, Page Up, Page Down, Enter (pointer on a Limiter)",
        "Ceiling, gain and start the loudness again (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Clipper)",
        "Knee, ceiling and gain (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Saturator)",
        "Curve, output, drive and the DC filter (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Redux)",
        "Rate, bits and dither (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter or an Auto filter)",
        "Cutoff, resonance, drive and the slope (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Chorus-ensemble)",
        "Delay, amount, rate and the mode (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Phaser-flanger)",
        "Center, feedback, speed and the mode (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an Auto pan)",
        "Phase, amount, speed, pan or tremolo, and remove the point under the pointer (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Multiband dynamics)",
        "Band, its threshold, its gain and its solo (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Delay)",
        "Note value or time, mix, feedback and freeze (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Grain delay)",
        "Note value or time, pitch, feedback and the number of grains (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter delay)",
        "Note value or time, volume and feedback of the selected line, and the next line (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Beat repeat)",
        "Grid, gate and chance, and Hold on or off (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Time shaper)",
        "Pattern, mix and gate width, the time or the volume curve, and remove the point under the pointer (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Vocoder)",
        "Formant, gain and width, and Freeze on or off (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Utility)",
        "Pan, width and gain, and mono or stereo (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Spectrum)",
        "Tilt, range and average, and Freeze on or off (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Up, Down, Enter (pointer on a Tuner)",
        "Reference pitch, and Mute on or off (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Loudness)",
        "Time of the history, target and peak limit, and start the measurement again (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Insert, Delete (pointer on the steps of MDRC)",
        "Select a step, then its value, its moves or its octave, its kind, add a step and remove it \
         (Shift: fine steps). In the wave table: select a button, and Enter switches it",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an LFO)",
        "Phase, softening, speed, draw this shape, and remove the point under the pointer (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Envelope follower)",
        "Attack, gain and release (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Step modulator)",
        "Move the pattern, value of the step under the pointer, speed (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Random modulator)",
        "Chance, softening, speed, Hold or Glide (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Arpeggiator)",
        "Move the pattern, value of the step under the pointer, rate (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Chord)",
        "Interval and velocity of the selected voice, select a voice (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Scale)",
        "Root, shift and scale",
    ),
    row(
        "Device panel",
        "Left, Right, Page Up, Page Down (pointer on a Note length)",
        "Gate or time, and note value (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Velocity)",
        "Curve louder or softer, the point under the pointer, random (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Random)",
        "Range, chance and interval (Shift: fine steps)",
    ),
    row(
        "Device panel",
        "Ctrl+D, Ctrl+C, Ctrl+V",
        "Duplicate, copy the selected device, paste the copy after it",
    ),
    named(
        KeyCommand::GroupDevice,
        "Device panel",
        "Group into a rack",
        "Ctrl+G",
        "Put the selected device into a new rack",
    ),
    row(
        "Device panel",
        "Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D (pointer on a patch graph)",
        "Remove, select all, copy, cut, paste at the pointer and duplicate the modules of a Sounder Patch",
    ),
    row(
        "Device panel",
        "Ctrl+wheel, Ctrl+=, Ctrl+-, Ctrl+0, Ctrl+Shift+0 (pointer on a patch graph)",
        "Zoom at the pointer, larger, smaller, show all modules, show the selected modules",
    ),
    row(
        "Device panel",
        "Drag, Shift+drag (on the empty patch graph)",
        "Move the view, select the modules in a rectangle",
    ),
];

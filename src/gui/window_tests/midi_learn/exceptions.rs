//! The controls of the device panels that have no MIDI learn, with the reason.
//!
//! A new control has MIDI learn, or it gets an entry here. The menu of a control in this list
//! has no entry for MIDI learn: it does not tell why.

/// Controls of one kind without MIDI learn.
pub(super) struct Exception {
    /// Why the controls have no MIDI learn.
    pub why: &'static str,
    /// The role and the name of each control. A `*` stands for any characters.
    /// A name with ` @ ` holds only in the panel after it.
    pub names: &'static [&'static str],
}

/// All controls without MIDI learn.
pub(super) const EXCEPTIONS: &[Exception] = &[
    Exception {
        why: "It is a part of the frame of the panel: views, pages, channels, order of the devices",
        names: &[
            "Button +",
            "Button + Add effect",
            "Button A",
            "Button A→B",
            "Button B",
            "Button Clip",
            "Button Devices",
            "Button Edit panel",
            "Button Graph",
            "Button Hide",
            "Button In: *",
            "Button Instrument",
            "Button L",
            "Button Large",
            "Button M",
            "Button Open as a tab",
            "Button Panel",
            "Button Parameters…",
            "Button S",
            "Button SEQ ▾",
            "Button ⇄",
            "Button ✎ Notes",
            "Button ▾",
            "Button ◂",
            "Button ✕",
            "Button ●",
            "ComboBox The channel that the device panel shows",
            "DisclosureTriangle *",
            "ScrollBar *",
            "Tab *",
        ],
    },
    Exception {
        why: "The switch of a device is not a parameter of the device",
        names: &["Button ⏻"],
    },
    Exception {
        why: "It loads, saves or changes a preset, a file or a kit",
        names: &[
            "Button A0*",
            "Button Edit…",
            "Button Export .syx…",
            "Button Factory",
            "Button Import*",
            "Button Init",
            "Button Load *",
            "Button Mutate",
            "Button Presets*",
            "Button Random",
            "Button Replace…",
            "Button Save*",
            "Button ▶",
            "Button ◀",
            "Slider Mutate amount",
            "Unknown Click to load a sample*",
        ],
    },
    Exception {
        why: "It only selects what the panel shows",
        names: &[
            "Button 1",
            "Button 2",
            "Button 3",
            "Button 4",
            "Button 5",
            "Button 6",
            "Button 7",
            "Button 8",
            "Button Band *",
            "Button Drive @ Distortion",
            "Button Dynamics @ Distortion",
            "Button Chorus @ Synth2 page 6",
            "Button Compressor @ Synth2 page 6",
            "Button Delay @ Synth2 page 6",
            "Button Distortion @ Synth2 page 6",
            "Button EQ @ Synth2 page 6",
            "Button Filter @ Synth2 page 6",
            "Button Flanger @ Synth2 page 6",
            "Button High @ Multiband",
            "Button Hyper @ Synth2 page 6",
            "Button Low @ Multiband",
            "Button Mid @ Multiband",
            "Button COMBI",
            "Button PROG",
            "Button Phaser @ Synth2 page 6",
            "Button Reverb @ Synth2 page 6",
            "Button Time @ TimeShaper",
            "Button Volume @ TimeShaper",
            "Button Wave table @ org.sounder.chip page 1",
            "Button Pitch table @ org.sounder.chip page 1",
            "Button Pulse table @ org.sounder.chip page 1",
            "Button Cutoff table @ org.sounder.chip page 1",
            "Button Wave lane @ org.sounder.chip page 1",
            "Button Pitch lane @ org.sounder.chip page 1",
            "Button Pulse lane @ org.sounder.chip page 1",
            "Button Cutoff lane @ org.sounder.chip page 1",
            "ComboBox Osc 1 @ Rack",
            "Unknown Pad *",
        ],
    },
    Exception {
        why: "It adds or removes a part of the device",
        names: &["Button + *", "Button Add *", "Button Remove", "Button 🗑"],
    },
    Exception {
        why: "It is only for the ear or the eye now: the project does not keep it",
        names: &[
            "Button Listen",
            "Button Measure",
            "Button Mute @ Tuner",
            "Button Reset",
            "Button Reset loudness",
            "Button Solo",
        ],
    },
    Exception {
        why: "It sets many values at one time, and each of them has MIDI learn at its knob",
        names: &[
            "Button Cuts at half",
            "Button Cuts off",
            "Button Draw this",
            "Button Edit as matrix",
        ],
    },
    Exception {
        why: "It changes the steps or the target of a modulator, which are not parameters",
        names: &[
            "Button Choose a track…",
            "Button Left @ StepModulator",
            "Button Map",
            "Button Reverse @ StepModulator",
            "Button Right @ StepModulator",
            "Unknown  @ StepModulator",
        ],
    },
    Exception {
        why: "It changes the frame tables, which are not parameters",
        names: &[
            "Button First step of the table @ org.sounder.chip page 1",
            "TextInput The steps as text.*",
        ],
    },
    Exception {
        why: "It is a source of modulation: a person drags it to a knob",
        names: &[
            "Button Aftertouch",
            "Button Amp env",
            "Button Env *",
            "Button Filter env",
            "Button Osc 1 env",
            "Button Osc 2 env",
            "Button Osc 3 env",
            "Button Key",
            "Button LFO *",
            "Button Lane *",
            "Button Macro *",
            "Button Mod env",
            "Button Mod wheel",
            "Button Pitch env",
            "Button Velocity",
        ],
    },
    Exception {
        why: "It is a picture: its handles and its knobs have MIDI learn",
        names: &[
            "Button *picture",
            "Button Transfer curve",
            "Canvas *",
            "Unknown Click to play the instrument*",
            "Unknown One cycle of the wave. *",
            "Unknown The operators: *",
            "Unknown The output of the synth*",
            "Unknown The shape of the LFO.*",
            "Unknown The zones with the waveforms*",
        ],
    },
    Exception {
        why: "The connections of the route are not parameters",
        names: &[
            "Button Filter → FX @ Synth2 page 10",
            "Button Parallel @ Synth2 page 10",
            "Button Serial @ Synth2 page 10",
            "Unknown *right-click for more. @ Synth2 page 10",
        ],
    },
    Exception {
        why: "The mix and the zones of a rack chain are not parameters: map a macro",
        names: &[
            "Button Chain *",
            "SpinButton 0",
            "SpinButton 127",
            "SpinButton C-1",
            "SpinButton G9",
            "SpinButton Pan: *",
            "SpinButton dB",
        ],
    },
];

/// Give the reason why the control `name` of `panel` has no MIDI learn, or `None` if it must have
/// it.
pub(super) fn reason(panel: &str, name: &str) -> Option<&'static str> {
    let is_named = |rule: &str| {
        let (rule, place) = match rule.split_once(" @ ") {
            Some((rule, place)) => (rule, place),
            None => (rule, panel),
        };
        let matches = match rule.split_once('*') {
            Some((start, end)) => name.starts_with(start) && name.ends_with(end),
            None => name == rule,
        };
        place == panel && matches
    };
    let found = EXCEPTIONS
        .iter()
        .find(|exception| exception.names.iter().any(|rule| is_named(rule)));
    found.map(|exception| exception.why)
}

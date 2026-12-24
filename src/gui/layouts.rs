//! The hand-made layouts of the built-in devices: the sections of knobs and
//! the parameter names in each section.
//!
//! The device panel gives each section a header and puts the sections side
//! by side (see [`super::params::show_device`]). The names are the parameter
//! names of the devices. A parameter that a layout does not name goes to a
//! last section "More", so a new parameter is never lost.

use sounder_dsp::ParamInfo;
use sounder_engine::{DeviceKind, InstrumentKind};

/// A layout: the sections with their names and the parameter names in them.
/// A section with an empty name has no header.
pub type Layout = &'static [(&'static str, &'static [&'static str])];

const EQ: Layout = &[
    ("Low", &["Low freq", "Low gain"]),
    ("Mid 1", &["Mid 1 freq", "Mid 1 gain", "Mid 1 Q"]),
    ("Mid 2", &["Mid 2 freq", "Mid 2 gain", "Mid 2 Q"]),
    ("High", &["High freq", "High gain"]),
    ("", &["Output"]),
];

const COMPRESSOR: Layout = &[
    ("Dynamics", &["Threshold", "Ratio", "Knee"]),
    ("Time", &["Attack", "Release", "Lookahead"]),
    ("Output", &["Makeup", "Mix"]),
];

const GATE: Layout = &[
    ("Level", &["Threshold", "Return", "Range"]),
    ("Time", &["Attack", "Hold", "Release"]),
];

const DELAY: Layout = &[
    ("Time", &["Sync", "Time"]),
    (
        "Feedback",
        &["Feedback", "Ping-pong", "Low cut", "High cut"],
    ),
    ("", &["Mix"]),
];

const REVERB: Layout = &[
    ("Room", &["Size", "Damping", "Width"]),
    ("", &["Pre-delay", "Mix"]),
];

const FILTER: Layout = &[("Filter", &["Type", "Cutoff", "Resonance"]), ("", &["Mix"])];

const UTILITY: Layout = &[("", &["Gain", "Pan", "Width"])];

const LIMITER: Layout = &[
    ("Level", &["Gain", "Ceiling", "True peak"]),
    ("Time", &["Release", "Lookahead"]),
];

const GLUE: Layout = &[
    ("Dynamics", &["Threshold", "Ratio", "Range"]),
    ("Time", &["Attack", "Release"]),
    ("Output", &["Makeup", "Soft clip", "Mix"]),
];

const MULTIBAND: Layout = &[
    ("", &["Low split", "High split"]),
    ("Low", &["Low threshold", "Low ratio", "Low gain"]),
    ("Mid", &["Mid threshold", "Mid ratio", "Mid gain"]),
    ("High", &["High threshold", "High ratio", "High gain"]),
    ("", &["Attack", "Release", "Output"]),
];

const SATURATOR: Layout = &[("", &["Drive", "Curve"]), ("Output", &["Output", "Mix"])];

const OVERDRIVE: Layout = &[
    ("Band", &["Low", "High"]),
    ("", &["Drive", "Tone"]),
    ("Output", &["Output", "Mix"]),
];

const REDUX: Layout = &[("", &["Bits", "Rate", "Jitter", "Mix"])];

const AUTO_FILTER: Layout = &[
    ("Filter", &["Type", "Cutoff", "Resonance"]),
    ("LFO", &["LFO amount", "Shape", "Rate", "Sync", "Phase"]),
    ("Env", &["Env amount", "Env attack", "Env release"]),
    ("", &["Mix"]),
];

const AUTO_PAN: Layout = &[
    ("", &["Amount", "Shape"]),
    ("LFO", &["Rate", "Sync", "Phase", "Offset"]),
];

const CHORUS: Layout = &[
    ("", &["Mode", "Rate", "Amount", "Delay", "Feedback"]),
    ("Output", &["Width", "Mix"]),
];

const PHASER: Layout = &[
    ("", &["Mode", "Center", "Stages"]),
    ("LFO", &["Rate", "Sync", "Amount", "Spread"]),
    ("Output", &["Feedback", "Mix"]),
];

const BEAT_REPEAT: Layout = &[
    ("Timing", &["Interval", "Offset", "Grid", "Gate", "Chance"]),
    ("Output", &["Decay", "Pitch decay", "Mode", "Volume"]),
];

const CLIPPER: Layout = &[
    ("Clip", &["Gain", "Ceiling", "Knee", "Oversampling"]),
    ("Output", &["Mix"]),
];

/// The points of the curve have no knobs: the editor of the pattern "Drawn"
/// shows them (see [`panel_params`]).
const TIME_SHAPER: Layout = &[
    ("Time", &["Pattern", "Length", "Change", "Smooth"]),
    ("Output", &["Gate", "Gate width", "Mix"]),
];

const GRAIN_DELAY: Layout = &[
    ("Time", &["Sync", "Time", "Spray"]),
    ("Grains", &["Frequency", "Pitch"]),
    ("", &["Feedback", "Mix"]),
];

const FILTER_DELAY: Layout = &[
    (
        "Line 1",
        &[
            "Line 1 sync",
            "Line 1 time",
            "Line 1 freq",
            "Line 1 feedback",
            "Line 1 pan",
            "Line 1 volume",
        ],
    ),
    (
        "Line 2",
        &[
            "Line 2 sync",
            "Line 2 time",
            "Line 2 freq",
            "Line 2 feedback",
            "Line 2 pan",
            "Line 2 volume",
        ],
    ),
    (
        "Line 3",
        &[
            "Line 3 sync",
            "Line 3 time",
            "Line 3 freq",
            "Line 3 feedback",
            "Line 3 pan",
            "Line 3 volume",
        ],
    ),
    ("", &["Dry"]),
];

const VOCODER: Layout = &[
    ("Carrier", &["Carrier", "Bands", "Low", "High", "Width"]),
    ("Envelope", &["Attack", "Release"]),
    ("Output", &["Gain", "Mix"]),
];

const SPECTRUM: Layout = &[];

const TUNER: Layout = &[("", &["Reference"])];

const LOUDNESS: Layout = &[("", &["Target"])];

const CONVOLUTION: Layout = &[("Space", &["Space", "Pre-delay"]), ("", &["Dry", "Wet"])];

const EXTERNAL: Layout = &[
    ("Audio input", &["Input", "Channels", "Gain"]),
    ("Hardware", &["Latency"]),
];

const ARPEGGIATOR: Layout = &[(
    "",
    &["Style", "Rate", "Octaves", "Gate", "Swing", "Retrigger"],
)];

const CHORD: Layout = &[("", &["Shift 1", "Shift 2", "Shift 3"])];

const SCALE: Layout = &[("", &["Root", "Scale"])];

const NOTE_LENGTH: Layout = &[("", &["Length", "Gate"])];

const VELOCITY: Layout = &[("", &["Out low", "Out high", "Random"])];

const RANDOM: Layout = &[("", &["Chance", "Range", "Direction"])];

const LFO: Layout = &[("", &["Shape", "Rate", "Sync", "Phase", "Polarity"])];

const FOLLOWER: Layout = &[("", &["Gain", "Attack", "Release"])];

const STEP_MODULATOR: Layout = &[
    ("Rate", &["Sync", "Rate", "Length", "Glide"]),
    (
        "Steps",
        &[
            "Step 1", "Step 2", "Step 3", "Step 4", "Step 5", "Step 6", "Step 7", "Step 8",
            "Step 9", "Step 10", "Step 11", "Step 12", "Step 13", "Step 14", "Step 15", "Step 16",
        ],
    ),
];

const RANDOM_MODULATOR: Layout = &[("", &["Rate", "Sync", "Smooth"])];

const SYNTH: Layout = &[
    ("Oscillator", &["Wave", "Detune", "Osc 2"]),
    (
        "Filter",
        &[
            "Cutoff",
            "Resonance",
            "Filter env",
            "Filter decay",
            "Filter sustain",
        ],
    ),
    ("Amp", &["Attack", "Decay", "Sustain", "Release", "Volume"]),
];

const SAMPLER: Layout = &[
    ("Pitch", &["Root", "Tune"]),
    ("Amp", &["Attack", "Decay", "Sustain", "Release", "Volume"]),
];

/// The groups of the parameters of one drum pad, with the names without the
/// pad number, and the volume of the drum machine. The first group is in the
/// header of the pad editor.
pub const PAD: Layout = &[
    ("Voice", &["Voice"]),
    ("Level", &["Level", "Pan", "Velocity to level"]),
    ("Sound", &["Tune", "Tone"]),
    ("Drive", &["Drive"]),
    ("Pitch envelope", &["Pitch envelope", "Pitch envelope time"]),
    ("Envelope", &["Attack", "Decay", "Sustain", "Release"]),
    ("Filter", &["Filter", "Cutoff", "Resonance"]),
    ("Velocity", &["Velocity to filter"]),
    ("Kit", &["Volume"]),
    ("Sample", &["Start", "End", "Reverse"]),
    (
        "Routing",
        &["Send", "Send to", "Output", "Choke", "Mode", "Note"],
    ),
];

const PATCH: Layout = &[(
    "Knobs",
    &[
        "Knob 1", "Knob 2", "Knob 3", "Knob 4", "Knob 5", "Knob 6", "Knob 7", "Knob 8", "Knob 9",
        "Knob 10", "Knob 11", "Knob 12", "Knob 13", "Knob 14", "Knob 15", "Knob 16",
    ],
)];

const RACK: Layout = &[
    (
        "Macros",
        &[
            "Macro 1", "Macro 2", "Macro 3", "Macro 4", "Macro 5", "Macro 6", "Macro 7", "Macro 8",
        ],
    ),
    ("Chains", &["Chain select", "Mix"]),
];

/// Give the layout of a built-in effect, or `None` for a plugin.
pub fn device_layout(kind: DeviceKind) -> Option<Layout> {
    Some(match kind {
        DeviceKind::Eq => EQ,
        DeviceKind::Compressor => COMPRESSOR,
        DeviceKind::Gate => GATE,
        DeviceKind::Delay => DELAY,
        DeviceKind::Reverb => REVERB,
        DeviceKind::Filter => FILTER,
        DeviceKind::Utility => UTILITY,
        DeviceKind::Limiter => LIMITER,
        DeviceKind::Glue => GLUE,
        DeviceKind::Multiband => MULTIBAND,
        DeviceKind::Clipper => CLIPPER,
        DeviceKind::Saturator => SATURATOR,
        DeviceKind::Overdrive => OVERDRIVE,
        DeviceKind::Redux => REDUX,
        DeviceKind::AutoFilter => AUTO_FILTER,
        DeviceKind::AutoPan => AUTO_PAN,
        DeviceKind::Chorus => CHORUS,
        DeviceKind::Phaser => PHASER,
        DeviceKind::BeatRepeat => BEAT_REPEAT,
        DeviceKind::TimeShaper => TIME_SHAPER,
        DeviceKind::GrainDelay => GRAIN_DELAY,
        DeviceKind::FilterDelay => FILTER_DELAY,
        DeviceKind::Vocoder => VOCODER,
        DeviceKind::Spectrum => SPECTRUM,
        DeviceKind::Tuner => TUNER,
        DeviceKind::Loudness => LOUDNESS,
        DeviceKind::Convolution => CONVOLUTION,
        DeviceKind::Arpeggiator => ARPEGGIATOR,
        DeviceKind::Chord => CHORD,
        DeviceKind::Scale => SCALE,
        DeviceKind::NoteLength => NOTE_LENGTH,
        DeviceKind::Velocity => VELOCITY,
        DeviceKind::Random => RANDOM,
        DeviceKind::AudioRack | DeviceKind::MidiRack => RACK,
        DeviceKind::Lfo => LFO,
        DeviceKind::EnvelopeFollower => FOLLOWER,
        DeviceKind::StepModulator => STEP_MODULATOR,
        DeviceKind::RandomModulator => RANDOM_MODULATOR,
        DeviceKind::Patch => PATCH,
        DeviceKind::Plugin => return None,
    })
}

/// The most knobs that a collapsed box shows.
pub const MAIN_PARAMS: usize = 3;

/// Give the names of the most used parameters of a built-in effect: a
/// collapsed box shows them in one row. An empty list (a plugin, the
/// spectrum) lets the box take the favorites or the first parameters.
pub fn main_params(kind: DeviceKind) -> &'static [&'static str] {
    match kind {
        DeviceKind::Eq => &["Low gain", "Mid 1 gain", "High gain"],
        DeviceKind::Compressor | DeviceKind::Glue => &["Threshold", "Ratio", "Makeup"],
        DeviceKind::Gate => &["Threshold", "Release"],
        DeviceKind::Delay => &["Time", "Feedback", "Mix"],
        DeviceKind::Reverb => &["Size", "Pre-delay", "Mix"],
        DeviceKind::Filter | DeviceKind::AutoFilter => &["Cutoff", "Resonance"],
        DeviceKind::Utility => &["Gain", "Pan", "Width"],
        DeviceKind::Limiter => &["Gain", "Ceiling"],
        DeviceKind::Clipper => &["Gain", "Ceiling", "Knee"],
        DeviceKind::TimeShaper => &["Pattern", "Gate", "Mix"],
        DeviceKind::Multiband => &["Low gain", "Mid gain", "High gain"],
        DeviceKind::Saturator | DeviceKind::Overdrive => &["Drive", "Output", "Mix"],
        DeviceKind::Redux => &["Bits", "Rate", "Mix"],
        DeviceKind::AutoPan => &["Amount", "Rate"],
        DeviceKind::Chorus | DeviceKind::Phaser => &["Rate", "Amount", "Mix"],
        DeviceKind::BeatRepeat => &["Interval", "Grid", "Chance"],
        DeviceKind::GrainDelay => &["Time", "Pitch", "Mix"],
        DeviceKind::FilterDelay => &["Line 1 time", "Line 2 time", "Line 3 time"],
        DeviceKind::Vocoder => &["Carrier", "Bands", "Mix"],
        DeviceKind::Tuner => &["Reference"],
        DeviceKind::Loudness => &["Target"],
        DeviceKind::Convolution => &["Space", "Pre-delay", "Wet"],
        DeviceKind::Arpeggiator => &["Style", "Rate", "Octaves"],
        DeviceKind::Chord => &["Shift 1", "Shift 2", "Shift 3"],
        DeviceKind::Scale => &["Root", "Scale"],
        DeviceKind::NoteLength => &["Length", "Gate"],
        DeviceKind::Velocity => &["Out low", "Out high", "Random"],
        DeviceKind::Random => &["Chance", "Range"],
        DeviceKind::AudioRack | DeviceKind::MidiRack => &["Macro 1", "Macro 2", "Macro 3"],
        DeviceKind::Lfo => &["Shape", "Rate", "Sync"],
        DeviceKind::EnvelopeFollower => &["Gain", "Attack", "Release"],
        DeviceKind::StepModulator => &["Sync", "Length", "Glide"],
        DeviceKind::RandomModulator => &["Rate", "Sync", "Smooth"],
        DeviceKind::Patch => &["Knob 1", "Knob 2", "Knob 3"],
        DeviceKind::Spectrum | DeviceKind::Plugin => &[],
    }
}

/// Give the names of the most used parameters of a built-in instrument for a
/// collapsed box. An empty list lets the box take the first parameters.
pub fn main_instrument_params(kind: InstrumentKind) -> &'static [&'static str] {
    match kind {
        InstrumentKind::Synth => &["Cutoff", "Resonance", "Volume"],
        InstrumentKind::Synth2 => &["Filter 1 cutoff", "Filter 1 resonance", "Volume"],
        InstrumentKind::Sampler => &["Tune", "Release", "Volume"],
        InstrumentKind::Rack => &["Macro 1", "Macro 2", "Macro 3"],
        InstrumentKind::External => &["Gain", "Latency"],
        InstrumentKind::Patch => &["Knob 1", "Knob 2", "Knob 3"],
        InstrumentKind::Drums | InstrumentKind::Plugin => &[],
    }
}

/// Give the layout of a built-in instrument, or `None` for a plugin, the
/// drum machine (its pad view has [`PAD`]) and the synth version 2 (its
/// parameter groups are the sections).
pub fn instrument_layout(kind: InstrumentKind) -> Option<Layout> {
    match kind {
        InstrumentKind::Synth => Some(SYNTH),
        InstrumentKind::Sampler => Some(SAMPLER),
        InstrumentKind::Rack => Some(RACK),
        InstrumentKind::External => Some(EXTERNAL),
        InstrumentKind::Patch => Some(PATCH),
        InstrumentKind::Drums | InstrumentKind::Plugin | InstrumentKind::Synth2 => None,
    }
}

/// Give the parameters of a device that its panel shows as knobs, from `infos`
/// (all parameters). The points of the time shaper are only in its editor.
pub fn panel_params(kind: DeviceKind, infos: &[ParamInfo]) -> &[ParamInfo] {
    match kind {
        DeviceKind::TimeShaper => &infos[..sounder_dsp::effects::time_shaper::POINT_COUNT],
        _ => infos,
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::{device_params, instrument_params};

    use super::*;

    /// Check that a layout names each parameter one time and names nothing else.
    fn assert_complete(layout: Layout, infos: &[ParamInfo], what: &str) {
        let mut named: Vec<&str> = layout.iter().flat_map(|(_, p)| p.iter().copied()).collect();
        named.sort_unstable();
        let mut names: Vec<&str> = infos.iter().map(|i| i.name).collect();
        names.sort_unstable();
        assert_eq!(named, names, "{what}");
    }

    #[test]
    fn layouts_name_each_parameter_one_time() {
        for kind in DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS) {
            if let Some(layout) = device_layout(kind) {
                assert_complete(layout, panel_params(kind, device_params(kind)), kind.name());
            }
        }
        for kind in [InstrumentKind::Synth, InstrumentKind::Sampler] {
            let layout = instrument_layout(kind).unwrap();
            assert_complete(layout, instrument_params(kind), &format!("{kind:?}"));
        }
        let infos = sounder_dsp::drums::params();
        let mut pad: Vec<ParamInfo> = (0..sounder_dsp::drums::PAD_PARAMS)
            .map(|param| infos[sounder_dsp::drums::pad_param(0, param)])
            .map(|info| ParamInfo {
                name: info.name.strip_prefix("Pad 1 ").unwrap(),
                ..info
            })
            .collect();
        pad.push(infos[sounder_dsp::drums::VOLUME]);
        assert_complete(PAD, &pad, "drum pad");
    }

    #[test]
    fn main_params_exist_and_fit_one_row() {
        for kind in DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS) {
            let names = main_params(kind);
            assert!(names.len() <= MAIN_PARAMS, "{}", kind.name());
            for name in names {
                assert!(
                    device_params(kind).iter().any(|i| i.name == *name),
                    "{}: {name}",
                    kind.name()
                );
            }
        }
        for kind in [
            InstrumentKind::Synth,
            InstrumentKind::Synth2,
            InstrumentKind::Sampler,
            InstrumentKind::Rack,
        ] {
            for name in main_instrument_params(kind) {
                assert!(
                    instrument_params(kind).iter().any(|i| i.name == *name),
                    "{kind:?}: {name}"
                );
            }
        }
    }
}

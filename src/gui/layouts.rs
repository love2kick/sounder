//! The hand-made layouts of the built-in devices: the sections of knobs and
//! the parameter names in each section.
//!
//! The device panel gives each section a header and puts the sections side
//! by side (see [`super::params::show_device`]). The names are the parameter
//! names of the devices. A parameter that a layout does not name goes to a
//! last section "More", so a new parameter is never lost.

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

const ARPEGGIATOR: Layout = &[("", &["Style", "Rate", "Octaves", "Gate"])];

const CHORD: Layout = &[("", &["Shift 1", "Shift 2", "Shift 3"])];

const SCALE: Layout = &[("", &["Root", "Scale"])];

const NOTE_LENGTH: Layout = &[("", &["Length"])];

const VELOCITY: Layout = &[("", &["Out low", "Out high", "Random"])];

const RANDOM: Layout = &[("", &["Chance", "Range", "Direction"])];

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

/// The layout of the parameters of one drum pad, with the names without the
/// pad number, and the volume of the drum machine.
pub const PAD: Layout = &[
    (
        "Pad",
        &["Note", "Voice", "Tune", "Start", "Reverse", "Mode"],
    ),
    ("Envelope", &["Attack", "Decay", "Sustain", "Release"]),
    ("Tone", &["Tone", "Filter", "Cutoff", "Resonance", "Drive"]),
    (
        "Mix",
        &["Level", "Pan", "Send", "Send to", "Output", "Choke"],
    ),
    ("Velocity", &["Velocity to level", "Velocity to filter"]),
    ("Kit", &["Volume"]),
];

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
        DeviceKind::Arpeggiator => ARPEGGIATOR,
        DeviceKind::Chord => CHORD,
        DeviceKind::Scale => SCALE,
        DeviceKind::NoteLength => NOTE_LENGTH,
        DeviceKind::Velocity => VELOCITY,
        DeviceKind::Random => RANDOM,
        DeviceKind::AudioRack | DeviceKind::MidiRack => RACK,
        DeviceKind::Plugin => return None,
    })
}

/// Give the layout of a built-in instrument, or `None` for a plugin and the
/// drum machine (its pad view has [`PAD`]).
pub fn instrument_layout(kind: InstrumentKind) -> Option<Layout> {
    match kind {
        InstrumentKind::Synth => Some(SYNTH),
        InstrumentKind::Sampler => Some(SAMPLER),
        InstrumentKind::Rack => Some(RACK),
        InstrumentKind::Drums | InstrumentKind::Plugin => None,
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::ParamInfo;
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
                assert_complete(layout, device_params(kind), kind.name());
            }
        }
        for kind in [InstrumentKind::Synth, InstrumentKind::Sampler] {
            let layout = instrument_layout(kind).unwrap();
            assert_complete(layout, instrument_params(kind), &format!("{kind:?}"));
        }
        let infos = sounder_dsp::drums::params();
        let mut pad: Vec<ParamInfo> = infos[..sounder_dsp::drums::PAD_PARAMS]
            .iter()
            .map(|info| ParamInfo {
                name: info.name.strip_prefix("Pad 1 ").unwrap(),
                ..*info
            })
            .collect();
        pad.push(infos[sounder_dsp::drums::VOLUME]);
        assert_complete(PAD, &pad, "drum pad");
    }
}

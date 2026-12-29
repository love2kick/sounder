//! The usual parameters: the few parameters of each device that a person
//! automates first, each with a plain word for a beginner.
//!
//! The chooser of "Add automation" shows them under "Usual". At most
//! [`USUAL_MAX`] parameters for each device, the most useful one first. An
//! empty word means that the name of the parameter says enough. A device
//! that is not in the tables gives an empty list.

use sounder_engine::{DeviceKind, InstrumentKind};

/// The most usual parameters of one device.
pub const USUAL_MAX: usize = 3;

/// The usual parameters of a device: the name and a plain word for it.
pub type Usual = &'static [(&'static str, &'static str)];

/// Give the usual parameters of a built-in effect. The list is empty for a
/// plugin and for a device that nobody automates (a display, a scale).
pub fn device(kind: DeviceKind) -> Usual {
    match kind {
        DeviceKind::Eq => &[
            ("Point 1 gain", "bass"),
            ("Point 2 gain", "middle"),
            ("Point 3 gain", ""),
        ],
        DeviceKind::Filter => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Mix", "amount"),
        ],
        DeviceKind::AutoFilter => &[
            ("Cutoff", "brightness"),
            ("LFO amount", "wobble"),
            ("Mix", "amount"),
        ],
        DeviceKind::Compressor => &[
            ("Threshold", "pressure"),
            ("Makeup", "loudness"),
            ("Mix", "amount"),
        ],
        DeviceKind::Glue => &[
            ("Threshold", "pressure"),
            ("Makeup", "loudness"),
            ("Mix", "amount"),
        ],
        DeviceKind::Multiband => &[
            ("Low gain", "bass"),
            ("Mid gain", "middle"),
            ("High gain", "treble"),
        ],
        DeviceKind::Limiter => &[("Gain", "loudness"), ("Ceiling", "limit")],
        DeviceKind::Gate => &[("Threshold", "sensitivity"), ("Release", "tail")],
        DeviceKind::Clipper => &[("Gain", "push"), ("Ceiling", "limit"), ("Mix", "amount")],
        DeviceKind::Saturator => &[
            ("Drive", "warmth"),
            ("Output", "loudness"),
            ("Mix", "amount"),
        ],
        DeviceKind::Overdrive => &[("Drive", "dirt"), ("Tone", "brightness"), ("Mix", "amount")],
        DeviceKind::Distortion => &[
            ("Band 2 drive", "dirt"),
            ("Mix", "amount"),
            ("Output", "loudness"),
        ],
        DeviceKind::Redux => &[("Mix", "amount"), ("Rate", "roughness"), ("Bits", "noise")],
        DeviceKind::Chorus => &[("Mix", "amount"), ("Amount", "depth"), ("Rate", "speed")],
        DeviceKind::Phaser => &[("Mix", "amount"), ("Amount", "depth"), ("Rate", "speed")],
        DeviceKind::AutoPan => &[("Amount", "depth"), ("Rate", "speed")],
        DeviceKind::Delay => &[
            ("Mix", "amount"),
            ("Feedback", "repeats"),
            ("Time", "distance"),
        ],
        DeviceKind::GrainDelay => &[
            ("Mix", "amount"),
            ("Feedback", "repeats"),
            ("Spray", "scatter"),
        ],
        DeviceKind::FilterDelay => &[
            ("Line 1 volume", "echo left"),
            ("Line 2 volume", "echo middle"),
            ("Line 3 volume", "echo right"),
        ],
        DeviceKind::Reverb => &[("Mix", "amount"), ("Decay", "length"), ("Size", "room")],
        DeviceKind::Convolution => &[("Wet", "amount"), ("Dry", "clean sound")],
        DeviceKind::BeatRepeat => &[("Chance", "stutter"), ("Volume", "loudness")],
        DeviceKind::TimeShaper => &[("Mix", "amount")],
        DeviceKind::Vocoder => &[("Mix", "amount"), ("Gain", "loudness")],
        DeviceKind::Utility => &[("Gain", "loudness"), ("Width", "stereo"), ("Pan", "side")],
        DeviceKind::Arpeggiator => &[("Gate", "note length"), ("Swing", "groove")],
        DeviceKind::NoteLength => &[("Gate", "note length")],
        DeviceKind::Velocity => &[("Out high", "loudness"), ("Random", "variation")],
        DeviceKind::Random => &[("Chance", "surprise"), ("Range", "distance")],
        DeviceKind::Lfo => &[("Rate", "speed")],
        DeviceKind::RandomModulator => &[("Rate", "speed")],
        DeviceKind::StepModulator => &[("Rate", "speed"), ("Glide", "smoothness")],
        DeviceKind::EnvelopeFollower => &[("Gain", "sensitivity")],
        DeviceKind::AudioRack | DeviceKind::MidiRack => MACROS,
        DeviceKind::Patch => KNOBS,
        DeviceKind::Chord
        | DeviceKind::Scale
        | DeviceKind::Spectrum
        | DeviceKind::Tuner
        | DeviceKind::Loudness
        | DeviceKind::Plugin => &[],
    }
}

/// The first macros of a rack.
const MACROS: Usual = &[("Macro 1", ""), ("Macro 2", ""), ("Macro 3", "")];

/// The first knobs of a Sounder Patch.
const KNOBS: Usual = &[("Knob 1", ""), ("Knob 2", ""), ("Knob 3", "")];

/// Give the usual parameters of a built-in instrument. The list is empty for a plugin.
pub fn instrument(kind: InstrumentKind) -> Usual {
    match kind {
        InstrumentKind::Synth => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Detune", "width"),
        ],
        InstrumentKind::Synth2 => &[
            ("Filter 1 cutoff", "brightness"),
            ("Filter 1 resonance", "edge"),
            ("Unison detune", "width"),
        ],
        InstrumentKind::Sampler => &[("Tune", "pitch"), ("Release", "tail"), ("Volume", "level")],
        InstrumentKind::Drums => &[("Volume", "level")],
        InstrumentKind::Rack => MACROS,
        InstrumentKind::External => &[("Gain", "loudness")],
        InstrumentKind::Patch => KNOBS,
        InstrumentKind::Plugin => &[],
    }
}

/// Give the usual parameters of a Sounder synth by its plugin ID, or `None`
/// for a plugin of another maker.
pub fn plugin(id: &str) -> Option<Usual> {
    Some(match id {
        sounder_sketch::ID => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Vibrato", "shake"),
        ],
        sounder_mono::ID => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Brute factor", "dirt"),
        ],
        sounder_mdrc::ID => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Vibrato depth", "shake"),
        ],
        sounder_supernova::ID => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("Unison detune", "width"),
        ],
        sounder_fm6::ID => &[
            ("Feedback", "roughness"),
            ("LFO pitch depth", "shake"),
            ("Volume", "level"),
        ],
        sounder_workstation::ID => &[
            ("Cutoff", "brightness"),
            ("Resonance", "edge"),
            ("LFO to pitch", "shake"),
        ],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use sounder_engine::{device_params, instrument_params};

    use super::*;

    /// Check that each name is a parameter in `names`, one time, with room for all.
    fn check(what: &str, usual: Usual, names: &[&str]) {
        assert!(usual.len() <= USUAL_MAX, "{what}");
        for (place, (name, _)) in usual.iter().enumerate() {
            assert!(names.contains(name), "{what} has no parameter {name}");
            assert!(usual[..place].iter().all(|(n, _)| n != name), "{what}");
        }
    }

    /// AU-1: a new name of a parameter must change the tables too.
    #[test]
    fn each_usual_parameter_exists() {
        let racks = [DeviceKind::AudioRack, DeviceKind::MidiRack];
        for kind in DeviceKind::ALL
            .into_iter()
            .chain(DeviceKind::MIDI_EFFECTS)
            .chain(racks)
        {
            let infos = device_params(kind);
            let names: Vec<&str> = infos.iter().map(|i| i.name).collect();
            check(kind.name(), device(kind), &names);
            for (name, _) in device(kind) {
                let index = names.iter().position(|n| n == name).unwrap();
                let blocked = sounder_engine::param_changes_latency(kind, index);
                assert!(!blocked, "{}: {name} has no lane", kind.name());
            }
        }
        for kind in InstrumentKind::ALL {
            let infos = instrument_params(kind);
            let names: Vec<&str> = infos.iter().map(|i| i.name).collect();
            check(&format!("{kind:?}"), instrument(kind), &names);
        }
        let synths = [
            (sounder_sketch::ID, &sounder_sketch::PARAMS[..]),
            (sounder_mono::ID, &sounder_mono::PARAMS[..]),
            (sounder_mdrc::ID, &sounder_mdrc::PARAMS[..]),
            (sounder_supernova::ID, &sounder_supernova::PARAMS[..]),
            (sounder_fm6::ID, &sounder_fm6::PARAMS[..]),
            (sounder_workstation::ID, &sounder_workstation::PARAMS[..]),
        ];
        for (id, params) in synths {
            let names: Vec<&str> = params.iter().map(|p| p.name).collect();
            check(id, plugin(id).unwrap(), &names);
        }
        assert!(plugin("org.example.other").is_none());
    }
}

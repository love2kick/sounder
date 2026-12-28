//! The changes of a file of an older format version.

use sounder_core::warp::WarpMode;

use crate::automation::AutomationTarget;
use crate::clip::ClipParams;
use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::mapping::LearnTarget;
use crate::midi::InstrumentKind;
use crate::project::MidiOutputRoute;
use crate::rack::{all_device_ids, visit_devices_mut};

use super::file_types::{ClipContentFile, ProjectFile, SlotContentFile};
use super::{FORMAT_VERSION, ProjectFileError};

mod old_jumps;
mod old_modulators;

/// The frequency parameters of an EQ before version 32: the four bands.
const EQ_FREQUENCIES_31: [usize; 4] = [0, 2, 5, 8];

/// The parameter of the curve of a saturator. Version 43 gives it more steps.
const SATURATOR_CURVE: usize = 1;

/// The parameter of the type of a filter and of an auto filter. Version 44 gives it more steps.
const FILTER_TYPE: usize = 0;

/// The drum machine pad parameter of the output in versions 1 to 5 (see `sounder_dsp::drums`).
pub(super) const PAD_OUTPUT: usize = 17;

/// The number of parameters of one drum machine pad before version 31.
pub(super) const PAD_PARAMS: usize = 23;

/// The number of drum machine parameters before version 26: the pads and the
/// output volume. Then a mute and a solo for each pad follow.
pub(super) const DRUM_PARAMS_25: usize = crate::midi::DRUM_PADS * PAD_PARAMS + 1;

/// The number of drum machine parameters in the versions 26 to 30.
pub(super) const DRUM_PARAMS_30: usize = DRUM_PARAMS_25 + 2 * crate::midi::DRUM_PADS;

/// The defaults of the pad parameters of version 31: the end of the sample,
/// the amount in semitones and the time in seconds of the pitch envelope.
const NEW_PAD_DEFAULTS_31: [f32; 3] = [1.0, 0.0, 0.1];

/// Change a file of an older format version to the current version.
///
/// Each step changes one version to the next. The new fields have serde
/// defaults, so a step only sets values that depend on other fields.
///
/// # Errors
///
/// Gives an error for a version that no Sounder wrote (0).
pub fn migrate(file: &mut ProjectFile) -> Result<(), ProjectFileError> {
    if file.version == 0 {
        return Err(ProjectFileError::Version {
            found: 0,
            supported: FORMAT_VERSION,
        });
    }
    if file.version == 1 {
        for track in &mut file.tracks {
            track.midi = track.instrument.is_some();
        }
    }
    if file.version < 4 {
        for track in &mut file.tracks {
            if std::mem::take(&mut track.midi_out) {
                track.midi_output = Some(MidiOutputRoute::default());
            }
        }
    }
    if file.version < 5 {
        for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
            if let Some(sample) = instrument.sample.take() {
                instrument.samples = vec![Some(sample)];
            }
        }
    }
    if file.version < 8 {
        set_version_8_defaults(file);
    }
    if file.version < 6 {
        pad_outputs_to_chains(file);
    }
    if file.version < 25 {
        // Before phase 130 the selection of a MIDI track armed it: the arm of
        // such a file is not a wish of the user. An audio track has its arm
        // only from its button.
        for track in file.tracks.iter_mut().filter(|t| t.midi) {
            track.armed = false;
        }
    }
    if file.version < 26 {
        // An automation lane needs the value of its parameter when it stops.
        // The frozen tracks keep their originals.
        for instrument in file
            .tracks
            .iter_mut()
            .chain(&mut file.frozen)
            .filter_map(|t| t.instrument.as_mut())
            .filter(|i| i.kind == InstrumentKind::Drums && i.params.len() == DRUM_PARAMS_25)
        {
            let mutes = 2 * crate::midi::DRUM_PADS;
            instrument.params.resize(DRUM_PARAMS_25 + mutes, 0.0);
        }
    }
    if file.version < 31 {
        // As in version 26: a lane needs the value of its parameter.
        for instrument in file
            .tracks
            .iter_mut()
            .chain(&mut file.frozen)
            .filter_map(|t| t.instrument.as_mut())
            .filter(|i| i.kind == InstrumentKind::Drums && i.params.len() == DRUM_PARAMS_30)
        {
            for _ in 0..crate::midi::DRUM_PADS {
                instrument.params.extend(NEW_PAD_DEFAULTS_31);
            }
        }
    }
    if file.version < 32 {
        keep_old_ranges(file, DeviceKind::Eq, &EQ_FREQUENCIES_31);
    }
    if file.version < 43 {
        keep_old_ranges(file, DeviceKind::Saturator, &[SATURATOR_CURVE]);
    }
    if file.version < 44 {
        keep_old_ranges(file, DeviceKind::Filter, &[FILTER_TYPE]);
        keep_old_ranges(file, DeviceKind::AutoFilter, &[FILTER_TYPE]);
    }
    if file.version < 45 {
        old_jumps::keep_old_jumps(file, &old_jumps::JUMPS_44);
    }
    if file.version < 50 {
        old_jumps::keep_old_jumps(file, &old_jumps::JUMPS_49);
    }
    if file.version < 51 {
        old_modulators::keep_old_lists(file);
    }
    if file.version < 56 {
        visit_file_devices(file, &mut |device| {
            device.old_ranges |= device.kind == DeviceKind::Gate;
        });
    }
    file.version = FORMAT_VERSION;
    Ok(())
}

/// Keep the old parameter ranges of each device of a `kind` if a modulator, a
/// MIDI controller or a mapped computer key moves one of the parameters
/// `indices`. All move a value as a part of its range, so the wider range of the
/// new version would change the sound.
fn keep_old_ranges(file: &mut ProjectFile, kind: DeviceKind, indices: &[usize]) {
    let mut moved = controlled_parameters(file);
    moved.retain(|(_, index)| indices.contains(index));
    visit_file_devices(file, &mut |device| {
        if device.kind == kind {
            device.old_ranges = moved.iter().any(|(id, _)| *id == device.id);
        }
    });
}

/// Give the device parameters that a modulator, a MIDI controller or a mapped
/// computer key moves.
fn controlled_parameters(file: &mut ProjectFile) -> Vec<(DeviceId, usize)> {
    let mut moved = Vec::new();
    let controllers = file.midi_map.iter().map(|mapping| mapping.target);
    let keys = file.key_map.iter().map(|mapping| mapping.target);
    for target in controllers.chain(keys) {
        if let LearnTarget::Device(id, index) = target {
            moved.push((id, index));
        }
    }
    visit_file_devices(file, &mut |device| {
        for route in &device.modulation {
            if let AutomationTarget::Device(id, index) = route.target {
                moved.push((id, index));
            }
        }
    });
    moved
}

/// Call `visit` for each device of a file: in the tracks, the frozen tracks,
/// the returns, the master, the racks and the drum pads.
pub(super) fn visit_file_devices(file: &mut ProjectFile, visit: &mut impl FnMut(&mut DeviceModel)) {
    for track in file.tracks.iter_mut().chain(&mut file.frozen) {
        visit_devices_mut(&mut track.devices, visit);
        if let Some(instrument) = &mut track.instrument {
            for chain in &mut instrument.pad_chains {
                visit_devices_mut(chain, visit);
            }
            for chain in instrument.rack.iter_mut().flat_map(|rack| &mut rack.chains) {
                visit_devices_mut(&mut chain.devices, visit);
            }
        }
    }
    for list in file.returns.iter_mut().map(|r| &mut r.devices) {
        visit_devices_mut(list, visit);
    }
    visit_devices_mut(&mut file.master_devices, visit);
}

/// Give the audio clips of a file before version 8 the default seam fade and
/// the warp mode Tones, the only warp mode before version 8.
fn set_version_8_defaults(file: &mut ProjectFile) {
    for track in &mut file.tracks {
        for clip in &mut track.clips {
            if let ClipContentFile::Audio {
                audio, warp_mode, ..
            } = &mut clip.content
            {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
                *warp_mode = WarpMode::Tones;
            }
        }
        for slot in track.slots.iter_mut().flatten() {
            if let SlotContentFile::Audio(audio) = &mut slot.content {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
            }
        }
    }
}

/// Change the pad outputs to return tracks (version 5) to pad chains.
///
/// A pad that played to return track N gets a copy of the devices of that
/// return track as its pad chain, with new device IDs. Its output becomes
/// the pad chain (value 1).
fn pad_outputs_to_chains(file: &mut ProjectFile) {
    let mut ids = Vec::new();
    for list in file
        .tracks
        .iter()
        .flat_map(|t| &t.devices)
        .chain(file.returns.iter().flat_map(|r| &r.devices))
        .chain(&file.master_devices)
    {
        all_device_ids(std::slice::from_ref(list), &mut ids);
    }
    let mut next = ids.iter().map(|id| id.0).max().unwrap_or(0) + 1;
    let returns: Vec<Vec<DeviceModel>> = file.returns.iter().map(|r| r.devices.clone()).collect();
    for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
        if instrument.kind != InstrumentKind::Drums {
            continue;
        }
        for pad in 0..crate::midi::DRUM_PADS {
            let Some(value) = instrument.params.get_mut(pad * PAD_PARAMS + PAD_OUTPUT) else {
                continue;
            };
            let output = value.round() as usize;
            if output == 0 {
                continue;
            }
            *value = 1.0;
            let mut chain = returns.get(output - 1).cloned().unwrap_or_default();
            visit_devices_mut(&mut chain, &mut |device| {
                device.id = crate::device::DeviceId(next);
                next += 1;
            });
            if instrument.pad_chains.len() <= pad {
                instrument.pad_chains.resize_with(pad + 1, Vec::new);
            }
            instrument.pad_chains[pad] = chain;
        }
    }
}

//! The changes of a file of an older format version.
//!
//! Each step has its own file with the name of the version that needs it. The table [`STEPS`]
//! has their order.

use super::file_types::ProjectFile;
use super::{FORMAT_VERSION, ProjectFileError};
use crate::device::DeviceModel;
use crate::rack::visit_devices_mut;

pub(super) mod drum_params;
mod old_jumps;
mod old_ranges;
mod version_2;
mod version_25;
mod version_26;
mod version_31;
mod version_32;
mod version_4;
mod version_43;
mod version_44;
mod version_45;
mod version_5;
mod version_50;
mod version_51;
mod version_56;
mod version_6;
mod version_8;

/// A step: a file of a version before the number gets the change.
type Step = (u32, fn(&mut ProjectFile));

/// The steps in the order in which they run. A step sees the version of the file as it was read.
///
/// The order is not the order of the numbers: 8 runs before 6. The pad chains of version 6 must
/// be there before the marks of the devices (32 and later), and 26 fills the values of a drum
/// machine before 31.
const STEPS: [Step; 15] = [
    (2, version_2::mark_midi_tracks),
    (4, version_4::midi_out_to_route),
    (5, version_5::sample_to_list),
    (8, version_8::set_clip_defaults),
    (6, version_6::pad_outputs_to_chains),
    (25, version_25::disarm_midi_tracks),
    (26, version_26::add_pad_mutes),
    (31, version_31::add_pad_envelopes),
    (32, version_32::keep_eq_ranges),
    (43, version_43::keep_saturator_curves),
    (44, version_44::keep_filter_types),
    (45, version_45::keep_effect_jumps),
    (50, version_50::keep_vocoder_jumps),
    (51, version_51::keep_old_lists),
    (56, version_56::keep_gate_hold),
];

/// Change a file of an older format version to the current version.
///
/// The new fields have serde defaults, so a step only sets values that depend
/// on other fields.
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
    for (version, change) in STEPS {
        if file.version < version {
            change(file);
        }
    }
    file.version = FORMAT_VERSION;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A new step goes to its place in the table. The old steps keep their order.
    #[test]
    fn the_steps_keep_their_order() {
        let versions = STEPS.map(|(version, _)| version);
        assert_eq!(
            versions,
            [2, 4, 5, 8, 6, 25, 26, 31, 32, 43, 44, 45, 50, 51, 56]
        );
        assert!(versions.iter().all(|version| *version <= FORMAT_VERSION));
    }
}

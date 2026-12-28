//! The mark of a device that keeps its old parameter ranges.

use super::visit_file_devices;
use crate::automation::AutomationTarget;
use crate::device::{DeviceId, DeviceKind};
use crate::mapping::LearnTarget;
use crate::project_file::file_types::ProjectFile;

/// Keep the old parameter ranges of each device of a `kind` if a modulator, a
/// MIDI controller or a mapped computer key moves one of the parameters
/// `indices`. All move a value as a part of its range, so the wider range of the
/// new version would change the sound.
pub(super) fn keep_old_ranges(file: &mut ProjectFile, kind: DeviceKind, indices: &[usize]) {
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
pub(super) fn controlled_parameters(file: &mut ProjectFile) -> Vec<(DeviceId, usize)> {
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

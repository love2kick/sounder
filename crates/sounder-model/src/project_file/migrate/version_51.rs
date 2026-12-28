//! The migration to version 51 with the drawn shape of the LFO modulator and the 32 steps of the
//! step modulator: a modulator whose shape or length something moves keeps its old range.

use super::old_ranges::keep_old_ranges;
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// Mark each LFO whose shape, and each step modulator whose length, a modulator, a MIDI controller
/// or a key moves. They set a value as a part of its range, and both ranges are longer now. The
/// automation and the macros keep the value itself: they need no mark.
pub(super) fn keep_old_lists(file: &mut ProjectFile) {
    // The shape of the LFO, and the length of the step modulator.
    keep_old_ranges(file, DeviceKind::Lfo, &[0]);
    keep_old_ranges(file, DeviceKind::StepModulator, &[2]);
}

#[cfg(test)]
mod tests {
    use super::super::visit_file_devices;
    use super::*;
    use crate::automation::AutomationTarget;
    use crate::mapping::{LearnTarget, MidiMapping};
    use crate::project::{ChannelTarget, Project};
    use crate::project_file::tests::transport;
    use crate::project_file::{FORMAT_VERSION, ProjectFile};

    /// Only a moved shape or length sets the mark, and all devices keep their values.
    #[test]
    fn a_moved_shape_and_a_moved_length_keep_their_ranges() {
        let master = ChannelTarget::Master;
        for (kind, moved, other) in [(DeviceKind::Lfo, 0, 1), (DeviceKind::StepModulator, 2, 3)] {
            let mut project = Project::new();
            let mut add = |kind| project.add_device(master, kind, vec![1.0; 5]).unwrap();
            let ids = [add(kind), add(kind), add(kind), add(kind)];
            let source = add(DeviceKind::RandomModulator);
            for (id, index) in [(ids[0], moved), (ids[1], other)] {
                let target = AutomationTarget::Device(id, index);
                project.set_modulation(source, target, Some(0.3)).unwrap();
            }
            let (mut file, _) = ProjectFile::new(&project, transport(), None);
            file.midi_map = vec![MidiMapping {
                channel: 0,
                controller: 20,
                target: LearnTarget::Device(ids[2], moved),
            }];
            let text = file.to_text().unwrap();
            let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 50");
            assert_ne!(earlier, text);
            let mut read = ProjectFile::from_text(&earlier).unwrap();
            let mut marks = Vec::new();
            visit_file_devices(&mut read, &mut |device| {
                assert_eq!(device.params, [1.0; 5]);
                marks.push(device.old_ranges);
            });
            assert_eq!(marks, [true, false, true, false, false], "{kind:?}");
        }
    }
}

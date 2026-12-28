//! The migrations to the versions 45 and 50: a chorus, a phaser, an auto pan or a vocoder
//! whose steps something moves keeps its jumps.

use super::{ProjectFile, controlled_parameters, visit_file_devices};
use crate::automation::{AutomationLane, AutomationTarget};
use crate::device::{DeviceId, DeviceKind};
use crate::rack::{MacroTarget, RackModel};

/// The parameters of a kind of device whose moves the new version plays in another way.
pub(super) type Jumps = (DeviceKind, &'static [usize]);

/// The steps that jumped before version 45: the mode of the chorus, the mode and the stages of
/// the phaser, the shape of the auto pan.
pub(super) const JUMPS_44: [Jumps; 3] = [
    (DeviceKind::Chorus, &[0]),
    (DeviceKind::Phaser, &[0, 6]),
    (DeviceKind::AutoPan, &[1]),
];

/// The values that a vocoder before version 50 took in another way: the carrier and the number of
/// bands jumped, and the lowest and the highest frequency moved the filters in each frame.
pub(super) const JUMPS_49: [Jumps; 1] = [(DeviceKind::Vocoder, &[0, 1, 2, 3])];

/// Mark each device of `jumps` whose value something moves: a new device fades, so the
/// samples of the song would change.
pub(super) fn keep_old_jumps(file: &mut ProjectFile, jumps: &[Jumps]) {
    let mut moved = controlled_parameters(file);
    moved.extend(automated_parameters(file));
    visit_file_devices(file, &mut |device| {
        moved.extend(device.rack.iter().flat_map(|rack| macro_parameters(rack)));
    });
    visit_file_devices(file, &mut |device| {
        if let Some((_, steps)) = jumps.iter().find(|(kind, _)| *kind == device.kind) {
            device.old_ranges = moved
                .iter()
                .any(|(id, index)| *id == device.id && steps.contains(index));
        }
    });
}

/// Give the device parameters with an automation lane or a clip envelope, and the ones that
/// the macros of the instrument racks move.
fn automated_parameters(file: &ProjectFile) -> Vec<(DeviceId, usize)> {
    let tracks = || file.tracks.iter().chain(&file.frozen);
    let of_track = tracks().flat_map(|track| {
        let slots = track.slots.iter().flatten().flat_map(|s| &s.envelopes);
        let clips = track.clips.iter().flat_map(|clip| &clip.envelopes);
        track.automation.iter().chain(slots).chain(clips)
    });
    let of_returns = file.returns.iter().flat_map(|r| &r.automation);
    let lanes = of_track.chain(of_returns).chain(&file.master_automation);
    let of_lane = |lane: &AutomationLane| match lane.target {
        AutomationTarget::Device(id, index) => Some((id, index)),
        _ => None,
    };
    let instruments = tracks().filter_map(|track| track.instrument.as_ref());
    let racks = instruments.filter_map(|instrument| instrument.rack.as_deref());
    lanes
        .filter_map(of_lane)
        .chain(racks.flat_map(macro_parameters))
        .collect()
}

/// Give the device parameters that the macros of a rack move.
fn macro_parameters(rack: &RackModel) -> impl Iterator<Item = (DeviceId, usize)> + '_ {
    rack.maps.iter().filter_map(|map| match map.target {
        MacroTarget::Device(id, index) => Some((id, index)),
        MacroTarget::ChainInstrument(..) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{AutomationPoint, Envelope};
    use crate::mapping::{LearnTarget, MidiMapping};
    use crate::project::{ChannelTarget, Project};
    use crate::project_file::tests::transport;
    use crate::project_file::{FORMAT_VERSION, ProjectFile};
    use crate::rack::{MacroMap, RackChain};

    /// A device of an older file keeps its values. Each kind of control of a step sets
    /// the mark, a control of another value does not.
    #[test]
    fn the_devices_of_older_files_keep_their_values_and_jumps() {
        let master = ChannelTarget::Master;
        for (version, kind, step, other, count) in [
            (44, DeviceKind::Chorus, 0, 1, 7),
            (44, DeviceKind::Phaser, 0, 1, 9),
            (44, DeviceKind::Phaser, 6, 7, 9),
            (44, DeviceKind::AutoPan, 1, 0, 6),
            (49, DeviceKind::Vocoder, 0, 4, 9),
            (49, DeviceKind::Vocoder, 1, 7, 9),
            (49, DeviceKind::Vocoder, 3, 8, 9),
        ] {
            let mut project = Project::new();
            let values = vec![1.0; count];
            let track = project.add_track("track");
            let ret = project.add_return("return");
            let mut add = |channel| project.add_device(channel, kind, values.clone()).unwrap();
            let ids: [DeviceId; 6] = [
                add(ChannelTarget::Track(track)),
                add(ChannelTarget::Return(ret)),
                add(master),
                add(master),
                add(master),
                add(master),
            ];
            let lfo = project.add_device(master, DeviceKind::Lfo, vec![]).unwrap();
            for index in [step, other] {
                let mut project = project.clone();
                let lane = |id| {
                    let mut lane = AutomationLane::new(AutomationTarget::Device(id, index));
                    lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, 1.0)]);
                    lane
                };
                use crate::automation::AutomationOwner::{Master, Return, Track};
                for (owner, id) in [(Track(track), 0), (Return(ret), 1), (Master, 2)] {
                    project.lanes_mut(owner).unwrap().push(lane(ids[id]));
                }
                let target = AutomationTarget::Device(ids[3], index);
                project.set_modulation(lfo, target, Some(0.3)).unwrap();
                let (mut file, _) = ProjectFile::new(&project, transport(), None);
                file.midi_map = vec![MidiMapping {
                    channel: 0,
                    controller: 20,
                    target: LearnTarget::Device(ids[4], index),
                }];
                // The last device goes into a rack with a macro.
                let inner = file.master_devices.remove(3);
                assert_eq!(inner.id, ids[5]);
                let mut outer = file.master_devices[0].clone();
                outer.id = DeviceId(900);
                outer.kind = DeviceKind::AudioRack;
                outer.rack = Some(Box::new(RackModel {
                    chains: vec![RackChain {
                        devices: vec![inner],
                        ..RackChain::new("chain")
                    }],
                    maps: vec![MacroMap {
                        index: 0,
                        target: MacroTarget::Device(ids[5], index),
                        min: 0.0,
                        max: 1.0,
                    }],
                    ..RackModel::default()
                }));
                file.master_devices.push(outer);
                let text = file.to_text().unwrap();
                let earlier = text.replace(
                    &format!("version: {FORMAT_VERSION}"),
                    &format!("version: {version}"),
                );
                assert_ne!(earlier, text);
                for (text, is_kept) in [(&text, false), (&earlier, index == step)] {
                    let mut read = ProjectFile::from_text(text).unwrap();
                    assert_eq!(read.version, FORMAT_VERSION);
                    let mut marks = Vec::new();
                    visit_file_devices(&mut read, &mut |device| {
                        if device.kind == kind {
                            marks.push(device.old_ranges);
                            assert_eq!(device.params, values);
                        }
                    });
                    assert_eq!(marks, [is_kept; 6], "{kind:?} {index}");
                }
            }
        }
    }
}

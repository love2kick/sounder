//! Version 53 adds values of the MIDI effects. All come after the old ones, and a missing value has
//! its default: `migrate` changes nothing.

use super::transport;
use crate::device::DeviceKind;
use crate::project::{ChannelTarget, Project};
use crate::project_file::migrate::visit_file_devices;
use crate::project_file::{FORMAT_VERSION, ProjectFile};

/// A file of version 52 keeps its short value lists, without a mark for old ranges.
#[test]
fn the_midi_effects_of_a_version_52_file_keep_their_values() {
    let old: [(DeviceKind, &[f32]); 6] = [
        (DeviceKind::Arpeggiator, &[2.0, 3.0, 2.0, 0.7, 0.25, 1.0]),
        (DeviceKind::Chord, &[3.0, 7.0, 12.0]),
        (DeviceKind::Scale, &[2.0, 1.0]),
        (DeviceKind::NoteLength, &[1.0, 0.5]),
        (DeviceKind::Velocity, &[0.5, 20.0, 0.1]),
        (DeviceKind::Random, &[0.5, 3.0, 1.0]),
    ];
    let mut project = Project::new();
    let track = ChannelTarget::Track(project.add_midi_track("Keys", None));
    let ids = old.map(|(kind, values)| project.add_device(track, kind, values.to_vec()).unwrap());
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 52");
    assert_ne!(earlier, text);
    let mut read = ProjectFile::from_text(&earlier).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    visit_file_devices(&mut read, &mut |device| assert!(!device.old_ranges));
    let project = read.into_project(None).project;
    for (id, (kind, values)) in ids.into_iter().zip(old) {
        let device = project.device(id).unwrap();
        assert_eq!((device.kind, &device.params[..]), (kind, values));
    }
}

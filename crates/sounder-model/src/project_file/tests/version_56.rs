//! Version 56 changes the hold time of the gate: `migrate` marks each gate of an older file, so it
//! keeps its samples.

use super::transport;
use crate::device::DeviceKind;
use crate::project::{ChannelTarget, Project};
use crate::project_file::{FORMAT_VERSION, ProjectFile};

/// Each gate of a file of version 55 has the mark, also after the next save. A gate of this
/// version and the other devices have none.
#[test]
fn the_gates_of_a_version_55_file_keep_their_hold_time() {
    let values = vec![-22.0, 6.0, -80.0, 0.001, 0.04, 0.08, 20.0, 200.0];
    let mut project = Project::new();
    let track = project.add_track("track");
    let mut add = |channel, kind| project.add_device(channel, kind, values.clone()).unwrap();
    let gates = [
        add(ChannelTarget::Track(track), DeviceKind::Gate),
        add(ChannelTarget::Master, DeviceKind::Gate),
    ];
    let other = add(ChannelTarget::Master, DeviceKind::Compressor);
    let read = |text: &str| {
        let file = ProjectFile::from_text(text).unwrap();
        assert_eq!(file.version, FORMAT_VERSION);
        file.into_project(None).project
    };
    let text = |project: &Project| {
        let (file, _) = ProjectFile::new(project, transport(), None);
        file.to_text().unwrap()
    };
    let new = text(&project);
    let earlier = new.replace(&format!("version: {FORMAT_VERSION}"), "version: 55");
    assert_ne!(earlier, new);
    let old = read(&earlier);
    for (project, is_old) in [(read(&new), false), (read(&text(&old)), true), (old, true)] {
        for id in gates {
            let gate = project.device(id).unwrap();
            assert_eq!((gate.old_ranges, &gate.params), (is_old, &values));
        }
        assert!(!project.device(other).unwrap().old_ranges);
    }
}

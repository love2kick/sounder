//! Version 52 adds values of the utility, the spectrum analyzer and the loudness meter. All come
//! after the old ones, and a missing value has its default: `migrate` changes nothing.

use super::transport;
use crate::automation::AutomationTarget;
use crate::device::DeviceKind;
use crate::project::{ChannelTarget, Project};
use crate::project_file::migrate::visit_file_devices;
use crate::project_file::{FORMAT_VERSION, ProjectFile};

/// A file of version 51 keeps its short value lists. No range got longer: no device has the mark
/// for old ranges, also if a modulator moves it.
#[test]
fn the_tools_of_a_version_51_file_keep_their_values() {
    let old: [(DeviceKind, &[f32]); 4] = [
        (DeviceKind::Utility, &[-3.0, 0.25, 1.5]),
        (DeviceKind::Spectrum, &[]),
        (DeviceKind::Tuner, &[442.0]),
        (DeviceKind::Loudness, &[-16.0]),
    ];
    let mut project = Project::new();
    let master = ChannelTarget::Master;
    let ids = old.map(|(kind, values)| project.add_device(master, kind, values.to_vec()).unwrap());
    let lfo = project
        .add_device(master, DeviceKind::Lfo, Vec::new())
        .unwrap();
    let width = AutomationTarget::Device(ids[0], 2);
    project.set_modulation(lfo, width, Some(0.3)).unwrap();
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 51");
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

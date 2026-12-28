//! Version 54 adds the oversampling of the Distortion. It comes after the old values, and a missing
//! value has its default: `migrate` changes nothing.

use super::transport;
use crate::device::DeviceKind;
use crate::project::{ChannelTarget, Project};
use crate::project_file::migrate::visit_file_devices;
use crate::project_file::{FORMAT_VERSION, ProjectFile};

/// The number of values of a Distortion of version 53.
const OLD: usize = 83;

fn from_version_53(project: &Project) -> ProjectFile {
    let (file, _) = ProjectFile::new(project, transport(), None);
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 53");
    assert_ne!(earlier, text);
    ProjectFile::from_text(&earlier).unwrap()
}

/// A file of version 53 keeps its short value list, without a mark for old ranges.
#[test]
fn a_distortion_of_a_version_53_file_keeps_its_values() {
    let old: Vec<f32> = (0..OLD).map(|n| n as f32 * 0.25).collect();
    let mut project = Project::new();
    let kind = DeviceKind::Distortion;
    let id = (project.add_device(ChannelTarget::Master, kind, old.clone())).unwrap();
    let mut read = from_version_53(&project);
    assert_eq!(read.version, FORMAT_VERSION);
    visit_file_devices(&mut read, &mut |device| assert!(!device.old_ranges));
    let project = read.into_project(None).project;
    assert_eq!(project.device(id).unwrap().params, old);
}

/// The new value comes back from a file of this version.
#[test]
fn the_oversampling_of_a_distortion_round_trips() {
    let mut values = vec![0.0; OLD];
    values.push(1.0);
    let mut project = Project::new();
    let kind = DeviceKind::Distortion;
    let id = (project.add_device(ChannelTarget::Master, kind, values.clone())).unwrap();
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let read = ProjectFile::from_text(&file.to_text().unwrap()).unwrap();
    let project = read.into_project(None).project;
    assert_eq!(project.device(id).unwrap().params, values);
}

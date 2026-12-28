//! Version 55 adds the A/B compare of an instrument. An older file has none: `migrate` changes
//! nothing.

use super::transport;
use crate::midi::{InstrumentKind, InstrumentModel};
use crate::project::Project;
use crate::project_file::{FORMAT_VERSION, ProjectFile};

/// An instrument of a file of version 54 has no A/B compare and keeps its values.
#[test]
fn an_instrument_of_a_version_54_file_has_no_compare() {
    let synth = InstrumentModel {
        kind: InstrumentKind::Synth2,
        params: vec![0.5, 0.25],
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let mut project = Project::new();
    let track = project.add_midi_track("Synth", Some(synth.clone()));
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    assert!(!text.contains("compare"), "{text}");
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 54");
    assert_ne!(earlier, text);
    let read = ProjectFile::from_text(&earlier).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let project = read.into_project(None).project;
    let read = project.track(track).unwrap().instrument.as_ref().unwrap();
    assert_eq!(read.compare, None);
    assert_eq!(read.params, synth.params);
}

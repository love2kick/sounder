//! Version 58 keeps the ID of the project and the paths of the impulse files relative to the
//! project folder. An older file has no ID and full paths.

use std::path::{Path, PathBuf};

use super::transport;
use crate::device::{DeviceKind, DeviceModel};
use crate::project::{ChannelTarget, Project};
use crate::project_file::{FORMAT_VERSION, ProjectFile, ProjectId, file_version};

#[test]
fn an_id_is_a_text_of_16_digits() {
    let id = ProjectId::new(0x1f);
    assert_eq!(id.to_string(), "000000000000001f");
    assert_eq!(ProjectId::parse(&id.to_string()), Some(id));
    for other in [
        "",
        "1f",
        "../../../../etc/x",
        "00000000000000zz",
        "+00000000000001f",
    ] {
        assert_eq!(ProjectId::parse(other), None, "{other}");
    }
    // The value is in the archives of people: it never changes.
    let id = ProjectId::of_path(Path::new("/music/song.sounder"));
    assert_eq!(id, ProjectId::of_path(Path::new("/music/song.sounder")));
    assert_ne!(id, ProjectId::of_path(Path::new("/music/song2.sounder")));
    assert_eq!(
        ProjectId::of_path(Path::new("a")).to_string(),
        "af63dc4c8601ec8c"
    );
}

#[test]
fn the_id_round_trips_and_an_older_file_has_none() {
    let (mut file, _) = ProjectFile::new(&Project::new(), transport(), None);
    assert_eq!(file.id, None);
    assert!(!file.to_text().unwrap().contains("id: Some"));
    let id = ProjectId::new(77);
    file.id = Some(id);
    let text = file.to_text().unwrap();
    assert_eq!(ProjectFile::from_text(&text).unwrap().id, Some(id));
    // The start of a cut file still tells the ID and the version.
    assert_eq!(ProjectId::in_text(&text[..200]), Some(id));
    assert_eq!(file_version(&text[..200]), Some(FORMAT_VERSION));
    assert_eq!((ProjectId::in_text("ä"), file_version("ä")), (None, None));

    let old = text.replacen(&format!("  id: Some(\"{id}\"),\n"), "", 1);
    let old = old.replacen(&format!("version: {FORMAT_VERSION}"), "version: 57", 1);
    assert_eq!(file_version(&old), Some(57));
    let read = ProjectFile::from_text(&old).unwrap();
    assert_eq!((read.id, read.into_project(None).id), (None, None));
    // A text that is no ID does not stop the open.
    let odd = text.replacen(&id.to_string(), "../../x", 1);
    assert_eq!(ProjectFile::from_text(&odd).unwrap().id, None);
}

/// D223: the impulse files move with the project, in each chain.
#[test]
fn impulse_files_have_relative_paths_and_full_paths_still_open() {
    let mut project = Project::new();
    let track = project.add_track("A");
    let bus = project.add_return("Hall");
    let file = PathBuf::from("/music/song/audio/hall.wav");
    let chains = [
        ChannelTarget::Track(track),
        ChannelTarget::Return(bus),
        ChannelTarget::Master,
    ];
    for chain in chains {
        let kind = DeviceKind::Convolution;
        let device = project
            .insert_device(chain, None, kind, Vec::new(), None)
            .unwrap();
        project.device_mut(device).unwrap().impulse = Some(file.clone());
    }
    let mut pads = crate::midi::InstrumentModel {
        kind: crate::midi::InstrumentKind::Drums,
        params: Vec::new(),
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
    let device: DeviceModel = project.devices(ChannelTarget::Master).unwrap()[0].clone();
    pads.pad_chains = vec![vec![device]];
    project.add_midi_track("Drums", Some(pads));
    let files = |project: &Project| project.impulse_files();
    let count = files(&project).len();
    assert!(count >= 3);

    let folder = Path::new("/music/song");
    let (new, _) = ProjectFile::new(&project, transport(), Some(folder));
    let text = new.to_text().unwrap();
    assert!(
        !text.contains("/music/song") && text.contains("\"audio/hall.wav\""),
        "{text}"
    );
    let moved = ProjectFile::from_text(&text).unwrap();
    let moved = moved.into_project(Some(Path::new("/other"))).project;
    assert!(
        files(&moved)
            .iter()
            .all(|f| f == Path::new("/other/audio/hall.wav"))
    );

    let (full, _) = ProjectFile::new(&project, transport(), None);
    let text = full.to_text().unwrap();
    let old = text.replacen(&format!("version: {FORMAT_VERSION}"), "version: 57", 1);
    let read = ProjectFile::from_text(&old)
        .unwrap()
        .into_project(Some(folder));
    assert_eq!(files(&read.project), files(&project));
}

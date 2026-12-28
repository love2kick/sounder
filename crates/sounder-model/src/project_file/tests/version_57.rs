//! Version 57 adds the repeats of a slot clip on the grid of its line. A clip of an older file has
//! none: it plays one time or in a loop of its own length, as before.

use std::sync::Arc;

use super::transport;
use crate::line_repeat::ClipRepeat;
use crate::midi::MidiClip;
use crate::project::Project;
use crate::project_file::{FORMAT_VERSION, ProjectFile};
use crate::session::{SlotClip, SlotModel};

#[test]
fn the_repeats_of_a_slot_clip_round_trip_and_version_56_files_have_none() {
    let choices = [
        ClipRepeat::Once,
        ClipRepeat::Loop,
        ClipRepeat::Fill,
        ClipRepeat::Times(3),
    ];
    let mut project = Project::new();
    let track = project.add_midi_track("track", None);
    for (scene, repeat) in choices.into_iter().enumerate() {
        project.add_scene("");
        let clip = SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), 960.0, true)));
        let mut slot = SlotModel::new("clip", None, clip);
        slot.set_repeat(repeat);
        project.set_slot(track, scene, Some(slot)).unwrap();
    }
    let read = |text: &str| {
        let file = ProjectFile::from_text(text).unwrap();
        assert_eq!(file.version, FORMAT_VERSION);
        let project = file.into_project(None).project;
        [0, 1, 2, 3].map(|scene| project.slot(track, scene).unwrap().repeat())
    };
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    assert_eq!(read(&text), choices);

    // A file of version 56 has no field, only the loop switch of the clip.
    let fields = text
        .lines()
        .filter(|line| line.trim_start().starts_with("line: "));
    assert_eq!(fields.count(), 2, "{text}");
    let mut old: Vec<&str> = text.lines().collect();
    old.retain(|line| !line.trim_start().starts_with("line: "));
    let old = old.join("\n");
    let earlier = old.replace(&format!("version: {FORMAT_VERSION}"), "version: 56");
    assert_ne!(earlier, old);
    let [once, own, fill, times] = read(&earlier);
    assert_eq!((once, own), (ClipRepeat::Once, ClipRepeat::Loop));
    assert_eq!((fill, times), (ClipRepeat::Loop, ClipRepeat::Loop));
}

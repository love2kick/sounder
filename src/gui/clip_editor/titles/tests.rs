use super::*;
use sounder_model::{MidiClip, SlotClip};

use crate::gui::clip_editor::test_access::note;

#[test]
fn edit_notes_opens_the_open_clip_then_the_first_clip() {
    let mut project = Project::new();
    project.add_scene("1");
    project.add_scene("2");
    let track = project.add_midi_track("Keys", None);
    let other = project.add_midi_track("Bass", None);
    assert_eq!(track_clip(&project, track, None), None);
    let midi = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true);
    project.set_slot(
        track,
        1,
        Some(sounder_model::SlotModel::new(
            "A",
            None,
            SlotClip::Midi(std::sync::Arc::new(midi.clone())),
        )),
    );
    project.set_slot(
        other,
        0,
        Some(sounder_model::SlotModel::new(
            "B",
            None,
            SlotClip::Midi(std::sync::Arc::new(midi)),
        )),
    );
    assert_eq!(
        track_clip(&project, track, None),
        Some(ClipRef::Slot(track, 1))
    );
    // An open clip of another track does not count.
    let open = Some(ClipRef::Slot(other, 0));
    assert_eq!(
        track_clip(&project, track, open),
        Some(ClipRef::Slot(track, 1))
    );
    assert_eq!(track_clip(&project, other, open), open);
}

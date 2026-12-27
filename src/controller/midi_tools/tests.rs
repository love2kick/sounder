use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
use sounder_engine::{InstrumentKind, TrackId};

fn setup() -> (Controller, ClipRef) {
    let mut controller = offline_controller();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
    let track: TrackId = controller
        .add_track(NewTrack::Midi(Some(synth)), None)
        .unwrap();
    controller.add_scene("one");
    controller.insert_midi_clip(track, 0, Some(1)).unwrap();
    let clip = ClipRef::Slot(track, 0);
    let notes = vec![
        Note::new(0.0, 480.0, 60, 100),
        Note::new(0.0, 480.0, 64, 100),
        Note::new(960.0, 480.0, 67, 100),
    ];
    controller.set_notes(clip, notes, "notes").unwrap();
    (controller, clip)
}

fn notes(controller: &Controller, clip: ClipRef) -> Vec<Note> {
    controller.midi_clip(clip).unwrap().1.notes().to_vec()
}

#[test]
fn tool_on_group_changes_only_the_group_and_undo_restores() {
    let (mut controller, clip) = setup();
    let before = notes(&controller, clip);
    let group = [before[2]];
    let changed = controller
        .apply_note_tool(clip, Some(&group), NoteTool::Mute(true), 1)
        .unwrap();
    assert!(changed[0].muted);
    let after = notes(&controller, clip);
    assert_eq!(after.iter().filter(|n| n.muted).count(), 1);
    controller.undo().unwrap();
    assert_eq!(notes(&controller, clip), before);
}

#[test]
fn transpose_uses_the_project_scale() {
    let (mut controller, clip) = setup();
    controller.set_project_scale(Some(ProjectScale {
        root: 9,
        scale: Scale::Minor,
    }));
    controller
        .apply_note_tool(clip, None, NoteTool::TransposeInScale(1), 1)
        .unwrap();
    let pitches: Vec<u8> = notes(&controller, clip).iter().map(|n| n.pitch).collect();
    // A minor: C → D, E → F, G → A.
    assert_eq!(pitches, [62, 65, 69]);
}

#[test]
fn generator_replaces_notes_in_the_range() {
    let (mut controller, clip) = setup();
    let euclid = Generator::Euclid(Euclid {
        steps: 4,
        pulses: 2,
        rotation: 0,
        pitch: 36,
        step: 240.0,
    });
    let new = controller
        .generate_notes(clip, &euclid, 0.0, 960.0, true)
        .unwrap();
    assert_eq!(new.len(), 2);
    let all = notes(&controller, clip);
    assert_eq!(all.len(), 3, "two new notes and the note after the range");
    assert!(all.iter().any(|n| n.pitch == 67));
}

#[test]
fn hidden_notes_move_with_the_clip_end() {
    let (mut controller, clip) = setup();
    // A shorter clip hides the note at 960.
    controller.set_midi_clip_length(clip, 960.0).unwrap();
    controller.duplicate_midi_loop(clip).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!(midi.length(), 1_920.0);
    assert!(midi.notes().iter().all(|n| n.pitch != 67), "still hidden");
    assert_eq!(midi.hidden_notes()[0].start, 1_920.0);

    controller.shift_midi_time(clip, 0.0, 480.0).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!(midi.hidden_notes()[0].start, 2_400.0);
    // A longer clip shows the hidden note after the copied loop.
    controller.set_midi_clip_length(clip, 3_840.0).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert!(
        midi.notes()
            .iter()
            .any(|n| n.pitch == 67 && n.start == 2_400.0)
    );
}

#[test]
fn loop_crop_duplicate_and_time_shift() {
    let (mut controller, clip) = setup();
    controller.set_midi_clip_loop(clip, 960.0, 1_920.0).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!((midi.loop_start(), midi.length()), (960.0, 1_920.0));

    controller.duplicate_midi_loop(clip).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!(midi.length(), 2_880.0);
    assert_eq!(midi.loop_start(), 960.0);
    assert!(
        midi.notes()
            .iter()
            .any(|n| n.start == 1_920.0 && n.pitch == 67)
    );

    controller.crop_midi_clip(clip).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!((midi.loop_start(), midi.length()), (0.0, 1_920.0));
    assert_eq!(midi.notes()[0].start, 0.0);
    assert_eq!(midi.notes().len(), 2);

    controller.shift_midi_time(clip, 0.0, 480.0).unwrap();
    let midi = controller.midi_clip(clip).unwrap().1;
    assert_eq!(midi.length(), 2_400.0);
    assert_eq!(midi.notes()[0].start, 480.0);
    controller.shift_midi_time(clip, 0.0, -480.0).unwrap();
    assert_eq!(controller.midi_clip(clip).unwrap().1.notes()[0].start, 0.0);
    assert!(controller.set_midi_clip_loop(clip, 500.0, 400.0).is_err());
}

/// B9: the offsets of the drum notes stay with the notes in all edits of
/// the song and of the clip, and an undo brings the old ones back.
#[test]
fn note_offsets_survive_the_edits() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_core::midi::{NoteOffsets, OffsetKind};

    let mut c = offline_controller();
    let drums = InstrumentChoice::Builtin(sounder_engine::InstrumentKind::Drums);
    let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
    let clip = c.insert_timeline_midi_clip(track, 0.0, 7_680.0).unwrap();
    let place = ClipRef::Timeline(clip);
    let notes: Vec<Note> = (0..8)
        .map(|n| Note::new(f64::from(n) * 960.0 + 13.0, 200.0, 36, 100))
        .collect();
    c.set_notes(place, notes, "Notes").unwrap();
    let offsets = NoteOffsets {
        pitch: -7,
        pan: 40,
        decay: -60,
    };
    for (kind, value) in [
        (OffsetKind::Pitch, -7),
        (OffsetKind::Pan, 40),
        (OffsetKind::Decay, -60),
    ] {
        c.apply_note_tool(place, None, NoteTool::Offset(kind, value), 1)
            .unwrap();
    }
    // Each note of the track has the offsets.
    let check = |c: &Controller, count: usize, what: &str| {
        let clips = &c.project().track(track).unwrap().clips;
        let notes: Vec<Note> = clips
            .iter()
            .filter_map(|clip| c.midi_clip(ClipRef::Timeline(clip.id)))
            .flat_map(|(_, midi)| midi.notes().to_vec())
            .collect();
        assert!(notes.len() >= count, "{what}: {} notes", notes.len());
        assert!(notes.iter().all(|n| n.offsets == offsets), "{what}");
    };
    check(&c, 8, "the tool");
    for tool in [
        NoteTool::TransposeInScale(1),
        NoteTool::Reverse,
        NoteTool::Stretch(0.5),
        NoteTool::Humanize {
            timing: 5.0,
            velocity: 5,
            length: 0.1,
        },
        NoteTool::Strum(10.0),
        NoteTool::Chop(2),
        NoteTool::Join,
        NoteTool::SetLength(120.0),
        NoteTool::VelocityRamp(40, 100),
    ] {
        c.apply_note_tool(place, None, tool, 1).unwrap();
        check(&c, 1, tool.label());
        c.undo().unwrap();
    }
    c.quantize_clip(
        place,
        sounder_model::Quantization::Sixteenth,
        1.0,
        0.5,
        true,
    )
    .unwrap();
    check(&c, 8, "quantize");
    c.copy_clip(clip).unwrap();
    c.paste_clip(track, 7_680.0).unwrap();
    check(&c, 16, "paste");
    c.duplicate_clip(clip).unwrap();
    check(&c, 8, "duplicate");
    c.stretch_clip(clip, 0.5).unwrap();
    check(&c, 8, "stretch");
    c.split_clip(clip, 1_920.0).unwrap();
    check(&c, 8, "split");
    c.add_locator(0.0, "A");
    c.add_locator(3_840.0, "B");
    c.duplicate_section(0, 0).unwrap();
    check(&c, 8, "section");
    // The file keeps them too.
    let text = {
        let (file, _) = c.document(None);
        file.to_text().unwrap()
    };
    let loaded = sounder_model::ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None);
    c.project = loaded.project;
    check(&c, 8, "file");
    c.duplicate_track(track).unwrap();
    c.delete_range(&[track], 0.0, 1e9);
    c.undo().unwrap();
    check(&c, 8, "undo");
}

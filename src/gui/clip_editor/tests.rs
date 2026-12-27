use super::*;
use crate::gui::actions::MidiClipAction;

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

#[test]
fn a_painted_row_has_a_note_on_each_step() {
    let taken = note(960.0, 480.0, 60);
    let midi = MidiClip::new(vec![taken, note(0.0, 3840.0, 61)], 3840.0, true);
    let mut painted = vec![note(240.0, 480.0, 60)];
    paint_to(&mut painted, &midi, 240.0, 300.0);
    assert_eq!(
        painted,
        [note(240.0, 480.0, 60)],
        "the pointer is in its step"
    );
    // One jump of the pointer to the right, one to the left over the clip start.
    paint_to(&mut painted, &midi, 240.0, 1500.0);
    paint_to(&mut painted, &midi, 240.0, -50.0);
    let mut starts: Vec<f64> = painted.iter().map(|n| n.start).collect();
    starts.sort_by(f64::total_cmp);
    assert_eq!(starts, [0.0, 240.0, 480.0, 720.0, 1440.0]);
    assert!(painted.iter().all(|n| n.length == 240.0));
    paint_to(&mut painted, &midi, 240.0, 99_999.0);
    assert!(painted.iter().all(|n| n.start < 3840.0));
    assert_eq!(painted.len(), 14);
}

#[test]
fn a_grid_cell_starts_at_or_before_the_tick() {
    let state = ClipEditorUi {
        grid: EditGrid::Sixteenth,
        ..Default::default()
    };
    let signature = TimeSignature::default();
    assert_eq!(state.cell_start(479.0, signature), 240.0);
    assert_eq!(state.cell_start(480.0, signature), 480.0);
}

#[test]
fn quantize_text_counts_moved_notes() {
    assert_eq!(quantize_text(0), "Quantize: no note moved");
    assert_eq!(quantize_text(1), "Quantize: 1 note moved");
    assert_eq!(quantize_text(12), "Quantize: 12 notes moved");
}

#[test]
fn palette_commands_set_the_editor_state() {
    let mut state = ClipEditorUi::default();
    assert_eq!(state.tool(), None);
    state.run(EditorCommand::Draw);
    // Without a clip, no tool shows.
    assert_eq!(state.tool(), None);
    state.open(ClipRef::Slot(TrackId(1), 0));
    assert_eq!(state.tool(), Some("Draw"));
    state.run(EditorCommand::StepInput);
    assert_eq!(state.tool(), Some("Step input"));
    state.run(EditorCommand::Generate);
    assert!(state.generate.open);
    state.run(EditorCommand::QuantizeSettings);
    assert!(state.quantize_window);
    state.run(EditorCommand::Quantize);
    assert!(state.quantize_request);
    assert_eq!(state.clip(), Some(ClipRef::Slot(TrackId(1), 0)));
}

fn note(start: f64, length: f64, pitch: u8) -> Note {
    Note {
        start,
        length,
        pitch,
        velocity: 100,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    }
}

#[test]
fn move_drag_changes_time_and_pitch_in_clip_range() {
    let drag = NoteDrag {
        kind: NoteDragKind::Move,
        origin: Place::default(),
        ticks: 480.0,
        pitch: -2,
        velocity: 0,
        copy: false,
    };
    let moved = moved_notes(
        &[note(0.0, 240.0, 60), note(3_700.0, 100.0, 1)],
        drag,
        3_840.0,
    );
    assert_eq!(moved[0], note(480.0, 240.0, 58));
    assert_eq!(moved[1].start, 3_839.0, "a note stays inside the clip");
    assert_eq!(moved[1].pitch, 0);
}

#[test]
fn length_drag_keeps_at_least_one_tick() {
    let drag = NoteDrag {
        kind: NoteDragKind::Length,
        origin: Place::default(),
        ticks: -500.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    assert_eq!(
        moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0)[0].length,
        1.0
    );
}

#[test]
fn snap_follows_time_signature_changes_over_a_timeline_clip() {
    // 4/4 from tick 0, 3/4 from tick 3840 (bar 2). The clip starts at tick 1920.
    let timeline = TempoTimeline::new(
        48_000.0,
        120.0,
        TimeSignature::default(),
        &[],
        &[(3_840.0, TimeSignature::new(3, 4).unwrap())],
    );
    let state = ClipEditorUi {
        grid: EditGrid::Bar,
        meter: Meter::of(&timeline, 1_920.0, 7_680.0),
        ..ClipEditorUi::default()
    };
    let signature = TimeSignature::default();
    // The 4/4 part counts from -1920 (tick 0): its next bar line is the change.
    assert_eq!(state.snapped(500.0, signature), 1_920.0);
    // The 3/4 bars start at 1920 (clip ticks): 1920, 4800, 7680.
    assert_eq!(state.snapped(4_500.0, signature), 4_800.0);
    assert_eq!(state.snapped(7_000.0, signature), 7_680.0);
    // A slot clip has no meter: bars of the project time signature.
    let slot = ClipEditorUi {
        grid: EditGrid::Bar,
        ..ClipEditorUi::default()
    };
    assert_eq!(slot.snapped(4_500.0, signature), 3_840.0);
}

#[test]
fn replace_notes_swaps_selected_notes() {
    let all = [note(0.0, 10.0, 60), note(10.0, 10.0, 62)];
    let result = replace_notes(&all, &all[1..], &[note(20.0, 10.0, 64)]);
    assert_eq!(result, [note(0.0, 10.0, 60), note(20.0, 10.0, 64)]);
}

#[test]
fn grid_maps_pitches_to_rows() {
    let grid = Grid {
        rect: Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(400.0, 300.0)),
        axis: TimeAxis {
            left: 0.0,
            scroll: 0.0,
            points_per_tick: 0.1,
        },
        pitch_scroll: 600.0,
        rows: Rows::new(|_| true),
        row: DEFAULT_ROW,
    };
    let y = grid.y_of(60).unwrap();
    assert_eq!(grid.pitch_at(y + 1.0), 60);
    assert_eq!(grid.pitch_at(y + DEFAULT_ROW - 1.0), 60);
    assert_eq!(grid.pitch_at(y - 1.0), 61);
    assert!(is_black(61) && !is_black(60));
}

#[test]
fn folded_rows_hide_other_pitches() {
    let rows = Rows::new(|p| Scale::MajorPentatonic.contains(0, p) && (60..72).contains(&p));
    assert_eq!(rows.pitches, [69, 67, 64, 62, 60]);
    assert_eq!(rows.index[64], Some(2));
    assert_eq!(rows.index[65], None);
    assert_eq!(rows.nearest(65), 2, "the nearest visible row is E (64)");
    let all = Rows::new(|_| false);
    assert_eq!(all.pitches.len(), 128, "an empty fold shows all rows");
}

#[test]
fn ghost_notes_keep_their_timeline_places() {
    let clip = |notes: Vec<Note>, start: f64, length: f64, offset: f64| MidiArrangementClip {
        clip: std::sync::Arc::new(MidiClip::new(notes, 1_920.0, true)),
        start,
        length,
        offset,
    };
    // This clip starts at tick 3840 and shows its content from 0.
    let this = clip(Vec::new(), 3_840.0, 3_840.0, 0.0);
    // The other clip loops 1920 ticks of content from tick 0 for 3 bars.
    let other = clip(vec![note(160.0, 100.0, 60)], 0.0, 11_520.0, 0.0);
    let mut ghosts = Vec::new();
    place_ghosts(&this, &other, 1_920.0, &mut ghosts);
    // Repeats at 3840 + 160 = 4000: content tick 160 of this clip.
    assert_eq!(ghosts, [note(160.0, 100.0, 60)]);
}

/// Phase 140: "Follow" does not turn the page of a clip that is in view.
#[test]
fn follow_keeps_a_clip_that_is_in_view() {
    let mut state = ClipEditorUi {
        zoom: 100.0,
        ..ClipEditorUi::default()
    };
    let length = 15_360.0; // 16 quarter notes: 1600 points.
    follow_play(&mut state, length - 10.0, length, 1600.0);
    assert_eq!(state.scroll, 0.0);
    // In a narrow view the page turns, and the loop start turns it back.
    follow_play(&mut state, 7_600.0, length, 800.0);
    assert!(state.scroll > 0.0);
    follow_play(&mut state, 10.0, length, 800.0);
    assert_eq!(state.scroll, 0.0);
}

#[test]
fn snap_follows_grid_and_switch() {
    let mut state = ClipEditorUi::default();
    let signature = TimeSignature::default();
    assert_eq!(state.snapped(130.0, signature), 240.0);
    state.snap = false;
    assert_eq!(state.snapped(130.4, signature), 130.0);
    state.grid = EditGrid::Off;
    assert_eq!(state.new_length(signature), 240.0);
    state.new_note_length = Some(960.0);
    assert_eq!(state.new_length(signature), 960.0, "the last length wins");
}

#[test]
fn edit_grid_has_triplets_and_thirty_seconds() {
    let signature = TimeSignature::default();
    let zoom = 0.1;
    assert_eq!(
        EditGrid::ThirtySecond.ticks(signature, false, zoom),
        Some(120.0)
    );
    assert_eq!(EditGrid::Eighth.ticks(signature, true, zoom), Some(320.0));
    assert_eq!(
        EditGrid::Sixteenth.ticks(signature, true, zoom),
        Some(160.0)
    );
    assert_eq!(EditGrid::Bar.ticks(signature, false, zoom), Some(3_840.0));
    assert_eq!(EditGrid::Off.ticks(signature, true, zoom), None);
    let three_four = TimeSignature::new(3, 4).unwrap();
    assert_eq!(EditGrid::Bar.ticks(three_four, false, zoom), Some(2_880.0));
}

#[test]
fn auto_grid_follows_the_zoom() {
    let signature = TimeSignature::default();
    // 80 points for a quarter note: a sixteenth note is 20 points.
    let zoom = 80.0 / 960.0;
    assert_eq!(EditGrid::auto(zoom, false), EditGrid::Sixteenth);
    assert_eq!(EditGrid::Auto.ticks(signature, false, zoom), Some(240.0));
    // Zoom in 4 times: a 1/32 step is 40 points.
    assert_eq!(EditGrid::auto(zoom * 4.0, false), EditGrid::ThirtySecond);
    // Triplets are smaller: at 80 points a 1/16T step is 13.3 points.
    assert_eq!(EditGrid::auto(zoom, true), EditGrid::Sixteenth);
    assert_eq!(EditGrid::auto(zoom * 0.8, true), EditGrid::Eighth);
    // Far out: a bar.
    assert_eq!(EditGrid::auto(0.0001, false), EditGrid::Bar);
    assert_eq!(
        EditGrid::Auto.label(EditGrid::Sixteenth, true),
        "Auto (1/16T)"
    );
}

#[test]
fn row_zoom_keeps_the_pitch_under_the_pointer() {
    let mut state = ClipEditorUi {
        pitch_scroll: 600.0,
        ..ClipEditorUi::default()
    };
    // The pointer is 100 points under the top: row (600 + 100) / 12.
    let place = (600.0 + 100.0) / state.row;
    state.set_row(24.0, 100.0, 128, 300.0);
    assert_eq!(state.row, 24.0);
    assert!(((state.pitch_scroll + 100.0) / state.row - place).abs() < 1e-3);
    state.set_row(100.0, 0.0, 128, 300.0);
    assert_eq!(state.row, MAX_ROW);
    state.set_row(1.0, 0.0, 128, 300.0);
    assert_eq!(state.row, MIN_ROW);
}

#[test]
fn start_drag_keeps_the_note_end() {
    let drag = NoteDrag {
        kind: NoteDragKind::Start,
        origin: Place::default(),
        ticks: 240.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], drag, 3_840.0);
    assert_eq!(moved[0], note(720.0, 240.0, 60));
    let far = NoteDrag {
        ticks: 2_000.0,
        ..drag
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], far, 3_840.0);
    assert_eq!(moved[0], note(959.0, 1.0, 60), "one tick stays");
    let early = NoteDrag {
        ticks: -2_000.0,
        ..drag
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], early, 3_840.0);
    assert_eq!(moved[0], note(0.0, 960.0, 60), "the start stops at 0");
}

#[test]
fn shift_drag_keeps_one_axis() {
    let grid = Grid {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0)),
        axis: TimeAxis {
            left: 0.0,
            scroll: 0.0,
            points_per_tick: 0.1,
        },
        pitch_scroll: 600.0,
        rows: Rows::new(|_| true),
        row: DEFAULT_ROW,
    };
    let drag = NoteDrag {
        kind: NoteDragKind::Move,
        origin: Place {
            tick: 1000.0,
            y: 700.0,
        },
        ticks: 0.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    // 48 points right (480 ticks) and 30 points down (about 2 rows).
    let pointer = Pos2::new(148.0, 130.0);
    let free = drag_change(drag, pointer, &grid, Some(240.0), false);
    assert_eq!(free.ticks, 480.0);
    assert!(free.pitch < 0);
    let locked = drag_change(drag, pointer, &grid, Some(240.0), true);
    assert_eq!((locked.ticks, locked.pitch), (480.0, 0));
    let down = drag_change(drag, Pos2::new(110.0, 160.0), &grid, Some(240.0), true);
    assert_eq!(down.ticks, 0.0, "the larger move is vertical");
    assert!(down.pitch < 0);
}

#[test]
fn line_drag_sets_values_along_the_line() {
    let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(400.0, 127.0));
    let axis = TimeAxis {
        left: 0.0,
        scroll: 0.0,
        points_per_tick: 0.1,
    };
    let notes = [
        note(0.0, 10.0, 60),
        note(1_000.0, 10.0, 60),
        note(2_000.0, 10.0, 60),
        note(3_000.0, 10.0, 60),
    ];
    // From x 0 at value 27 up to x 200 at value 127: a crescendo.
    let from = Pos2::new(0.0, 100.0);
    let to = Pos2::new(200.0, 0.0);
    let (targets, changed) = line_notes(
        &notes,
        &[],
        false,
        &axis,
        (from, to),
        lane,
        NoteValue::Velocity,
    );
    assert_eq!(targets.len(), 3, "the note at x 300 is not under the line");
    let velocities: Vec<u8> = changed.iter().map(|n| n.velocity).collect();
    assert_eq!(velocities, [27, 77, 127]);
    // With the selection only, one note changes.
    let (targets, changed) = line_notes(
        &notes,
        &notes[1..2],
        true,
        &axis,
        (from, to),
        lane,
        NoteValue::Chance,
    );
    assert_eq!(targets, [notes[1]]);
    assert_eq!(changed[0].chance, 61, "chance goes up to 100");
}

#[test]
fn velocity_drag_changes_velocity_in_range() {
    let drag = NoteDrag {
        kind: NoteDragKind::Velocity,
        origin: Place::default(),
        ticks: 0.0,
        pitch: 0,
        velocity: 40,
        copy: false,
    };
    let moved = moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0);
    assert_eq!(moved[0].velocity, 127);
    assert_eq!(moved[0].start, 0.0);
}

#[test]
fn views_are_kept_for_each_clip() {
    let mut state = ClipEditorUi::default();
    let first = ClipRef::Slot(TrackId(1), 0);
    state.zoom = 33.0;
    state.scroll = 960.0;
    state.remember_view(first);
    state.zoom = 80.0;
    assert!(state.restore_view(first));
    assert_eq!((state.zoom, state.scroll), (33.0, 960.0));
    for scene in 1..=MAX_VIEWS {
        state.remember_view(ClipRef::Slot(TrackId(1), scene));
    }
    assert_eq!(state.views.len(), MAX_VIEWS);
    assert!(!state.restore_view(first), "the oldest view goes away");
}

#[test]
fn paste_after_the_clip_end_makes_no_edit() {
    // D39: an empty paste made an undo step that changed nothing.
    let midi = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 10.0, 62)],
        insert: 2_000.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    assert!(actions.is_empty(), "{actions:?}");
    state.selection = vec![note(900.0, 50.0, 60)];
    duplicate_selection(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        TimeSignature::default(),
        &mut actions,
    );
    assert!(actions.is_empty(), "{actions:?}");
}

#[test]
fn a_pasted_note_over_the_end_is_selected_as_stored() {
    // D42: the selection kept the long note, the clip stored a short one.
    let midi = MidiClip::new(Vec::new(), 1_000.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 200.0, 62)],
        insert: 900.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    let Some(Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))) = actions.pop() else {
        panic!("no paste");
    };
    let stored = midi.with_notes(notes);
    assert_eq!(stored.notes(), state.selection);
    // Delete finds the note.
    delete_selection(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &stored,
        &mut actions,
    );
    let Some(Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))) = actions.pop() else {
        panic!("no delete");
    };
    assert!(notes.is_empty());
}

#[test]
fn paste_moves_the_insert_position() {
    // D42: a second paste put the notes on top of the first ones.
    let midi = MidiClip::new(Vec::new(), 3_840.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 240.0, 60), note(480.0, 240.0, 62)],
        insert: 960.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    assert_eq!(state.insert, 960.0 + 720.0);
}

#[test]
fn bars_and_beats_parse() {
    assert_eq!(parse_bars_beats("2", 4.0), Some(8.0));
    assert_eq!(parse_bars_beats("1.3", 4.0), Some(7.0));
    assert_eq!(parse_bars_beats("0.2", 4.0), Some(2.0));
    assert_eq!(parse_bars_beats("0.0", 4.0), None);
    assert_eq!(parse_bars_beats("x", 4.0), None);
}

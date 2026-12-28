use super::*;
use sounder_core::time::TempoTimeline;

use crate::gui::clip_editor::meter::Meter;

#[test]
fn a_grid_cell_starts_at_or_before_the_tick() {
    let state = ClipEditorUi {
        snap: SnapGrid {
            grid: EditGrid::Sixteenth,
            ..SnapGrid::default()
        },
        ..Default::default()
    };
    let signature = TimeSignature::default();
    assert_eq!(state.cell_start(479.0, signature), 240.0);
    assert_eq!(state.cell_start(480.0, signature), 480.0);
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
        snap: SnapGrid {
            grid: EditGrid::Bar,
            meter: Meter::of(&timeline, 1_920.0, 7_680.0),
            ..SnapGrid::default()
        },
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
        snap: SnapGrid {
            grid: EditGrid::Bar,
            ..SnapGrid::default()
        },
        ..ClipEditorUi::default()
    };
    assert_eq!(slot.snapped(4_500.0, signature), 3_840.0);
}

#[test]
fn snap_follows_grid_and_switch() {
    let mut state = ClipEditorUi::default();
    let signature = TimeSignature::default();
    assert_eq!(state.snapped(130.0, signature), 240.0);
    state.snap.on = false;
    assert_eq!(state.snapped(130.4, signature), 130.0);
    state.snap.grid = EditGrid::Off;
    assert_eq!(state.new_length(signature), 240.0);
    state.new_note.length = Some(960.0);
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

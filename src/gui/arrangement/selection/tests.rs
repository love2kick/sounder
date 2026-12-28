use super::*;

#[test]
fn paste_goes_to_the_insert_position_and_moves_it() {
    let mut state = ArrangementUi::default();
    // Without a click the paste uses the play position.
    assert_eq!(state.selection.paste_position(0.0), 0.0);
    // A click on a clip from 0 to 1920 puts the insert position at its end.
    state.selection.insert = Some(1920.0);
    assert_eq!(state.selection.paste_position(0.0), 1920.0);
    // The pasted clips are selected, and the next paste goes after them.
    state.select_pasted(&[
        (TrackId(1), ClipId(7), 1920.0, 3840.0),
        (TrackId(2), ClipId(8), 1920.0, 5760.0),
    ]);
    assert_eq!(state.selection.clip, Some(ClipId(7)));
    assert_eq!(state.selection.extra, [ClipId(8)]);
    assert_eq!(state.selection.paste_position(0.0), 5760.0);
}

/// Give a controller with three MIDI tracks and an arrangement state
/// with rows of 50 points from the top 100, and one clip per bar on
/// the first track.
fn three_rows() -> (Controller, ArrangementUi, Vec<TrackId>, Vec<ClipId>) {
    use crate::controller::{NewTrack, offline_controller};
    let mut controller = offline_controller();
    let tracks: Vec<TrackId> = (0..3)
        .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let clips: Vec<ClipId> = (0..3)
        .map(|bar| {
            controller
                .insert_timeline_midi_clip(tracks[0], f64::from(bar) * 1_920.0, 960.0)
                .unwrap()
        })
        .collect();
    let rows = tracks
        .iter()
        .enumerate()
        .map(|(row, id)| {
            let top = 100.0 + 50.0 * row as f32;
            (*id, Rect::from_x_y_ranges(0.0..=1_000.0, top..=top + 50.0))
        })
        .collect();
    let mut state = ArrangementUi::default();
    state.view.timeline = Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1_000.0, 250.0));
    state.rows.tracks = rows;
    (controller, state, tracks, clips)
}

#[test]
fn row_drag_selects_one_track_or_more_with_shift() {
    let (controller, state, tracks, _) = three_rows();
    let drag = RowDrag {
        row: 0,
        tick: 1_920.0,
        at: 1_920.0,
        y: 20.0,
        band: false,
    };
    // A drag to the third row without Shift keeps the first track.
    let range = drag_range(&controller, &state, drag, 220.0, 960.0, false).unwrap();
    assert_eq!(range.tracks, [tracks[0]]);
    assert_eq!(
        (range.start, range.end),
        (960.0, 1_920.0),
        "the ends are sorted"
    );
    let range = drag_range(&controller, &state, drag, 220.0, 3_840.0, true).unwrap();
    assert_eq!(range.tracks, tracks);
    assert!(drag_range(&controller, &state, drag, 120.0, 1_920.0, false).is_none());
}

#[test]
fn shift_click_selects_the_clips_between_on_one_track() {
    let (controller, _, tracks, clips) = three_rows();
    let track = controller.project().track(tracks[0]).unwrap();
    assert_eq!(clips_between(track, clips[2], clips[0]).unwrap(), clips);
    assert_eq!(
        clips_between(track, clips[1], clips[2]).unwrap(),
        [clips[1], clips[2]]
    );
    let other = controller.project().track(tracks[1]).unwrap();
    assert!(clips_between(other, clips[0], clips[1]).is_none());
}

#[test]
fn ctrl_click_and_a_drag_keep_the_other_clips() {
    let [a, b, c] = [ClipId(1), ClipId(2), ClipId(3)];
    let mut selection = Selection::default();
    selection.select(&[a]);
    selection.toggle(b);
    selection.toggle(c);
    assert_eq!(selection.clips(), [a, b, c]);
    // The last clip takes the place of a removed main clip.
    selection.toggle(a);
    assert_eq!(selection.clips(), [c, b]);
    selection.select_for_drag(b);
    assert_eq!(selection.clips(), [b, c]);
    selection.select_for_drag(a);
    assert_eq!(selection.clips(), [a]);
    selection.clear();
    assert!(selection.clips().is_empty());
}

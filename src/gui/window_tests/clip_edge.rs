//! Window tests of the right edge of a clip in the Arrangement view (phase 202):
//! a MIDI clip gets empty room, a loop repeats, an audio clip stops at its file.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_model::{ClipModel, ClipParams, ClipSource, MidiArrangementClip, TimelineContent};

use egui::Stroke;

use super::edge_scroll::{hold, release};
use super::*;
use crate::gui::theme::Palette;

type Window = Harness<'static, SounderApp>;

const BAR: f64 = 3840.0;

/// The MIDI content of a timeline clip.
fn midi(harness: &Window, id: ClipId) -> MidiArrangementClip {
    match &controller(harness).project().clip(id).unwrap().1.content {
        TimelineContent::Midi(midi) => midi.clone(),
        TimelineContent::Audio(_) => panic!("a MIDI clip"),
    }
}

/// The right edge of the frame that the drag draws.
fn preview_end(harness: &Window) -> f32 {
    let selected = Palette::of_ctx(&harness.ctx).selected;
    let timeline = harness.state().arrangement.view.timeline;
    let shapes = harness.output().shapes.iter();
    let mut frames = shapes.filter_map(|clipped| match &clipped.shape {
        egui::epaint::Shape::Rect(rect)
            if rect.stroke == Stroke::new(2.0, selected) && timeline.contains(rect.rect.min) =>
        {
            Some(rect.rect.right())
        }
        _ => None,
    });
    frames.next_back().expect("the drag draws the clip")
}

/// Drag the right edge of the clip to `end` ticks. The frame during the drag must
/// have the same end as the clip after the drop.
fn drag_edge(harness: &mut Window, id: ClipId, end: f64) {
    let edge = timeline_clip(harness, id).right_center() - Vec2::new(2.0, 0.0);
    let (track, clip) = controller(harness).project().clip(id).unwrap();
    let old = clip.end(controller(harness).settings().tempo);
    let place = |h: &Window, tick| {
        let state = &h.state().arrangement;
        state.timeline_rect(track, 0.0, tick).unwrap().right()
    };
    let to = edge + Vec2::new(place(harness, end) - place(harness, old), 0.0);
    hold(harness, edge, to, Modifiers::NONE, 2);
    let preview = preview_end(harness);
    release(harness, to);
    let result = timeline_clip(harness, id).right();
    assert!((preview - result).abs() < 0.5, "{preview} {result}");
}

fn first_clip(harness: &Window, track: TrackId) -> ClipId {
    controller(harness).project().track(track).unwrap().clips[0].id
}

/// RR-6: longer, shorter and longer again, on the grid. The notes stay, the
/// piano roll shows the room, and each drag is one undo step.
#[test]
fn a_drag_of_the_right_edge_makes_a_midi_clip_longer() {
    let (mut harness, [track, _]) = midi_window();
    let id = first_clip(&harness, track);
    let notes = midi(&harness, id).clip.notes().to_vec();
    let depth = controller(&harness).history_depth();
    // Near bar 4: the edge goes to the grid.
    drag_edge(&mut harness, id, 3.0 * BAR + 20.0);
    let long = midi(&harness, id);
    assert_eq!((long.length, long.clip.length()), (3.0 * BAR, 3.0 * BAR));
    assert_eq!(long.clip.notes(), notes);
    assert_eq!(controller(&harness).history_depth(), depth + 1);

    // The user writes a note in the new room.
    harness.state_mut().editor.open(ClipRef::Timeline(id));
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 4);
    let at = harness.state().editor.note_point(2.0 * BAR, 60);
    assert!(harness.state().editor.notes_rect.unwrap().contains(at));
    drag(
        &mut harness,
        at + Vec2::new(2.0, 0.0),
        at + Vec2::new(30.0, 0.0),
    );
    assert_eq!(midi(&harness, id).clip.notes().len(), 2);

    // A shorter clip hides the note, and a longer one shows it again.
    drag_edge(&mut harness, id, BAR);
    assert_eq!(midi(&harness, id).length, BAR);
    assert_eq!(midi(&harness, id).clip.notes().len(), 2);
    drag_edge(&mut harness, id, 4.0 * BAR);
    let last = midi(&harness, id);
    assert_eq!((last.length, last.clip.notes().len()), (4.0 * BAR, 2));

    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(midi(&harness, id).length, BAR);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(midi(&harness, id).length, 3.0 * BAR);
}

/// RR-6: a loop repeats its content, and an audio clip stops at the end of its file.
#[test]
fn a_loop_repeats_and_an_audio_clip_stops_at_its_file() {
    let (mut harness, [track, _]) = midi_window();
    let id = first_clip(&harness, track);
    let live = controller_mut(&mut harness);
    live.set_clip_loop(id, Some(BAR)).unwrap();
    // Two seconds at 48 kHz: one bar at 120 BPM.
    let buffer = AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
    let audio = live.add_audio_clip_for_test(ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams::full(96_000, 0.0, 48_000.0),
    });
    live.set_tempo(120.0);
    frames(&mut harness, 3);

    drag_edge(&mut harness, id, 3.0 * BAR);
    let looped = midi(&harness, id);
    assert_eq!((looped.length, looped.clip.length()), (3.0 * BAR, BAR));

    for end in [3.0 * BAR, 0.5 * BAR] {
        drag_edge(&mut harness, audio, end);
        let live = controller(&harness);
        let clip = live.project().clip(audio).unwrap().1;
        assert_eq!(clip.end(120.0), end.min(BAR));
    }
}

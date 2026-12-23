//! Window tests of phase 148: the pads of a drum track light for each clip
//! that plays, and they show which clips use them.

use super::cells::cells_window;
use super::space::step_window;
use super::*;
use crate::controller::PadUse;
use sounder_dsp::drums::PADS;
use sounder_engine::{LaneStatus, Source};
use sounder_model::Note;

const BAR: f64 = 3840.0;

/// Give one short note for each pad, one on each beat.
fn hits(harness: &Harness<'static, SounderApp>, track: TrackId, pads: &[usize]) -> Vec<Note> {
    let notes = controller(harness).pad_notes(track).unwrap();
    let hit = |(beat, &pad): (usize, &usize)| Note::new(beat as f64 * 960.0, 120.0, notes[pad], 90);
    pads.iter().enumerate().map(hit).collect()
}

/// A drum track with the clip "Main" (pads 1 and 2) and the clip "Verse beat"
/// (pads 1 and 3) in the grid and a clip in the arrangement (pad 6). "Main"
/// is open in the clip editor. The window has the interface size `zoom`.
fn beat_window(zoom: f32) -> (Harness<'static, SounderApp>, TrackId, [ClipRef; 3]) {
    let (mut harness, [track, ..]) = cells_window();
    let live = controller_mut(&mut harness);
    for scene in 0..2 {
        live.add_scene("line");
        live.insert_midi_clip(track, scene, Some(1)).unwrap();
    }
    let song = live.insert_timeline_midi_clip(track, 0.0, BAR).unwrap();
    let clips = [
        ClipRef::Slot(track, 0),
        ClipRef::Slot(track, 1),
        ClipRef::Timeline(song),
    ];
    for (clip, name, pads) in [
        (clips[0], "Main", &[0, 1][..]),
        (clips[1], "Verse beat", &[0, 2]),
        (clips[2], "Song beat", &[5]),
    ] {
        let notes = hits(&harness, track, pads);
        let live = controller_mut(&mut harness);
        live.set_notes(clip, notes, "Notes").unwrap();
        live.rename_clip(clip, name).unwrap();
    }
    harness.state_mut().update_settings(|s| s.zoom = zoom);
    harness.state_mut().editor.open(clips[0]);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 4);
    (harness, track, clips)
}

/// Act as the engine: the grid plays line `scene` of the track.
fn play_line(harness: &mut Harness<'static, SounderApp>, track: TrackId, scene: usize) {
    let live = controller_mut(harness);
    let lane = LaneStatus {
        playing: Some(scene),
        ..LaneStatus::default()
    };
    live.report_lane_for_tests(track, lane);
    live.report_source_for_tests(Source::Grid, true, 0.0);
    frames(harness, 2);
}

/// Give the rectangles with the color of a light.
fn lit_rects(harness: &Harness<'static, SounderApp>) -> Vec<Rect> {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Rect(rect) if rect.fill == drums::LIT_COLOR => Some(rect.rect),
            _ => None,
        })
        .collect()
}

/// Act as the engine: the pads hit until the window shows the light. A light
/// is shorter than a slow frame of a test. Give the lit rectangles.
fn hit(harness: &mut Harness<'static, SounderApp>, track: TrackId, pads: u16) -> Vec<Rect> {
    wait_for(harness, "no light", |harness| lit_rects(harness).is_empty());
    wait_for(harness, "the light", |harness| {
        controller_mut(harness).report_pads(track, pads);
        frames(harness, 1);
        !lit_rects(harness).is_empty()
    });
    lit_rects(harness)
}

fn pad(harness: &Harness<'static, SounderApp>, track: TrackId, pad: usize) -> Rect {
    drums::pad_rect(&harness.ctx, track, pad).expect("the pads show")
}

/// D-2: with "Main" open, "Verse beat" plays: its pads light in the step view,
/// in the row names, in the piano roll and in the device panel. A hit of
/// another track lights nothing.
#[test]
fn the_pads_light_for_a_clip_that_is_not_open() {
    let (mut harness, track, _) = beat_window(1.0);
    play_line(&mut harness, track, 1);
    let lit = hit(&mut harness, track, 0b100);
    let row = texts_in(&harness, harness.state().layout_rects.1)
        .into_iter()
        .filter(|(text, _)| text.starts_with("3 ") && !text.contains('\n'))
        .map(|(_, rect)| rect)
        .next()
        .expect("the row name of pad 3");
    assert_eq!(lit.len(), 2, "the pad and its row name: {lit:?}");
    assert!(lit.contains(&pad(&harness, track, 2)));
    assert!(lit.iter().any(|rect| rect.contains(row.center())));

    // A drum machine lights only for its own hits.
    wait_for(&mut harness, "no light", |h| lit_rects(h).is_empty());
    controller_mut(&mut harness).report_pads(TrackId(track.0 + 1), 0b1);
    frames(&mut harness, 1);
    assert_eq!(lit_rects(&harness), []);

    click_exact(&mut harness, "Piano roll");
    frames(&mut harness, 3);
    let lit = hit(&mut harness, track, 0b100);
    assert_eq!(lit.len(), 1, "one key: {lit:?}");
    let names = texts_in(&harness, lit[0].shrink(2.0));
    assert!(names.iter().any(|(t, _)| t.starts_with("3 ")), "{names:?}");

    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 3);
    let lit = hit(&mut harness, track, 0b1001);
    assert_eq!(lit, [0, 3].map(|index| pad(&harness, track, index)));
}

/// D-2: a hit while the transport stops asks for the frame that ends its
/// light. Then the window asks for no more fast frames.
#[test]
fn a_light_ends_without_the_transport() {
    let (mut harness, track, _) = beat_window(1.0);
    let delay = |harness: &Harness<'static, SounderApp>| {
        let output = &harness.output().viewport_output[&egui::ViewportId::ROOT];
        output.repaint_delay
    };
    hit(&mut harness, track, 0b1);
    let light = std::time::Duration::from_millis(80);
    assert!(delay(&harness) <= light, "{:?}", delay(&harness));
    wait_for(&mut harness, "a quiet window", |h| delay(h) > light);
    assert_eq!(lit_rects(&harness), []);
}

/// D-2, D-4: the editor names the track with its drum machine. While another
/// clip of the track plays, one line names it, no control moves, and a click
/// opens it.
#[test]
fn the_editor_names_the_drum_machine_and_the_clip_that_plays() {
    for zoom in [1.0, 1.25] {
        let (mut harness, track, clips) = beat_window(zoom);
        let panel = harness.state().layout_rects.1;
        let owner = format!("{track} ");
        let texts = texts_in(&harness, panel);
        assert!(
            (texts.iter()).any(|(t, _)| t.starts_with(&owner) && t.contains("· Drum machine")),
            "{texts:?}"
        );
        assert!(!shows_text(&harness, "Playing:"));
        let before = control_rects(&harness, panel);
        play_line(&mut harness, track, 0);
        assert!(!shows_text(&harness, "Playing:"), "the open clip plays");

        play_line(&mut harness, track, 1);
        let line = rects_of(&harness, "Playing: Verse beat · scene 2")[0];
        assert!(panel.contains_rect(line));
        let mut after = control_rects(&harness, panel);
        after.retain(|(name, _)| !name.contains("Playing:"));
        assert_eq!(before, after, "no control moves");
        click_at(&mut harness, line.center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(harness.state().editor.clip(), Some(clips[1]));
        assert!(!shows_text(&harness, "Playing:"));
    }
}

/// Give the marks of the clips on the pads.
fn marks(harness: &Harness<'static, SounderApp>, track: TrackId) -> [PadUse; PADS] {
    std::array::from_fn(|index| {
        let rect = pad(harness, track, index);
        let mut found = PadUse::None;
        for clipped in &harness.output().shapes {
            if let egui::epaint::Shape::Circle(circle) = &clipped.shape
                && rect.contains_rect(circle.visual_bounding_rect())
            {
                found = if circle.fill == Color32::TRANSPARENT {
                    PadUse::Other
                } else {
                    PadUse::Open
                };
            }
        }
        found
    })
}

fn uses(open: &[usize], other: &[usize]) -> [PadUse; PADS] {
    std::array::from_fn(|pad| {
        if open.contains(&pad) {
            PadUse::Open
        } else if other.contains(&pad) {
            PadUse::Other
        } else {
            PadUse::None
        }
    })
}

/// D-3: a dot marks the pads of the open clip, a ring the pads that only the
/// other clips use, in the grid and in the arrangement. The marks follow the
/// open clip and an edit.
#[test]
fn the_pads_show_which_clips_use_them() {
    for zoom in [1.0, 1.25] {
        let (mut harness, track, clips) = beat_window(zoom);
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            assert_eq!(marks(&harness, track), uses(&[0, 1], &[2, 5]), "{theme:?}");
        }
        harness.state_mut().editor.open(clips[2]);
        frames(&mut harness, 3);
        assert_eq!(marks(&harness, track), uses(&[5], &[0, 1, 2]));

        let notes = hits(&harness, track, &[5, 9]);
        let live = controller_mut(&mut harness);
        live.set_notes(clips[2], notes, "Notes").unwrap();
        frames(&mut harness, 3);
        assert_eq!(marks(&harness, track), uses(&[5, 9], &[0, 1, 2]));

        harness
            .state_mut()
            .devices
            .show_channel(ChannelTarget::Track(track));
        harness.state_mut().show_detail(DetailTab::Devices);
        frames(&mut harness, 3);
        assert_eq!(marks(&harness, track), uses(&[5, 9], &[0, 1, 2]));
    }
}

/// D-3: a track without other clips has only dots.
#[test]
fn one_clip_gives_only_dots() {
    let (harness, _, track) = step_window();
    assert_eq!(marks(&harness, track), uses(&[0, 1, 2], &[]));
}

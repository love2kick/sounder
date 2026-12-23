//! Window tests of phase 136: the lanes of the step view, the bounce of a
//! time range and the track presets.

use super::space::{double_click, step_grid, step_window};
use super::*;
use crate::controller::InstrumentChoice;
use sounder_core::midi::{NoteOffsets, OffsetKind};

/// Give the lane rectangle of the step view: the band under the step grid.
fn lane_rect(harness: &Harness<'static, SounderApp>) -> Rect {
    let (left, width, _) = step_grid(harness, 0, "1 ");
    let texts = texts_in(harness, harness.state().layout_rects.0);
    let name = texts.iter().find(|(t, _)| t.starts_with("1 · ")).unwrap().1;
    let bottom = name.bottom() + 2.0;
    Rect::from_min_max(
        Pos2::new(left, bottom - 56.0),
        Pos2::new(left + 32.0 * width, bottom),
    )
}

/// Select `name` in the menu of the lane.
fn select_lane(harness: &mut Harness<'static, SounderApp>, name: &str) {
    let lane = lane_rect(harness);
    let row = lane.top()..=lane.top() + 24.0;
    let texts = texts_in(harness, harness.state().layout_rects.0);
    let current = texts
        .iter()
        .find(|(t, r)| {
            ["Velocity", "Pitch", "Pan", "Decay"].contains(&t.as_str())
                && row.contains(&r.center().y)
                && r.left() < lane.left()
        })
        .unwrap()
        .1;
    click_at(harness, current.center(), Modifiers::NONE);
    frames(harness, 2);
    let mut items = rects_of(harness, name);
    items.retain(|r| (r.center() - current.center()).length() > 2.0);
    items.sort_by(|a, b| {
        let near = |r: &Rect| (r.center() - current.center()).length();
        near(a).total_cmp(&near(b))
    });
    click_at(harness, items[0].center(), Modifiers::NONE);
    frames(harness, 2);
}

/// Give the offsets of the notes of pad 1 by step.
fn offsets(
    harness: &Harness<'static, SounderApp>,
    clip: ClipRef,
    track: TrackId,
) -> Vec<(usize, NoteOffsets)> {
    let live = controller(harness);
    let pitch = live.pad_notes(track).unwrap()[0];
    let midi = live.midi_clip(clip).unwrap().1;
    let kick = midi.notes().iter().filter(|n| n.pitch == pitch);
    kick.map(|n| ((n.start / 240.0).round() as usize, n.offsets))
        .collect()
}

/// B9: the lane menu selects the pitch, the pan or the decay. A drag sets a
/// line of values, a double-click resets one step, an undo brings them back.
#[test]
fn the_step_lane_sets_pitch_pan_and_decay() {
    let (mut harness, clip, track) = step_window();
    for (kind, theme) in [
        (OffsetKind::Pitch, Theme::Light),
        (OffsetKind::Pan, Theme::HighContrast),
        (OffsetKind::Decay, Theme::Dark),
    ] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let before = lane_rect(&harness);
        select_lane(&mut harness, kind.name());
        assert_eq!(lane_rect(&harness), before, "the lane keeps its place");
        let width = before.width() / 32.0;
        let at = |step: f32, y: f32| Pos2::new(before.left() + (step + 0.5) * width, y);
        // From the top at step 1 to the bottom at step 13: only the steps with a note change.
        drag(
            &mut harness,
            at(0.0, before.top() + 0.5),
            // The pointer can leave the lane: the value stays at the limit.
            at(12.0, before.bottom() + 3.0),
        );
        frames(&mut harness, 2);
        let values = |h: &Harness<'static, SounderApp>| -> Vec<i8> {
            let steps = offsets(h, clip, track);
            steps[..5].iter().map(|(_, o)| o.get(kind)).collect()
        };
        let set = values(&harness);
        assert!(set[0] >= kind.max() - 2, "{kind:?}: {set:?}");
        assert!(set[3] <= 2 - kind.max(), "{kind:?}: {set:?}");
        assert!(set.windows(2).take(3).all(|w| w[1] < w[0]), "{set:?}");
        assert_eq!(set[4], 0, "the step after the drag");
        double_click(&mut harness, at(12.0, before.top() + 5.0));
        frames(&mut harness, 2);
        assert_eq!(values(&harness)[3], 0, "{kind:?}: the reset");
        assert_eq!(values(&harness)[0], set[0], "the other steps stay");
        assert_eq!(
            overlaps(&texts_in(&harness, harness.state().layout_rects.0)),
            []
        );
    }
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 5);
    let lane = lane_rect(&harness);
    assert!(
        harness
            .state()
            .layout_rects
            .0
            .contains_rect(lane.with_max_x(lane.left() + 10.0))
    );
    harness.ctx.set_zoom_factor(1.0);
    // Undo to the notes without changes.
    while offsets(&harness, clip, track)
        .iter()
        .any(|(_, o)| !o.is_default())
    {
        controller_mut(&mut harness).undo().unwrap();
    }
}

/// Click with the right button.
fn right_click(harness: &mut Harness<'static, SounderApp>, at: Pos2) {
    play(
        harness,
        ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
}

/// B8: a drag over the rows selects a time, and the menu of a clip in it
/// bounces the time in place. The menu says what happens. One undo brings the
/// MIDI clip back.
#[test]
fn the_clip_menu_bounces_the_time_selection() {
    let (mut harness, [a, b]) = midi_window();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    controller_mut(&mut harness)
        .set_instrument(a, Some(synth))
        .unwrap();
    frames(&mut harness, 2);
    let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
    let rect = timeline_clip(&harness, clip);
    // From the free place after the clip back to its middle.
    let from = Pos2::new(rect.right() + rect.width() * 0.5, rect.center().y);
    drag(&mut harness, from, rect.center());
    frames(&mut harness, 2);
    right_click(
        &mut harness,
        rect.center() + egui::vec2(rect.width() * 0.2, 6.0),
    );
    click_label(&mut harness, "Bounce to audio");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "The new track is muted"));
    assert!(shows_text(&harness, "The clips in the range go away"));
    click_exact(&mut harness, "In place");
    wait_renders(&mut harness);
    let project = controller(&harness).project();
    assert_eq!(project.tracks().len(), 3);
    let source = &project.tracks()[0];
    let audio = &project.tracks()[1];
    assert_eq!(source.id, a);
    assert!(source.clips[0].end(120.0) < 3_840.0, "the range is free");
    assert!(!audio.is_midi() && audio.clips.len() == 1 && audio.devices.is_empty());
    assert_eq!(audio.clips[0].start(), source.clips[0].end(120.0));
    assert_eq!(project.track(b).unwrap().clips.len(), 1, "not selected");
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let project = controller(&harness).project();
    assert_eq!(project.tracks().len(), 2);
    assert_eq!(project.tracks()[0].clips[0].end(120.0), 3_840.0);
}

/// B5: the track menu saves the track as a preset, the browser shows it under
/// Tracks, a double-click adds it, and its menu makes it the default for new
/// MIDI tracks and takes this back.
#[test]
fn a_track_becomes_a_preset_and_the_default_midi_track() {
    let (mut harness, [a, _]) = midi_window();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let live = controller_mut(&mut harness);
    live.set_instrument(a, Some(drums)).unwrap();
    live.rename_track(a, "Zebra kit").unwrap();
    frames(&mut harness, 2);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let header = texts_in(&harness, all)
        .into_iter()
        .find(|(text, _)| *text == format!("{a} Zebra kit"))
        .expect("the header shows the track name");
    right_click(&mut harness, header.1.center());
    click_label(&mut harness, "Save track as preset");
    frames(&mut harness, 2);
    assert!(shows_text(&harness, &format!("Save track {a} as a preset")));
    click_exact(&mut harness, "OK");
    frames(&mut harness, 2);
    find_in_browser(&mut harness, "Zebra kit");
    // The scan of the preset folders runs on its own thread. The list has the
    // factory tracks before the scan ends: wait for the row of the new preset.
    let preset_row = |h: &Harness<'static, SounderApp>| {
        let browser = h.state().browser.rect().expect("the browser shows");
        rects_of(h, "Zebra kit")
            .into_iter()
            .find(|row| browser.contains_rect(*row))
    };
    wait_for(&mut harness, "the new track preset", |h| {
        preset_row(h).is_some()
    });
    let row = |h: &Harness<'static, SounderApp>| preset_row(h).unwrap().center();
    let at = row(&harness);
    double_click(&mut harness, at);
    frames(&mut harness, 2);
    let kinds = |h: &Harness<'static, SounderApp>| -> Vec<Option<InstrumentKind>> {
        let tracks = controller(h).project().tracks().iter();
        tracks
            .map(|t| t.instrument.as_ref().map(|i| i.kind))
            .collect()
    };
    assert_eq!(kinds(&harness).len(), 3);
    assert_eq!(kinds(&harness)[2], Some(InstrumentKind::Drums));

    let new_track = |h: &mut Harness<'static, SounderApp>| {
        press_key(h, Key::T, Modifiers::COMMAND | Modifiers::SHIFT);
        frames(h, 2);
        let tracks = controller(h).project().tracks();
        let newest = tracks.iter().max_by_key(|t| t.id.0).unwrap();
        newest.instrument.as_ref().unwrap().kind
    };
    let at = row(&harness);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Use as default MIDI track");
    frames(&mut harness, 2);
    assert!(
        harness
            .state()
            .settings
            .saved()
            .default_midi_track
            .is_some()
    );
    assert_eq!(new_track(&mut harness), InstrumentKind::Drums);
    let at = row(&harness);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Back to the factory default MIDI track");
    frames(&mut harness, 2);
    assert_eq!(harness.state().settings.saved().default_midi_track, None);
    assert_eq!(new_track(&mut harness), InstrumentKind::Synth2);
    let path = crate::presets::user_root().unwrap();
    std::fs::remove_file(path.join("tracks/Zebra kit.soundertrack")).unwrap();
}

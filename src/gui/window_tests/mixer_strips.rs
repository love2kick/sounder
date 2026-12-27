//! The mixer strips and the channel buttons of the views.

use super::*;

/// Phase 71: Ctrl+click on the S button of a track solos this track only.
#[test]
fn ctrl_click_on_solo_solos_one_track_only() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let tracks: Vec<TrackId> = controller(&harness)
        .project()
        .tracks()
        .iter()
        .take(3)
        .map(|t| t.id)
        .collect();
    let solo_button = |h: &Harness<'static, SounderApp>, track: TrackId| {
        let row = h
            .state()
            .arrangement
            .timeline_rect(track, 0.0, 1.0)
            .expect("the track shows");
        rects_of(h, "S")
            .into_iter()
            .find(|r| row.y_range().contains(r.center().y) && r.right() <= row.left())
            .expect("the track header has a solo button")
    };
    for track in &tracks[..2] {
        let button = solo_button(&harness, *track);
        click_at(&mut harness, button.center(), Modifiers::NONE);
    }
    let soloed = |h: &Harness<'static, SounderApp>| -> Vec<bool> {
        tracks
            .iter()
            .map(|t| controller(h).project().track(*t).unwrap().channel.solo)
            .collect()
    };
    assert_eq!(soloed(&harness), [true, true, false]);
    let button = solo_button(&harness, tracks[2]);
    click_at(&mut harness, button.center(), Modifiers::COMMAND);
    assert_eq!(soloed(&harness), [false, false, true]);
}

/// W-027: the strips of the mixer fit the view at the heights S and M of
/// the detail area: the faders are at least 120 points high and not cut.
#[test]
fn the_mixer_strips_fit_the_view_with_the_detail_area() {
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    for height in [240.0, crate::settings::DEFAULT_PANEL_HEIGHT] {
        let ctx = harness.ctx.clone();
        harness.state_mut().set_panel_height(&ctx, height);
        frames(&mut harness, 4);
        let (view, _) = harness.state().layout_rects;
        // The strips scroll to the right: only the top and the bottom must not cut them.
        let cut: Vec<String> = controls(&harness)
            .into_iter()
            .filter(|(_, _, rect)| view.x_range().contains(rect.center().x))
            .filter(|(_, _, rect)| {
                let inside = rect.intersect(view).height() > 1.0;
                inside && (rect.top() < view.top() - 1.0 || rect.bottom() > view.bottom() + 1.0)
            })
            .map(|(label, role, rect)| format!("{role:?} '{label}' at {rect:?}"))
            .collect();
        assert_eq!(cut, Vec::<String>::new(), "{height}");
        let faders: Vec<Rect> = controls(&harness)
            .into_iter()
            .filter(|(_, role, rect)| {
                *role == egui::Role::Slider && rect.height() > rect.width() * 3.0
            })
            .map(|(_, _, rect)| rect)
            .filter(|rect| view.intersects(*rect))
            .collect();
        assert!(!faders.is_empty(), "{height}: the faders show");
        for fader in faders {
            assert!(fader.height() >= 119.0, "{height}: {fader:?}");
            assert!(view.contains_rect(fader), "{height}: {fader:?} in {view:?}");
        }
    }
}

/// W-030: a mixer strip has no remove button. The track menu deletes the
/// track, and Ctrl+Z brings it back.
#[test]
fn the_mixer_strip_has_no_remove_button_and_the_menu_deletes() {
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 3);
    assert!(rects_of(&harness, "Remove").is_empty());
    let count = controller(&harness).project().tracks().len();
    let (view, _) = harness.state().layout_rects;
    let first = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", first.id, first.name);
    let strip = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the mixer shows the first strip");
    play(
        &mut harness,
        ui_driver::click_events(
            strip.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_label(&mut harness, "Delete the track");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().tracks().len(), count - 1);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().tracks().len(), count);
}

/// Give the button `label` in the Session header of `track`: in the column
/// of the track, above the first slot.
fn session_header_button(
    harness: &Harness<'static, SounderApp>,
    label: &str,
    track: TrackId,
) -> Rect {
    let slot = harness
        .state()
        .session
        .slot_rect((track, 0))
        .expect("the first slot shows");
    rects_of(harness, label)
        .into_iter()
        .find(|r| slot.x_range().contains(r.center().x) && r.bottom() <= slot.top())
        .unwrap_or_else(|| panic!("the Session header of {track} has {label}"))
}

/// U-3: S in a Session header solos the track, Ctrl+click on a second S
/// leaves one solo, M mutes the track.
#[test]
fn session_header_solo_ctrl_click_and_mute() {
    let mut harness = window();
    let tracks = first_two_tracks(&harness);
    let channel = |h: &Harness<'static, SounderApp>, track: TrackId| {
        controller(h).project().track(track).unwrap().channel
    };
    let solo = session_header_button(&harness, "S", tracks[0]);
    click_at(&mut harness, solo.center(), Modifiers::NONE);
    assert!(channel(&harness, tracks[0]).solo);
    let solo = session_header_button(&harness, "S", tracks[1]);
    click_at(&mut harness, solo.center(), Modifiers::COMMAND);
    assert!(!channel(&harness, tracks[0]).solo && channel(&harness, tracks[1]).solo);
    let mute = session_header_button(&harness, "M", tracks[0]);
    click_at(&mut harness, mute.center(), Modifiers::NONE);
    assert!(channel(&harness, tracks[0]).mute);
}

/// U-3: the M buttons of the Session, Arrangement and Mixer views give one hint.
#[test]
fn the_three_views_give_the_same_mute_hint() {
    let mut harness = window();
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        let area = harness.state().layout_rects.0;
        let mute = rects_of(&harness, "M")
            .into_iter()
            .find(|r| area.contains(r.center()))
            .unwrap_or_else(|| panic!("{view:?} has an M button"));
        play(
            &mut harness,
            VecDeque::from([vec![Event::PointerMoved(mute.center())]]),
        );
        frames(&mut harness, 2);
        assert_eq!(
            harness.state().info_text.as_deref(),
            Some(super::super::track_controls::MUTE_HINT),
            "{view:?}"
        );
    }
}

/// U-3: the mixer row shows a volume slider under each column and keeps the
/// column widths. A drag of the slider changes the volume of the track.
#[test]
fn the_mixer_row_keeps_the_columns_and_sets_the_volume() {
    let mut harness = short_panel_window();
    let tracks = first_two_tracks(&harness);
    let before = harness.state().session.slot_rect((tracks[1], 0)).unwrap();
    click_exact(&mut harness, "Mixer row");
    frames(&mut harness, 2);
    assert!(harness.state().session.mixer_row);
    assert_eq!(
        harness.state().session.slot_rect((tracks[1], 0)),
        Some(before)
    );
    let column = harness.state().session.slot_rect((tracks[0], 0)).unwrap();
    let area = harness.state().layout_rects.0;
    let volume = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(tracks[0])
            .unwrap()
            .channel
            .volume
    };
    let old = volume(&harness);
    let slider = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
        .map(|node| node.rect())
        .filter(|r| area.contains(r.center()) && r.top() > column.bottom())
        .find(|r| column.x_range().contains(r.center().x))
        .expect("a volume slider under the first column");
    let from = slider.center();
    play(
        &mut harness,
        ui_driver::drag_events(from, from - Vec2::new(30.0, 0.0), Modifiers::NONE),
    );
    frames(&mut harness, 2);
    assert!(volume(&harness) < old, "{old} → {}", volume(&harness));
}

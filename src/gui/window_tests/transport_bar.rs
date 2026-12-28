//! The transport row and the start marker.

use super::*;

/// W-030 step 5: with Follow on, a stop (a jump of the stopped play head)
/// scrolls the Arrangement view to the play head, and "Fit" shows bar 1.
#[test]
fn a_stop_with_follow_and_fit_show_the_start() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    harness.state_mut().arrangement.view.scroll = 200_000.0;
    // The play head stopped at 0 after it was somewhere else.
    harness.state_mut().arrangement.view.last_position = 50_000.0;
    frames(&mut harness, 2);
    assert!(
        harness.state().arrangement.view.scroll < 1.0,
        "the view follows the stop: {}",
        harness.state().arrangement.view.scroll
    );
    // "Fit" from a scrolled view (Follow is off after a zoom) shows bar 1.
    harness.state_mut().arrangement.view.scroll = 200_000.0;
    frames(&mut harness, 1);
    click_button(&mut harness, "Fit");
    frames(&mut harness, 2);
    assert_eq!(harness.state().arrangement.view.scroll, 0.0);
}

/// A1: a Play that the engine does not confirm shows "Wait" in the button of
/// the same size. A second Space cancels it.
#[test]
fn the_play_button_shows_that_it_waits_for_the_engine() {
    let mut harness = window();
    frames(&mut harness, 2);
    let button = rects_of(&harness, "▶ Play")[0];
    let (area, before) = below_the_menu(&harness);
    controller_mut(&mut harness).wait_for_output();
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert!(controller(&harness).wants_play());
    wait_for(&mut harness, "the wait of Play", |h| {
        !rects_of(h, "▶ Wait").is_empty()
    });
    assert_eq!(rects_of(&harness, "▶ Wait")[0], button);
    let names = |list: &[(String, Rect)]| list.iter().map(|(_, r)| *r).collect::<Vec<_>>();
    let after = control_rects(&harness, area);
    assert_eq!(names(&after), names(&before), "no control moves");
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!controller(&harness).wants_play());
    assert_eq!(rects_of(&harness, "▶ Play")[0], button);
}

/// A7: the transport controls stay on one row at 1400 points, also with the
/// automation mode, a long scale name and a long song.
#[test]
fn the_transport_is_one_row_at_1400_points() {
    let mut harness = window();
    let scale = sounder_model::ProjectScale {
        root: 1,
        scale: sounder_core::midi::Scale::Minor,
    };
    let live = controller_mut(&mut harness);
    live.set_project_scale(Some(scale));
    live.set_automation_write(true);
    frames(&mut harness, 3);
    let row = rects_of(&harness, "■ Stop")[0].center().y;
    for label in [
        "−3 %",
        "+3 %",
        "Key C#m",
        "Capture MIDI",
        "● Automation",
        "Touch",
    ] {
        let rect = *rects_of(&harness, label)
            .first()
            .unwrap_or_else(|| panic!("no {label}"));
        assert!(rect.y_range().contains(row), "{label}: {rect:?}");
        assert!(rect.right() < SIZE.x, "{label}: {rect:?}");
    }
    // The last clip of the demo ends at bar 20, at 120 BPM.
    let end = controller(&harness).project().arrangement_end(120.0) / 1_920.0;
    let text = format!("Time 0:00 of 0:{:02}", end as u32);
    assert!(!rects_of(&harness, &text).is_empty(), "no {text}");
}

/// A7: the frame rate of the info view shows only with its setting.
#[test]
fn the_frame_rate_shows_only_with_the_setting() {
    let mut harness = window();
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Window: "));
    let mut harness = window_with(|s| s.show_frame_times = true);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Window: "));
}

/// Put the play position at `tick` as a stop there does: the start marker stays.
fn stop_at(harness: &mut Harness<'static, SounderApp>, tick: f64) {
    let controller = controller_mut(harness);
    controller.locate(tick);
    controller.take_located();
    frames(harness, 1);
}

/// Give the start marker and the play position.
fn marker_and_position(harness: &Harness<'static, SounderApp>) -> (f64, f64) {
    (
        harness.state().arrangement.start_marker(),
        controller(harness).settings().position,
    )
}

/// A3: with the setting "Start marker" Space starts at the marker of the last click
/// or of the time selection, and Shift+click on "Play" goes on from the stop position.
#[test]
fn space_starts_at_the_marker_and_shift_click_continues() {
    let (mut harness, [a, _]) = midi_window();
    let marker = crate::settings::SpaceStart::Marker;
    harness
        .state_mut()
        .update_settings(move |s| s.space_starts_at = marker);
    let point = row_point(&harness, a, 2.0 * BAR);
    click_at(&mut harness, point, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 0.0));
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));

    stop_at(&mut harness, 5.0 * BAR);
    let play_button = rects_of(&harness, "▶ Play")[0].center();
    click_at(&mut harness, play_button, Modifiers::SHIFT);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 5.0 * BAR));
    click_exact(&mut harness, "▶ Play");
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));

    // The time selection, also after a drag to the left.
    let (from, to) = (
        row_point(&harness, a, 4.0 * BAR),
        row_point(&harness, a, 3.0 * BAR),
    );
    drag(&mut harness, from, to);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (3.0 * BAR, 3.0 * BAR));

    // A clip: the paste goes after it, the song starts with it. "Follow"
    // scrolled the view to the jumps.
    let (zoom, _, tracks) = harness.state().arrangement.view_place();
    harness
        .state_mut()
        .arrangement
        .set_view_place((zoom, 0.0, tracks));
    frames(&mut harness, 1);
    let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
    let rect = timeline_clip(&harness, clip);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));

    // The Session view does not show the marker: no jump.
    stop_at(&mut harness, 5.0 * BAR);
    harness.state_mut().view = View::Session;
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 5.0 * BAR));
    harness.state_mut().view = View::Mixer;
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));
}

/// A3: each jump of the song moves the marker: the ruler, "Go to bar 1", a
/// locator, a second stop and an agent. A recording from stop starts there.
#[test]
fn jumps_move_the_start_marker_and_a_recording_starts_there() {
    let (mut harness, [a, _]) = midi_window();
    let ruler = |h: &Harness<'static, SounderApp>, tick: f64| {
        let x = row_point(h, a, tick).x;
        Pos2::new(x, h.state().arrangement.view.timeline.top() - 4.0)
    };
    let at = ruler(&harness, 3.0 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (3.0 * BAR, 3.0 * BAR));
    press_key(&mut harness, Key::Home, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));
    controller_mut(&mut harness).add_locator(2.0 * BAR, "Drop");
    press_key(&mut harness, Key::ArrowRight, Modifiers::COMMAND);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));
    click_exact(&mut harness, "■ Stop");
    assert_eq!(marker_and_position(&harness).0, 0.0);
    controller_mut(&mut harness).locate_bar(5);
    frames(&mut harness, 1);
    assert_eq!(marker_and_position(&harness), (4.0 * BAR, 4.0 * BAR));

    stop_at(&mut harness, 6.0 * BAR);
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    assert_eq!(marker_and_position(&harness), (4.0 * BAR, 4.0 * BAR));
}

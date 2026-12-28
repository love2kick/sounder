//! Window tests of Space as a pause and of Shift+Space (phase 202).

use super::*;
use crate::gui::theme::Palette;
use crate::settings::SpaceStart;
use sounder_engine::Source;

type Window = Harness<'static, SounderApp>;

const BAR: f64 = 3840.0;

/// Act as the engine: the arrangement plays (or stops) at `tick`.
fn report(harness: &mut Window, playing: bool, tick: f64) {
    let live = controller_mut(harness);
    live.report_position_for_tests(tick);
    live.report_source_for_tests(Source::Arrangement, playing, tick);
    frames(harness, 1);
}

/// Press Space (with Shift for `shift`) and give the transport commands.
fn space(harness: &mut Window, shift: bool) -> Vec<String> {
    controller_mut(harness).sent.clear();
    let modifiers = if shift {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    press_key(harness, Key::Space, modifiers);
    let mut sent = std::mem::take(&mut controller_mut(harness).sent);
    sent.retain(|text| {
        ["Play", "Stop", "Locate"]
            .iter()
            .any(|c| text.starts_with(c))
    });
    sent
}

/// Tell if the ruler shows the start marker "▶".
fn mark_shows(harness: &Window) -> bool {
    let color = Palette::of_ctx(&harness.ctx).playhead;
    let timeline = harness.state().arrangement.view.timeline;
    // The view tabs have a mark with the same color.
    let ruler = Rect::from_x_y_ranges(timeline.x_range(), timeline.top() - 26.0..=timeline.top());
    harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::epaint::Shape::Path(path)
            if path.fill == color && path.points.len() == 3 && ruler.contains(path.points[0]))
    })
}

/// Play to `tick` and press Space there.
fn pause_at(harness: &mut Window, tick: f64) {
    report(harness, true, tick);
    assert_eq!(space(harness, false), ["Stop"]);
    report(harness, false, tick);
}

fn marker(harness: &Window) -> f64 {
    harness.state().arrangement.start_marker()
}

/// The screen place of `tick` in the clip row of `track`. "Follow" scrolled the
/// view to the play head: it goes back to the start.
fn point(harness: &mut Window, track: TrackId, tick: f64) -> Pos2 {
    let (zoom, _, tracks) = harness.state().arrangement.view_place();
    let state = &mut harness.state_mut().arrangement;
    state.set_view_place((zoom, 0.0, tracks));
    frames(harness, 1);
    let state = &harness.state().arrangement;
    let rect = state.timeline_rect(track, tick, tick + 1.0);
    rect.expect("the track has a row").left_center()
}

fn locate(tick: f64) -> String {
    format!("Locate({tick:?})")
}

/// RR-3: Space continues from the same place. A click, a click on a clip and a
/// time selection after the stop give another place, a click before it does not.
#[test]
fn space_pauses_and_a_click_after_the_stop_moves_the_start() {
    let (mut harness, [a, _]) = midi_window();
    assert_eq!(space(&mut harness, false), ["Play"]);
    pause_at(&mut harness, 5.0 * BAR + 7.0);
    assert_eq!(marker(&harness), 5.0 * BAR + 7.0);
    assert!(mark_shows(&harness));
    assert_eq!(space(&mut harness, false), ["Play"], "no jump");

    // A click while the song plays does not move the pause.
    report(&mut harness, true, 5.5 * BAR);
    assert!(!mark_shows(&harness), "Space pauses at the play head");
    let at = point(&mut harness, a, 2.0 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    pause_at(&mut harness, 6.0 * BAR);
    assert_eq!(marker(&harness), 6.0 * BAR);
    assert_eq!(space(&mut harness, false), ["Play"]);

    pause_at(&mut harness, 6.0 * BAR);
    let at = point(&mut harness, a, 2.0 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    let expected = [locate(2.0 * BAR), "Play".to_owned()];
    assert_eq!(space(&mut harness, false), expected);

    pause_at(&mut harness, 6.0 * BAR);
    let (from, to) = (
        point(&mut harness, a, 3.0 * BAR),
        point(&mut harness, a, 4.0 * BAR),
    );
    drag(&mut harness, from, to);
    let expected = [locate(3.0 * BAR), "Play".to_owned()];
    assert_eq!(space(&mut harness, false), expected);

    pause_at(&mut harness, 6.0 * BAR);
    let at = point(&mut harness, a, 0.5 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    assert_eq!(marker(&harness), 0.0, "the start of the clip");

    // Shift+click on "Play" goes on from the stop, also after a click.
    controller_mut(&mut harness).sent.clear();
    let play = rects_of(&harness, "▶ Play")[0].center();
    click_at(&mut harness, play, Modifiers::SHIFT);
    let sent = &controller(&harness).sent;
    assert!(!sent.iter().any(|s| s.starts_with("Locate")), "{sent:?}");
    assert_eq!(controller(&harness).settings().position, 6.0 * BAR);
}

/// RR-3: the pause also holds for "■ Stop", in the Mixer and after a project
/// load. A second stop goes to the start.
#[test]
fn the_buttons_and_the_mixer_pause_too() {
    let (mut harness, _) = midi_window();
    harness.state_mut().view = View::Mixer;
    report(&mut harness, true, 4.0 * BAR);
    click_exact(&mut harness, "■ Stop");
    report(&mut harness, false, 4.0 * BAR);
    assert_eq!(space(&mut harness, false), ["Play"]);
    pause_at(&mut harness, 5.0 * BAR);
    click_exact(&mut harness, "■ Stop");
    assert_eq!(marker(&harness), 0.0);

    // The grid of the Session view does not move the place in the song.
    harness.state_mut().view = View::Arrangement;
    pause_at(&mut harness, 5.0 * BAR);
    let live = controller_mut(&mut harness);
    live.report_source_for_tests(Source::Grid, true, 9.0 * BAR);
    frames(&mut harness, 1);
    let live = controller_mut(&mut harness);
    live.report_source_for_tests(Source::Grid, false, 9.0 * BAR);
    frames(&mut harness, 1);
    assert_eq!(marker(&harness), 5.0 * BAR);
}

/// RR-3: the old way stays in the setting: a stop does not move the marker.
#[test]
fn the_start_marker_setting_plays_the_same_part_again() {
    let (mut harness, [a, _]) = midi_window();
    harness
        .state_mut()
        .update_settings(|s| s.space_starts_at = SpaceStart::Marker);
    let at = point(&mut harness, a, 2.0 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    report(&mut harness, true, 4.0 * BAR);
    assert!(mark_shows(&harness));
    pause_at(&mut harness, 5.0 * BAR);
    assert_eq!(marker(&harness), 2.0 * BAR);
    let expected = [locate(2.0 * BAR), "Play".to_owned()];
    assert_eq!(space(&mut harness, false), expected);
}

/// RR-3: Space after a recording plays the take, also when the recording began
/// while the song played. A stop in the count-in keeps the place.
#[test]
fn space_after_a_recording_plays_the_take() {
    let (mut harness, _) = midi_window();
    report(&mut harness, true, 3.0 * BAR);
    controller_mut(&mut harness).start_capture_for_tests();
    report(&mut harness, true, 6.0 * BAR);
    assert_eq!(space(&mut harness, true), Vec::<String>::new());
    assert!(shows_text(&harness, "Shift+Space goes to no other place"));
    assert_eq!(space(&mut harness, false), ["Stop"]);
    controller_mut(&mut harness)
        .set_arrangement_record(false)
        .unwrap();
    report(&mut harness, false, 6.0 * BAR);
    assert_eq!(marker(&harness), 3.0 * BAR);
    let expected = [locate(3.0 * BAR), "Play".to_owned()];
    assert_eq!(space(&mut harness, false), expected);
    // After the take the pause works again.
    pause_at(&mut harness, 4.0 * BAR);
    assert_eq!(space(&mut harness, false), ["Play"]);

    // Ctrl+R begins at the marker: here the place of the stop.
    pause_at(&mut harness, 4.5 * BAR);
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    assert_eq!(controller(&harness).settings().position, 4.5 * BAR);
}

/// RR-3: Shift+Space goes to the start of the section, then to the start of the
/// song, with both values of the setting.
#[test]
fn shift_space_goes_to_the_section_and_to_the_song_start() {
    for start in [SpaceStart::PlayPosition, SpaceStart::Marker] {
        let (mut harness, [a, _]) = midi_window();
        harness
            .state_mut()
            .update_settings(move |s| s.space_starts_at = start);
        // Without a section: the start of the song.
        pause_at(&mut harness, 5.0 * BAR);
        assert_eq!(space(&mut harness, true), [locate(0.0)]);
        controller_mut(&mut harness).add_locator(BAR, "Verse");
        controller_mut(&mut harness).add_locator(4.0 * BAR, "Drop");
        pause_at(&mut harness, 5.0 * BAR);
        // A stopped song stays stopped, and Space plays from there.
        assert_eq!(space(&mut harness, true), [locate(4.0 * BAR)]);
        assert_eq!(marker(&harness), 4.0 * BAR);
        assert_eq!(space(&mut harness, false), ["Play"]);
        assert_eq!(controller(&harness).settings().position, 4.0 * BAR);
        assert_eq!(space(&mut harness, true), [locate(0.0)]);

        // A song that plays goes on: no stop. A second press comes in time.
        report(&mut harness, true, 6.0 * BAR);
        assert_eq!(space(&mut harness, true), [locate(4.0 * BAR)]);
        report(&mut harness, true, 4.0 * BAR + 700.0);
        assert_eq!(space(&mut harness, true), [locate(0.0)]);

        // After a stop and a click, the place of the click counts.
        pause_at(&mut harness, 6.0 * BAR);
        let at = point(&mut harness, a, 2.0 * BAR);
        click_at(&mut harness, at, Modifiers::NONE);
        assert_eq!(space(&mut harness, true), [locate(BAR)], "{start:?}");
    }
}

/// RR-3: Shift+Space is text in a field, and Space tries a sound in the browser
/// while Shift+Space still jumps.
#[test]
fn shift_space_does_not_take_the_keys_of_other_places() {
    let (mut harness, _) = midi_window();
    pause_at(&mut harness, 5.0 * BAR);
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    assert_eq!(space(&mut harness, true), Vec::<String>::new());
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(harness.state().browser.takes_keys());
    assert_eq!(space(&mut harness, true), [locate(0.0)]);
    assert!(harness.state().browser.takes_keys());

    // The piano keys do not take it, and the Session view keeps its Space.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    harness.state_mut().keyboard.enabled = true;
    pause_at(&mut harness, 5.0 * BAR);
    assert_eq!(space(&mut harness, true), [locate(0.0)]);
    harness.state_mut().view = View::Session;
    report(&mut harness, true, 5.0 * BAR);
    assert_eq!(space(&mut harness, true), ["Stop"]);
}

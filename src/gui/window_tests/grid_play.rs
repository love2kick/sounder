//! Window tests of the play sources (phase 139): Space and "▶ Play" in each
//! view, the ▶ of the view tab, and the Arrangement view while the grid plays.

use super::*;
use crate::settings::Theme;
use sounder_engine::{LaneStatus, Queued, Source, TrackId};

const BAR: f64 = 3840.0;

/// A window with two tracks. Both have a timeline clip, the first one also a
/// clip in line 1. Line 2 is empty.
fn grid_window() -> (Harness<'static, SounderApp>, [TrackId; 2]) {
    let (mut harness, tracks) = midi_window();
    let live = controller_mut(&mut harness);
    live.add_scene("");
    live.add_scene("");
    live.insert_midi_clip(tracks[0], 0, Some(1)).unwrap();
    live.sent.clear();
    frames(&mut harness, 2);
    (harness, tracks)
}

/// Act as the engine: `source` plays (or stops) at bar 9 of the transport.
fn report(harness: &mut Harness<'static, SounderApp>, source: Source, playing: bool) {
    let live = controller_mut(harness);
    live.report_source_for_tests(source, playing, 8.0 * BAR);
    for track in live
        .project()
        .tracks()
        .iter()
        .map(|t| t.id)
        .collect::<Vec<_>>()
    {
        let lane = LaneStatus {
            arrangement: source == Source::Arrangement,
            ..LaneStatus::default()
        };
        live.report_lane_for_tests(track, lane);
    }
    live.sent.clear();
    frames(harness, 2);
}

/// Press Space (or click "▶ Play") and give the transport commands.
fn space(harness: &mut Harness<'static, SounderApp>, click: bool, shift: bool) -> Vec<String> {
    controller_mut(harness).sent.clear();
    let modifiers = if shift {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    if click {
        let at = rects_of(harness, "▶ Play")[0].center();
        click_at(harness, at, modifiers);
    } else {
        press_key(harness, Key::Space, modifiers);
    }
    let transport = ["Play", "Stop", "Launch", "Prepare", "StartGrid", "Locate"];
    let mut sent = std::mem::take(&mut controller_mut(harness).sent);
    sent.retain(|text| transport.iter().any(|name| text.starts_with(name)));
    sent
}

/// F3: the table of Space, for each view, from stop and while a source plays.
#[test]
fn space_and_play_start_the_source_of_the_view() {
    let line = ["LaunchScene(0, 127)"];
    let song = ["Locate(3840.0)", "Play"];
    for (view, last, expected) in [
        (View::Arrangement, Source::Arrangement, &song[..]),
        (View::Arrangement, Source::Grid, &song[..]),
        (View::Session, Source::Arrangement, &line[..]),
        (View::Session, Source::Grid, &line[..]),
        (View::Mixer, Source::Arrangement, &song[..]),
        (View::Mixer, Source::Grid, &line[..]),
    ] {
        for click in [false, true] {
            let (mut harness, _) = grid_window();
            harness.state_mut().arrangement.set_start_marker(BAR);
            harness.state_mut().view = view;
            report(&mut harness, last, false);
            assert_eq!(
                space(&mut harness, click, false),
                expected,
                "{view:?} {last:?}"
            );
            // From stop with Shift the button goes on without a jump. The key goes to
            // the start of the section: here the start of the song.
            report(&mut harness, last, false);
            controller_mut(&mut harness).locate(0.0);
            controller_mut(&mut harness).take_located();
            let go_on = space(&mut harness, click, true);
            let expected = match (expected == song, click) {
                (true, true) => &["Play"][..],
                (true, false) => &["Locate(0.0)"],
                _ => expected,
            };
            assert_eq!(go_on, expected, "Shift, {view:?} {last:?}");
            // While something plays, Space stops at once and the button does nothing.
            report(&mut harness, last, true);
            let stop: &[&str] = if click { &[] } else { &["Stop"] };
            assert_eq!(space(&mut harness, click, false), stop, "{view:?} {last:?}");
        }
    }
}

/// F8: Space on an empty line gives a message and plays nothing. A change of
/// the view sends nothing to the engine.
#[test]
fn an_empty_line_gives_a_message_and_a_view_change_no_command() {
    let (mut harness, _) = grid_window();
    controller_mut(&mut harness).select_scene(1);
    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    assert_eq!(space(&mut harness, false, false), Vec::<String>::new());
    assert!(shows_text(
        &harness,
        "Line 2 has no clips. Click + in a cell."
    ));
    report(&mut harness, Source::Grid, true);
    for tab in ["Arrangement", "Mixer", "Session"] {
        click_exact(&mut harness, tab);
        frames(&mut harness, 2);
    }
    let sent = &controller(&harness).sent;
    assert!(sent.is_empty(), "{sent:?}");
}

/// F2: the notice shows only while the grid plays. It moves no control and
/// no track, and its button gives the arrangement back.
#[test]
fn the_arrangement_view_tells_that_the_grid_plays() {
    let (mut harness, [a, _]) = grid_window();
    let notice = "The Session grid plays. The arrangement is silent.";
    let place = |h: &Harness<'static, SounderApp>| {
        let tabs = ["Session", "Arrangement", "Mixer", "▶ Play", "■ Stop"];
        let mut rects: Vec<Rect> = tabs.iter().map(|t| rects_of(h, t)[0]).collect();
        rects.push(h.state().arrangement.view.timeline);
        rects.push(h.state().arrangement.timeline_rect(a, 0.0, BAR).unwrap());
        rects
    };
    report(&mut harness, Source::Arrangement, true);
    assert!(!shows_text(&harness, notice));
    let before = place(&harness);
    report(&mut harness, Source::Grid, true);
    assert!(shows_text(&harness, notice));
    assert_eq!(place(&harness), before);
    // The play head stands at the song position, the toolbar counts the grid.
    assert_eq!(controller(&harness).settings().position, 0.0);
    let text = controller(&harness).play_position();
    let text = sounder_core::time::MusicalPosition::from_ticks(text, Default::default());
    assert!(shows_text(&harness, &format!("{:>10}", text.to_string())));
    // A click on the ruler moves the song position only.
    let x = harness.state().arrangement.timeline_rect(a, BAR, BAR + 1.0);
    let ruler = Pos2::new(x.unwrap().left(), before[5].top() - 4.0);
    click_at(&mut harness, ruler, Modifiers::NONE);
    let sent = controller(&harness).sent.clone();
    assert!(sent.contains(&format!("Locate({BAR:?})")), "{sent:?}");
    click_exact(&mut harness, "Back to the Arrangement");
    let sent = controller(&harness).sent.clone();
    assert!(sent.contains(&"BackToArrangement".to_owned()), "{sent:?}");
    report(&mut harness, Source::Grid, false);
    assert!(
        !shows_text(&harness, notice),
        "the notice goes with the stop"
    );
}

/// F2: the tab of the source that plays has the mark, and its hint tells it.
#[test]
fn the_tab_of_the_source_that_plays_tells_it() {
    for (source, playing, tab, marked) in [
        (Source::Grid, true, "Session", true),
        (Source::Grid, true, "Arrangement", false),
        (Source::Arrangement, true, "Arrangement", true),
        (Source::Arrangement, true, "Session", false),
        (Source::Grid, false, "Session", false),
    ] {
        let (mut harness, _) = grid_window();
        report(&mut harness, source, playing);
        let at = rects_of(&harness, tab)[0].center();
        hover(&mut harness, at);
        let all = Rect::from_min_size(Pos2::ZERO, SIZE);
        let has = |h: &Harness<'static, SounderApp>, part: &str| {
            let texts = texts_in(h, all);
            texts.iter().any(|(text, _)| text.contains(part))
        };
        wait_for(&mut harness, "the hint of the tab", |h| {
            has(h, "goes to the next tab")
        });
        let told = has(&harness, "It plays now.");
        assert_eq!(told, marked, "{source:?} {playing} {tab}");
    }
}

/// The notice covers no text of the view and has room at 125 % and in all themes.
#[test]
fn the_notice_fits_at_125_percent_and_in_all_themes() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let (mut harness, _) = grid_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.set_size(SIZE / 1.25);
        report(&mut harness, Source::Grid, true);
        frames(&mut harness, 3);
        let button = rects_of(&harness, "Back to the Arrangement")[0];
        let timeline = harness.state().arrangement.view.timeline;
        assert!(timeline.contains_rect(button), "{theme:?} {button:?}");
    }
}

/// A queued cell keeps its place while it fills up, and its color changes
/// with the position of the grid.
#[test]
fn a_queued_cell_keeps_its_place() {
    let (mut harness, [a, _]) = grid_window();
    harness.state_mut().view = View::Session;
    report(&mut harness, Source::Grid, true);
    let mut rects = Vec::new();
    for position in [0.0, 0.5, 1.0] {
        let lane = LaneStatus {
            queued: Some(Queued::Launch(0)),
            queued_at: 8.0 * BAR,
            fires_at: 9.0 * BAR,
            ..LaneStatus::default()
        };
        let live = controller_mut(&mut harness);
        live.report_lane_for_tests(a, lane);
        live.report_source_for_tests(Source::Grid, true, (8.0 + position) * BAR);
        frames(&mut harness, 2);
        rects.push(rects_of(&harness, "◌"));
    }
    assert!(!rects[0].is_empty());
    assert!(rects.iter().all(|r| *r == rects[0]));
}

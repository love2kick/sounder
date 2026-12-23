//! Window tests of the width and the scroll of the mixer strips (phase 150):
//! the default width, "Fit all", the wheel, the scroll to the selection and at
//! the edges during a drag.

use sounder_engine::ReturnId;

use super::mixer::{Window, control, name_rect, small_mixer};
use super::*;
use crate::gui::mixer::StripSize;
use crate::settings::{DEFAULT_STRIP_WIDTH, MAX_STRIP_WIDTH, MIN_STRIP_WIDTH, Settings};

/// A window of 1400 points: the size of a laptop.
const LAPTOP: Vec2 = Vec2::new(1400.0, 860.0);

/// Turn the wheel at `at` with `modifiers` and let the smooth scroll end.
fn turn(harness: &mut Window, at: Pos2, delta: Vec2, modifiers: Modifiers) {
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers,
    };
    play(
        harness,
        VecDeque::from([
            vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(at)],
            vec![wheel],
        ]),
    );
    frames(harness, 20);
    play(
        harness,
        VecDeque::from([vec![Event::ModifiersChanged(Modifiers::NONE)]]),
    );
}

/// The channel of the track at `index`.
fn track(harness: &Window, index: usize) -> ChannelTarget {
    ChannelTarget::Track(controller(harness).project().tracks()[index].id)
}

/// The vertical faders in the view, from the left.
fn faders(harness: &Window) -> Vec<Rect> {
    space::faders(harness)
}

/// The faders of the tracks that show in full, from the left.
fn whole_tracks(harness: &Window) -> Vec<Rect> {
    let (tracks, _) = track_area(harness);
    let mut shown = faders(harness);
    let widest = shown.iter().map(Rect::width).fold(0.0, f32::max);
    shown.retain(|r| tracks.contains_rect(*r) && r.width() == widest);
    shown
}

/// The width of a strip from the distance of two strips in a group.
fn strip_width(harness: &Window) -> f32 {
    let shown = whole_tracks(harness);
    let steps = shown.windows(2).map(|w| w[1].left() - w[0].left());
    steps.fold(f32::INFINITY, f32::min) - 2.0
}

/// The area of the tracks and the area of the return tracks.
fn track_area(harness: &Window) -> (Rect, Rect) {
    let view = harness.state().layout_rects.0;
    let texts = texts_in(harness, view);
    let title = |start: &str| {
        let found = texts.iter().find(|(text, _)| text.starts_with(start));
        found.expect("a title").1.left()
    };
    let (returns, master) = (title("Shared effects"), title("Master"));
    (
        view.with_max_x(returns - 4.0),
        Rect::from_x_y_ranges(returns..=master - 4.0, view.y_range()),
    )
}

/// The levels, the pans and the sends of all channels.
fn values(harness: &Window) -> String {
    let project = controller(harness).project();
    let tracks = project.tracks().iter();
    let tracks: Vec<_> = tracks.map(|t| (t.channel, t.sends.clone())).collect();
    let returns: Vec<_> = project.returns().iter().map(|r| r.channel).collect();
    format!("{tracks:?} {returns:?} {:?}", project.master())
}

/// W-1, W-3: at the start, a strip is wide and its targets are large. In a
/// window of 1400 points with the browser, five tracks show with the return
/// tracks and the master, also with six return tracks.
#[test]
fn the_default_strips_have_large_targets() {
    let mut harness = space::jcore_mixer(LAPTOP);
    assert!(harness.state().settings.saved().show_browser);
    assert_eq!(strip_width(&harness), DEFAULT_STRIP_WIDTH);
    assert!(whole_tracks(&harness).len() >= 5);
    let first = track(&harness, 1);
    for label in ["M", "S", "●"] {
        let rect = control(&harness, first, label);
        assert!(rect.height() >= 24.0 && rect.width() >= 32.0, "{rect:?}");
    }
    let ret = controller(&harness).project().returns()[0].name.clone();
    for label in ["Pan", &format!("Send to {ret}")] {
        let rect = control(&harness, first, label);
        assert!(rect.height() >= 20.0 && rect.width() >= 110.0, "{rect:?}");
    }
    let fader = faders(&harness)[0];
    assert!(fader.width() >= 34.0, "{fader:?}");
    for _ in 0..4 {
        controller_mut(&mut harness).add_return("More");
    }
    frames(&mut harness, 30);
    assert!(whole_tracks(&harness).len() >= 5);
    // The new return track is in the view, and its area scrolls.
    let last = controller(&harness).project().returns().last().unwrap().id;
    let (_, area) = track_area(&harness);
    let new = name_rect(&harness, ChannelTarget::Return(last));
    assert!(area.contains(new.center()), "{new:?} {area:?}");
    let at = new.center() + egui::vec2(0.0, 200.0);
    turn(&mut harness, at, egui::vec2(0.0, 900.0), Modifiers::NONE);
    let first = controller(&harness).project().returns()[0].id;
    let first: ReturnId = first;
    let shown = name_rect(&harness, ChannelTarget::Return(first));
    assert!(area.contains(shown.center()));
}

/// W-1: the wheel scrolls the tracks from each place of the mixer, also with
/// Shift. Over a fader, a send, the pan and the master it changes no value.
#[test]
fn the_wheel_scrolls_and_changes_no_value() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let before = values(&harness);
    let steps = controller(&harness).history_depth();
    let first = track(&harness, 1);
    let ret = controller(&harness).project().returns()[0].name.clone();
    let send = control(&harness, first, &format!("Send to {ret}")).center();
    let shown = faders(&harness);
    let places = [
        shown[1].center(),
        send,
        control(&harness, first, "Pan").center(),
        control(&harness, first, "M").center(),
        shown[shown.len() - 2].center(),
        shown[shown.len() - 1].center(),
    ];
    let start = name_rect(&harness, first);
    let down = egui::vec2(0.0, -100.0);
    for at in places {
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            turn(&mut harness, at, down, modifiers);
            let moved = start.left() - name_rect(&harness, first).left();
            assert!((moved - 100.0).abs() < 1.0, "{at:?} {modifiers:?}: {moved}");
            turn(&mut harness, at, -down, modifiers);
            assert_eq!(name_rect(&harness, first), start, "{at:?} {modifiers:?}");
        }
    }
    assert_eq!(values(&harness), before);
    assert_eq!(controller(&harness).history_depth(), steps);
}

/// W-1: while the strips are higher than the view, the wheel scrolls them up and
/// down and Shift+wheel to the side.
#[test]
fn a_very_low_area_scrolls_in_both_ways() {
    let mut harness = space::jcore_mixer(Vec2::new(1400.0, 640.0));
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 4);
    let first = track(&harness, 1);
    let start = name_rect(&harness, first);
    let at = start.center();
    let down = egui::vec2(0.0, -40.0);
    turn(&mut harness, at, down, Modifiers::SHIFT);
    let moved = name_rect(&harness, first);
    assert!((start.left() - moved.left() - 40.0).abs() < 1.0);
    assert_eq!(moved.top(), start.top());
    let lines = |h: &Window| rects_of(h, "Pan")[0].top();
    let before = lines(&harness);
    turn(&mut harness, at, down, Modifiers::NONE);
    assert!(lines(&harness) < before - 20.0);
}

/// W-2: Ctrl+wheel changes the width, and the strip under the pointer stays
/// there. The interface keeps its size, and the settings get the width.
#[test]
fn ctrl_wheel_changes_the_width_at_the_pointer() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let target = track(&harness, 5);
    let at = faders(&harness)[1].center();
    turn(&mut harness, at, egui::vec2(0.0, -400.0), Modifiers::NONE);
    let at = control(&harness, target, "M").center();
    for (turns, up) in [(8, true), (16, false)] {
        for _ in 0..turns {
            let way = if up { 50.0 } else { -50.0 };
            turn(&mut harness, at, egui::vec2(0.0, way), Modifiers::COMMAND);
            let name = name_rect(&harness, target);
            assert!(name.x_range().expand(16.0).contains(at.x), "{name:?}");
        }
        let limit = if up { MAX_STRIP_WIDTH } else { MIN_STRIP_WIDTH };
        assert_eq!(strip_width(&harness), limit);
        let saved = StripSize::of(harness.state().settings.saved());
        assert_eq!((saved.width, saved.fit), (limit, false));
    }
    assert_eq!(harness.ctx.zoom_factor(), 1.0);
}

/// W-2: "−", "+", a drag and a double-click on the slider in the tab bar. The
/// selected strip stays in the view, and the keys of the mixer still work.
#[test]
fn the_slider_and_its_buttons_change_the_width() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let target = track(&harness, 3);
    let at = name_rect(&harness, target).center();
    click_at(&mut harness, at, Modifiers::NONE);
    let buttons = |h: &Window| {
        let names = ["Narrower strips", "Strip width", "Wider strips", "Fit all"];
        names.map(|name| rects_of(h, name)[0])
    };
    let places = buttons(&harness);
    click_exact(&mut harness, "Wider strips");
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), DEFAULT_STRIP_WIDTH + 10.0);
    for _ in 0..2 {
        click_exact(&mut harness, "Narrower strips");
    }
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), DEFAULT_STRIP_WIDTH - 10.0);
    let slider = places[1];
    let y = slider.center().y;
    let end = Pos2::new(slider.right() + 4.0, y);
    drag(&mut harness, slider.center(), end);
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), MAX_STRIP_WIDTH);
    assert_eq!(
        harness.state().settings.saved().mixer_strip_width,
        MAX_STRIP_WIDTH
    );
    let (tracks, _) = track_area(&harness);
    assert!(tracks.contains_rect(name_rect(&harness, target)));
    assert_eq!(buttons(&harness), places, "no control moves");
    space::double_click(&mut harness, slider.center());
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), DEFAULT_STRIP_WIDTH);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().selected_channel(),
        Some(track(&harness, 4)),
        "the slider keeps no keys"
    );
}

/// W-2: "Fit all" shows all channels and gives the own width back. With few
/// channels it changes nothing. The width comes back from the settings file.
#[test]
fn fit_all_is_a_switch_and_the_file_keeps_the_width() {
    let mut harness = space::jcore_mixer(Vec2::new(1900.0, 1000.0));
    let count = faders(&harness).len();
    assert!(count < 22);
    click_exact(&mut harness, "Wider strips");
    frames(&mut harness, 2);
    let own = strip_width(&harness);
    click_exact(&mut harness, "Fit all");
    frames(&mut harness, 2);
    assert_eq!(faders(&harness).len(), 22);
    assert!(strip_width(&harness) < 80.0);
    let saved = harness.state().settings.saved().clone();
    assert!(saved.mixer_fit_all);
    click_exact(&mut harness, "Fit all");
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), own);

    let path = std::env::temp_dir().join(format!("sounder-strips-{}.ron", std::process::id()));
    harness.state().settings.saved().save(&path).unwrap();
    let loaded = Settings::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let mut live = offline_controller();
    live.stop_autosave();
    for _ in 0..3 {
        live.add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
    }
    let mut harness = open_window(live, loaded, View::Mixer);
    frames(&mut harness, 3);
    assert_eq!(strip_width(&harness), own);
    click_exact(&mut harness, "Fit all");
    frames(&mut harness, 2);
    assert_eq!(strip_width(&harness), own, "all channels fit before");
}

/// W-4: a key, a click in another view and a new track scroll to the selected
/// strip. A scroll by hand stays, and a click on a cut strip scrolls nothing.
#[test]
fn only_a_selection_from_outside_scrolls_the_strips() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let last = controller(&harness).project().tracks().len() - 1;
    let target = track(&harness, last);
    let ChannelTarget::Track(id) = target else {
        unreachable!()
    };
    let in_view = |h: &Window, target: ChannelTarget| {
        let (tracks, _) = track_area(h);
        let project = controller(h).project();
        let ChannelTarget::Track(id) = target else {
            unreachable!()
        };
        let name = format!("{id} {}", project.track(id).unwrap().name);
        rects_of(h, &name).iter().any(|r| tracks.contains_rect(*r))
    };
    assert!(!in_view(&harness, target));
    // Another view selects the last track.
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    harness.state_mut().select_track(id);
    frames(&mut harness, 3);
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 40);
    assert!(in_view(&harness, target));
    // A scroll by hand stays, also after a visit to another view.
    let at = faders(&harness)[1].center();
    turn(&mut harness, at, egui::vec2(0.0, 5000.0), Modifiers::NONE);
    let first = track(&harness, 0);
    for view in [View::Mixer, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 40);
    }
    assert!(in_view(&harness, first) && !in_view(&harness, target));
    // A click on the cut strip at the edge selects it at its place.
    let (tracks, _) = track_area(&harness);
    let before = faders(&harness)[0];
    let place = Pos2::new(tracks.right() - 12.0, name_rect(&harness, first).center().y);
    let old = harness.state().selected_channel();
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 40);
    let new = harness.state().selected_channel();
    assert_ne!(new, old, "the click selects");
    assert_eq!(faders(&harness)[0], before, "the click scrolls nothing");
    // A key brings the next channel into the view.
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    frames(&mut harness, 40);
    let next = harness.state().selected_channel().unwrap();
    assert!(next != new.unwrap() && in_view(&harness, next));
    // A new track comes at the end and is selected.
    controller_mut(&mut harness)
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    frames(&mut harness, 40);
    let new = track(&harness, last + 1);
    assert_eq!(harness.state().selected_channel(), Some(new));
    assert!(in_view(&harness, new));
}

/// W-1: a drag of a track by its grip to the right edge scrolls the strips, and
/// the drop puts the track to a place that did not show.
#[test]
fn a_drag_to_the_edge_scrolls_the_strips() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let target = track(&harness, 0);
    let ChannelTarget::Track(id) = target else {
        unreachable!()
    };
    let grip = name_rect(&harness, target).left_center() - egui::vec2(6.0, 0.0);
    let (tracks, _) = track_area(&harness);
    let edge = Pos2::new(tracks.right() - 14.0, grip.y);
    drag_with_rest(&mut harness, (grip, edge, edge), 240);
    frames(&mut harness, 3);
    let index = controller(&harness).project().track_index(id).unwrap();
    assert!(index > 9, "the track is at {index}");
}

/// W-1: an effect from the browser goes to a strip that did not show.
#[test]
fn an_effect_from_the_browser_scrolls_to_a_far_strip() {
    let mut harness = space::jcore_mixer(LAPTOP);
    let counts = |h: &Window| -> Vec<usize> {
        let tracks = controller(h).project().tracks().iter();
        tracks.map(|t| t.devices.len()).collect()
    };
    let before = counts(&harness);
    find_in_browser(&mut harness, "Vocoder");
    let from = rects_of(&harness, "Vocoder")[0].center();
    let (tracks, _) = track_area(&harness);
    let edge = Pos2::new(tracks.right() - 14.0, tracks.top() + 160.0);
    drag_with_rest(&mut harness, (from, edge, edge), 240);
    frames(&mut harness, 3);
    let after = counts(&harness);
    let changed = (0..before.len()).find(|i| after[*i] == before[*i] + 1);
    assert!(
        changed.is_some_and(|index| index > 9),
        "{before:?} {after:?}"
    );
}

/// Set the width of the strips.
fn harness_width(harness: &mut Window, width: f32) {
    harness.state_mut().mixer.strips = StripSize { width, fit: false };
    frames(harness, 3);
}

/// The strict grid at each width: the parts have the same lines in all strips,
/// no texts overlap, in the three themes and at 125 %, also in a low area, with
/// few tracks and without a track.
#[test]
fn the_strips_are_in_order_at_each_width() {
    let check = |harness: &mut Window, what: &str| {
        for width in [80.0, DEFAULT_STRIP_WIDTH, MAX_STRIP_WIDTH] {
            harness_width(harness, width);
            for (theme, zoom) in [
                (Theme::Light, 1.0),
                (Theme::HighContrast, 1.25),
                (Theme::Dark, 1.0),
            ] {
                settings::apply_theme(&harness.ctx, theme);
                harness.ctx.set_zoom_factor(zoom);
                frames(harness, 4);
                let view = harness.state().layout_rects.0;
                let about = format!("{what}, {width}, {theme:?}, {zoom}");
                assert_eq!(overlaps(&texts_in(harness, view)), [], "{about}");
                let lines = |label: &str| -> Vec<f32> {
                    let rects = rects_of(harness, label).into_iter();
                    let inside = rects.filter(|r| view.contains_rect(*r));
                    inside.map(|r| r.top()).collect()
                };
                for label in ["Pan", "M"] {
                    let tops = lines(label);
                    // A low area at 125 % scrolls up and down.
                    let shows = what != "low area" || zoom == 1.0;
                    assert!(!tops.is_empty() || !shows, "{about}: no {label}");
                    assert!(tops.iter().all(|y| *y == tops[0]), "{about}: {tops:?}");
                }
            }
        }
    };
    let mut song = space::jcore_mixer(LAPTOP);
    check(&mut song, "song");
    song.state_mut().set_detail_hidden(false);
    frames(&mut song, 3);
    check(&mut song, "low area");
    // At the first size of the detail area, the values and the scroll bar under
    // the strips are in the view.
    harness_width(&mut song, DEFAULT_STRIP_WIDTH);
    let view = song.state().layout_rects.0;
    let last = track(&song, 0);
    let peak = control(&song, last, "Held peak -inf");
    assert!(peak.bottom() + 14.0 <= view.bottom(), "{peak:?} {view:?}");
    let (mut small, ..) = small_mixer();
    check(&mut small, "small");
    let mut live = offline_controller();
    live.stop_autosave();
    let mut empty = open_window(live, Settings::default(), View::Mixer);
    check(&mut empty, "empty");
    assert_eq!(rects_of(&empty, "+ MIDI track").len(), 1);
}

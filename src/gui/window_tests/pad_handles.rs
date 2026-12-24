//! Window tests of phase 163: the handles on the pictures of a drum pad.

use sounder_dsp::drums::{
    ATTACK, CUTOFF, DECAY, END, FILTER, MODE, RELEASE, REVERSE, START, SUSTAIN, VOICE, pad_param,
};
use sounder_dsp::spectrogram::hz_at;

use super::pad_editor::{control, editor_window, panel, picture, set, value};
use super::*;

type Window = Harness<'static, SounderApp>;

/// The names of the handles.
const NAMES: [&str; 6] = ["Start", "End", "Attack", "Decay", "Release", "Cutoff"];

/// The area of the handle of a parameter that takes the pointer, if it shows.
fn handle(harness: &Window, name: &str) -> Option<Rect> {
    let found = rects_of(harness, &format!("{name} handle"));
    assert!(found.len() <= 1, "{name}: {found:?}");
    found.first().copied()
}

fn center(harness: &Window, name: &str) -> Pos2 {
    let rect = handle(harness, name);
    rect.unwrap_or_else(|| panic!("no handle {name}")).center()
}

/// The x range and the length in seconds of the time axis. The filter is on:
/// the line of the cutoff has the width of the pictures.
fn axis(harness: &Window, track: TrackId) -> (Rect, f64) {
    let (_, picture) = controller(harness).pad_picture(track, 0).unwrap();
    (handle(harness, "Cutoff").unwrap(), picture.seconds)
}

/// Press at `from` and move to `to`, without the release.
fn press_and_move(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    play(harness, held_events(from, to, modifiers).0);
}

/// The events of a drag before the release, and the release.
fn held_events(
    from: Pos2,
    to: Pos2,
    modifiers: Modifiers,
) -> (VecDeque<Vec<Event>>, VecDeque<Vec<Event>>) {
    let mut events = ui_driver::drag_events(from, to, modifiers);
    let released = |list: &Vec<Event>| {
        (list.iter()).any(|e| matches!(e, Event::PointerButton { pressed: false, .. }))
    };
    let at = events.iter().position(released).expect("a release");
    let release = events.split_off(at);
    (events, release)
}

fn release(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    play(harness, held_events(from, to, modifiers).1);
    frames(harness, 2);
}

/// A kick with a filter, a sustain and a release, so it has all envelope handles.
fn kick_window() -> (Window, TrackId) {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    for (param, value) in [(SUSTAIN, 0.4), (RELEASE, 0.3), (FILTER, 1.0)] {
        set(&mut harness, track, param, value);
    }
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    (harness, track)
}

/// Drop the demo sample `perc_crossed_120` from the browser on `to`.
fn drop_sample(harness: &mut Window, to: Pos2) {
    let from = sample_row(harness, "perc_crossed_120");
    press_and_move(harness, from, to, Modifiers::NONE);
    assert!(shows_text(harness, "perc_crossed_120"));
    release(harness, from, to, Modifiers::NONE);
}

/// A pad with a sample and a filter. The drop on the picture loads the sample.
fn sample_window() -> (Window, TrackId) {
    let (mut harness, track) = kick_window();
    let to = axis(&harness, track).0.center() + Vec2::new(0.0, 25.0);
    drop_sample(&mut harness, to);
    wait_for(&mut harness, "the sample", |h| {
        handle(h, "Start").is_some() && controller(h).pad_picture_ready(track, 0)
    });
    frames(&mut harness, 1);
    (harness, track)
}

/// The open item of phase 162: a drop of a sample on the picture loads it. A
/// handle under the pointer does not take the drop.
#[test]
fn a_sample_dropped_on_the_picture_or_on_a_handle_loads() {
    let (harness, track) = sample_window();
    assert_eq!(value(&harness, track, VOICE), 0.0);
    drop(harness);
    let (mut harness, track) = kick_window();
    let to = center(&harness, "Decay");
    let decay = value(&harness, track, DECAY);
    drop_sample(&mut harness, to);
    wait_for(&mut harness, "the sample", |h| handle(h, "Start").is_some());
    assert_eq!(value(&harness, track, VOICE), 0.0);
    assert_eq!(
        value(&harness, track, DECAY),
        decay,
        "the drop moves no handle"
    );
}

/// A drag of an envelope handle gives the time under the pointer. The time
/// axis stays during the drag, one undo step takes it back, and the picture follows.
#[test]
fn a_drag_of_an_envelope_handle_sets_the_time_under_the_pointer() {
    for (name, param) in [("Attack", ATTACK), ("Decay", DECAY), ("Release", RELEASE)] {
        let (mut harness, track) = kick_window();
        let before = value(&harness, track, param);
        let key = picture(&mut harness, track, 0);
        let depth = controller(&harness).history_depth();
        let from = center(&harness, name);
        let (area, seconds) = axis(&harness, track);
        let to = from + Vec2::new(if name == "Attack" { 40.0 } else { -45.0 }, 6.0);
        press_and_move(&mut harness, from, to, Modifiers::NONE);
        picture(&mut harness, track, 0);
        let at = center(&harness, name);
        assert!((at.x - to.x).abs() < 1.0, "{name}: {at} under {to}");
        assert_eq!(at.y, from.y, "{name}");
        let shown = |h: &Window| texts_in(h, panel(h)).into_iter().map(|(text, _)| text);
        assert!(
            shown(&harness).any(|text| text.starts_with(&format!("{name} "))),
            "{name}: the value shows"
        );
        let moved = f64::from((to.x - from.x) / area.width()) * seconds;
        let now = value(&harness, track, param);
        assert!(
            (f64::from(now - before) - moved).abs() < seconds * 0.005,
            "{name}: {before} to {now}, not by {moved}"
        );
        release(&mut harness, from, to, Modifiers::NONE);
        assert_eq!(value(&harness, track, param), now, "{name}");
        assert_ne!(picture(&mut harness, track, 0), key, "{name}");
        assert_eq!(controller(&harness).history_depth(), depth + 1, "{name}");
        controller_mut(&mut harness).undo().unwrap();
        assert_eq!(value(&harness, track, param), before, "{name}");
        assert_eq!(picture(&mut harness, track, 0), key, "{name}");
    }
}

/// A drag past the right edge makes the sound longer. The axis gets longer
/// only after the release, and no control moves.
#[test]
fn a_drag_past_the_edge_makes_the_sound_longer() {
    let (mut harness, track) = kick_window();
    set(&mut harness, track, SUSTAIN, 0.0);
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    let (area, seconds) = axis(&harness, track);
    let controls = control_rects(&harness, panel(&harness));
    let marks = |h: &Window| -> Vec<(String, Rect)> {
        let mut texts = texts_in(h, panel(h));
        texts.retain(|(text, _)| text.ends_with(" s") && !text.contains("Decay"));
        texts
    };
    let old = marks(&harness);
    let from = center(&harness, "Decay");
    let to = Pos2::new(area.right() + area.width() * 0.5, from.y);
    press_and_move(&mut harness, from, to, Modifiers::NONE);
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    let decay = f64::from(value(&harness, track, DECAY));
    assert!((decay - seconds * 1.5).abs() < seconds * 0.02, "{decay}");
    assert_eq!(marks(&harness), old, "the axis stays");
    release(&mut harness, from, to, Modifiers::NONE);
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    assert_ne!(marks(&harness), old, "the axis follows");
    assert!(axis(&harness, track).1 > seconds);
    assert_same_rects(&harness, panel(&harness), &controls, "a drag of the decay");
}

/// Shift moves a handle at a tenth of the speed. A double-click gives the default value.
#[test]
fn shift_is_a_fine_drag_and_a_double_click_gives_the_default() {
    let (mut harness, track) = kick_window();
    let before = value(&harness, track, DECAY);
    let (area, seconds) = axis(&harness, track);
    let from = center(&harness, "Decay");
    let to = from - Vec2::new(60.0, 0.0);
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    let moved = f64::from(before - value(&harness, track, DECAY));
    let full = f64::from(60.0 / area.width()) * seconds;
    assert!(
        moved > full * 0.05 && moved < full * 0.25,
        "{moved} of {full}"
    );
    picture(&mut harness, track, 0);
    frames(&mut harness, 10);
    set(&mut harness, track, ATTACK, 0.1);
    picture(&mut harness, track, 0);
    frames(&mut harness, 2);
    let at = center(&harness, "Attack");
    automation_chooser::double_click(&mut harness, at);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, track, ATTACK), 0.0005);
}

/// The strip shows the whole sample: a drag of its handles cuts the part and
/// gives it back. The two handles do not go past each other.
#[test]
fn the_strip_cuts_the_sample_and_gives_it_back() {
    let (mut harness, track) = sample_window();
    let end = pad_param(0, END);
    for reverse in [0.0, 1.0] {
        set(&mut harness, track, REVERSE, reverse);
        let whole = picture(&mut harness, track, 0);
        frames(&mut harness, 1);
        let (left, right) = (
            handle(&harness, "Start").unwrap().right(),
            handle(&harness, "End").unwrap().left(),
        );
        let depth = controller(&harness).history_depth();
        let from = center(&harness, "Start");
        let quarter = Vec2::new((right - left) * 0.25, 0.0);
        drag(&mut harness, from, from + quarter);
        assert!((value(&harness, track, START) - 0.25).abs() < 0.01);
        assert_eq!(controller(&harness).history_depth(), depth + 1);
        assert_ne!(picture(&mut harness, track, 0), whole);
        frames(&mut harness, 1);
        let from = center(&harness, "End");
        let to = from - 2.0 * quarter;
        press_and_move(&mut harness, from, to, Modifiers::NONE);
        // The value covers no other text.
        let mut texts = texts_in(&harness, panel(&harness));
        texts.retain(|(text, _)| text.starts_with("End ") || text.contains(" s  "));
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert_eq!(overlaps(&texts), []);
        release(&mut harness, from, to, Modifiers::NONE);
        assert!((value(&harness, track, end) - 0.5).abs() < 0.01);
        // The handle stops at the other one.
        let from = center(&harness, "End");
        drag(&mut harness, from, from - 3.0 * quarter);
        let (low, high) = (value(&harness, track, START), value(&harness, track, end));
        assert!(high > low && high < low + 0.01, "{low} {high}");
        frames(&mut harness, 1);
        let (start, stop) = (handle(&harness, "Start"), handle(&harness, "End"));
        assert!(!start.unwrap().shrink(0.6).intersects(stop.unwrap()));
        // Back to the whole sample, also with the pointer outside the strip.
        let from = center(&harness, "End");
        drag(&mut harness, from, from + 4.0 * quarter);
        let from = center(&harness, "Start");
        drag(&mut harness, from, from - 2.0 * quarter);
        assert_eq!(value(&harness, track, START), 0.0);
        assert_eq!(value(&harness, track, end), 1.0);
        assert_eq!(picture(&mut harness, track, 0), whole, "the whole sample");
    }
}

/// The line on the spectrogram changes the cutoff only while a filter is on.
#[test]
fn the_line_of_the_cutoff_needs_a_filter() {
    let (mut harness, track) = kick_window();
    let from = center(&harness, "Cutoff");
    let depth = controller(&harness).history_depth();
    let to = from + Vec2::new(5.0, 40.0);
    press_and_move(&mut harness, from, to, Modifiers::NONE);
    let at = center(&harness, "Cutoff");
    assert!((at.y - to.y).abs() < 1.0, "{at} under {to}");
    release(&mut harness, from, to, Modifiers::NONE);
    let cutoff = value(&harness, track, CUTOFF);
    // 1k and 100 are a third of the axis apart.
    let texts = texts_in(&harness, panel(&harness));
    let y = |name: &str| (texts.iter().find(|(t, _)| t == name).unwrap().1.center()).y;
    let decades = f64::from((y("100") - to.y) / (y("100") - y("1k")));
    let expected = 100.0 * 10.0_f64.powf(decades);
    assert!(
        (f64::from(cutoff) / expected - 1.0).abs() < 0.08,
        "{cutoff} {expected}"
    );
    assert_eq!(controller(&harness).history_depth(), depth + 1);
    assert!((hz_at(0.0) - 20.0).abs() < 1e-9);

    set(&mut harness, track, FILTER, 0.0);
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    assert_eq!(handle(&harness, "Cutoff"), None);
    let depth = controller(&harness).history_depth();
    drag(&mut harness, to, from);
    assert_eq!(value(&harness, track, CUTOFF), cutoff);
    assert_eq!(value(&harness, track, FILTER), 0.0);
    assert_eq!(controller(&harness).history_depth(), depth);
}

/// A handle whose parameter does nothing does not show.
#[test]
fn a_handle_without_an_effect_does_not_show() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let shown = |h: &mut Window| -> Vec<&str> {
        picture(h, track, 0);
        frames(h, 1);
        (NAMES.into_iter())
            .filter(|name| handle(h, name).is_some())
            .collect()
    };
    assert_eq!(shown(&mut harness), ["Attack", "Decay"]);
    // The kick is silent before the end of the note: the release is outside.
    set(&mut harness, track, DECAY, 0.2);
    set(&mut harness, track, MODE, 1.0);
    assert_eq!(shown(&mut harness), ["Attack", "Decay"]);
    set(&mut harness, track, SUSTAIN, 0.5);
    assert_eq!(shown(&mut harness), ["Attack", "Decay", "Release"]);
    set(&mut harness, track, SUSTAIN, 1.0);
    assert_eq!(shown(&mut harness), ["Attack", "Release"]);
}

/// The handles are large enough, stay in the picture and do not cover each
/// other, in all themes, in a small window and at a large interface size.
#[test]
fn the_handles_have_room_in_each_window() {
    for (size, zoom) in [(SIZE, 1.0), (SIZE, 1.25), (Vec2::new(1100.0, 700.0), 1.0)] {
        let (mut harness, track) = editor_window(size, zoom);
        for (param, value) in [
            (FILTER, 1.0),
            (SUSTAIN, 0.5),
            (DECAY, 0.01),
            (RELEASE, 0.005),
            (ATTACK, 0.0005),
        ] {
            set(&mut harness, track, param, value);
        }
        picture(&mut harness, track, 0);
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            let area = panel(&harness);
            let mut places = Vec::new();
            for name in &NAMES[2..] {
                let rect = handle(&harness, name).unwrap_or_else(|| panic!("no {name}"));
                assert!(
                    rect.width() >= 10.0 && rect.height() >= 10.0,
                    "{name}: {rect}"
                );
                assert!(area.contains_rect(rect), "{name} at {size}");
                assert!(rect.right() < control(&harness, "Level").left(), "{name}");
                places.push(((*name).to_owned(), rect));
            }
            assert_eq!(overlaps(&places), [], "{size} {theme:?}");
        }
    }
}

/// The pictures stay in the panel when it scrolls.
#[test]
fn a_scroll_cuts_the_pictures_at_the_edge_of_the_panel() {
    let (mut harness, track) = editor_window(Vec2::new(1100.0, 700.0), 1.0);
    set(&mut harness, track, FILTER, 1.0);
    picture(&mut harness, track, 0);
    frames(&mut harness, 1);
    let color = theme::Palette::of(&harness.ctx.global_style().visuals).note;
    let left = axis(&harness, track).0.left();
    let clips = |h: &Window| -> Vec<Rect> {
        let shapes = &h.output().shapes;
        let wave = shapes.iter().filter(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => {
                (mesh.vertices.first()).is_some_and(|v| v.color == color && v.pos.x >= left - 1.0)
            }
            _ => false,
        });
        wave.map(|shape| shape.clip_rect).collect()
    };
    let before = clips(&harness);
    assert!(!before.is_empty(), "the waveform shows");
    let at = control(&harness, "Level").center();
    space::wheel(&mut harness, at, Vec2::new(0.0, -60.0));
    let after = clips(&harness);
    assert_ne!(after, before, "the panel scrolled");
    // The numbers of the axis have the visible part of the pictures as their clip.
    let visible = (harness.output().shapes.iter())
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "100" => Some(shape.clip_rect),
            _ => None,
        })
        .expect("the axis shows");
    for clip in after.into_iter().filter(|clip| clip.is_positive()) {
        assert!(visible.contains_rect(clip), "{clip} in {visible}");
    }
}

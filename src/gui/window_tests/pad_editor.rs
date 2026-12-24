//! Window tests of phase 162: the editor of a drum pad with its pictures.

use sounder_dsp::drums::{CUTOFF, DECAY, OUTPUT, PAN, PadMutes, VOICE, pad_param};
use sounder_model::{ChainRef, DeviceKind};

use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

/// Open a window of `size` with a new drum machine in the device panel.
pub(super) fn editor_window(size: Vec2, zoom: f32) -> (Harness<'static, SounderApp>, TrackId) {
    let mut harness = window_with(|s| s.zoom = zoom);
    harness.set_size(size);
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    let target = sounder_engine::ChannelTarget::Track(track);
    harness.state_mut().devices.show_channel(target);
    frames(&mut harness, 4);
    (harness, track)
}

pub(super) fn panel(harness: &Harness<'static, SounderApp>) -> Rect {
    harness.state().layout_rects.1
}

/// Wait until the picture of the current state of a pad shows. Give its key.
pub(super) fn picture(
    harness: &mut Harness<'static, SounderApp>,
    track: TrackId,
    pad: usize,
) -> u64 {
    wait_for(harness, "the picture", |h| {
        controller(h).pad_picture_ready(track, pad)
    });
    frames(harness, 1);
    controller(harness).pad_picture(track, pad).unwrap().0
}

pub(super) fn value(harness: &Harness<'static, SounderApp>, track: TrackId, param: usize) -> f32 {
    let track = controller(harness).project().track(track).unwrap();
    track.instrument.as_ref().unwrap().params[param]
}

pub(super) fn set(
    harness: &mut Harness<'static, SounderApp>,
    track: TrackId,
    param: usize,
    value: f32,
) {
    controller_mut(harness)
        .set_instrument_param(track, param, value)
        .unwrap();
    frames(harness, 2);
}

/// The control `label` of the device panel.
pub(super) fn control(harness: &Harness<'static, SounderApp>, label: &str) -> Rect {
    let panel = panel(harness);
    rects_of(harness, label)
        .into_iter()
        .find(|rect| panel.contains(rect.center()))
        .unwrap_or_else(|| panic!("no control {label}"))
}

/// Give the text in the panel that ends with "dB" and has a length.
fn facts(harness: &Harness<'static, SounderApp>) -> String {
    texts_in(harness, panel(harness))
        .into_iter()
        .map(|(text, _)| text)
        .find(|text| text.contains(" s  "))
        .expect("the length and the peak show")
}

/// The main controls show without a scroll, in all themes, in a small window
/// and at a large interface size, and no text is over another one.
#[test]
fn the_picture_and_the_main_controls_show_without_a_scroll() {
    for (size, zoom) in [(SIZE, 1.0), (SIZE, 1.25), (Vec2::new(1100.0, 700.0), 1.0)] {
        let (mut harness, track) = editor_window(size, zoom);
        picture(&mut harness, track, 0);
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            let area = panel(&harness);
            let mut places = Vec::new();
            for label in [
                "Level", "Pan", "Tune", "Drive", "Decay", "Cutoff", "+ Effect",
            ] {
                let rect = control(&harness, label);
                assert!(
                    area.contains_rect(rect),
                    "{label} at {size}: {rect} in {area}"
                );
                places.push((label.to_owned(), rect));
            }
            assert_eq!(overlaps(&places), [], "{size} {theme:?}");
            let texts = texts_in(&harness, area);
            for text in ["100", "1k", "10k", "0"] {
                assert!(texts.iter().any(|(t, _)| t == text), "{text} at {size}");
            }
            assert!(facts(&harness).contains("dB"));
        }
    }
}

/// A drag on Decay changes the picture, and no control moves. A second look
/// at the same state starts no new render.
#[test]
fn a_knob_drag_changes_the_picture_and_moves_no_control() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let before = picture(&mut harness, track, 0);
    let (area, text) = (panel(&harness), facts(&harness));
    let controls = control_rects(&harness, area);
    let at = control(&harness, "Decay").center();
    drag(&mut harness, at, at + Vec2::new(0.0, 40.0));
    assert!(value(&harness, track, DECAY) < 0.5);
    let after = picture(&mut harness, track, 0);
    assert_ne!(after, before);
    assert_ne!(facts(&harness), text, "the length follows");
    assert_same_rects(&harness, area, &controls, "a drag on Decay");

    let jobs = controller(&harness).pad_picture_jobs();
    frames(&mut harness, 10);
    assert_eq!(
        controller(&harness).pad_picture_jobs(),
        jobs,
        "no work at rest"
    );
}

/// "M" and "S" of the header mute and solo the pad. The picture stays.
#[test]
fn the_header_mutes_and_solos_the_pad() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let key = picture(&mut harness, track, 0);
    let load = control(&harness, "Load sample…");
    let at = |label: &str| {
        // The switches are in the header row, at the left of "Load sample…".
        let mut found = rects_of(&harness, label);
        found.retain(|r| (r.center().y - load.center().y).abs() < 4.0 && r.right() < load.left());
        found.last().expect("the switch shows").center()
    };
    let (mute, solo) = (at("M"), at("S"));
    let mutes = |harness: &Harness<'static, SounderApp>| -> PadMutes {
        controller(harness).pad_mutes(track).unwrap()
    };
    click_at(&mut harness, mute, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(mutes(&harness).muted[0]);
    click_at(&mut harness, solo, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(mutes(&harness).soloed[0]);
    assert_eq!(control(&harness, "Load sample…"), load);
    assert_eq!(picture(&mut harness, track, 0), key, "the picture stays");
    click_at(&mut harness, mute, Modifiers::NONE);
    click_at(&mut harness, solo, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!mutes(&harness).muted[0] && !mutes(&harness).soloed[0]);
}

/// "▶" starts the pad on the press and ends it on the release. The line of
/// the play position moves over the picture and goes away at its end.
#[test]
fn the_play_button_plays_and_a_line_follows_a_hit() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    picture(&mut harness, track, 0);
    let load = control(&harness, "Load sample…");
    let mut buttons = rects_of(&harness, "▶");
    buttons.retain(|r| (r.center().y - load.center().y).abs() < 4.0);
    controller_mut(&mut harness).sent.clear();
    click_at(&mut harness, buttons[0].center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let sent = std::mem::take(&mut controller_mut(&mut harness).sent);
    let notes = sent.iter().filter(|c| c.starts_with("PadNote")).count();
    assert_eq!(notes, 2, "a start and an end: {sent:?}");

    assert_eq!(play_line(&harness), None);
    controller_mut(&mut harness).report_pads(track, 1);
    frames(&mut harness, 1);
    let first = play_line(&harness).expect("the line shows");
    std::thread::sleep(Duration::from_millis(30));
    frames(&mut harness, 1);
    let second = play_line(&harness).expect("the line shows");
    assert!(second > first, "{first} {second}");
    wait_for(&mut harness, "the end of the sound", |h| {
        play_line(h).is_none()
    });
    // A hit of another pad has no line here.
    controller_mut(&mut harness).report_pads(track, 0b10);
    frames(&mut harness, 1);
    assert_eq!(play_line(&harness), None);
}

/// Give the x of the play line in the device panel.
fn play_line(harness: &Harness<'static, SounderApp>) -> Option<f32> {
    let color = theme::Palette::of(&harness.ctx.global_style().visuals).play;
    let panel = panel(harness);
    let shapes = &harness.output().shapes;
    shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::LineSegment { points, stroke }
            if stroke.color == color && panel.contains(points[0]) =>
        {
            Some(points[0].x)
        }
        _ => None,
    })
}

/// The voice menu of the header selects "Sample". A pad without a sample has
/// a text and the button in its picture, and the controls keep their places.
#[test]
fn a_pad_without_a_sample_tells_what_to_do() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    picture(&mut harness, track, 0);
    let area = panel(&harness);
    let (level, effect) = (control(&harness, "Level"), control(&harness, "+ Effect"));
    let voice = control(&harness, "Voice: Kick");
    click_at(&mut harness, voice.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    click_exact(&mut harness, "Sample");
    frames(&mut harness, 3);
    assert_eq!(value(&harness, track, VOICE), 0.0);
    let texts = texts_in(&harness, area);
    assert!(
        texts.iter().any(|(t, _)| t == "Pad 1 has no sample."),
        "{texts:?}"
    );
    assert_eq!(rects_of(&harness, "Load sample…").len(), 1);
    assert_eq!(control(&harness, "Level"), level);
    assert_eq!(control(&harness, "+ Effect"), effect);
    assert_eq!(control(&harness, "Voice: Sample"), voice);
    let button = control(&harness, "Load sample…");
    assert!(button.top() > level.top(), "the button is in the picture");
}

/// A dim control tells its reason, and still works.
#[test]
fn a_control_without_an_effect_tells_the_reason() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let at = control(&harness, "Cutoff").center();
    harness.hover_at(at);
    wait_for(&mut harness, "the reason", |h| {
        shows_text(h, "This does nothing now: the filter is off.")
    });
    let before = value(&harness, track, CUTOFF);
    drag(&mut harness, at, at + Vec2::new(0.0, 40.0));
    assert!(value(&harness, track, CUTOFF) < before);
}

/// An effect of the chain has a button under the picture and changes the
/// picture. Without the output "Pad chain" a text tells that it has no signal.
#[test]
fn an_effect_of_the_pad_shows_and_changes_the_picture() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let before = picture(&mut harness, track, 0);
    let add = control(&harness, "+ Effect").center();
    click_at(&mut harness, add, Modifiers::NONE);
    frames(&mut harness, 3);
    let depth = controller(&harness).history_depth();
    // The browser has a row with the same name at the left of the menu.
    let mut items = rects_of(&harness, "Saturator");
    items.retain(|r| r.left() > harness.state().layout_rects.1.left());
    click_at(&mut harness, items[0].center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).history_depth(), depth + 1);
    let row = control(&harness, "+ Effect");
    let button = control(&harness, "Saturator");
    assert!((button.center().y - row.center().y).abs() < 3.0, "{button}");
    assert_ne!(picture(&mut harness, track, 0), before);
    assert!(!shows_text(&harness, "The effects get no signal"));

    set(&mut harness, track, pad_param(0, OUTPUT), 0.0);
    assert!(shows_text(&harness, "The effects get no signal"));

    // The button goes to the controls of the effect.
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 20);
    assert!(
        !rects_of(&harness, "+ Effect").contains(&row),
        "the panel scrolled to the controls of the effect"
    );
}

/// A plugin is not in the picture: a text tells it (PE-2).
#[test]
fn a_plugin_of_the_pad_has_a_text() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let chain = ChainRef::Pad(track, 0);
    let live = controller_mut(&mut harness);
    live.insert_chain_device(
        chain,
        None,
        &crate::controller::DeviceChoice::Builtin(DeviceKind::Eq),
    )
    .unwrap();
    live.make_pad_plugin(track, 0);
    picture(&mut harness, track, 0);
    assert!(shows_text(&harness, "Without "));
}

/// The selected pad is the same in the device panel and in the step view (PE-5).
#[test]
fn the_step_view_and_the_panel_share_the_selected_pad() {
    let (mut harness, _, track) = space::step_window();
    let row = drums::pad_rect(&harness.ctx, track, 5).expect("the pads show");
    click_at(&mut harness, row.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let target = sounder_engine::ChannelTarget::Track(track);
    harness.state_mut().view = View::Session;
    harness.state_mut().devices.show_channel(target);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    assert!(shows_text(&harness, "Pad 6 · "));
}

/// A right-click on a control of the pad has the MIDI learn and the automation.
#[test]
fn the_controls_of_the_pad_keep_their_menus() {
    let (mut harness, track) = editor_window(SIZE, 1.0);
    let at = control(&harness, "Pan").center();
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(&mut harness, events);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Add automation"));
    assert!(shows_text(&harness, "MIDI learn"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    drag(&mut harness, at, at + Vec2::new(0.0, 30.0));
    assert!(value(&harness, track, pad_param(0, PAN)) < 0.0);
}

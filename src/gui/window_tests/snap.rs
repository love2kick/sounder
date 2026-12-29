//! Window tests of phase 219: the steps and the marks of knobs, sliders and handles.

use sounder_dsp::effects::{filter, utility::GAIN};
use sounder_engine::ChannelParam;
use sounder_model::DeviceKind;

use super::*;
use crate::controller::DeviceChoice;

type Window = Harness<'static, SounderApp>;

/// A window whose device panel shows a device of `kind`, with parameter `index` at `value`.
fn window_with(kind: DeviceKind, index: usize, value: f32) -> (Window, DeviceId) {
    let (mut harness, [track, _]) = midi_window();
    let channel = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(&mut harness)
        .insert_device(channel, None, &choice)
        .unwrap();
    controller_mut(&mut harness)
        .set_device_param(id, index, value)
        .unwrap();
    harness.state_mut().devices.show_channel(channel);
    harness.state_mut().devices.select_device(channel, id);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 8);
    (harness, id)
}

fn gain_window(db: f32) -> (Window, DeviceId) {
    window_with(DeviceKind::Utility, GAIN, db)
}

fn param(harness: &Window, id: DeviceId, index: usize) -> f32 {
    controller(harness).project().device(id).unwrap().params[index]
}

/// The knob of the device panel with the name `label`.
fn knob(harness: &Window, label: &str) -> Pos2 {
    let panel = harness.state().layout_rects.1;
    let mut rects = rects_of(harness, label);
    rects.retain(|rect| panel.contains(rect.center()));
    let rect = rects.last().unwrap_or_else(|| panic!("no {label}"));
    rect.center()
}

fn button(at: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    }
}

/// Drag from `at` along `way` in steps of `step` points, and give the gain after each one.
fn gains(harness: &mut Window, id: DeviceId, (at, way): (Pos2, Vec2), keys: Modifiers) -> Vec<f32> {
    let count = way.length().round() as usize;
    let events = |list| VecDeque::from([list]);
    play(
        harness,
        events(vec![Event::ModifiersChanged(keys), Event::PointerMoved(at)]),
    );
    play(harness, events(vec![button(at, true, keys)]));
    let mut list = Vec::new();
    for n in 1..=count {
        let to = at + way * n as f32 / count as f32;
        play(harness, events(vec![Event::PointerMoved(to)]));
        list.push(param(harness, id, GAIN));
    }
    play(harness, events(vec![button(at + way, false, keys)]));
    let free = Event::ModifiersChanged(Modifiers::NONE);
    play(harness, events(vec![free]));
    list
}

fn up(harness: &Window, points: f32) -> (Pos2, Vec2) {
    (knob(harness, "Gain"), Vec2::new(0.0, -points))
}

fn is_step(value: f32, steps: f32) -> bool {
    (value * steps - (value * steps).round()).abs() < 1e-3
}

#[test]
fn a_mark_holds_a_knob_and_the_drag_goes_on() {
    let (mut harness, id) = gain_window(-4.0);
    let way = up(&harness, 40.0);
    let list = gains(&mut harness, id, way, Modifiers::NONE);
    let held = list.iter().filter(|db| **db == 0.0).count();
    assert!((8..=13).contains(&held), "{held} points: {list:?}");
    for pair in list.windows(2) {
        assert!((0.0..=1.01).contains(&(pair[1] - pair[0])), "{list:?}");
    }
    assert!(*list.last().unwrap() > 5.0, "{list:?}");
    assert!(list.iter().all(|db| is_step(*db, 2.0)), "{list:?}");
}

#[test]
fn shift_gives_fine_steps_without_marks() {
    let (mut harness, id) = gain_window(-0.4);
    let way = up(&harness, 40.0);
    let list = gains(&mut harness, id, way, Modifiers::SHIFT);
    assert!(list.iter().all(|db| is_step(*db, 10.0)), "{list:?}");
    let held = list.iter().filter(|db| **db == 0.0).count();
    assert!((1..=4).contains(&held), "{list:?}");
    let last = *list.last().unwrap();
    assert!((0.6..=1.2).contains(&last), "{list:?}");
}

#[test]
fn ctrl_goes_from_mark_to_mark() {
    let (mut harness, id) = gain_window(-4.0);
    let way = up(&harness, 60.0);
    let mut list = gains(&mut harness, id, way, Modifiers::COMMAND | Modifiers::CTRL);
    list.dedup();
    assert_eq!(list, [-4.0, 0.0, 6.0, 12.0]);
}

#[test]
fn a_value_between_two_steps_moves_with_the_hand_only() {
    let (mut harness, id) = gain_window(-3.37);
    let at = knob(&harness, "Gain");
    let depth = controller(&harness).history_depth();
    let still = gains(&mut harness, id, (at, Vec2::ZERO), Modifiers::NONE);
    assert!(still.is_empty());
    frames(&mut harness, 1);
    assert_eq!(param(&harness, id, GAIN), -3.37, "a click");
    assert_eq!(controller(&harness).history_depth(), depth);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 6);
    let way = up(&harness, 12.0);
    let list = gains(&mut harness, id, way, Modifiers::NONE);
    let first = list.iter().find(|db| **db != -3.37).unwrap();
    assert!(*first > -3.37 && is_step(*first, 2.0), "{list:?}");
    controller_mut(&mut harness)
        .set_device_param(id, GAIN, -3.37)
        .unwrap();
    frames(&mut harness, 3);
    let way = up(&harness, 12.0);
    let list = gains(&mut harness, id, (way.0, -way.1), Modifiers::NONE);
    let first = list.iter().find(|db| **db != -3.37).unwrap();
    assert!(*first < -3.37 && is_step(*first, 2.0), "{list:?}");
}

#[test]
fn the_setting_turns_the_marks_off_and_the_steps_stay() {
    let (mut harness, id) = gain_window(-4.0);
    harness
        .state_mut()
        .update_settings(|settings| settings.knob_marks = false);
    let way = up(&harness, 40.0);
    let list = gains(&mut harness, id, way, Modifiers::NONE);
    let held = list.iter().filter(|db| **db == 0.0).count();
    assert!((1..=2).contains(&held), "{list:?}");
    assert!(list.iter().all(|db| is_step(*db, 2.0)), "{list:?}");
}

#[test]
fn the_general_tab_has_the_switch_of_the_marks() {
    let mut harness = window();
    press_key(&mut harness, Key::Comma, Modifiers::COMMAND);
    frames(&mut harness, 3);
    click_exact(&mut harness, "General");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Marks hold a knob");
    frames(&mut harness, 2);
    assert!(!harness.state().settings.saved().knob_marks);
}

#[test]
fn a_typed_value_and_the_default_are_exact() {
    let (mut harness, id) = gain_window(0.0);
    let at = knob(&harness, "Gain");
    let type_text_at = |harness: &mut Window, text: Option<&str>| {
        frames(harness, 10);
        click_at(harness, at, Modifiers::NONE);
        wait_for(harness, "the text field", |h| {
            h.ctx.memory(|memory| memory.focused().is_some())
        });
        if let Some(text) = text {
            press_key(harness, Key::A, Modifiers::COMMAND);
            type_text(harness, text);
        }
        press_key(harness, Key::Enter, Modifiers::NONE);
        frames(harness, 3);
    };
    type_text_at(&mut harness, Some("-3.37 dB"));
    assert_eq!(param(&harness, id, GAIN), -3.37);
    // Enter without an edit keeps the digits that the text does not show.
    type_text_at(&mut harness, None);
    assert_eq!(param(&harness, id, GAIN), -3.37);
    // The default of the rate of Redux is between two steps of 100 Hz.
    let rate = sounder_dsp::effects::redux::RATE;
    let (mut harness, id) = window_with(DeviceKind::Redux, rate, 5_000.0);
    let at = knob(&harness, "Rate");
    space::double_click(&mut harness, at);
    frames(&mut harness, 2);
    assert_eq!(param(&harness, id, rate), 11_025.0);
}

#[test]
fn the_wheel_moves_in_steps_and_stops_at_a_mark() {
    let (mut harness, id) = gain_window(-1.37);
    let at = knob(&harness, "Gain");
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(&mut harness, 4);
    let mut list = Vec::new();
    for _ in 0..4 {
        harness.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        frames(&mut harness, 1);
        list.push(param(&harness, id, GAIN));
    }
    assert_eq!(list, [-1.0, -0.5, 0.0, 0.5]);
}

#[test]
fn a_handle_of_a_graph_moves_in_steps() {
    let (mut harness, id) = window_with(DeviceKind::Filter, filter::CUTOFF, 640.3);
    let old = param(&harness, id, filter::RESONANCE);
    let at = knob(&harness, "Filter handle");
    drag(&mut harness, at, at + Vec2::new(20.0, 0.0));
    let hz = param(&harness, id, filter::CUTOFF);
    assert!(hz > 700.0, "{hz}");
    assert!(is_step(hz, if hz < 1_000.0 { 1.0 } else { 0.1 }), "{hz}");
    let resonance = param(&harness, id, filter::RESONANCE);
    assert_eq!(resonance.to_bits(), old.to_bits(), "the other axis");
}

/// The fader and the pan of the mixer: no jump at a press, steps, and the mark at the center.
#[test]
fn a_fader_and_a_pan_have_steps_and_marks() {
    let (mut harness, [track, _]) = midi_window();
    harness.state_mut().view = View::Mixer;
    let target = ChannelTarget::Track(track);
    let gain = sounder_ui::level::fader_to_gain(-3.37);
    for change in [ChannelParam::Volume(gain), ChannelParam::Pan(-0.123)] {
        controller_mut(&mut harness)
            .set_channel(target, change)
            .unwrap();
    }
    frames(&mut harness, 5);
    let channel = |h: &Window| *controller(h).project().channel(target).unwrap();
    let name = mixer::control(&harness, target, "Pan");
    let fader = controls(&harness)
        .into_iter()
        .filter(|(_, role, _)| *role == egui::Role::Slider)
        .map(|(_, _, rect)| rect)
        .filter(|rect| rect.height() > 100.0)
        .find(|rect| name.expand(8.0).x_range().contains(rect.center().x))
        .expect("the fader");
    let range = fader.y_range().shrink(7.0);
    let y = |db: f32| egui::remap(db, -60.0..=12.0, range.max..=range.min);
    let handle = Pos2::new(fader.center().x, y(-3.37) + 3.0);
    click_at(&mut harness, handle, Modifiers::NONE);
    assert_eq!(channel(&harness).volume.to_bits(), gain.to_bits());
    drag(&mut harness, handle, handle + Vec2::new(0.0, 30.0));
    let db = sounder_ui::level::gain_to_fader(channel(&harness).volume);
    assert!(db < -7.0 && is_step(db, 2.0), "{db}");

    let pan = mixer::control(&harness, target, "Pan");
    let part = pan.width() / 2.0;
    let from = pan.center();
    drag(&mut harness, from, from + Vec2::new(0.123 * part, 0.0));
    assert_eq!(channel(&harness).pan, 0.0);
    drag(&mut harness, from, from + Vec2::new(0.4 * part, 0.0));
    let value = channel(&harness).pan;
    assert!(value > 0.3 && is_step(value, 100.0), "{value}");
}

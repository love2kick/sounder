//! Window tests of phase 195: the mouse wheel on knobs and sliders. A frame of the
//! test window is 0.25 s long.

use sounder_dsp::effects::filter::CUTOFF;
use sounder_engine::{ChannelTarget, DeviceId};
use sounder_model::DeviceKind;

use super::*;
use crate::controller::DeviceChoice;

type Window = Harness<'static, SounderApp>;

/// A window with two MIDI tracks. The first one has a filter, and the device panel
/// shows it.
fn filter_window() -> (Window, DeviceId) {
    window_with(DeviceKind::Filter)
}

fn window_with(kind: DeviceKind) -> (Window, DeviceId) {
    let (mut harness, [track, _]) = midi_window();
    let channel = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(&mut harness)
        .insert_device(channel, None, &choice)
        .unwrap();
    harness.state_mut().devices.show_channel(channel);
    harness.state_mut().devices.select_device(channel, id);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 8);
    (harness, id)
}

/// The position (0 to 1) of the cutoff knob.
fn cutoff(harness: &Window, id: DeviceId) -> f32 {
    let value = controller(harness).project().device(id).unwrap().params[CUTOFF];
    sounder_engine::device_params(DeviceKind::Filter)[CUTOFF].to_normalized(value)
}

/// The knob of the device panel with the name `label`.
fn knob(harness: &Window, label: &str) -> Pos2 {
    let panel = harness.state().layout_rects.1;
    let mut rects = rects_of(harness, label);
    rects.retain(|rect| panel.contains(rect.center()));
    rects
        .last()
        .unwrap_or_else(|| panic!("no {label}"))
        .center()
}

/// Turn the wheel in one frame.
fn turn(harness: &mut Window, unit: egui::MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
    let held = Event::ModifiersChanged(modifiers);
    harness.input_mut().events.push(held);
    harness.input_mut().events.push(Event::MouseWheel {
        unit,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers,
    });
    frames(harness, 1);
    let free = Event::ModifiersChanged(Modifiers::NONE);
    harness.input_mut().events.push(free);
    frames(harness, 1);
}

/// Turn the wheel by one step up.
fn step(harness: &mut Window) {
    let line = egui::MouseWheelUnit::Line;
    turn(harness, line, Vec2::new(0.0, 1.0), Modifiers::NONE);
}

fn point(harness: &mut Window, at: Pos2, count: usize) {
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(harness, count);
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

fn assert_near(value: f32, wanted: f32) {
    assert!((value - wanted).abs() < 1e-3, "{value}, not {wanted}");
}

#[test]
fn five_steps_on_a_knob_after_a_rest_are_one_undo_step() {
    let (mut harness, id) = filter_window();
    // Down first: the default is at the end of the range.
    let at = knob(&harness, "Cutoff");
    drag(&mut harness, at, at + Vec2::new(0.0, 40.0));
    frames(&mut harness, 4);
    let start = cutoff(&harness, id);
    let steps = depth(&harness);
    point(&mut harness, at + Vec2::new(1.0, 0.0), 1);
    point(&mut harness, at, 3);
    for _ in 0..5 {
        step(&mut harness);
    }
    // Each step ends on a useful value, and a mark can stop one of them.
    let after = cutoff(&harness, id);
    assert!((0.035..0.052).contains(&(after - start)), "{start} {after}");
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(knob(&harness, "Cutoff"), at, "the panel does not scroll");
    // Shift gives fine steps. After a pause it is a new undo step.
    frames(&mut harness, 4);
    let line = egui::MouseWheelUnit::Line;
    turn(&mut harness, line, Vec2::new(0.0, 1.0), Modifiers::SHIFT);
    assert_near(cutoff(&harness, id), after + 0.001);
    assert_eq!(depth(&harness), steps + 2);
    // A drag directly after the wheel has its own step.
    drag(&mut harness, at, at + Vec2::new(0.0, 20.0));
    assert_eq!(depth(&harness), steps + 3);
    for _ in 0..3 {
        controller_mut(&mut harness).undo().unwrap();
    }
    assert_near(cutoff(&harness, id), start);
}

#[test]
fn a_scroll_of_the_panel_changes_no_value() {
    let (mut harness, id) = filter_window();
    let at = knob(&harness, "Cutoff");
    drag(&mut harness, at, at + Vec2::new(0.0, 40.0));
    frames(&mut harness, 4);
    let project = controller(&harness).project().revision();
    // The movement starts on the panel and passes the knob.
    let panel = harness.state().layout_rects.1;
    let empty = Pos2::new(panel.right() - 30.0, panel.bottom() - 10.0);
    point(&mut harness, empty, 4);
    step(&mut harness);
    for _ in 0..12 {
        point(&mut harness, at, 1);
        step(&mut harness);
    }
    // The movement starts too early after the pointer came.
    point(&mut harness, empty, 4);
    point(&mut harness, at, 1);
    for _ in 0..12 {
        step(&mut harness);
    }
    // The hand goes on without a movement of the pointer: the knob waits.
    frames(&mut harness, 8);
    step(&mut harness);
    // Ctrl, a movement to the side and a touchpad below one step.
    point(&mut harness, empty, 2);
    let line = egui::MouseWheelUnit::Line;
    let up = Vec2::new(0.0, 1.0);
    for (delta, modifiers) in [
        (up, Modifiers::COMMAND | Modifiers::CTRL),
        (Vec2::new(1.0, 0.0), Modifiers::NONE),
    ] {
        point(&mut harness, at - Vec2::new(8.0, 0.0), 1);
        point(&mut harness, at, 4);
        turn(&mut harness, line, delta, modifiers);
        frames(&mut harness, 4);
    }
    assert_eq!(controller(&harness).project().revision(), project);
    // A touchpad gives many small movements.
    let start = cutoff(&harness, id);
    point(&mut harness, empty, 2);
    point(&mut harness, at, 4);
    for n in 1..=12 {
        let small = Vec2::new(0.2, -5.0);
        let point = egui::MouseWheelUnit::Point;
        turn(&mut harness, point, small, Modifiers::NONE);
        let steps = (n / 8) as f32;
        assert_near(cutoff(&harness, id), start - 0.01 * steps);
    }
}

#[test]
fn the_switch_turns_the_wheel_off() {
    let (mut harness, _) = filter_window();
    harness
        .state_mut()
        .update_settings(|settings| settings.wheel_knobs = false);
    let at = knob(&harness, "Cutoff");
    point(&mut harness, at, 4);
    let project = controller(&harness).project().revision();
    let line = egui::MouseWheelUnit::Line;
    for _ in 0..3 {
        let down = Vec2::new(0.0, -1.0);
        turn(&mut harness, line, down, Modifiers::NONE);
    }
    assert_eq!(controller(&harness).project().revision(), project);
}

#[test]
fn the_general_tab_has_the_switch() {
    let mut harness = window();
    press_key(&mut harness, Key::Comma, Modifiers::COMMAND);
    frames(&mut harness, 3);
    click_exact(&mut harness, "General");
    frames(&mut harness, 2);
    click_exact(&mut harness, "The mouse wheel turns knobs");
    frames(&mut harness, 2);
    assert!(!harness.state().settings.saved().wheel_knobs);
}

#[test]
fn a_menu_of_steps_moves_by_one_step() {
    let (mut harness, id) = window_with(DeviceKind::BeatRepeat);
    let infos = sounder_engine::device_params(DeviceKind::BeatRepeat);
    let index = infos.iter().position(|i| i.steps.len() > 2).unwrap();
    let value = |h: &Window| controller(h).project().device(id).unwrap().params[index];
    let start = value(&harness);
    let label = labels_with(&harness, &format!("{}: ", infos[index].name));
    let at = knob(&harness, &label[0]);
    point(&mut harness, at, 4);
    step(&mut harness);
    assert_eq!(value(&harness), start + 1.0);
}

#[test]
fn the_list_of_a_plugin_and_the_knobs_of_a_synth_turn_too() {
    let (mut harness, track) = super::automation_chooser::big_plugin_window();
    let device = controller(&harness).project().track(track).unwrap().devices[0].id;
    let owner = sounder_plugin::Owner::Device(device);
    harness.state_mut().plugin_params.open(owner);
    frames(&mut harness, 3);
    let name = *rects_of(&harness, "Knob 3").last().expect("the list shows");
    let value = |h: &Window| {
        controller(h)
            .project()
            .device(device)
            .unwrap()
            .params
            .clone()
    };
    let before = value(&harness);
    let steps = depth(&harness);
    point(
        &mut harness,
        Pos2::new(name.left() + 190.0, name.center().y),
        4,
    );
    step(&mut harness);
    step(&mut harness);
    frames(&mut harness, 1);
    let after = value(&harness);
    let changed: Vec<usize> = (0..after.len())
        .filter(|&n| before.get(n).copied().unwrap_or_default() != after[n])
        .collect();
    assert_eq!(changed, [3], "{after:?}");
    assert_eq!(depth(&harness), steps + 1);
}

#[test]
fn a_knob_of_an_instrument_turns() {
    let (mut harness, [track, _]) = super::automation_chooser::synth_window();
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 8);
    let params = |h: &Window| {
        let track = controller(h).project().track(track).unwrap();
        track.instrument.as_ref().unwrap().params.clone()
    };
    let before = params(&harness);
    let page = knob(&harness, "Filter");
    click_at(&mut harness, page, Modifiers::NONE);
    frames(&mut harness, 3);
    let at = knob(&harness, "Cutoff");
    point(&mut harness, at, 4);
    let line = egui::MouseWheelUnit::Line;
    let down = Vec2::new(0.0, -1.0);
    turn(&mut harness, line, down, Modifiers::NONE);
    assert_ne!(params(&harness), before);
}

/// The macros of a rack and the knobs of a Sounder Patch.
#[test]
fn a_macro_and_a_knob_of_a_patch_turn() {
    use crate::controller::{InstrumentChoice, NewTrack};
    let (mut harness, _) = midi_window();
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(Some(rack)), None)
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 8);
    let instrument = |h: &Window| {
        let track = controller(h).project().track(track).unwrap();
        track.instrument.clone().unwrap()
    };
    let name = instrument(&harness).rack.unwrap().macro_name(0).to_string();
    let at = knob(&harness, &name);
    point(&mut harness, at, 4);
    let steps = depth(&harness);
    step(&mut harness);
    step(&mut harness);
    assert_near(instrument(&harness).params[0], 0.02);
    assert_eq!(depth(&harness), steps + 1);

    // The knob of a module in the graph changes the patch.
    let patch = small_patch();
    let view = patch_editor::View::Graph;
    let owner = patch_window(&mut harness, patch.clone(), view);
    let ctx = harness.ctx.clone();
    harness.state_mut().set_panel_height(&ctx, 520.0);
    frames(&mut harness, 3);
    let graph = rects_of(&harness, patch_editor::GRAPH_LABEL)[0];
    let title = graph.min + Vec2::new(20.0 + 190.0 + 40.0, 30.0 + 8.0);
    click_at(&mut harness, title, Modifiers::NONE);
    frames(&mut harness, 3);
    let osc = &patch.graph.modules[1];
    let specs = osc.param_specs();
    let index = specs.iter().position(|spec| spec.steps.is_empty()).unwrap();
    let at = knob(&harness, &specs[index].name);
    let steps = depth(&harness);
    point(&mut harness, at, 4);
    step(&mut harness);
    step(&mut harness);
    let now = controller(&harness).patch(owner).unwrap();
    assert_ne!(now.graph.modules[1].params, osc.params);
    assert_eq!(depth(&harness), steps + 1);
}

//! Window tests of phase 166: the reverb with its two pictures.

use sounder_dsp::effects::reverb::{
    BALANCE, DAMPING, DECAY, DUCKING, FREEZE, HIGH_CUT, HIGH_FREQ, Kind, LOW_CUT, LOW_DECAY,
    LOW_FREQ, MIX, PRE_DELAY, SIZE, TYPE, start_values,
};
use sounder_engine::ChannelTarget;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

pub(super) type Window = Harness<'static, SounderApp>;

/// The names of the pictures for the clicks.
const TIME: &str = "Reverb time picture";
const TONE: &str = "Reverb frequency picture";

/// The names of all handles.
const HANDLES: [&str; 7] = [
    "Decay handle",
    "Pre-delay handle",
    "Balance handle",
    "Low decay handle",
    "Damping handle",
    "Low cut handle",
    "High cut handle",
];

/// Open a window with a new reverb on a new track.
fn reverb_window(
    size: Vec2,
    kind: NewTrack,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    device_window(DeviceKind::Reverb, TIME, size, kind, change)
}

/// Open a window with a new `device` on a new track and wait for its `picture`.
pub(super) fn device_window(
    device: DeviceKind,
    picture: &str,
    size: Vec2,
    kind: NewTrack,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    let mut harness = window_with(change);
    harness.set_size(size);
    let track = controller_mut(&mut harness).add_track(kind, None).unwrap();
    let target = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(device);
    let id = controller_mut(&mut harness)
        .insert_device(target, None, &choice)
        .unwrap();
    harness.state_mut().devices.select_device(target, id);
    wait_for(&mut harness, "the panel", |h| {
        !rects_of(h, picture).is_empty()
    });
    frames(&mut harness, 4);
    (harness, id)
}

fn standard() -> (Window, DeviceId) {
    reverb_window(super::SIZE, NewTrack::Midi(None), |_| {})
}

pub(super) fn edit(harness: &mut Window, id: DeviceId, changes: &[(usize, f32)]) {
    controller_mut(harness)
        .edit_device(id, "Edit", changes)
        .unwrap();
    frames(harness, 2);
}

pub(super) fn values(harness: &Window, id: DeviceId) -> Vec<f32> {
    let device = controller(harness).project().device(id);
    device.unwrap().params.clone()
}

pub(super) fn value(harness: &Window, id: DeviceId, index: usize) -> f32 {
    values(harness, id)[index]
}

/// The control `label` in the device panel.
pub(super) fn control(harness: &Window, label: &str) -> Rect {
    let panel = panel(harness);
    let mut found = rects_of(harness, label);
    found.retain(|rect| panel.contains(rect.center()));
    assert_eq!(found.len(), 1, "{label}: {found:?}");
    found[0]
}

pub(super) fn center(harness: &Window, label: &str) -> Pos2 {
    control(harness, label).center()
}

pub(super) fn click(harness: &mut Window, label: &str) {
    let at = center(harness, label);
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 2);
}

/// Drag the handle `label` by `by`. Give its place before the drag.
pub(super) fn drag_by(harness: &mut Window, label: &str, by: Vec2, keys: Modifiers) -> Pos2 {
    let from = center(harness, label);
    let events = ui_driver::drag_events(from, from + by, keys);
    play(harness, events);
    frames(harness, 2);
    from
}

pub(super) fn double_click(harness: &mut Window, label: &str) {
    let at = center(harness, label);
    super::space::double_click(harness, at);
    frames(harness, 2);
}

/// Open the menu at `at` and click the item `label` that is the nearest one.
pub(super) fn menu(harness: &mut Window, at: Pos2, label: &str) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 2);
    let near = |a: &Rect| a.left_top().distance(at);
    let items = super::menu_keys::entries(harness, label);
    let item = items
        .iter()
        .map(|(rect, _)| rect)
        .min_by(|a, b| near(a).total_cmp(&near(b)));
    let item = item.unwrap_or_else(|| panic!("no {label}")).center();
    click_at(harness, item, Modifiers::NONE);
    frames(harness, 2);
}

/// Move the pointer to `at` without a click.
pub(super) fn hover(harness: &mut Window, at: Pos2) {
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(harness, 3);
}

/// Turn the wheel up by 40 points (one step) at `at` and wait for its end.
pub(super) fn wheel(harness: &mut Window, at: Pos2) {
    hover(harness, at);
    harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 40.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    frames(harness, 20);
}

pub(super) fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

pub(super) fn undo(harness: &mut Window) {
    controller_mut(harness).undo().unwrap();
    frames(harness, 2);
}

pub(super) fn near(value: f32, wanted: f32, part: f32) {
    assert!((value / wanted - 1.0).abs() < part, "{value}, not {wanted}");
}

#[test]
fn a_new_reverb_is_a_hall_and_a_button_changes_the_type_in_one_undo_step() {
    let (mut harness, id) = standard();
    assert_eq!(values(&harness, id), start_values());
    assert_eq!(value(&harness, id, TYPE), Kind::Hall.value());
    let steps = depth(&harness);
    for (n, kind) in [Kind::Plate, Kind::Classic, Kind::Ambience, Kind::Room]
        .into_iter()
        .enumerate()
    {
        click(&mut harness, kind.name());
        assert_eq!(value(&harness, id, TYPE), kind.value());
        assert_eq!(depth(&harness), steps + n + 1);
    }
    // A click on the present type is no change.
    click(&mut harness, "Room");
    assert_eq!(depth(&harness), steps + 4);
    undo(&mut harness);
    assert_eq!(value(&harness, id, TYPE), Kind::Ambience.value());
    // The other values stay.
    assert_eq!(value(&harness, id, DAMPING), start_values()[DAMPING]);
}

#[test]
fn a_drag_of_the_decay_is_one_undo_step_and_shift_is_fine() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    drag_by(
        &mut harness,
        "Decay handle",
        Vec2::new(-60.0, 5.0),
        Modifiers::NONE,
    );
    let coarse = value(&harness, id, DECAY);
    assert!(coarse > 0.8 && coarse < 1.6, "{coarse} s");
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);

    drag_by(
        &mut harness,
        "Decay handle",
        Vec2::new(-60.0, 5.0),
        Modifiers::SHIFT,
    );
    let fine = value(&harness, id, DECAY);
    assert!(fine < 1.99 && fine > 1.7, "{fine} s");
    double_click(&mut harness, "Decay handle");
    assert_eq!(value(&harness, id, DECAY), 2.0);
    // Without a change there is no undo step.
    let steps = depth(&harness);
    double_click(&mut harness, "Decay handle");
    assert_eq!(depth(&harness), steps);
}

/// The time axis stays during a drag: the handle follows the pointer. After
/// the release the axis fits again.
#[test]
fn the_time_axis_does_not_move_during_a_drag() {
    let (mut harness, _) = standard();
    let from = center(&harness, "Decay handle");
    let press = |pressed: bool, at: Pos2| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    hover(&mut harness, from);
    harness.input_mut().events.push(press(true, from));
    frames(&mut harness, 1);
    for step in 1..=8 {
        let at = from - Vec2::new(12.0 * step as f32, 0.0);
        harness.input_mut().events.push(Event::PointerMoved(at));
        frames(&mut harness, 2);
        let handle = center(&harness, "Decay handle");
        // A mark can hold the handle for a short way.
        assert!((handle.x - at.x).abs() < 8.0, "{handle:?}, {at:?}");
    }
    let at = from - Vec2::new(96.0, 0.0);
    harness.input_mut().events.push(press(false, at));
    frames(&mut harness, 3);
    let fit = center(&harness, "Decay handle");
    assert!((fit.x - from.x).abs() < 12.0, "{fit:?}, {from:?}");
}

#[test]
fn the_handles_of_the_time_picture_change_their_values() {
    let (mut harness, id) = standard();
    drag_by(
        &mut harness,
        "Pre-delay handle",
        Vec2::new(40.0, 0.0),
        Modifiers::NONE,
    );
    let pre_delay = value(&harness, id, PRE_DELAY);
    assert!(pre_delay > 0.05 && pre_delay <= 0.2, "{pre_delay} s");
    double_click(&mut harness, "Pre-delay handle");
    assert_eq!(value(&harness, id, PRE_DELAY), 0.01);

    let steps = depth(&harness);
    drag_by(
        &mut harness,
        "Balance handle",
        Vec2::new(-40.0, -20.0),
        Modifiers::NONE,
    );
    let (balance, size) = (value(&harness, id, BALANCE), value(&harness, id, SIZE));
    assert!(balance > 0.2 && balance < 0.6, "{balance}");
    assert!((size - 0.5).abs() < 0.02, "{size}");
    assert_eq!(depth(&harness), steps + 1);
    // The handle is under the pointer again.
    drag_by(
        &mut harness,
        "Balance handle",
        Vec2::new(0.0, 300.0),
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, BALANCE), -1.0);
    double_click(&mut harness, "Balance handle");
    assert_eq!(value(&harness, id, BALANCE), 0.0);
}

#[test]
fn the_wheel_and_a_drag_with_alt_change_only_the_size() {
    let (mut harness, id) = standard();
    let mut expected = values(&harness, id);
    let area = control(&harness, TIME);
    let free = area.min + area.size() * Vec2::new(0.6, 0.3);
    for at in [free, center(&harness, "Decay handle")] {
        wheel(&mut harness, at);
        expected[SIZE] += 0.02;
        near(value(&harness, id, SIZE), expected[SIZE], 0.002);
    }
    let events = ui_driver::drag_events(free, free - Vec2::new(40.0, 0.0), Modifiers::ALT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    let size = value(&harness, id, SIZE);
    assert!(size < 0.6 && size > 0.5, "{size}");
    expected[SIZE] = size;
    assert_eq!(values(&harness, id), expected);
    // A drag without Alt does nothing.
    drag(&mut harness, free, free - Vec2::new(40.0, 0.0));
    assert_eq!(values(&harness, id), expected);
}

#[test]
fn the_handles_of_the_frequency_picture_change_their_values() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    drag_by(
        &mut harness,
        "Low decay handle",
        Vec2::new(20.0, 25.0),
        Modifiers::NONE,
    );
    let (hz, low) = (
        value(&harness, id, LOW_FREQ),
        value(&harness, id, LOW_DECAY),
    );
    assert!(hz > 400.0 && hz < 700.0, "{hz} Hz");
    assert!(low > 0.3 && low < 0.8, "{low}");
    assert_eq!(depth(&harness), steps + 1);
    double_click(&mut harness, "Low decay handle");
    assert_eq!(value(&harness, id, LOW_DECAY), 1.0);

    // The handle of the damping stays on its curve, under the pointer.
    let by = Vec2::new(-15.0, 20.0);
    let from = drag_by(&mut harness, "Damping handle", by, Modifiers::NONE);
    let handle = center(&harness, "Damping handle");
    assert!((handle - from - by).length() < 1.5, "{handle:?} {from:?}");
    assert!(value(&harness, id, DAMPING) > start_values()[DAMPING] + 0.05);
    assert!(value(&harness, id, HIGH_FREQ) < 5_000.0);
    drag_by(
        &mut harness,
        "Damping handle",
        Vec2::new(0.0, -120.0),
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, DAMPING), 0.0);
    double_click(&mut harness, "Damping handle");
    assert_eq!(value(&harness, id, DAMPING), 0.5);

    for (label, index, by) in [
        ("Low cut handle", LOW_CUT, 50.0),
        ("High cut handle", HIGH_CUT, -50.0),
    ] {
        let off = value(&harness, id, index);
        drag_by(&mut harness, label, Vec2::new(by, 0.0), Modifiers::NONE);
        let moved = (value(&harness, id, index) / off).log2().abs();
        assert!(moved > 2.0 && moved < 4.0, "{label}: {moved} octaves");
        // At the edge the cut is off again.
        drag_by(
            &mut harness,
            label,
            Vec2::new(-2.0 * by, 0.0),
            Modifiers::NONE,
        );
        assert_eq!(value(&harness, id, index), off, "{label}");
    }
}

#[test]
fn classic_has_its_five_controls_and_the_handle_moves_the_size() {
    let (mut harness, id) = standard();
    click(&mut harness, "Classic");
    let shown = HANDLES.map(|label| rects_of(&harness, label).len());
    assert_eq!(shown, [1, 1, 0, 0, 0, 0, 0]);
    let before = values(&harness, id);
    let by = Vec2::new(-20.0, 0.0);
    let from = drag_by(&mut harness, "Decay handle", by, Modifiers::NONE);
    let after = values(&harness, id);
    assert!(after[SIZE] < before[SIZE] - 0.02, "{}", after[SIZE]);
    assert_eq!(after[DECAY], before[DECAY]);
    drag_by(
        &mut harness,
        "Decay handle",
        Vec2::new(400.0, 0.0),
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, SIZE), 1.0);
    double_click(&mut harness, "Decay handle");
    assert_eq!(value(&harness, id, SIZE), 0.7);
    assert!((center(&harness, "Decay handle").x - from.x).abs() < 20.0);

    let reason = "Classic has only Size, Damping, Width, Pre-delay and Mix. Select another type.";
    for label in ["Decay", "High cut", "Freeze"] {
        let at = center(&harness, label);
        hover(&mut harness, at);
        wait_for(&mut harness, label, |h| shows_text(h, reason));
        let away = control(&harness, TIME).center();
        hover(&mut harness, away);
        wait_for(&mut harness, "no reason", |h| !shows_text(h, reason));
    }
    // The button and the key do nothing.
    let steps = depth(&harness);
    click(&mut harness, "Freeze");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, FREEZE), 0.0);
    assert_eq!(depth(&harness), steps);
}

#[test]
fn controls_without_an_effect_tell_the_reason() {
    let (mut harness, id) = standard();
    let tells = |h: &mut Window, label: &str, reason: &str| {
        let at = center(h, label);
        hover(h, at);
        wait_for(h, reason, |h| shows_text(h, reason));
    };
    tells(&mut harness, "Low freq", "Low decay is 1.0x.");
    edit(&mut harness, id, &[(DAMPING, 0.0)]);
    tells(&mut harness, "High freq", "Damping is 0.");
    click(&mut harness, "Freeze");
    assert_eq!(value(&harness, id, FREEZE), 1.0);
    assert!(shows_text(&harness, "Frozen"));
    tells(
        &mut harness,
        "Damping",
        "Freeze holds the tail. Turn Freeze off.",
    );
    edit(&mut harness, id, &[(FREEZE, 0.0), (BALANCE, -1.0)]);
    assert!(!shows_text(&harness, "Frozen"));
    tells(
        &mut harness,
        "Decay",
        "Balance is at early only: the tail is off.",
    );
}

#[test]
fn the_menu_of_the_pictures_sets_the_type_the_freeze_and_the_balance() {
    let (mut harness, id) = standard();
    let area = control(&harness, TONE);
    let tone = area.min + area.size() * Vec2::new(0.3, 0.7);
    let area = control(&harness, TIME);
    let time = area.min + area.size() * Vec2::new(0.6, 0.3);
    let steps = depth(&harness);
    menu(&mut harness, tone, "Plate");
    assert_eq!(value(&harness, id, TYPE), Kind::Plate.value());
    menu(&mut harness, time, "Freeze");
    assert_eq!(value(&harness, id, FREEZE), 1.0);
    let handle = center(&harness, "Balance handle");
    for (at, label, balance) in [
        (time, "Early only", -1.0),
        (tone, "Tail only", 1.0),
        (handle, "Early and tail", 0.0),
    ] {
        menu(&mut harness, at, label);
        assert_eq!(value(&harness, id, BALANCE), balance);
    }
    assert_eq!(depth(&harness), steps + 5);
}

/// The buttons of a type and of Freeze have the menu of a parameter.
#[test]
fn the_button_freeze_has_the_learn_of_its_parameter() {
    let (mut harness, id) = standard();
    controller_mut(&mut harness).set_map_mode(true);
    click(&mut harness, "Freeze");
    let learn = sounder_model::LearnTarget::Device(id, FREEZE);
    assert_eq!(controller(&harness).learn_waiting(), Some(learn));
    assert_eq!(value(&harness, id, FREEZE), 0.0);
}

#[test]
fn the_keys_work_only_while_the_pointer_is_on_the_panel() {
    let (mut harness, id) = standard();
    let before = values(&harness, id);
    let at = control(&harness, TIME).center();
    hover(&mut harness, at);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    near(
        value(&harness, id, DECAY),
        2.0 * 2.0_f32.powf(1.0 / 12.0),
        1e-4,
    );
    press_key(&mut harness, Key::ArrowLeft, Modifiers::SHIFT);
    near(
        value(&harness, id, DECAY),
        2.0 * 2.0_f32.powf(0.9 / 12.0),
        1e-4,
    );
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    near(value(&harness, id, MIX), before[MIX] + 0.04, 1e-4);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    press_key(&mut harness, Key::PageUp, Modifiers::SHIFT);
    near(value(&harness, id, PRE_DELAY), 0.016, 1e-4);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, FREEZE), 1.0);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, FREEZE), 0.0);

    let after = values(&harness, id);
    hover(&mut harness, Pos2::new(300.0, 200.0));
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    assert_eq!(values(&harness, id), after);
}

/// Give the live bars that a picture in `area` shows.
pub(super) fn live_bars(h: &Window, area: Rect) -> Vec<Rect> {
    let shapes = h.output().shapes.iter();
    let bars = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Rect(rect) if (rect.rect.width() - 4.0).abs() < 0.01 => Some(rect.rect),
        _ => None,
    });
    bars.filter(|bar| area.contains_rect(*bar) && bar.height() > 1.0)
        .collect()
}

/// The bars show the reports of the engine: the wet level and the ducking.
#[test]
fn the_live_bars_show_the_level_and_the_ducking() {
    let (mut harness, id) = standard();
    let area = control(&harness, TIME);
    let bars = |h: &Window| live_bars(h, area);
    assert!(bars(&harness).is_empty());
    let mut report = |display: f32, reduction: f32| {
        let status = sounder_engine::DeviceStatus {
            peak: 0.5,
            reduction,
            load: 0.0,
            display,
            loudness: None,
        };
        controller_mut(&mut harness).report_device(id, status);
        frames(&mut harness, 1);
        bars(&harness)
    };
    let [level, ducking] = report(-30.0, -15.0)[..] else {
        panic!("two bars")
    };
    assert_eq!(level.left(), area.left());
    assert_eq!(ducking.right(), area.right());
    assert!((ducking.height() * 4.0 - level.height()).abs() < 0.5);
    assert!(report(-120.0, 0.0).is_empty());
}

#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [TIME, TONE, "Classic", "Freeze", "Large", "Mix", "Ducking"];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    for kind in Kind::ALL {
        edit(&mut harness, id, &[(TYPE, kind.value())]);
        assert_eq!(places(&harness), before, "{}", kind.name());
    }
    let long = [
        (DECAY, 30.0),
        (PRE_DELAY, 0.2),
        (BALANCE, -1.0),
        (HIGH_FREQ, 16_000.0),
        (DUCKING, 1.0),
        (FREEZE, 1.0),
    ];
    edit(&mut harness, id, &long);
    assert_eq!(places(&harness), before);
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    frames(&mut harness, 3);
    let pictures = rects_of(&harness, TIME);
    assert_eq!(pictures.len(), 2);
    let widest = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *pictures.iter().max_by(widest).unwrap();
    assert!(large.width() > 500.0 && large.height() > 250.0, "{large:?}");
    // A reverb has no spectrum: a scope would keep the chain awake.
    assert_eq!(controller(&harness).scope(), None);
    // All knobs are in one row, and the row fits under the pictures.
    let below = |label: &str| {
        let rects = rects_of(&harness, label);
        let knob = rects
            .into_iter()
            .find(|r| r.top() >= large.bottom() && r.bottom() < large.bottom() + 90.0);
        knob.unwrap_or_else(|| panic!("no {label}"))
    };
    let tones = rects_of(&harness, TONE);
    let end = tones.iter().map(|r| r.right()).fold(0.0, f32::max);
    assert_eq!(below("Decay").top(), below("Ducking").top());
    assert!(below("Ducking").right() <= end + 1.0);

    let handles = rects_of(&harness, "Decay handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from - Vec2::new(100.0, 0.0));
    let decay = value(&harness, id, DECAY);
    assert!(decay < 1.7 && decay > 1.0, "{decay} s");
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, TIME).is_empty());
}

/// The panel works on an audio track, fits into the device area of a small
/// window, also with large text, and paints in each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    let zooms = [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ];
    for (zoom, theme) in zooms {
        let (harness, _) = reverb_window(Vec2::new(1100.0, 700.0), NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        let labels = [
            TIME, TONE, "Ambience", "Freeze", "Large", "Mix", "Ducking", "Low cut",
        ];
        for label in labels.into_iter().chain(HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, TIME).height() >= 79.0);
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_reverb_panel() {
    let (mut harness, id) = standard();
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("panel: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}

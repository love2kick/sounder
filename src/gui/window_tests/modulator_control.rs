//! Window tests of phase 185: the on switch and the polarity of the modulators, and the
//! modulation of lists and switches.

use sounder_dsp::effects::glue::RATIO;
use sounder_dsp::effects::{beat_repeat, filter, limiter};
use sounder_model::{AutomationTarget, DeviceKind};

use super::*;
use crate::controller::{DeviceChoice, NewTrack};

type Window = Harness<'static, SounderApp>;

/// The parameter "Grid" of the beat repeat.
const GRID: usize = beat_repeat::GRID;

/// Open a window with a `kind` and `lfos` LFOs on a new track.
fn device_with_lfos(kind: DeviceKind, lfos: usize) -> (Window, DeviceId, Vec<DeviceId>) {
    let mut harness = window();
    let c = controller_mut(&mut harness);
    let track = ChannelTarget::Track(c.add_track(NewTrack::Audio, None).unwrap());
    let mut add = |kind| {
        c.insert_device(track, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    };
    let device = add(kind);
    let lfos = (0..lfos).map(|_| add(DeviceKind::Lfo)).collect();
    harness.state_mut().devices.show_channel(track);
    harness.state_mut().show_detail(DetailTab::Devices);
    // The Session view scrolls to the new track first.
    frames(&mut harness, 40);
    (harness, device, lfos)
}

/// Give the number of undo steps.
fn steps(harness: &Window) -> usize {
    controller(harness).history_labels().0.len()
}

/// Give the value of a parameter.
fn value(harness: &Window, device: DeviceId, index: usize) -> f32 {
    controller(harness).project().device(device).unwrap().params[index]
}

/// Give the rectangle of the list `name`, whatever its value is.
fn list(harness: &Window, name: &str) -> Rect {
    let label = labels_with(harness, &format!("{name}: "));
    rects_of(harness, &label[0])[0]
}

/// Give the texts of the tooltip at `at`.
fn tip(harness: &mut Window, at: Pos2) -> String {
    harness.hover_at(at);
    frames(harness, 90);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let texts = texts_in(harness, all);
    texts.into_iter().map(|(text, _)| text + "\n").collect()
}

/// Click the item `label` of the open card.
fn click_in_card(harness: &mut Window, label: &str) {
    let at = in_card(harness, label).center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 2);
}

/// RP-11: the card of a knob has the switches of the Mod kit. Each click is one undo step,
/// the depth stays, and the card shows the real range.
#[test]
fn the_card_turns_a_modulator_off_and_changes_its_directions() {
    let (mut harness, device, lfos) = device_with_lfos(DeviceKind::Filter, 1);
    let cutoff = AutomationTarget::Device(device, filter::CUTOFF);
    controller_mut(&mut harness)
        .set_modulation(lfos[0], cutoff, Some(0.2))
        .unwrap();
    frames(&mut harness, 2);
    let before = steps(&harness);
    let knob = rects_of(&harness, "Cutoff")[0].center();
    right_click(&mut harness, knob);
    click_exact(&mut harness, "Modulation…");
    frames(&mut harness, 3);
    let route = |h: &Window| {
        let model = controller(h).project().device(lfos[0]).unwrap();
        (
            model.bypass,
            model.modulation[0].bipolar,
            model.modulation[0].amount,
        )
    };
    let range = |h: &Window| {
        let texts = texts_in(h, mod_card::card_rect(&h.ctx).expect("a card is open"));
        let found = texts
            .into_iter()
            .find(|(text, _)| text.starts_with("Range: "));
        found.expect("the card shows the range").0
    };
    let both = range(&harness);
    click_in_card(&mut harness, "± Both directions");
    assert_eq!(route(&harness), (false, Some(false), 0.2));
    assert_eq!(steps(&harness), before + 1);
    let one = range(&harness);
    let end = |text: &str| text.rsplit(" to ").next().unwrap().to_owned();
    assert_ne!(both, one);
    assert_eq!(end(&both), end(&one), "only the low end moves");
    click_in_card(&mut harness, "On");
    assert_eq!(route(&harness), (true, Some(false), 0.2));
    assert_eq!(steps(&harness), before + 2);
    assert_eq!(range(&harness), "Range: off");
    controller_mut(&mut harness).undo().unwrap();
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert_eq!(route(&harness), (false, None, 0.2));
    assert_eq!(range(&harness), both);
}

/// RP-11: the box of a modulator that is off shows it in place of the output, and no control moves.
#[test]
fn the_box_of_a_modulator_that_is_off_tells_it() {
    let (mut harness, device, lfos) = device_with_lfos(DeviceKind::Filter, 1);
    let cutoff = AutomationTarget::Device(device, filter::CUTOFF);
    let c = controller_mut(&mut harness);
    c.set_modulation(lfos[0], cutoff, Some(0.2)).unwrap();
    frames(&mut harness, 3);
    let panel = harness.state().layout_rects.1;
    // The list "Retrigger" has the text "Off" too.
    let off = |h: &Window| {
        let texts = texts_in(h, panel);
        texts.iter().filter(|(text, _)| text == "Off").count() > 1
    };
    assert!(!off(&harness));
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 3);
        let rects = control_rects(&harness, panel);
        for bypass in [true, false] {
            controller_mut(&mut harness)
                .set_device_bypass(lfos[0], bypass)
                .unwrap();
            frames(&mut harness, 3);
            assert_eq!(off(&harness), bypass);
            assert_same_rects(&harness, panel, &rects, "the switch");
        }
    }
}

/// RP-12: "New LFO on this list" makes the LFO in one undo step. Then a drag changes the
/// depth and not the step, and the list does not open. The hint names the steps.
#[test]
fn a_list_takes_an_lfo_and_a_drag_sets_its_depth() {
    let (mut harness, device, _) = device_with_lfos(DeviceKind::BeatRepeat, 1);
    let grid = list(&harness, "Grid");
    let before = steps(&harness);
    right_click(&mut harness, grid.center());
    click_exact(&mut harness, "New LFO on this list");
    frames(&mut harness, 3);
    assert_eq!(steps(&harness), before + 1);
    assert_eq!(list(&harness, "Grid"), grid, "the list keeps its place");
    assert!(card_title(&harness, "LFO 2 → Grid"));
    assert!(mod_card::depth_mode(&harness.ctx));
    let channel = controller(&harness)
        .project()
        .device_channel(device)
        .unwrap();
    let lfo = controller(&harness).modulators(channel).last().unwrap();
    let target = AutomationTarget::Device(device, GRID);
    assert_eq!(targets_of(&harness, lfo), [(target, 0.5)]);

    let step = value(&harness, device, GRID);
    drag_up(&mut harness, grid.center(), 40.0, Modifiers::NONE);
    let depth = targets_of(&harness, lfo)[0].1;
    assert!(depth > 0.6, "{depth}");
    assert_eq!(value(&harness, device, GRID), step);
    assert_eq!(steps(&harness), before + 2, "a drag is one step");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!mod_card::depth_mode(&harness.ctx));

    controller_mut(&mut harness)
        .set_modulation(lfo, target, Some(0.25))
        .unwrap();
    let text = tip(&mut harness, grid.center());
    assert!(text.contains("LFO 2 +25 %: 1/32 to 1/8\n"), "{text}");

    // Without the depth mode the list opens and sets its step as before.
    click_at(&mut harness, grid.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    click_exact(&mut harness, "1/2");
    frames(&mut harness, 3);
    assert_eq!(value(&harness, device, GRID), 4.0);
}

/// RP-12: a click on a bar below a list opens the card of its source, also at 125 %.
#[test]
fn a_click_on_a_bar_below_a_list_opens_its_card() {
    let (mut harness, device, lfos) = device_with_lfos(DeviceKind::Glue, 2);
    harness.ctx.set_zoom_factor(1.25);
    let ratio = value(&harness, device, RATIO);
    for lfo in &lfos {
        controller_mut(&mut harness)
            .set_modulation(*lfo, AutomationTarget::Device(device, RATIO), Some(0.5))
            .unwrap();
    }
    frames(&mut harness, 40);
    for (n, title) in ["LFO 1 → Ratio", "LFO 2 → Ratio"].into_iter().enumerate() {
        let below = list(&harness, "Ratio").center_bottom();
        let at = below + egui::vec2(0.0, 3.0 + 5.0 * n as f32);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 3);
        assert!(card_title(&harness, title), "{title}");
        assert_eq!(value(&harness, device, RATIO), ratio, "the list is closed");
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 3);
    }
}

/// RP-12: a button of a panel takes a modulator from the map mode: the click makes the target
/// and does not set the button.
#[test]
fn a_button_of_a_panel_takes_the_click_of_the_map_mode() {
    let (mut harness, device, lfos) = device_with_lfos(DeviceKind::Filter, 1);
    controller_mut(&mut harness).set_modulation_mapping(Some(lfos[0]));
    frames(&mut harness, 3);
    let before = value(&harness, device, filter::TYPE);
    let panel = harness.state().layout_rects.1;
    let button = rects_of(&harness, "Notch")
        .into_iter()
        .find(|rect| panel.contains_rect(*rect))
        .unwrap();
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let target = AutomationTarget::Device(device, filter::TYPE);
    assert_eq!(targets_of(&harness, lfos[0]), [(target, 0.5)]);
    assert_eq!(value(&harness, device, filter::TYPE), before);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_ne!(
        value(&harness, device, filter::TYPE),
        before,
        "a plain click"
    );
}

/// RP-12: a switch that changes the latency has the item, but off with a reason.
#[test]
fn a_switch_that_changes_the_latency_tells_why_it_takes_no_lfo() {
    let (mut harness, device, _) = device_with_lfos(DeviceKind::Limiter, 0);
    let name = sounder_engine::device_params(DeviceKind::Limiter)[limiter::TRUE_PEAK].name;
    let panel = harness.state().layout_rects.1;
    let button = rects_of(&harness, name)
        .into_iter()
        .find(|rect| panel.contains_rect(*rect))
        .unwrap_or_else(|| panic!("no {name}"));
    let before = steps(&harness);
    right_click(&mut harness, button.center());
    let item = rects_of(&harness, "New LFO on this switch")[0];
    let text = tip(&mut harness, item.center());
    assert!(text.contains("latency"), "{text}");
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(steps(&harness), before);
    assert_eq!(
        controller(&harness)
            .project()
            .device(device)
            .unwrap()
            .modulation,
        []
    );
}

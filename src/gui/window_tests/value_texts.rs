//! Window tests of phase 181: typed values, slow rates and percent on the knobs,
//! and the parameter list of a distortion.

use sounder_dsp::effects::{distortion, reverb};
use sounder_model::DeviceKind;

use super::reverb_panel::{Window, center, device_window, edit, near, value};
use super::*;
use crate::controller::NewTrack;

/// A window with one device of `kind` on a track. `control` is a control of its panel.
fn window(kind: DeviceKind, control: &str) -> (Window, DeviceId) {
    device_window(kind, control, super::SIZE, NewTrack::Midi(None), |_| {})
}

/// Click a knob, type `text` over its value and press Enter.
fn type_value(harness: &mut Window, knob: &str, text: &str) {
    frames(harness, 10);
    let at = center(harness, knob);
    click_at(harness, at, Modifiers::NONE);
    wait_for(harness, "the text field", |h| {
        h.ctx.memory(|memory| memory.focused().is_some())
    });
    press_key(harness, Key::A, Modifiers::COMMAND);
    type_text(harness, text);
    press_key(harness, Key::Enter, Modifiers::NONE);
    frames(harness, 3);
}

/// RP-2: a typed percent, a percent without its sign and a stored value.
#[test]
fn a_typed_amount_is_a_percent_or_a_stored_value() {
    let (mut harness, id) = window(DeviceKind::Reverb, "Mix");
    for (typed, wanted, shown) in [
        ("70 %", 0.7, "70 %"),
        ("0.8", 0.8, "80 %"),
        ("45", 0.45, "45 %"),
        ("1", 1.0, "100 %"),
        ("0.5", 0.5, "50 %"),
    ] {
        type_value(&mut harness, "Mix", typed);
        near(value(&harness, id, reverb::MIX), wanted, 1e-5);
        assert!(shows_text(&harness, shown), "{typed}");
    }
}

/// RP-1: a slow rate shows its value, and a typed one is exact.
#[test]
fn a_slow_rate_shows_its_decimals() {
    let (mut harness, id) = window(DeviceKind::Chorus, "Rate");
    let infos = sounder_engine::device_params(DeviceKind::Chorus);
    let rate = infos.iter().position(|p| p.name == "Rate").unwrap();
    edit(&mut harness, id, &[(rate, 0.3)]);
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "0.30 Hz"));
    type_value(&mut harness, "Rate", "0.07 Hz");
    near(value(&harness, id, rate), 0.07, 1e-5);
    assert!(shows_text(&harness, "0.070 Hz"));
}

/// RP-3: "Add automation" lists the bands that run.
#[test]
fn the_automation_list_has_the_bands_that_run() {
    let (mut harness, id) = window(DeviceKind::Distortion, "Mix all");
    let channel = controller(&harness).project().device_channel(id).unwrap();
    let rows = |harness: &mut Window, search: &str| {
        let app = harness.state_mut();
        let live = app.controller.take().expect("the window runs");
        app.choose_automation(&live, channel);
        app.automation.search_for(&live, search);
        app.controller = Some(live);
        frames(harness, 2);
        let count = harness.state().automation.row_count();
        press_key(harness, Key::Escape, Modifiers::NONE);
        count
    };
    assert_eq!(rows(&mut harness, "band 2 drive"), 1);
    assert_eq!(rows(&mut harness, "band 3 drive"), 0);
    edit(&mut harness, id, &[(distortion::COUNT, 2.0)]);
    assert_eq!(rows(&mut harness, "band 3 drive"), 1);
}

//! Tests of the step texts and the bars of lists.

use sounder_dsp::ParamInfo;
use sounder_model::AutomationTarget;

use super::*;
use crate::gui::knob_routes::RouteId;

static TYPE: ParamInfo = ParamInfo::stepped("Type", &["Low", "High", "Band", "Notch", "Peak"], 0);

/// Give a route with the depth `amount` and the change of the position `now`.
fn route(amount: f32, both_sides: bool, now: Option<f32>) -> CardRoute {
    CardRoute {
        id: RouteId::Chain(sounder_engine::DeviceId(1), AutomationTarget::Volume),
        source: "LFO 1".into(),
        color: egui::Color32::RED,
        mark: 0,
        amount,
        both_sides,
        bipolar: Some(both_sides),
        on: true,
        now,
    }
}

/// The hint has the steps that the engine plays: [`ParamInfo::from_normalized`] gives both.
#[test]
fn the_hint_names_the_range_and_the_step_that_plays() {
    let text = hint(&TYPE, 2.0, &[route(0.25, true, Some(0.1))]);
    assert!(
        text.starts_with("LFO 1 +25 %: High to Notch\nPlays now: Band\n"),
        "{text}"
    );
    let text = hint(&TYPE, 2.0, &[route(0.5, false, Some(0.2))]);
    assert!(
        text.starts_with("LFO 1 +50 %: Band to Peak\nPlays now: Notch\n"),
        "{text}"
    );
    // The movements of two sources add.
    let routes = [route(0.25, false, Some(0.1)), route(0.25, false, Some(0.1))];
    assert!(hint(&TYPE, 2.0, &routes).contains("Plays now: Notch\n"));
    let text = hint(&TYPE, 2.0, &[route(0.1, true, None)]);
    assert!(
        text.starts_with("LFO 1 +10 %: stays at Band, the depth is too small\nRight"),
        "{text}"
    );
}

#[test]
fn a_bar_changes_its_cell_where_the_engine_changes_the_step() {
    for n in 0..=400 {
        let position = n as f32 / 400.0;
        let step = TYPE.from_normalized(position) as usize;
        assert_eq!(step_at(TYPE.steps.len(), position), step, "{position}");
    }
    assert_eq!(step_at(2, 0.49), 0);
    assert_eq!(step_at(2, 0.5), 1);
}

#[test]
fn a_control_has_its_word() {
    let on = ParamInfo::stepped("On", &["Off", "On"], 0);
    let knob = ParamInfo::linear("Mix", 0.0, 1.0, 0.5, sounder_dsp::Unit::Percent);
    assert_eq!([&TYPE, &on, &knob].map(word), ["list", "switch", "knob"]);
    assert_eq!(new_lfo_text(&TYPE), "New LFO on this list");
}

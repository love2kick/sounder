//! The switch of the oversampling in the first row of the distortion panel.

use eframe::egui::{Ui, Vec2, vec2};
use sounder_dsp::effects::distortion::OVERSAMPLING;

use super::super::actions::Action;
use super::super::panel_parts::Parts;

/// The size of a button of the switch in points.
const BUTTON: Vec2 = vec2(24.0, 18.0);

/// The steps of the oversampling with their hints.
const STEPS: [(f32, &str, &str); 2] = [
    (
        0.0,
        "2x",
        "Oversampling 2x: each curve runs at two times the sample rate. This is enough for low \
         sounds and a low drive",
    ),
    (
        1.0,
        "4x",
        "Oversampling 4x: each curve runs at four times the sample rate. High notes with a lot \
         of drive have less aliasing (wrong tones). The device needs about twice the processor \
         time. The latency stays the same",
    ),
];

/// Show the buttons "2x" and "4x" for all bands in a row that goes from right to left.
pub(super) fn show(ui: &mut Ui, parts: &Parts<'_>, actions: &mut Vec<Action>) {
    // The row keeps the height of the numbers of the bands.
    ui.spacing_mut().interact_size.y = BUTTON.y;
    ui.spacing_mut().button_padding = vec2(3.0, 1.0);
    parts.with_knobs(|knobs| {
        for (to, name, hint) in STEPS.into_iter().rev() {
            let state = (OVERSAMPLING, to, parts.values[OVERSAMPLING] == to);
            parts.switch(ui, knobs, (BUTTON, name, hint), state, actions);
        }
    });
}

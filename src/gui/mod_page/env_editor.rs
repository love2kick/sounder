//! The editor of an envelope of the kit: the shape and the settings.

use eframe::egui::{Pos2, Sense, Shape, Stroke, Ui, pos2, vec2};
use sounder_modkit::Source;

use super::editor_parts::{EDITOR_SIZE, editor_frame, number};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::mod_colors;
use crate::gui::mod_kit::{KitView, env_level};

/// Show the editor of kit envelope `n`: the shape and the settings.
pub(super) fn env_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    picture(ui, view, n);
    settings(ui, view, n, actions);
}

/// Show the shape of kit envelope `n`.
fn picture(ui: &mut Ui, view: &KitView<'_>, n: usize) {
    let env = view.mods().envelopes[n];
    let (rect, response) =
        ui.allocate_exact_size(vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]), Sense::hover());
    response.hint(
        "The envelope: delay, attack, hold, decay, sustain and release. The note ends at the line.",
    );
    editor_frame(ui, rect, 0, false);
    // The picture shows the segments and a held part as long as the attack and the decay.
    let hold = env.delay + env.attack + env.hold + env.decay;
    let sustain = (0.25 * hold).max(0.05);
    let total = (hold + sustain + env.release).max(1e-3);
    let line: Vec<Pos2> = (0..=160)
        .map(|i| {
            let t = total * i as f32 / 160.0;
            let level = env_level(&env, t, hold + sustain);
            pos2(
                rect.left() + rect.width() * t / total,
                rect.bottom() - 2.0 - (rect.height() - 4.0) * level,
            )
        })
        .collect();
    let source = Source::Env((view.place.kit.first_envelope + n) as u8);
    let color = mod_colors::kit(ui.visuals(), source);
    let painter = ui.painter_at(rect);
    painter.add(Shape::line(line, Stroke::new(1.5, color)));
    let x = rect.left() + rect.width() * (hold + sustain) / total;
    painter.line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.0, sounder_ui::widgets::dim_color(ui.visuals())),
    );
}

/// Show the times, the sustain level and the curves of kit envelope `n`.
fn settings(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let env = view.mods().envelopes[n];
    ui.horizontal_wrapped(|ui| {
        let fields: [(&str, f32, f32, &str); 9] = [
            ("Delay", env.delay, 30.0, " s"),
            ("Attack", env.attack, 30.0, " s"),
            ("Hold", env.hold, 30.0, " s"),
            ("Decay", env.decay, 30.0, " s"),
            ("Sustain", env.sustain, 1.0, ""),
            ("Release", env.release, 30.0, " s"),
            ("A curve", env.attack_curve, 1.0, ""),
            ("D curve", env.decay_curve, 1.0, ""),
            ("R curve", env.release_curve, 1.0, ""),
        ];
        for (field, (name, value, max, suffix)) in fields.into_iter().enumerate() {
            let min = if field >= 6 { -1.0 } else { 0.0 };
            if let Some(value) = number(ui, name, value, min..=max, suffix) {
                view.edit(actions, |m| {
                    let e = &mut m.envelopes[n];
                    *[
                        &mut e.delay,
                        &mut e.attack,
                        &mut e.hold,
                        &mut e.decay,
                        &mut e.sustain,
                        &mut e.release,
                        &mut e.attack_curve,
                        &mut e.decay_curve,
                        &mut e.release_curve,
                    ][field] = value;
                });
            }
        }
    });
}

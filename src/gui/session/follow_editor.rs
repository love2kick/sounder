//! The controls of a follow action.

use eframe::egui::{self, ComboBox, DragValue, Slider, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::{FollowAction, FollowKind};

use crate::gui::info::Hint;

/// Show the controls of a follow action. Give the new value if the user changed it.
///
/// `linked_text` tells what the linked time is (the clip length or the longest clip).
pub(super) fn follow_editor(
    ui: &mut Ui,
    follow: Option<FollowAction>,
    signature: TimeSignature,
    linked_text: &str,
) -> Option<Option<FollowAction>> {
    let mut on = follow.is_some();
    let mut value = follow.unwrap_or_default();
    let mut changed = ui
        .checkbox(&mut on, "Follow action")
        .hint("After the time, action A or action B launches another clip or scene by itself")
        .changed();
    ui.add_enabled_ui(on, |ui| {
        egui::Grid::new("follow").num_columns(2).show(ui, |ui| {
            ui.label("Action A");
            changed |= follow_kind_combo(ui, "follow a", &mut value.a);
            ui.end_row();
            ui.label("Action B");
            changed |= follow_kind_combo(ui, "follow b", &mut value.b);
            ui.end_row();
            ui.label("Chance of A");
            let mut percent = value.chance_a * 100.0;
            let slider = Slider::new(&mut percent, 0.0..=100.0)
                .suffix(" %")
                .fixed_decimals(0);
            if sounder_ui::cell::slider_box(ui, slider, 5).changed() {
                value.chance_a = percent / 100.0;
                changed = true;
            }
            ui.end_row();
            ui.label("Time");
            ui.horizontal(|ui| {
                changed |= ui
                    .checkbox(&mut value.linked, "Linked")
                    .hint_with(|| format!("The time is {linked_text}"))
                    .changed();
                ui.add_enabled_ui(!value.linked, |ui| {
                    changed |= follow_time(ui, &mut value.time, signature);
                });
            });
            ui.end_row();
        });
    });
    changed.then_some(on.then_some(value))
}

/// Show a follow action kind as a menu. Give `true` if the user changed it.
fn follow_kind_combo(ui: &mut Ui, id: &str, kind: &mut FollowKind) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .width(90.0)
        .selected_text(kind.label())
        .show_ui(ui, |ui| {
            for value in FollowKind::ALL {
                changed |= ui.selectable_value(kind, value, value.label()).changed();
            }
        });
    changed
}

/// Show a follow time in ticks as bars and beats. Give `true` if the user changed it.
fn follow_time(ui: &mut Ui, ticks: &mut f64, signature: TimeSignature) -> bool {
    let (mut bars, mut beats) = bars_and_beats(*ticks, signature);
    let changed = ui
        .add(DragValue::new(&mut bars).range(0..=999).suffix(" bars"))
        .changed()
        | ui.add(
            DragValue::new(&mut beats)
                .range(0..=u32::from(signature.numerator()) - 1)
                .suffix(" beats"),
        )
        .changed();
    if changed {
        let time = follow_ticks(bars, beats, signature);
        // A time of 0 does not act: keep one beat at least.
        *ticks = if time > 0.0 {
            time
        } else {
            f64::from(signature.ticks_per_beat())
        };
    }
    changed
}

/// Give whole bars and beats for a time in ticks. The rest of a beat is cut.
fn bars_and_beats(ticks: f64, signature: TimeSignature) -> (u32, u32) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats = (ticks / beat).round().max(0.0) as u32;
    let per_bar = u32::from(signature.numerator());
    (beats / per_bar, beats % per_bar)
}

/// Give the time in ticks of bars and beats.
fn follow_ticks(bars: u32, beats: u32, signature: TimeSignature) -> f64 {
    f64::from(bars) * f64::from(signature.ticks_per_bar())
        + f64::from(beats) * f64::from(signature.ticks_per_beat())
}

#[cfg(test)]
mod tests;

//! The window with the settings of a scene.

use eframe::egui::{self, ComboBox, DragValue, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::SceneModel;

use super::follow_editor::follow_editor;
use crate::controller::Controller;
use crate::gui::actions::{Action, SceneAction};

/// The denominators of the time signature menu.
const DENOMINATORS: [u8; 4] = [2, 4, 8, 16];

/// Show the window with the tempo, the time signature and the follow action of the scene in
/// `window`.
pub(super) fn scene_window(
    ctx: &egui::Context,
    controller: &Controller,
    window: &mut Option<usize>,
    actions: &mut Vec<Action>,
) {
    let Some(scene) = *window else {
        return;
    };
    let Some(model) = controller.project().scenes().get(scene) else {
        *window = None;
        return;
    };
    let signature = controller.settings().time_signature;
    let mut open = true;
    egui::Window::new(format!("Scene {} {}", scene + 1, model.name))
        .id(egui::Id::unique("scene settings"))
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("A launch of the scene sets these values at the launch grid step.");
            if let Some(tempo) = tempo_row(ui, model, controller.settings().tempo) {
                actions.push(SceneAction::Tempo(scene, tempo).into());
            }
            if let Some(signature) = signature_row(ui, model, signature) {
                actions.push(SceneAction::Signature(scene, signature).into());
            }
            ui.separator();
            if let Some(follow) =
                follow_editor(ui, model.follow, signature, "the longest clip of the scene")
            {
                actions.push(SceneAction::Follow(scene, follow).into());
            }
        });
    if !open {
        *window = None;
    }
}

/// Show the tempo of a scene. `tempo` is the tempo of the song. Give the new value if the user
/// changed it.
fn tempo_row(ui: &mut Ui, model: &SceneModel, tempo: f64) -> Option<Option<f64>> {
    ui.horizontal(|ui| {
        let mut on = model.tempo.is_some();
        let mut bpm = model.tempo.unwrap_or(tempo);
        let changed = ui.checkbox(&mut on, "Tempo").changed()
            | ui.add_enabled(
                on,
                DragValue::new(&mut bpm).range(20.0..=999.0).suffix(" BPM"),
            )
            .changed();
        changed.then_some(on.then_some(bpm))
    })
    .inner
}

/// Show the time signature of a scene. `signature` is the one of the song. Give the new value if
/// the user changed it.
fn signature_row(
    ui: &mut Ui,
    model: &SceneModel,
    signature: TimeSignature,
) -> Option<Option<TimeSignature>> {
    ui.horizontal(|ui| {
        let current = model.time_signature().unwrap_or(signature);
        let mut on = model.signature.is_some();
        let (mut numerator, mut denominator) = (current.numerator(), current.denominator());
        let mut changed = ui.checkbox(&mut on, "Time signature").changed();
        ui.add_enabled_ui(on, |ui| {
            changed |= ui
                .add(DragValue::new(&mut numerator).range(1..=TimeSignature::MAX_NUMERATOR))
                .changed();
            ui.label("/");
            ComboBox::from_id_salt("scene denominator")
                .width(40.0)
                .selected_text(denominator.to_string())
                .show_ui(ui, |ui| {
                    for value in DENOMINATORS {
                        changed |= ui
                            .selectable_value(&mut denominator, value, value.to_string())
                            .changed();
                    }
                });
        });
        changed.then(|| TimeSignature::new(numerator, denominator).filter(|_| on))
    })
    .inner
}

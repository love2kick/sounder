//! The Groove menu of the toolbar.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::TimelineContent;

use super::ArrangementUi;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, SongAction};
use crate::gui::info::Hint;

/// The Groove menu of the toolbar: the groove pool, extract and commit.
pub(super) fn groove_menu(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let clip = state
        .selected
        .filter(|id| {
            controller
                .project()
                .clip(*id)
                .is_some_and(|(_, c)| matches!(c.content, TimelineContent::Midi(_)))
        })
        .map(ClipRef::Timeline);
    ui.menu_button("Groove", |ui| {
        ui.label(RichText::new("Groove pool").strong());
        let grooves = &controller.project().song().grooves;
        if grooves.is_empty() {
            ui.weak("Empty. Add a factory groove or extract one from a clip.");
        }
        for (index, groove) in grooves.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(&groove.name);
                if ui
                    .add_enabled(clip.is_some(), Button::new("Commit"))
                    .why("Commit: select a MIDI clip first")
                    .hint("Write the groove into the notes of the selected MIDI clip")
                    .clicked()
                    && let Some(clip) = clip
                {
                    actions.push(SongAction::CommitGroove(index, clip, state.groove).into());
                }
                if ui.small_button("✕").hint("Remove the groove").clicked() {
                    actions.push(SongAction::RemoveGroove(index).into());
                }
            });
        }
        for (value, name) in [
            (&mut state.groove.timing, "Timing"),
            (&mut state.groove.velocity, "Velocity"),
            (&mut state.groove.quantize, "Quantize"),
        ] {
            let slider = egui::Slider::new(value, 0.0..=1.0)
                .text(name)
                .fixed_decimals(2);
            sounder_ui::cell::slider_box(ui, slider, 4);
        }
        ui.separator();
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        if ui
            .add_enabled(
                clip.is_some(),
                Button::new("Extract from the selected clip"),
            )
            .why("Extract: select a clip first")
            .hint("Make a groove of 16 sixteenth notes from the notes of the clip")
            .clicked()
            && let Some(clip) = clip
        {
            actions.push(SongAction::ExtractGroove(clip, sixteenth, 16).into());
            ui.close();
        }
        ui.menu_button("Add a factory groove", |ui| {
            for (index, groove) in sounder_model::Groove::factory().iter().enumerate() {
                if ui.button(&groove.name).clicked() {
                    actions.push(SongAction::AddFactoryGroove(index).into());
                    ui.close();
                }
            }
        });
    })
    .response
    .hint("The groove pool: swing and timing patterns for MIDI clips");
}

//! The Groove menu of the toolbar.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{Groove, GrooveAmounts, TimelineContent};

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
        .selection
        .clip
        .filter(|id| {
            controller
                .project()
                .clip(*id)
                .is_some_and(|(_, c)| matches!(c.content, TimelineContent::Midi(_)))
        })
        .map(ClipRef::Timeline);
    ui.menu_button("Groove", |ui| {
        ui.label(RichText::new("Groove pool").strong());
        pool_items(ui, controller, state.menus.groove, clip, actions);
        for (value, name) in [
            (&mut state.menus.groove.timing, "Timing"),
            (&mut state.menus.groove.velocity, "Velocity"),
            (&mut state.menus.groove.quantize, "Quantize"),
        ] {
            let slider = egui::Slider::new(value, 0.0..=1.0)
                .text(name)
                .fixed_decimals(2);
            sounder_ui::cell::slider_box(ui, slider, 4);
        }
        ui.separator();
        new_groove_items(ui, clip, actions);
    })
    .response
    .hint("The groove pool: swing and timing patterns for MIDI clips");
}

/// The grooves of the pool: each one commits to the MIDI clip `clip` or goes away.
fn pool_items(
    ui: &mut Ui,
    controller: &Controller,
    amounts: GrooveAmounts,
    clip: Option<ClipRef>,
    actions: &mut Vec<Action>,
) {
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
                actions.push(SongAction::CommitGroove(index, clip, amounts).into());
            }
            if ui.small_button("✕").hint("Remove the groove").clicked() {
                actions.push(SongAction::RemoveGroove(index).into());
            }
        });
    }
}

/// The items that add a groove to the pool: from `clip` or a factory groove.
fn new_groove_items(ui: &mut Ui, clip: Option<ClipRef>, actions: &mut Vec<Action>) {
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
        for (index, groove) in Groove::factory().iter().enumerate() {
            if ui.button(&groove.name).clicked() {
                actions.push(SongAction::AddFactoryGroove(index).into());
                ui.close();
            }
        }
    });
}

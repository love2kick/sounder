//! The samples that the Granular modules of a Sounder Patch instrument read:
//! one row for each sample above the editor of the patch.
//!
//! The patch can be the instrument of a track or of a rack chain. A file that
//! the user drops on a row goes into its sample ([`slot_at`]).

use eframe::egui::{Context, Id, Pos2, Rect, RichText, Ui};
use sounder_patch::Patch;

use super::actions::{Action, DialogAction, SynthAction};
use crate::controller::chain_patch::read_slots;
use crate::controller::{Controller, PatchOwner};
use crate::gui::info::Hint;

/// The place of a sample row in the pass `pass`.
#[derive(Clone, Copy)]
struct Row {
    pass: u64,
    rect: Rect,
    owner: PatchOwner,
    slot: usize,
}

/// Give the ID of the list of the rows in the egui memory.
fn rows_id() -> Id {
    Id::unique("patch sample rows")
}

/// Give the patch and the sample (from 0) of the row at `position` in the last frame.
pub fn slot_at(ctx: &Context, position: Pos2) -> Option<(PatchOwner, usize)> {
    let pass = ctx.cumulative_pass_nr();
    let rows = ctx.data(|d| d.get_temp::<Vec<Row>>(rows_id()))?;
    rows.iter()
        .rfind(|row| row.pass + 1 >= pass && row.rect.contains(position))
        .map(|row| (row.owner, row.slot))
}

/// Keep the place of the row of `slot` for the drop of a file.
fn note_row(ui: &Ui, rect: Rect, owner: PatchOwner, slot: usize) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
        let rows = d.get_temp_mut_or_default::<Vec<Row>>(rows_id());
        rows.retain(|row| row.pass + 1 >= pass);
        rows.push(Row {
            pass,
            rect: rect.intersect(ui.clip_rect()),
            owner,
            slot,
        });
    });
}

/// Put the row of the sample `slot` of `owner` on `rect` for a test, for one frame.
#[cfg(test)]
pub fn put_row(ctx: &Context, rect: Rect, owner: PatchOwner, slot: usize) {
    let pass = ctx.cumulative_pass_nr();
    let row = Row {
        pass,
        rect,
        owner,
        slot,
    };
    ctx.data_mut(|d| d.insert_temp(rows_id(), vec![row]));
}

/// Show the samples that `patch` of `owner` reads: the file name, "Load…",
/// "From clip" and "✕". An effect has no samples.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    owner: PatchOwner,
    patch: &Patch,
    actions: &mut Vec<Action>,
) {
    if let PatchOwner::Device(id) = owner
        && controller.project().chain_patch(id).is_none()
    {
        return;
    }
    let used = read_slots(&patch.graph);
    for slot in (0..used.len()).filter(|slot| used[*slot]) {
        let row = ui.horizontal(|ui| sample_row(ui, controller, owner, slot, actions));
        note_row(ui, row.response.rect, owner, slot);
    }
}

/// Show the name and the buttons of one sample.
fn sample_row(
    ui: &mut Ui,
    controller: &Controller,
    owner: PatchOwner,
    slot: usize,
    actions: &mut Vec<Action>,
) {
    let sample = controller.patch_sample(owner, slot);
    ui.label(format!("Sample {}", slot + 1));
    let name = sample
        .and_then(|s| s.file.as_ref())
        .and_then(|f| f.file_name())
        .map_or_else(
            || "none: the grains read their input".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
    ui.label(RichText::new(name).weak());
    if ui
        .small_button("Load…")
        .hint("Load an audio file into this sample, or drop a file on the row")
        .clicked()
    {
        actions.push(DialogAction::PatchSample(owner, slot).into());
    }
    let clips = controller.audio_clips();
    ui.add_enabled_ui(!clips.is_empty(), |ui| {
        ui.menu_button("From clip", |ui| {
            for (clip, _, name) in clips {
                if ui.button(name).clicked() {
                    actions.push(SynthAction::PatchSampleFromClip(owner, slot, clip).into());
                    ui.close();
                }
            }
        })
        .response
        .hint("Load the audio file of an audio clip of the project")
        .on_disabled_hover_text("The project has no audio clips");
    });
    if sample.is_some()
        && ui
            .small_button("✕")
            .hint("Remove the sample: the grains read their input")
            .clicked()
    {
        actions.push(SynthAction::ClearPatchSample(owner, slot).into());
    }
}

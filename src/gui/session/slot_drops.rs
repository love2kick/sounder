//! What a drag puts into a slot: a block of slots or a clip of the timeline.

use eframe::egui::{self, Response, Ui};
use sounder_model::TrackModel;

use super::cell_paint::drop_frame;
use super::grid::shown_tracks;
use super::{Cell, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, SlotAction};
use crate::gui::arrangement::ClipPayload;
use crate::gui::dnd;

/// Give the step (visible tracks, rows) from one slot to another, or `None`
/// if a track does not show.
pub(super) fn block_step(controller: &Controller, from: Cell, to: Cell) -> Option<(isize, isize)> {
    let shown = shown_tracks(controller.project());
    let column = |cell: Cell| Some(shown.iter().position(|&t| t == cell.0)? as isize);
    Some((column(to)? - column(from)?, to.1 as isize - from.1 as isize))
}

/// Frame the slots that a drag of the selected block fills.
pub(super) fn block_drop_frames(ui: &Ui, controller: &Controller, state: &SessionUi) {
    let Some(from) = egui::DragAndDrop::payload::<Cell>(ui.ctx()) else {
        return;
    };
    let target = ui.ctx().pointer_latest_pos().and_then(|p| state.slot_at(p));
    let (Some(target), true) = (target, state.block_with(*from).is_some()) else {
        return;
    };
    let Some((columns, down)) = block_step(controller, *from, target) else {
        return;
    };
    let shown = shown_tracks(controller.project());
    for &(rect, track, row) in &state.slot_rects {
        // The slot of the block that comes here.
        let source = shown
            .iter()
            .position(|&t| t == track)
            .and_then(|column| shown.get(column.checked_add_signed(-columns)?))
            .zip(row.checked_add_signed(-down));
        if source.is_some_and(|(&track, row)| state.is_selected((track, row))) {
            drop_frame(ui, rect);
        }
    }
}

/// Make the slot cell `whole` a target for a clip that the user drags from
/// the Arrangement view: a drop puts a copy of the clip into the slot.
pub(super) fn clip_drop(
    ui: &Ui,
    controller: &Controller,
    whole: &Response,
    track: &TrackModel,
    scene: usize,
    actions: &mut Vec<Action>,
) {
    dnd::target::<ClipPayload>(ui, whole, |&ClipPayload(id)| {
        let (_, clip) = controller.project().clip(id).ok_or("The clip is gone.")?;
        let midi = matches!(clip.content, sounder_model::TimelineContent::Midi(_));
        if midi != track.is_midi() {
            return Err(format!(
                "{} {} does not take this clip: MIDI clips go to MIDI tracks, audio clips to \
                 audio tracks.",
                track.id, track.name
            ));
        }
        let what = format!("\"{}\"", clip.name);
        let place = format!("{} {}, scene {}", track.id, track.name, scene + 1);
        Ok(crate::controller::DropPlan {
            doing: format!("Copy {what} into the slot of {place}"),
            done: format!("{what} copied to {place}"),
        })
    });
    if let Some(payload) = dnd::take::<ClipPayload>(whole) {
        actions.push(SlotAction::FromClip(payload.0, track.id, scene).into());
    }
}

//! What a drag puts on an empty place of a row: a clip of the Session view or a new clip.

use eframe::egui::{self, Rect, StrokeKind, Ui};
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_engine::TrackId;
use sounder_model::TrackModel;

use super::ArrangementUi;
use crate::controller::{ArrangePlace, Controller, GridPart, Place};
use crate::gui::actions::{Action, MidiClipAction, SceneAction, SlotAction};
use crate::gui::theme::Palette;
use crate::gui::{dnd, session};

/// Make the clip row `row` of `track` a target for a slot, a block of slots or
/// a line that the user drags from the Session view: a drop puts a copy of
/// the slot clip at `place`, and the clips of a block or a line on their tracks.
pub(super) fn slot_drop(
    ui: &Ui,
    controller: &Controller,
    state: &ArrangementUi,
    row: &egui::Response,
    (track, place): (&TrackModel, Place),
    actions: &mut Vec<Action>,
) {
    let Place::Timeline(_, tick) = place else {
        return;
    };
    let at = MusicalPosition::from_ticks(tick, controller.settings().time_signature);
    dnd::target::<session::SceneDrag>(ui, row, |line| {
        let scene = controller.project().scenes().get(line.0);
        let name = &scene.ok_or("The line is gone.")?.name;
        Ok(crate::controller::DropPlan {
            doing: format!("Put line \"{name}\" with all its clips at bar {}", at.bar),
            done: format!("Line \"{name}\" copied"),
        })
    });
    if let Some(line) = dnd::take::<session::SceneDrag>(row) {
        let place = ArrangePlace::At(tick);
        actions.push(SceneAction::ToArrangement(GridPart::Lines(vec![line.0]), place).into());
    }
    let cells = state.dragged_cells;
    dnd::target::<(TrackId, usize)>(ui, row, |&(from, scene)| {
        if cells > 1 {
            return Ok(crate::controller::DropPlan {
                doing: format!("Copy {cells} clips to their tracks at {at}"),
                done: format!("{cells} clips copied"),
            });
        }
        let slot = controller
            .project()
            .slot(from, scene)
            .ok_or("The slot is empty.")?;
        if slot.clip.midi().is_some() != track.is_midi() {
            return Err(format!(
                "{} {} does not take this clip: MIDI clips go to MIDI tracks, audio clips to \
                 audio tracks.",
                track.id, track.name
            ));
        }
        Ok(crate::controller::DropPlan {
            doing: format!(
                "Copy \"{}\" to {} {} at {at}",
                slot.name, track.id, track.name
            ),
            done: format!("\"{}\" copied to {} {}", slot.name, track.id, track.name),
        })
    });
    if let Some(from) = dnd::take::<(TrackId, usize)>(row) {
        actions.push(SlotAction::ToTrack(*from, track.id, tick).into());
    }
}

/// Draw a new MIDI clip with a drag on an empty row in Draw mode: show the
/// clip while the drag runs and make it at the release. `tick` is the snapped place of the
/// pointer.
pub(super) fn draw_new_clip(
    ui: &Ui,
    state: &mut ArrangementUi,
    row: &egui::Response,
    (track, tick): (TrackId, Option<f64>),
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if row.drag_started()
        && let Some(tick) = tick
    {
        state.drags.new_clip = Some((track, tick));
    }
    let Some((from_track, from)) = state.drags.new_clip.filter(|(t, _)| *t == track) else {
        return;
    };
    let to = tick.unwrap_or(from);
    let (start, length) = state.grid.drawn_clip(from, to, signature);
    if row.drag_stopped() {
        state.drags.new_clip = None;
        actions.push(MidiClipAction::InsertOnTimeline(from_track, start, length).into());
        return;
    }
    let rect = Rect::from_x_y_ranges(
        state.view.x_of(start)..=state.view.x_of(start + length),
        row.rect.top() + 2.0..=row.rect.bottom() - 2.0,
    );
    let palette = Palette::of_ui(ui);
    ui.painter_at(state.view.timeline).rect_stroke(
        rect,
        3.0,
        palette.stroke(2.0, palette.selected),
        StrokeKind::Inside,
    );
}

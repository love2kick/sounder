//! A drag of a clip: what it changes and how it looks.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Response, StrokeKind, Ui, Vec2};
use sounder_core::time::MusicalPosition;
use sounder_engine::TrackId;
use sounder_model::{ClipId, TimelineClip, TimelineContent};

use super::clip::ClipBlock;
use super::selection::clips_span;
use super::{ArrangementUi, ClipPayload};
use crate::controller::Controller;
use crate::gui::actions::{Action, ClipAction};
use crate::gui::label_mono;
use crate::gui::theme::{Palette, on_color};

/// The width of the trim zone at each clip edge in points.
const EDGE_WIDTH: f32 = 6.0;

/// What a drag on a clip changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragKind {
    Move,
    TrimStart,
    TrimEnd,
    /// Alt+drag of the right edge: the content stretches with the clip.
    Stretch,
}

impl DragKind {
    /// Tell if the drag changes the right edge of the clip.
    fn is_at_end(self) -> bool {
        matches!(self, Self::TrimEnd | Self::Stretch)
    }
}

/// Give what a drag from `pointer` on a clip at `rect` changes.
pub(super) fn kind_at(ui: &Ui, rect: Rect, pointer: Pos2) -> DragKind {
    if pointer.x - rect.left() < EDGE_WIDTH {
        DragKind::TrimStart
    } else if rect.right() - pointer.x >= EDGE_WIDTH {
        DragKind::Move
    } else if ui.input(|input| input.modifiers.alt) {
        DragKind::Stretch
    } else {
        DragKind::TrimEnd
    }
}

/// A drag on a clip that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ClipDrag {
    pub(super) clip: ClipId,
    pub(super) kind: DragKind,
    /// The pointer position in ticks at the drag start.
    origin: f64,
    /// The clip start and end in ticks at the drag start.
    start: f64,
    end: f64,
    /// The track under the pointer (for a move).
    track: TrackId,
    /// The new position in ticks: the start for a move and a start trim, the end for an end
    /// trim and a stretch.
    value: f64,
}

/// Give the stretch factor of a drag of the right edge.
fn stretch_factor(drag: &ClipDrag) -> f64 {
    (drag.value - drag.start) / (drag.end - drag.start)
}

/// Give the text of a stretch factor, for example "× 0.5" or "× 0.667".
fn factor_text(factor: f64) -> String {
    let text = format!("{factor:.3}");
    format!("× {}", text.trim_end_matches('0').trim_end_matches('.'))
}

/// Tell if a drag of the section bar or of a clip copies: Ctrl is down now.
pub(super) fn copies(ui: &Ui) -> bool {
    ui.input(|input| input.modifiers.command)
}

/// Start, move and end a drag of a clip or of its edge.
pub(super) fn drag_clip(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    block: &ClipBlock<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    // A drag starts after the pointer moved a few points: use the press position.
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        start_drag(ui, state, block, position);
    }
    if !block.dragging {
        return;
    }
    if response.dragged()
        && let (Some(drag), Some(position)) = (state.drags.clip, response.interact_pointer_pos())
    {
        state.drags.clip = Some(move_drag(controller, state, drag, position));
    }
    if response.drag_stopped()
        && let Some(drag) = state.drags.clip.take()
    {
        match drag.kind {
            DragKind::Move => drop_clips(ui, controller, state, (block.track.id, drag), actions),
            _ => actions.extend(edge_action(&drag)),
        }
    }
}

/// Start a drag with the press at `position`. The clip becomes the main selection.
fn start_drag(ui: &Ui, state: &mut ArrangementUi, block: &ClipBlock<'_>, position: Pos2) {
    let kind = kind_at(ui, block.rect, position);
    let id = block.clip.id;
    state.selection.select_for_drag(id);
    state.selection.track = Some(block.track.id);
    if kind == DragKind::Move {
        egui::DragAndDrop::set_payload(ui.ctx(), ClipPayload(id));
    }
    let (start, end) = (block.clip.start(), block.end());
    state.drags.clip = Some(ClipDrag {
        clip: id,
        kind,
        origin: state.view.tick_of(position.x),
        start,
        end,
        track: block.track.id,
        value: if kind.is_at_end() { end } else { start },
    });
}

/// Give `drag` with the pointer at `position`.
fn move_drag(
    controller: &Controller,
    state: &ArrangementUi,
    drag: ClipDrag,
    position: Pos2,
) -> ClipDrag {
    let signature = controller.settings().time_signature;
    let position = state.view.in_view(position);
    let delta = state.view.tick_of(position.x) - drag.origin;
    let old = if drag.kind.is_at_end() {
        drag.end
    } else {
        drag.start
    };
    let value = if drag.kind == DragKind::Stretch {
        let range = (drag.start, drag.end);
        let points_per_tick = state.view.points_per_tick();
        (state.grid).stretch_end(range, old + delta, points_per_tick, signature)
    } else {
        state.grid.snapped(old + delta, signature)
    };
    let mut rows = state.rows.tracks.iter();
    let track = rows
        .find(|(_, row)| drag.kind == DragKind::Move && row.y_range().contains(position.y))
        .map_or(drag.track, |(id, _)| *id);
    ClipDrag {
        value,
        track,
        ..drag
    }
}

/// Move or copy the selected clips to the place of `drag`. `from` is the track of the clip.
fn drop_clips(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    (from, drag): (TrackId, ClipDrag),
    actions: &mut Vec<Action>,
) {
    let row = |id: TrackId| controller.project().track_index(id).unwrap_or_default() as isize;
    let rows = row(drag.track) - row(from);
    let ticks = drag.value - drag.start;
    if ticks == 0.0 && rows == 0 {
        return;
    }
    let ids = state.selection.clips();
    let start = clips_span(controller, &ids).map(|(start, _)| start);
    let action = if copies(ui) {
        ClipAction::CopyBy(ids, ticks, rows)
    } else if state.ripple && rows == 0 {
        ClipAction::RippleMove(ids, ticks)
    } else if ids.len() > 1 {
        ClipAction::MoveAll(ids, ticks, rows)
    } else {
        let other = (rows != 0).then_some(drag.track);
        ClipAction::Move(drag.clip, drag.value, other)
    };
    actions.push(action.into());
    if let Some(start) = start {
        state.set_start_marker(start + ticks);
    }
}

/// Give the action for the drop of an edge, or `None` if the edge did not move.
fn edge_action(drag: &ClipDrag) -> Option<Action> {
    let old = if drag.kind.is_at_end() {
        drag.end
    } else {
        drag.start
    };
    if drag.value == old {
        return None;
    }
    let action = match drag.kind {
        DragKind::Move => return None,
        DragKind::TrimStart => ClipAction::TrimStart(drag.clip, drag.value),
        DragKind::TrimEnd => ClipAction::TrimEnd(drag.clip, drag.value),
        DragKind::Stretch => ClipAction::Stretch(drag.clip, stretch_factor(drag)),
    };
    Some(action.into())
}

/// Draw the dragged clip at its new place, with "+" if the drop copies it.
pub(super) fn draw_drag_preview(ui: &Ui, state: &ArrangementUi, controller: &Controller) {
    let Some(drag) = state.drags.clip else {
        return;
    };
    let Some((_, clip)) = controller.project().clip(drag.clip) else {
        return;
    };
    let (start, end) = preview_range(controller, clip, &drag);
    let Some(index) = state
        .rows
        .tracks
        .iter()
        .position(|(id, _)| *id == drag.track)
    else {
        return;
    };
    let top = state.rows.top(index);
    let rect = Rect::from_x_y_ranges(
        state.view.x_of(start)..=state.view.x_of(end),
        top + 2.0..=top + state.rows.clip_height(index) - 2.0,
    );
    let painter = ui.painter_at(state.view.timeline);
    let palette = Palette::of_ui(ui);
    painter.rect_stroke(
        rect,
        3.0,
        palette.stroke(2.0, palette.selected),
        StrokeKind::Inside,
    );
    if drag.kind == DragKind::Move && copies(ui) {
        let mark = Rect::from_center_size(rect.left_top() + Vec2::splat(9.0), Vec2::splat(14.0));
        painter.rect_filled(mark, 3.0, palette.selected);
        painter.text(
            mark.center(),
            Align2::CENTER_CENTER,
            "+",
            label_mono(ui.style()),
            on_color(palette.selected),
        );
    }
    let text = if drag.kind == DragKind::Stretch {
        let warps = matches!(&clip.content, TimelineContent::Audio(a) if a.warp.is_none());
        let warp = if warps { " · turns warp on" } else { "" };
        format!("{}{warp}", factor_text(stretch_factor(&drag)))
    } else {
        let tick = if drag.kind.is_at_end() { end } else { start };
        MusicalPosition::from_ticks(tick, controller.settings().time_signature).to_string()
    };
    painter.text(
        rect.left_bottom() + Vec2::new(4.0, -3.0),
        Align2::LEFT_BOTTOM,
        text,
        FontId::monospace(11.0),
        palette.strong,
    );
}

/// Give the start and the end of `clip` in ticks after the drop of `drag`.
fn preview_range(controller: &Controller, clip: &TimelineClip, drag: &ClipDrag) -> (f64, f64) {
    let tempo = controller.settings().tempo;
    match drag.kind {
        DragKind::Move => (drag.value, drag.value + clip.length(tempo)),
        DragKind::Stretch => (drag.start, drag.value.max(drag.start + 1.0)),
        DragKind::TrimStart | DragKind::TrimEnd => {
            // The same trim as the drop: an audio clip stops at the end of its file.
            let map = controller.tempo_timeline_48k();
            let mut trimmed = clip.clone();
            let mean = clip.mean_tempo(&map, drag.value);
            if drag.kind == DragKind::TrimEnd {
                trimmed.trim_end(drag.value, mean);
            } else {
                trimmed.trim_start(drag.value, mean);
            }
            (trimmed.start(), trimmed.end(tempo))
        }
    }
}

//! A drag of a clip: what it changes and how it looks.

use eframe::egui::{Align2, FontId, Rect, StrokeKind, Ui, Vec2};
use sounder_core::time::MusicalPosition;
use sounder_engine::TrackId;
use sounder_model::{ClipId, TimelineContent};

use super::ArrangementUi;
use crate::controller::Controller;
use crate::gui::label_mono;
use crate::gui::theme::{Palette, on_color};

/// What a drag on a clip changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragKind {
    Move,
    TrimStart,
    TrimEnd,
    /// Alt+drag of the right edge: the content stretches with the clip.
    Stretch,
}

/// A drag on a clip that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ClipDrag {
    pub(super) clip: ClipId,
    pub(super) kind: DragKind,
    /// The pointer position in ticks at the drag start.
    pub(super) origin: f64,
    /// The clip start and end in ticks at the drag start.
    pub(super) start: f64,
    pub(super) end: f64,
    /// The track under the pointer (for a move).
    pub(super) track: TrackId,
    /// The new position in ticks: the start for a move and a start trim, the end for an end
    /// trim and a stretch.
    pub(super) value: f64,
}

/// Give the stretch factor of a drag of the right edge.
pub(super) fn stretch_factor(drag: &ClipDrag) -> f64 {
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

/// Draw the dragged clip at its new place, with "+" if the drop copies it.
pub(super) fn draw_drag_preview(ui: &Ui, state: &ArrangementUi, controller: &Controller) {
    let Some(drag) = state.drag else {
        return;
    };
    let tempo = controller.settings().tempo;
    let Some((_, clip)) = controller.project().clip(drag.clip) else {
        return;
    };
    let (start, end) = match drag.kind {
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
    };
    let Some(index) = state.rows.iter().position(|(id, _)| *id == drag.track) else {
        return;
    };
    let top = state.rows[index].1.top();
    let rect = Rect::from_x_y_ranges(
        state.x_of(start)..=state.x_of(end),
        top + 2.0..=top + state.clip_row(index) - 2.0,
    );
    let painter = ui.painter_at(state.timeline);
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
    let position = MusicalPosition::from_ticks(
        match drag.kind {
            DragKind::Move | DragKind::TrimStart => start,
            DragKind::TrimEnd | DragKind::Stretch => end,
        },
        controller.settings().time_signature,
    );
    let text = if drag.kind == DragKind::Stretch {
        let warps = matches!(&clip.content, TimelineContent::Audio(a) if a.warp.is_none());
        let warp = if warps { " · turns warp on" } else { "" };
        format!("{}{warp}", factor_text(stretch_factor(&drag)))
    } else {
        position.to_string()
    };
    painter.text(
        rect.left_bottom() + Vec2::new(4.0, -3.0),
        Align2::LEFT_BOTTOM,
        text,
        FontId::monospace(11.0),
        palette.strong,
    );
}

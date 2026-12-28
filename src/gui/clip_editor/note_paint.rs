//! The look of the rows, the beats, the notes and the play position.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::TimeSignature;
use sounder_dsp::param::note_name;
use sounder_model::{FULL_CHANCE, Note};

use super::ClipEditorUi;
use super::keys::LABEL_ROW;
use super::meter::Meter;
use super::note_grid::{Grid, is_black};
use super::scale_view::ScaleView;
use crate::gui::envelope::TimeAxis;
use crate::gui::theme::Palette;

/// The smallest note width in points with the pitch name inside.
const LABEL_NOTE_WIDTH: f32 = 30.0;

/// The edge color of a note outside the scale.
const OUT_OF_SCALE: Color32 = Color32::from_rgb(255, 150, 40);

/// Draw the play position line over `rect` if the clip plays.
pub(super) fn play_line(ui: &Ui, rect: Rect, axis: &TimeAxis, play: Option<f64>) {
    let Some(play) = play else {
        return;
    };
    let x = axis.x_of(play);
    if rect.x_range().contains(x) {
        ui.painter_at(rect)
            .vline(x, rect.y_range(), Stroke::new(1.5, Palette::of_ui(ui).play));
    }
}

/// Draw the rows: the rows of the black keys are darker. With the scale, the
/// rows of the scale notes are lighter and the rows of the root lighter still.
pub(super) fn draw_rows(painter: &egui::Painter, grid: &Grid, scale: &ScaleView) {
    let rect = grid.rect;
    let palette = Palette::of_ctx(painter.ctx());
    for (row, &pitch) in grid.rows.pitches.iter().enumerate() {
        let y = grid.row_y(row);
        if y + grid.row < rect.top() || y > rect.bottom() {
            continue;
        }
        let row_rect =
            Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), grid.row));
        let fill = match scale.contains(pitch) {
            Some(true) if pitch % 12 == scale.root % 12 => palette.ink(22),
            Some(true) => palette.ink(10),
            Some(false) => Color32::from_black_alpha(60),
            None if is_black(pitch) => Color32::from_black_alpha(40),
            None => Color32::TRANSPARENT,
        };
        painter.rect_filled(row_rect, 0.0, fill);
        if pitch % 12 == 0 {
            painter.hline(
                rect.x_range(),
                y + grid.row,
                Stroke::new(1.0, palette.grid_line),
            );
        }
    }
}

/// Draw one note: the fill shade follows the velocity, the border shows the
/// selection, a chance under 100 % and a pitch outside the scale.
pub(super) fn draw_note(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    note: &Note,
    selected: bool,
    state: &ClipEditorUi,
) {
    let palette = Palette::of_ui(ui);
    let shade = 0.45 + 0.55 * f32::from(note.velocity) / 127.0;
    let fill = if note.muted {
        palette.muted
    } else {
        palette.note.gamma_multiply(shade)
    };
    painter.rect_filled(rect, 2.0, fill);
    if note.muted {
        painter.hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, palette.text),
        );
    }
    let stroke = if selected {
        palette.stroke(1.5, palette.selected)
    } else if state.scale.contains(note.pitch) == Some(false) {
        Stroke::new(1.5, OUT_OF_SCALE)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(140))
    };
    if note.chance < FULL_CHANCE {
        dashed_rect(painter, rect, stroke);
    } else {
        painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
    }
    if state.view.row >= LABEL_ROW && rect.width() >= LABEL_NOTE_WIDTH {
        painter.text(
            rect.left_center() + Vec2::new(3.0, 0.0),
            Align2::LEFT_CENTER,
            note_name(note.pitch),
            FontId::proportional((state.view.row * 0.62).min(12.0)),
            ui.visuals().strong_text_color(),
        );
    }
}

/// Draw a rectangle with a dashed border: a note with a chance under 100 %.
fn dashed_rect(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(Shape::dashed_line(&corners, stroke, 3.0, 2.0));
}

/// Draw the bar and beat lines of the clip. Each part of `meter` counts its
/// lines from its own bar origin. An empty meter uses `signature`.
pub(super) fn draw_beats(
    painter: &egui::Painter,
    grid: &Grid,
    meter: &Meter,
    signature: TimeSignature,
    length: f64,
) {
    let palette = Palette::of_ctx(painter.ctx());
    let single = [(0.0, 0.0, signature)];
    let parts: &[(f64, f64, TimeSignature)] = if meter.parts.is_empty() {
        &single
    } else {
        &meter.parts
    };
    let left = grid.axis.tick_of(grid.rect.left()).max(0.0);
    let right = grid.axis.tick_of(grid.rect.right()).min(length);
    for (index, &(from, origin, signature)) in parts.iter().enumerate() {
        let to = parts.get(index + 1).map_or(right, |p| p.0.min(right));
        let beat = f64::from(signature.ticks_per_beat());
        let bar = f64::from(signature.ticks_per_bar());
        if to < left || beat * grid.axis.points_per_tick < 4.0 {
            continue;
        }
        let first = ((from.max(left) - origin) / beat).ceil() as i64;
        let last = ((to - origin) / beat).floor() as i64;
        for index in first..=last {
            let tick = origin + index as f64 * beat;
            let strong = ((tick - origin) % bar).abs() < 1e-6;
            let alpha = if strong { 60 } else { 25 };
            painter.vline(
                grid.axis.x_of(tick),
                grid.rect.y_range(),
                Stroke::new(1.0, palette.ink(alpha)),
            );
        }
    }
}

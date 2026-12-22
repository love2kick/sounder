//! An editor of a curve of points from 0 to 1 on both axes, with a straight
//! line between the points: the remap curve of a wavetable oscillator and
//! the drawn response of a Synth v2 filter.
//!
//! A drag on the area moves the nearest point or adds a point, a right-click
//! on a point removes it. A point stays between its neighbors, so the
//! points keep the order of `x`. The change goes out at the release of the
//! mouse: one undo step for each drag.

use eframe::egui::{self, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2};

use crate::gui::info::Hint;

/// The distance in points from a point that grabs it.
const GRAB: f32 = 7.0;

/// The points during a drag and the index of the moving point.
type Draft = (Vec<[f32; 2]>, usize);

/// Show the editor `label` of `points` in an area of `size`. `id` keeps
/// the drag state. `background` paints under the curve (the rectangle of the
/// area is its argument). Give the new points when a drag ends or a point goes.
pub fn edit(
    ui: &mut Ui,
    id: Id,
    label: &str,
    size: Vec2,
    points: &[[f32; 2]],
    hint: &str,
    background: impl FnOnce(&Painter, Rect),
) -> Option<Vec<[f32; 2]>> {
    edit_snapped(ui, id, label, size, points, None, hint, background)
}

/// Show the editor like [`edit`]. With `snap`, the points go to a grid of so
/// many steps in `x` and in `y`, except while Shift is down.
#[expect(
    clippy::too_many_arguments,
    reason = "the editor needs its place, its points, its grid and its texts"
)]
pub fn edit_snapped(
    ui: &mut Ui,
    id: Id,
    label: &str,
    size: Vec2,
    points: &[[f32; 2]],
    snap: Option<[f32; 2]>,
    hint: &str,
    background: impl FnOnce(&Painter, Rect),
) -> Option<Vec<[f32; 2]>> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, label));
    let response = response.hint(hint);
    let mut draft: Option<Draft> = ui.data(|d| d.get_temp(id));
    let shown = draft
        .as_ref()
        .map_or_else(|| points.to_vec(), |(points, _)| points.clone());
    let to_screen = |p: [f32; 2]| {
        pos2(
            rect.left() + p[0] * rect.width(),
            rect.bottom() - p[1] * rect.height(),
        )
    };
    let snap = snap.filter(|_| !ui.input(|i| i.modifiers.shift));
    let to_curve = |pos: Pos2| {
        let point = [
            ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
            ((rect.bottom() - pos.y) / rect.height()).clamp(0.0, 1.0),
        ];
        match snap {
            Some([x, y]) => [(point[0] * x).round() / x, (point[1] * y).round() / y],
            None => point,
        }
    };
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    background(&painter, rect);
    let color = visuals.selection.stroke.color;
    if let (Some(first), Some(last)) = (shown.first(), shown.last()) {
        let line: Vec<Pos2> = std::iter::once([0.0, first[1]])
            .chain(shown.iter().copied())
            .chain(std::iter::once([1.0, last[1]]))
            .map(to_screen)
            .collect();
        painter.add(Shape::line(line, Stroke::new(1.5, color)));
        for point in &shown {
            painter.circle_filled(to_screen(*point), 3.5, visuals.strong_text_color());
        }
    }
    let nearest = |pos: Pos2| {
        shown
            .iter()
            .enumerate()
            .map(|(n, p)| (n, to_screen(*p).distance(pos)))
            .filter(|(_, distance)| *distance <= GRAB)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| n)
    };
    let mut result = None;
    if response.secondary_clicked()
        && let Some(n) = response.interact_pointer_pos().and_then(nearest)
    {
        let mut points = shown.clone();
        points.remove(n);
        result = Some(points);
    }
    // The drag starts where the button went down, not where the drag shows.
    let press = ui.input(|i| i.pointer.press_origin());
    if response.drag_started()
        && let Some(pos) = press.or_else(|| response.interact_pointer_pos())
    {
        let mut points = shown.clone();
        let index = nearest(pos).unwrap_or_else(|| {
            let point = to_curve(pos);
            let at = points.partition_point(|p| p[0] <= point[0]);
            points.insert(at, point);
            at
        });
        draft = Some((points, index));
    }
    if response.dragged()
        && let (Some(pos), Some((points, index))) = (response.interact_pointer_pos(), &mut draft)
    {
        let low = index.checked_sub(1).map_or(0.0, |n| points[n][0]);
        let high = points.get(*index + 1).map_or(1.0, |p| p[0]);
        let [x, y] = to_curve(pos);
        points[*index] = [x.clamp(low, high), y];
    }
    if response.drag_stopped()
        && let Some((points, _)) = draft.take()
    {
        result = Some(points);
    }
    ui.data_mut(|d| match draft {
        Some(draft) => {
            d.insert_temp(id, draft);
        }
        None => d.remove::<Draft>(id),
    });
    result
}

/// Paint the lines of a grid of `columns` by `rows` cells in `rect`.
pub fn grid(painter: &Painter, rect: Rect, columns: usize, rows: usize, stroke: Stroke) {
    for n in 1..columns {
        let x = rect.left() + rect.width() * n as f32 / columns as f32;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
    }
    for n in 1..rows {
        let y = rect.top() + rect.height() * n as f32 / rows as f32;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
    }
}

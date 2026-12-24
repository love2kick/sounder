//! The displays of the clipper and the time shaper in the device panel.
//!
//! The clipper shows its transfer curve with a dot at the level of the input.
//! The time shaper shows its position curve with the place in the song. With
//! the pattern "Drawn" the curve is an editor of points
//! (see [`point_editor`]).

use eframe::egui::{Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::{clipper, time_shaper};
use sounder_model::DeviceModel;

use super::actions::Action;
use super::point_editor;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The size of the displays in points.
const SIZE: [f32; 2] = [300.0, 110.0];

/// The input range of the transfer curve in dB, from left to right.
const INPUT_DB: (f32, f32) = (-36.0, 12.0);

/// The output range of the transfer curve in dB, from bottom to top.
const OUTPUT_DB: (f32, f32) = (-36.0, 3.0);

/// The rows of the grid of the position curve.
const ROWS: usize = 4;

/// Give the display value that the engine reported last, or `None` without one.
fn display(controller: &Controller, device: &DeviceModel) -> Option<f32> {
    controller
        .device_status(device.id)
        .map(|status| status.display)
        .filter(|value| value.is_finite())
}

/// Show the transfer curve of a clipper with the level of the input.
pub fn clipper(ui: &mut Ui, controller: &Controller, device: &DeviceModel) {
    let (rect, response) = ui.allocate_exact_size(vec2(SIZE[0], SIZE[1]), Sense::hover());
    response.hint(
        "The transfer curve: the input level from left (-36 dB) to right (+12 dB), the output \
         level from bottom to top. The dashed line is the ceiling. The dot is the level now.",
    );
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let part = |db: f32, range: (f32, f32)| ((db - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    let at = |input: f32, output: f32| {
        pos2(
            rect.left() + rect.width() * part(input, INPUT_DB),
            rect.bottom() - rect.height() * part(output, OUTPUT_DB),
        )
    };
    for db in [-24.0, -12.0, 0.0] {
        painter.line_segment([at(db, OUTPUT_DB.0), at(db, OUTPUT_DB.1)], grid);
        painter.line_segment([at(INPUT_DB.0, db), at(INPUT_DB.1, db)], grid);
    }
    let output = |input: f32| {
        let gain = sounder_core::level::db_to_gain(input);
        sounder_core::level::gain_to_db(clipper::transfer(&device.params, gain))
    };
    let info = &clipper::PARAMS[clipper::CEILING];
    let ceiling = device.params.get(clipper::CEILING).copied();
    let ceiling = info.clamp(ceiling.unwrap_or(info.default));
    painter.extend(Shape::dashed_line(
        &[at(INPUT_DB.0, ceiling), at(INPUT_DB.1, ceiling)],
        Stroke::new(1.0, sounder_ui::widgets::dim_color(visuals)),
        4.0,
        4.0,
    ));
    let curve: Vec<Pos2> = (0..=96)
        .map(|n| {
            let input = INPUT_DB.0 + (INPUT_DB.1 - INPUT_DB.0) * n as f32 / 96.0;
            at(input, output(input))
        })
        .collect();
    painter.add(Shape::line(
        curve,
        Stroke::new(1.5, visuals.selection.stroke.color),
    ));
    if let Some(input) = display(controller, device).filter(|db| *db > INPUT_DB.0) {
        painter.circle_filled(at(input, output(input)), 4.0, visuals.strong_text_color());
    }
}

/// Show the position curve of a time shaper: the editor of the points for the
/// pattern "Drawn", else the curve of the pattern.
pub fn time_shaper(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let params = &device.params;
    let value = |index: usize| params.get(index).copied().unwrap_or(0.0);
    let bars = if value(time_shaper::LENGTH) >= 0.5 {
        2
    } else {
        1
    };
    let place = display(controller, device);
    let visuals = ui.visuals();
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let closed = visuals
        .widgets
        .noninteractive
        .bg_stroke
        .color
        .gamma_multiply(0.5);
    let playhead = Stroke::new(1.0, sounder_ui::widgets::dim_color(visuals));
    let curve_stroke = Stroke::new(1.5, visuals.selection.stroke.color);
    // The grid, the closed parts of the gate and the place in the song.
    let background = |painter: &Painter, rect: Rect| {
        const COLUMNS: usize = 128;
        for n in 0..COLUMNS {
            let x = (n as f32 + 0.5) / COLUMNS as f32;
            if time_shaper::gate_at(params, x) < 0.5 {
                let left = rect.left() + rect.width() * n as f32 / COLUMNS as f32;
                let size = vec2(rect.width() / COLUMNS as f32, rect.height());
                painter.rect_filled(
                    Rect::from_min_size(pos2(left, rect.top()), size),
                    0.0,
                    closed,
                );
            }
        }
        point_editor::grid(painter, rect, 4 * bars, ROWS, line);
        if let Some(place) = place {
            let x = rect.left() + rect.width() * place;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], playhead);
        }
    };
    let size = vec2(SIZE[0], SIZE[1]);
    if value(time_shaper::PATTERN) as usize == time_shaper::DRAWN {
        drawn(ui, device, size, bars, background, actions);
        return;
    }
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.hint(
        "The pattern over its one or two bars. The top is the sound now, the bottom is the \
         full pattern length back in time. Dark parts are closed by the gate. Choose the \
         pattern \"Drawn\" to draw your own curve.",
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
    background(&painter, rect);
    let points = rect.width() as usize;
    let curve: Vec<Pos2> = (0..points)
        .map(|n| {
            let x = n as f32 / points as f32;
            let back = time_shaper::offset_at(params, x);
            pos2(
                rect.left() + x * rect.width(),
                // The line at the top stays in the frame.
                rect.top() + 1.0 + back * (rect.height() - 2.0),
            )
        })
        .collect();
    painter.add(Shape::line(curve, curve_stroke));
}

/// Show the editor of the drawn curve. The points are on a grid of 1/16 notes.
fn drawn(
    ui: &mut Ui,
    device: &DeviceModel,
    size: Vec2,
    bars: usize,
    background: impl FnOnce(&Painter, Rect),
    actions: &mut Vec<Action>,
) {
    // The editor has 1 at the top, the curve has 0 (now) there.
    let flip = |points: Vec<[f32; 2]>| -> Vec<[f32; 2]> {
        points.into_iter().map(|[x, y]| [x, 1.0 - y]).collect()
    };
    let points = flip(time_shaper::points(&device.params));
    let id = Id::unique(("time shaper curve", device.id.0));
    let hint = "Drag to add or move a point, right-click a point to remove it. The points snap to 1/16 notes, with Shift they move free. The top is the sound now, the bottom is the full pattern length back in time. A line down plays slower, a step down plays a part again.";
    let steps = 16.0 * bars as f32;
    let snap = Some([steps, steps]);
    let edited = point_editor::edit_snapped(
        ui,
        id,
        "Time curve editor",
        size,
        &points,
        snap,
        hint,
        background,
    );
    if let Some(mut points) = edited {
        // One point more than the device has: the new point does not come.
        if points.len() <= time_shaper::MAX_POINTS {
            points = flip(points);
            actions.push(Action::DeviceParams(
                device.id,
                time_shaper::point_params(&points),
            ));
        }
    }
}

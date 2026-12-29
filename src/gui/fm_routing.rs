//! The routing page of FM6: the picture of the operator graph and the
//! matrix of the modulation levels (phase 110).
//!
//! - The graph: a box for each operator that runs, the carriers in the
//!   bottom row, each modulator one row above the highest operator that it
//!   modulates. A line goes from a modulator down into its target, a loop
//!   on a box is the feedback, a line from a carrier goes to the output.
//!   The line width follows the level.
//! - The matrix: a row for each operator (the target), a column for each
//!   operator (the source) and the output column. A vertical drag on a cell
//!   changes the level, a double-click sets 0 or 100 %, a right-click 0. In
//!   the routing "Algorithm" the matrix shows the algorithm and does not
//!   change: the button "Edit as matrix" copies the algorithm into the
//!   matrix and switches the routing to it.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use sounder_engine::TrackId;
use sounder_fm6::algorithms::{ALGORITHMS, OPERATORS, Routing, feedback_amount};
use sounder_fm6::{index, matrix_values};
use sounder_ui::handle;

use super::actions::{Action, InstrumentAction};
use super::learn;
use super::synth_view::SynthView;
use crate::controller::LearnTarget;
use crate::gui::info::Hint;

/// The size of a matrix cell in points.
const CELL: f32 = 15.0;

/// The size of the graph picture in points.
const GRAPH: [f32; 2] = [140.0, 150.0];

/// The size of an operator box of the graph in points.
const BOX: f32 = 16.0;

/// The level change of a drag over one cell height.
const DRAG_STEP: f32 = 0.1;

/// The routing that the page shows: the matrix, or the algorithm as a matrix.
struct Shown {
    routing: Routing,
    /// Tells if the routing is the matrix (the cells can change).
    matrix: bool,
    /// The number of operators: 6 for an algorithm, 8 for the matrix.
    operators: usize,
}

/// Give the routing of the FM6 parameter values `value` (by index).
fn shown(value: &dyn Fn(usize) -> f32) -> Shown {
    if value(index::ROUTING) >= 0.5 {
        let amounts = std::array::from_fn(|to| {
            std::array::from_fn(|from| value(index::fm(from + 1, to + 1)))
        });
        let outs = std::array::from_fn(|op| value(index::OUT1 + op));
        return Shown {
            routing: Routing::new(amounts, outs),
            matrix: true,
            operators: OPERATORS,
        };
    }
    let algorithm = &ALGORITHMS[(value(index::ALGORITHM).round().max(0.0) as usize).min(31)];
    Shown {
        routing: Routing::of_algorithm(algorithm, feedback_amount(value(index::FEEDBACK))),
        matrix: false,
        operators: 6,
    }
}

/// Show the routing page of the FM6 `synth`: the graph and the matrix side by side.
pub fn show(ui: &mut Ui, synth: &SynthView<'_>, actions: &mut Vec<Action>) {
    let track = synth.track;
    let value = |index: usize| synth.value(index);
    let shown = shown(&value);
    ui.horizontal_top(|ui| {
        graph(ui, track, &shown);
        ui.vertical(|ui| {
            if !shown.matrix
                && ui
                    .small_button("Edit as matrix")
                    .hint("Copy the algorithm and its feedback into the matrix and switch the routing to \"Matrix\": then each level can change and operators 7 and 8 can join")
                    .clicked()
            {
                let changes = matrix_values(value(index::ALGORITHM), value(index::FEEDBACK));
                actions.push(InstrumentAction::Params(track, changes).into());
            }
            matrix(ui, synth, &shown, actions);
        });
    });
}

/// Give the row of each operator in the graph (0 is the bottom row, the
/// carriers), or `None` for an operator that does not run.
fn rows(shown: &Shown) -> [Option<usize>; OPERATORS] {
    let routing = &shown.routing;
    let mut rows = [None; OPERATORS];
    for (op, row) in rows.iter_mut().enumerate().take(shown.operators) {
        if routing.out(op) != 0.0 {
            *row = Some(0);
        }
    }
    // A modulator goes one row above its highest target. Feedback does not count.
    for _ in 0..OPERATORS {
        for from in 0..shown.operators {
            let above = (0..shown.operators)
                .filter(|&to| to != from && routing.amount(from, to) != 0.0)
                .filter_map(|to| rows[to])
                .max()
                .map(|row| row + 1);
            if let Some(above) = above
                && rows[from].is_none_or(|row| row < above && routing.out(from) == 0.0)
            {
                rows[from] = Some(above.min(OPERATORS - 1));
            }
        }
    }
    rows
}

/// Draw the graph of the operators. A click on an operator selects it (see
/// [`super::synth_hero::operator`]): its box has a frame.
fn graph(ui: &mut Ui, track: TrackId, shown: &Shown) {
    let (rect, response) = ui.allocate_exact_size(vec2(GRAPH[0], GRAPH[1]), Sense::click());
    let response = response.hint("The operators: the carriers in the bottom row, each modulator above the operators it modulates. A loop is the feedback. The line width follows the level. Click an operator to show its knobs.");
    let selected = super::synth_hero::operator(ui.ctx(), track) - 1;
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let rows = rows(shown);
    let top = rows.iter().flatten().max().copied().unwrap_or(0);
    let places = places(rect, shown, &rows, top);
    let color = visuals.selection.stroke.color;
    let line = |amount: f32| Stroke::new(0.5 + 2.5 * amount.abs().min(1.0), color);
    let routing = &shown.routing;
    let out_y = rect.bottom() - 0.3 * BOX;
    for (op, place) in places.iter().enumerate() {
        let Some(at) = *place else { continue };
        for (to, target) in places.iter().enumerate() {
            let amount = routing.amount(op, to);
            let Some(target) = *target else { continue };
            if amount == 0.0 {
                continue;
            }
            if to == op {
                feedback_loop(&painter, at, line(amount));
            } else {
                painter.line_segment(
                    [at + vec2(0.0, BOX / 2.0), target - vec2(0.0, BOX / 2.0)],
                    line(amount),
                );
            }
        }
        if routing.out(op) != 0.0 {
            painter.line_segment(
                [at + vec2(0.0, BOX / 2.0), pos2(at.x, out_y)],
                line(routing.out(op)),
            );
        }
    }
    painter.line_segment(
        [
            pos2(rect.left() + 8.0, out_y),
            pos2(rect.right() - 8.0, out_y),
        ],
        Stroke::new(1.5, sounder_ui::widgets::dim_color(visuals)),
    );
    for (op, place) in places.iter().enumerate() {
        let Some(at) = *place else { continue };
        let fill = if routing.out(op) != 0.0 {
            color.gamma_multiply(0.5)
        } else {
            visuals.widgets.inactive.bg_fill
        };
        let square = Rect::from_center_size(at, vec2(BOX, BOX));
        painter.rect_filled(square, 2.0, fill);
        if op == selected {
            painter.rect_stroke(
                square.expand(2.0),
                3.0,
                Stroke::new(1.5, visuals.strong_text_color()),
                egui::StrokeKind::Outside,
            );
        }
        painter.text(
            at,
            Align2::CENTER_CENTER,
            (op + 1).to_string(),
            super::label_mono(ui.style()),
            visuals.strong_text_color(),
        );
    }
    if let Some(pointer) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
    {
        let hit = places
            .iter()
            .enumerate()
            .find_map(|(op, place)| place.filter(|at| at.distance(pointer) <= BOX).map(|_| op));
        if let Some(op) = hit {
            super::synth_hero::set_operator(ui.ctx(), track, op + 1);
        }
    }
}

/// Give the place of each operator box in `rect`. The carriers spread over
/// the bottom row. A modulator goes to the mean place of its targets, so
/// its lines do not cross the boxes between, and the boxes of a row keep a
/// distance.
fn places(
    rect: Rect,
    shown: &Shown,
    rows: &[Option<usize>; OPERATORS],
    top: usize,
) -> [Option<Pos2>; OPERATORS] {
    let row_height = (rect.height() - 2.0 * BOX) / (top + 1).max(1) as f32;
    let gap = 1.6 * BOX;
    let mut places: [Option<Pos2>; OPERATORS] = [None; OPERATORS];
    for row in 0..=top {
        let y = rect.bottom() - 1.6 * BOX - row as f32 * row_height;
        let ops: Vec<usize> = (0..OPERATORS).filter(|&op| rows[op] == Some(row)).collect();
        let step = rect.width() / (ops.len() + 1) as f32;
        let mut xs: Vec<(f32, usize)> = ops
            .iter()
            .enumerate()
            .map(|(n, &op)| {
                let targets: Vec<f32> = (0..OPERATORS)
                    .filter(|&to| to != op && shown.routing.amount(op, to) != 0.0)
                    .filter_map(|to| places[to].map(|p| p.x))
                    .collect();
                let x = if row == 0 || targets.is_empty() {
                    rect.left() + step * (n + 1) as f32
                } else {
                    targets.iter().sum::<f32>() / targets.len() as f32
                };
                (x, op)
            })
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut last = f32::NEG_INFINITY;
        for (x, op) in xs {
            let x = x.max(last + gap).min(rect.right() - BOX);
            last = x;
            places[op] = Some(pos2(x, y));
        }
    }
    places
}

/// Draw the feedback loop of the box at `at`: a ring on its right side.
fn feedback_loop(painter: &egui::Painter, at: Pos2, stroke: Stroke) {
    let center = at + vec2(BOX * 0.75, -BOX * 0.25);
    painter.circle_stroke(center, BOX * 0.4, stroke);
}

/// Draw the matrix and change the cells with the mouse.
fn matrix(ui: &mut Ui, synth: &SynthView<'_>, shown: &Shown, actions: &mut Vec<Action>) {
    let track = synth.track;
    let columns = OPERATORS + 2;
    let size = vec2(columns as f32 * CELL, (OPERATORS + 1) as f32 * CELL);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    let weak = visuals.weak_text_color();
    let font = super::small_font(ui.style());
    let cell_rect = |row: usize, column: usize| {
        Rect::from_min_size(
            rect.min + vec2(column as f32 * CELL, row as f32 * CELL),
            vec2(CELL - 1.0, CELL - 1.0),
        )
    };
    for op in 0..OPERATORS {
        let header = cell_rect(0, op + 1).center();
        painter.text(
            header,
            Align2::CENTER_CENTER,
            (op + 1).to_string(),
            font.clone(),
            weak,
        );
        let side = cell_rect(op + 1, 0).center();
        painter.text(
            side,
            Align2::CENTER_CENTER,
            (op + 1).to_string(),
            font.clone(),
            weak,
        );
    }
    painter.text(
        cell_rect(0, OPERATORS + 1).center(),
        Align2::CENTER_CENTER,
        "Out",
        font,
        weak,
    );
    for to in 0..OPERATORS {
        for column in 0..=OPERATORS {
            let (value, param) = if column < OPERATORS {
                (
                    shown.routing.amount(column, to),
                    index::fm(column + 1, to + 1),
                )
            } else {
                (shown.routing.out(to), index::OUT1 + to)
            };
            let cell = cell_rect(to + 1, column + 1);
            let used = to < shown.operators && column.min(to) < shown.operators;
            let id = egui::Id::unique(("fm6 cell", track.0, param));
            let sense = if shown.matrix {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            };
            let response = ui.interact(cell, id, sense);
            paint_cell(&painter, cell, value, column == to, used, &visuals);
            if !shown.matrix {
                continue;
            }
            let response = response.hint(cell_hint(column, to));
            let new = if response.double_clicked() {
                Some(if value > 0.0 { 0.0 } else { 1.0 })
            } else if response.dragged() {
                let way = -handle::drag_step(ui, &response).y / CELL * DRAG_STEP;
                actions.extend(synth.move_by(ui, param, way));
                None
            } else {
                None
            };
            if let Some(new) = new {
                actions.push(InstrumentAction::Param(track, param, new).into());
            }
            cell_menu(synth, &response, param, actions);
        }
    }
}

/// Give a cell its right-click menu: the level 0 and MIDI learn.
fn cell_menu(synth: &SynthView<'_>, response: &Response, param: usize, actions: &mut Vec<Action>) {
    let target = LearnTarget::Instrument(synth.track, param);
    learn::mark(response, synth.controller, &[target]);
    response.context_menu(|ui| {
        if ui.button("Set to 0 %").clicked() {
            actions.push(InstrumentAction::Param(synth.track, param, 0.0).into());
            ui.close();
        }
        ui.separator();
        learn::midi_items(ui, synth.controller, ("", target), actions);
    });
}

/// Give the hover text of the cell in `column` of the row of operator `to`.
fn cell_hint(column: usize, to: usize) -> String {
    let level =
        "Drag up or down: the level. Double-click: 0 or 100 %. Right-click: 0 %, MIDI learn.";
    if column == OPERATORS {
        format!("The output level of operator {}. {level}", to + 1)
    } else if column == to {
        format!("The feedback of operator {}. {level}", to + 1)
    } else {
        format!(
            "The modulation of operator {} by operator {}. {level}",
            to + 1,
            column + 1
        )
    }
}

/// Paint one matrix cell with the level `value` (0 to 1). The diagonal
/// (the feedback) has its own color, a cell outside the operators of an
/// algorithm is pale.
fn paint_cell(
    painter: &egui::Painter,
    cell: Rect,
    value: f32,
    diagonal: bool,
    used: bool,
    visuals: &egui::Visuals,
) {
    let background = if used {
        visuals.widgets.inactive.bg_fill
    } else {
        visuals.extreme_bg_color
    };
    painter.rect_filled(cell, 1.0, background);
    if value <= 0.0 {
        return;
    }
    let color = if diagonal {
        Color32::from_rgb(230, 150, 60)
    } else {
        visuals.selection.stroke.color
    };
    let side = cell.width() * value.clamp(0.05, 1.0).sqrt();
    painter.rect_filled(
        Rect::from_center_size(cell.center(), vec2(side, side)),
        1.0,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carriers_sit_below_their_modulators() {
        // Algorithm 1: 2>1, 6>5>4>3, carriers 1 and 3, feedback on 6.
        let value = |index: usize| if index == index::FEEDBACK { 7.0 } else { 0.0 };
        let algorithm = rows(&shown(&value));
        assert_eq!(
            &algorithm[..6],
            &[Some(0), Some(1), Some(0), Some(1), Some(2), Some(3)]
        );
        assert_eq!(&algorithm[6..], &[None, None]);
        // The matrix: 8 modulates 7, 7 is a carrier, 1 modulates itself.
        let value = |index: usize| match index {
            index::ROUTING => 1.0,
            i if i == index::fm(8, 7) || i == index::OUT1 + 6 || i == index::fm(1, 1) => 1.0,
            _ => 0.0,
        };
        let matrix = rows(&shown(&value));
        assert_eq!(matrix[6], Some(0));
        assert_eq!(matrix[7], Some(1));
        assert_eq!(matrix[0], None);
    }
}

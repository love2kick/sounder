//! The output of a modulator over the last seconds: now is at the right edge.

use eframe::egui::{Align2, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::ModulatorTrace;
use sounder_ui::graphs;

use super::Live;
use crate::controller::level_history::HISTORY_SECONDS;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, paint_dot};
use crate::gui::{history_picture, small_mono};

/// Paint a line for each second with its text at the bottom.
pub fn paint_seconds(ui: &Ui, rect: Rect, axes: Axes) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    let line = visuals.widgets.noninteractive.bg_stroke.color;
    let ink = visuals.text_color().gamma_multiply(0.8);
    for ago in 1..HISTORY_SECONDS as u8 {
        let x = axes.x(1.0 - f32::from(ago) / HISTORY_SECONDS);
        painter.vline(
            x,
            axes.rect.y_range(),
            Stroke::new(1.0, line.gamma_multiply(0.5)),
        );
        let at = pos2(x, rect.bottom() - 1.0);
        let font = small_mono(ui.style());
        painter.text(at, Align2::CENTER_BOTTOM, format!("-{ago} s"), font, ink);
    }
}

/// Paint the output and the dot of now. With `has_input`, the input of an envelope follower is an
/// area behind it.
pub fn paint(ui: &Ui, axes: Axes, live: Live<'_>, has_input: bool) {
    let Some(history) = live.history else {
        return;
    };
    let painter = ui.painter_at(axes.clip());
    let rect = axes.rect;
    let accent = ui.visuals().selection.stroke.color;
    let columns = history_picture::columns(rect, history);
    // From the oldest column to the newest one. A time without points is a hole.
    let all: Vec<(f32, Option<ModulatorTrace>)> = (columns.iter().enumerate().rev())
        .map(|(n, column)| (rect.right() - n as f32, column.modulator))
        .collect();
    for run in all.chunk_by(|a, b| a.1.is_some() == b.1.is_some()) {
        let points = |value: fn(&ModulatorTrace) -> f32| -> Vec<Pos2> {
            let known = run
                .iter()
                .filter_map(|(x, seen)| Some((*x, seen.as_ref()?)));
            known
                .map(|(x, seen)| pos2(x, axes.y(value(seen))))
                .collect()
        };
        let (high, low) = (points(|seen| seen.high), points(|seen| seen.low));
        if high.len() < 2 {
            continue;
        }
        if has_input {
            let input = points(|seen| seen.input.min(1.0));
            graphs::fill_below(&painter, rect, &input, accent.gamma_multiply(0.3));
        }
        painter.add(Shape::line(joined(&high, &low), Stroke::new(1.5, accent)));
    }
    if let Some(now) = live.now.and_then(|point| point.modulator) {
        paint_dot(ui, &painter, pos2(rect.right(), axes.y(now.high)), 1.0);
    }
}

/// Give the line through both extremes of each column: a jump is a vertical line. The extreme that is
/// nearer to the column before comes first, so a slope has no teeth.
fn joined(high: &[Pos2], low: &[Pos2]) -> Vec<Pos2> {
    let mut line: Vec<Pos2> = Vec::with_capacity(2 * high.len());
    for (high, low) in std::iter::zip(high, low) {
        let is_flat = (high.y - low.y).abs() < 0.5;
        let last = line.last().map_or(high.y, |last| last.y);
        let (first, second) = if (last - high.y).abs() <= (last - low.y).abs() {
            (*high, *low)
        } else {
            (*low, *high)
        };
        line.push(first);
        line.extend((!is_flat).then_some(second));
    }
    line
}

/// Show the output in a picture of its own, with the lines of [`lfo_picture::paint_grid`].
pub fn show(ui: &mut Ui, size: Vec2, live: Live<'_>, bottom: f32, lines: &[(f32, &str)]) {
    let (rect, response) = lfo_picture::area(ui, size, "Modulator output picture");
    response.hint("The output of the modulator over the last 5 seconds, as it goes to the targets");
    if ui.is_rect_visible(rect) {
        let axes = Axes::new(super::room_of(rect), 1.0, bottom).within(rect);
        lfo_picture::paint_grid(ui, rect, axes, lines);
        paint_seconds(ui, rect, axes);
        paint(ui, axes, live, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slope goes one way, and a jump keeps both ends.
    #[test]
    fn the_line_has_no_teeth() {
        let points =
            |ys: [f32; 4]| [0, 1, 2, 3].map(|n: u8| pos2(f32::from(n), ys[usize::from(n)]));
        let (top, bottom) = ([0.0, 10.0, 20.0, 5.0], [10.0, 20.0, 30.0, 30.0]);
        let line = joined(&points(top), &points(bottom));
        let ys: Vec<f32> = line.iter().map(|point| point.y).collect();
        assert_eq!(ys, [0.0, 10.0, 10.0, 20.0, 20.0, 30.0, 30.0, 5.0]);
    }
}

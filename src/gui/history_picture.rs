//! The history picture of a dynamics device: its levels over the last
//! seconds. Now is at the right edge. [`Part`] selects what the picture shows.
//!
//! The picture asks for the points of its device ([`ask`]). At the end of a
//! frame [`send_asked`] tells the controller which pictures were visible, so the
//! engine sends only these points.

use eframe::egui::{self, Context, Id, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_engine::{DeviceId, GateState, TracePoint};
use sounder_ui::graphs::{self, TimeAxes, TimePlot};
use sounder_ui::widgets::dim_color;

use super::actions::{Action, AnalyzerAction};
use super::small_mono;
use super::theme::Palette;
use crate::controller::Controller;
use crate::controller::level_history::{HISTORY_SECONDS, LevelHistory};

/// The top and the bottom of the picture in dB, for the level and for the reduction.
const RANGE_DB: (f32, f32) = (0.0, -60.0);

/// The top and the bottom of the picture of a band in dB: the scale of a spectrum.
const BAND_RANGE_DB: (f32, f32) = (0.0, -90.0);

/// The top and the bottom of the picture of a gate in dB: the range of its threshold.
const GATE_RANGE_DB: (f32, f32) = (0.0, -80.0);

/// The top and the bottom of the picture of cut peaks in dB. The top is over
/// 0 dB: the peaks go over the ceiling before the cut.
const CUT_RANGE_DB: (f32, f32) = (12.0, -36.0);

/// The height of the strip with the state of a gate in points.
const STATE_STRIP: f32 = 5.0;

/// The level in dB at which the picture of a band has a gain change of 0 dB.
/// The change has the scale of the levels: 10 dB louder is 10 dB higher.
const NO_CHANGE_DB: f32 = -45.0;

/// The part of the device that a picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The whole device: its gain reduction goes down from the top.
    Device,
    /// One band (from 0): its gain change goes up and down from the middle.
    Band(usize),
    /// A gate: its gain goes down from the top, and a strip at the bottom shows its state.
    Gate,
    /// A limiter or a clipper: the level before the cut, and the output under it.
    Cut,
}

impl Part {
    fn range_db(self) -> (f32, f32) {
        match self {
            Self::Device => RANGE_DB,
            Self::Band(_) => BAND_RANGE_DB,
            Self::Gate => GATE_RANGE_DB,
            Self::Cut => CUT_RANGE_DB,
        }
    }

    /// The levels in dB with a line and a number.
    fn grid_db(self) -> &'static [f32] {
        match self {
            Self::Device => &[-12.0, -24.0, -36.0, -48.0],
            Self::Band(_) => &BAND_GRID_DB,
            Self::Gate => &[-20.0, -40.0, -60.0],
            Self::Cut => &[0.0, -12.0, -24.0],
        }
    }

    /// Give the level and the place of the second line in dB: the gain change,
    /// or the output for cut peaks.
    fn levels(self, point: &TracePoint) -> [f32; 2] {
        match self {
            Self::Device | Self::Gate => [point.level, point.reduction],
            Self::Cut => [point.level, point.output],
            Self::Band(band) => {
                let band = point.bands[band];
                [band.level, NO_CHANGE_DB + band.change]
            }
        }
    }
}

/// The levels in dB with a line and a number in the pictures of bands.
pub const BAND_GRID_DB: [f32; 4] = [-18.0, -36.0, -54.0, -72.0];

/// The time between two frames of a picture that moves while the song stops.
const FRAME: std::time::Duration = std::time::Duration::from_millis(33);

/// The ID of the list of the asked devices in the egui memory.
fn asked_id() -> Id {
    Id::unique("asked level histories")
}

/// Ask for the history of a device whose picture is visible in this frame.
pub fn ask(ctx: &Context, device: DeviceId) {
    ctx.data_mut(|d| {
        let asked = d.get_temp_mut_or_default::<Vec<DeviceId>>(asked_id());
        if !asked.contains(&device) {
            asked.push(device);
        }
    });
}

/// Draw the picture of a history that runs again soon.
pub fn keep_moving(ctx: &Context) {
    ctx.request_repaint_after(FRAME);
}

/// Ask the engine for the points of a device, and paint again while they have a sound.
pub fn watch(ui: &Ui, controller: &Controller, device: DeviceId) {
    ask(ui.ctx(), device);
    if (controller.level_history(device)).is_some_and(LevelHistory::moves) {
        keep_moving(ui.ctx());
    }
}

/// Tell the controller the devices of this frame, if they changed. The window
/// calls it one time in each frame, after all panels.
pub fn send_asked(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let asked = ctx.data_mut(|d| d.remove_temp::<Vec<DeviceId>>(asked_id()));
    let asked = asked.unwrap_or_default();
    if !controller.is_tracing(&asked) {
        actions.push(AnalyzerAction::TraceDevices(asked).into());
    }
}

/// Show the history of a part of a device in `size` with a line at each of the
/// `thresholds` in dB. Give the axes for the handles of the caller.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: DeviceId,
    part: Part,
    size: Vec2,
    thresholds: &[f32],
) -> (Response, TimeAxes) {
    let ago = [4.0, 3.0, 2.0, 1.0];
    let grid = ago.map(|seconds: f32| (HISTORY_SECONDS - seconds, format!("-{seconds:.0} s")));
    let (response, axes) = TimePlot {
        size,
        seconds: HISTORY_SECONDS,
        bend: 1.0,
        range_db: part.range_db(),
        levels: part.grid_db(),
        grid: Some(&grid),
        sense: Sense::click(),
        font: small_mono(ui.style()),
    }
    .show(ui);
    if !ui.is_rect_visible(axes.rect) {
        return (response, axes);
    }
    ask(ui.ctx(), device);
    let painter = ui.painter_at(axes.rect);
    let line = Stroke::new(1.0, dim_color(ui.visuals()));
    if matches!(part, Part::Band(_)) {
        painter.hline(axes.rect.x_range(), axes.y(NO_CHANGE_DB), line);
    }
    if let Some(history) = controller.level_history(device) {
        paint(ui, &axes, part, history);
        if history.moves() {
            keep_moving(ui.ctx());
        }
    }
    for y in thresholds.iter().map(|db| axes.y(*db)) {
        let ends = [pos2(axes.rect.left(), y), pos2(axes.rect.right(), y)];
        painter.extend(Shape::dashed_line(&ends, line, 4.0, 4.0));
    }
    (response, axes)
}

/// Give the extremes of the points for each pixel column of `rect`, from the
/// newest one at the right edge to the oldest one.
pub fn columns(rect: Rect, history: &LevelHistory) -> Vec<TracePoint> {
    let width = rect.width().max(1.0) as usize;
    let per_second = width as f32 / HISTORY_SECONDS;
    let mut columns: Vec<TracePoint> = Vec::with_capacity(width);
    let mut seconds = 0.0;
    for point in history.newest_first() {
        // A point can be wider than a column: it goes into each one that it touches.
        let first = (seconds * per_second) as usize;
        seconds += point.seconds;
        let last = ((seconds * per_second) as usize).max(first);
        if first >= width {
            break;
        }
        columns.resize(
            columns.len().max(last.min(width - 1) + 1),
            TracePoint::SILENCE,
        );
        for column in columns.iter_mut().take(last + 1).skip(first) {
            column.join(*point);
        }
    }
    columns
}

/// Paint the levels of `part`: an area with a line for its gain change. Of cut
/// peaks the output is the area, and the part over it that is gone has the
/// warning color.
fn paint(ui: &Ui, axes: &TimeAxes, part: Part, history: &LevelHistory) {
    let rect = axes.rect;
    let painter = ui.painter_at(rect);
    let columns = columns(rect, history);
    let line = |which: usize| -> Vec<egui::Pos2> {
        let points = columns.iter().enumerate().rev();
        points
            .map(|(n, column)| pos2(rect.right() - n as f32, axes.y(part.levels(column)[which])))
            .collect()
    };
    let accent = ui.visuals().selection.stroke.color;
    let warning = Palette::of_ui(ui).warning;
    let (level, second) = (line(0), line(1));
    if part == Part::Cut {
        graphs::fill_between(&painter, &level, &second, warning.gamma_multiply(0.7));
        graphs::fill_below(&painter, rect, &second, accent.gamma_multiply(0.45));
        painter.add(Shape::line(level, Stroke::new(1.0, warning)));
        painter.add(Shape::line(second, Stroke::new(1.0, accent)));
        return;
    }
    graphs::fill_below(&painter, rect, &level, accent.gamma_multiply(0.45));
    painter.add(Shape::line(level, Stroke::new(1.0, accent)));
    if part == Part::Gate {
        paint_states(&painter, rect, &columns, accent);
    }
    painter.add(Shape::line(second, Stroke::new(2.0, warning)));
}

/// Paint a strip at the bottom where the gate is open. It is weak in the hold time.
fn paint_states(
    painter: &egui::Painter,
    rect: Rect,
    columns: &[TracePoint],
    accent: egui::Color32,
) {
    let mut newest = 0;
    for run in columns.chunk_by(|a, b| a.gate == b.gate) {
        let oldest = newest + run.len();
        let color = match run[0].gate {
            GateState::Open => Some(accent),
            GateState::Hold => Some(accent.gamma_multiply(0.5)),
            GateState::Closed => None,
        };
        if let Some(color) = color {
            let x = |column: usize| rect.right() - column as f32;
            let strip = Rect::from_x_y_ranges(
                x(oldest)..=x(newest),
                rect.bottom() - STATE_STRIP..=rect.bottom(),
            );
            painter.rect_filled(strip, 0.0, color);
        }
        newest = oldest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller;

    /// Each point is in the picture at its time, also a short peak in a narrow picture.
    #[test]
    fn a_short_peak_stays_in_its_column() {
        let mut c = offline_controller();
        let id = DeviceId(1);
        c.trace_devices(&[id]);
        let point = |level| TracePoint {
            seconds: 0.005,
            level,
            ..TracePoint::SILENCE
        };
        let mut points = vec![point(-40.0); 1_000];
        // One second before the end.
        points[799] = point(-3.0);
        c.report_trace(id, &points);
        let history = c.level_history(id).unwrap();
        for width in [50.0, 300.0, 2_000.0] {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(width, 100.0));
            let columns = columns(rect, history);
            assert_eq!(columns.len(), width as usize);
            let peak = columns.iter().position(|column| column.level == -3.0);
            let peak = peak.unwrap() as f32 / width * HISTORY_SECONDS;
            assert!((peak - 1.0).abs() < 0.11, "{width}: {peak} s");
            assert!(columns.iter().all(|column| column.level >= -40.0), "a hole");
        }
    }
}

//! Graphs of the device panel: envelope shapes, frequency plots and wave cycles.
//!
//! A frequency plot has a log frequency axis from 20 Hz to 20 kHz and a
//! linear dB axis. The caller gives the curve as a function of the
//! frequency, and optionally a spectrum behind it.

use crate::handle;
use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
};

/// The lowest frequency of a frequency plot in Hz.
pub const MIN_HZ: f32 = 20.0;

/// The highest frequency of a frequency plot in Hz.
pub const MAX_HZ: f32 = 20_000.0;

/// The dB range of the spectrum behind a curve: from this level to 0 dB.
const SPECTRUM_FLOOR_DB: f32 = -90.0;

/// The frequencies with a grid line in Hz, and their numbers.
const GRID_HZ: [(f32, &str); 3] = [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")];

/// The levels in dB with a grid line and a number.
const GRID_DB: [f32; 5] = [12.0, 6.0, 0.0, -6.0, -12.0];

/// The axes of a frequency plot: the rectangle and the dB range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrequencyAxes {
    /// The plot area.
    pub rect: Rect,
    /// The dB value at the top of the plot.
    pub top_db: f32,
    /// The dB value at the bottom of the plot.
    pub bottom_db: f32,
}

impl FrequencyAxes {
    /// Give the x position of a frequency in Hz.
    pub fn x(&self, hz: f32) -> f32 {
        let fraction = (hz.clamp(MIN_HZ, MAX_HZ) / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln();
        self.rect.left() + self.rect.width() * fraction
    }

    /// Give the frequency in Hz at an x position.
    pub fn hz(&self, x: f32) -> f32 {
        let fraction = ((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0);
        MIN_HZ * (MAX_HZ / MIN_HZ).powf(fraction)
    }

    /// Give the y position of a level in dB. Levels outside the range go to the edge.
    pub fn y(&self, db: f32) -> f32 {
        let fraction = (self.top_db - db) / (self.top_db - self.bottom_db);
        self.rect.top() + self.rect.height() * fraction.clamp(0.0, 1.0)
    }

    /// Give the level in dB at a y position.
    pub fn db(&self, y: f32) -> f32 {
        let fraction = ((y - self.rect.top()) / self.rect.height()).clamp(0.0, 1.0);
        self.top_db - fraction * (self.top_db - self.bottom_db)
    }

    /// Give the position of a point at a frequency and a level.
    pub fn point(&self, hz: f32, db: f32) -> Pos2 {
        pos2(self.x(hz), self.y(db))
    }
}

/// A plot over the frequency: the grid, a spectrum and curves.
///
/// Give the parts that the plot has and call [`FrequencyPlot::show`].
pub struct FrequencyPlot<'a> {
    /// The size in points.
    pub size: Vec2,
    /// The level in dB at the top and at the bottom.
    pub range_db: (f32, f32),
    /// The input that the plot takes.
    pub sense: Sense,
    /// The font of the numbers of the grid, or `None` for a grid without
    /// numbers. The numbers bring the lines for the levels of `levels`.
    pub labels: Option<FontId>,
    /// The levels in dB with a line and a number.
    pub levels: &'a [f32],
    /// The text of a level at the grid.
    pub level_text: fn(f32) -> String,
    /// The space under the numbers of the frequencies in points, for a
    /// picture that paints at its bottom.
    pub foot: f32,
    /// The spectrum behind the curve: the level of the signal in dB (0 dB at
    /// the top) at a frequency and the width of a pixel column as a frequency ratio.
    pub spectrum: Option<&'a dyn Fn(f32, f32) -> f32>,
    /// Tells if the plot shows the spectrum before the device as a thin
    /// line: the spectrum without the gain of the curve.
    pub before: bool,
    /// The curve of one part of the device, filled from the 0 dB line.
    pub part: Option<&'a dyn Fn(f32) -> f32>,
}

impl FrequencyPlot<'_> {
    /// Make a plot with the grid and a curve.
    pub fn new(size: Vec2, range_db: (f32, f32)) -> Self {
        Self {
            size,
            range_db,
            sense: Sense::hover(),
            labels: None,
            levels: &GRID_DB,
            level_text: db_text,
            foot: 0.0,
            spectrum: None,
            before: false,
            part: None,
        }
    }

    /// Show the plot. `curve` gives the level in dB at a frequency. Give the
    /// response and the axes, for the handles of the caller.
    pub fn show(self, ui: &mut Ui, curve: impl Fn(f32) -> f32) -> (Response, FrequencyAxes) {
        let (rect, response) = ui.allocate_exact_size(self.size, self.sense);
        let axes = FrequencyAxes {
            rect,
            top_db: self.range_db.0,
            bottom_db: self.range_db.1,
        };
        if !ui.is_rect_visible(rect) {
            return (response, axes);
        }
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        self.grid(ui, &painter, &axes);

        let columns = rect.width().max(1.0) as usize;
        let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / columns as f32);
        let points: Vec<(f32, f32)> = (0..columns)
            .map(|column| axes.hz(rect.left() + column as f32 + 0.5))
            .map(|hz| (hz, curve(hz)))
            .collect();
        let x = |column: usize| rect.left() + column as f32 + 0.5;
        if let Some(level) = self.spectrum {
            let y = |db: f32| {
                let fraction = (db - SPECTRUM_FLOOR_DB) / -SPECTRUM_FLOOR_DB;
                rect.bottom() - rect.height() * fraction.clamp(0.0, 1.0)
            };
            let levels: Vec<f32> = points.iter().map(|(hz, _)| level(*hz, ratio)).collect();
            let color = visuals.selection.bg_fill.gamma_multiply(0.5);
            fill_columns(&painter, rect, color, |n| (y(levels[n]), rect.bottom()));
            if self.before {
                // Where the curve is under the picture, almost nothing comes through:
                // the level before the device is not known, and the line has a gap.
                let stroke = Stroke::new(1.0, crate::widgets::dim_color(visuals));
                let before: Vec<Option<Pos2>> = (levels.iter().zip(&points).enumerate())
                    .map(|(n, (level, (_, gain)))| {
                        let known = *level > SPECTRUM_FLOOR_DB && *gain >= self.range_db.1;
                        known.then(|| pos2(x(n), y(level - gain)))
                    })
                    .collect();
                for run in before.split(Option::is_none).filter(|run| run.len() > 1) {
                    let line = run.iter().copied().flatten().collect();
                    painter.add(Shape::line(line, stroke));
                }
            }
        }
        if let Some(part) = self.part {
            let color = visuals.selection.stroke.color.gamma_multiply(0.25);
            let zero = axes.y(0.0);
            fill_columns(&painter, rect, color, |n| (zero, axes.y(part(points[n].0))));
        }
        self.numbers(ui, &painter, &axes);
        // A level outside the range goes out of the picture, not along its edge.
        let height = rect.height() / (self.range_db.0 - self.range_db.1);
        let line = (points.iter().enumerate())
            .map(|(n, (_, db))| pos2(x(n), rect.top() + (self.range_db.0 - db) * height));
        painter.add(Shape::line(
            line.collect(),
            Stroke::new(1.5, visuals.selection.stroke.color),
        ));
        (response, axes)
    }

    /// Paint the lines of the grid.
    fn grid(&self, ui: &Ui, painter: &Painter, axes: &FrequencyAxes) {
        let line = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        let rect = axes.rect;
        for (hz, _) in GRID_HZ {
            painter.vline(axes.x(hz), rect.y_range(), line);
        }
        painter.hline(rect.x_range(), axes.y(0.0), line);
        if self.labels.is_some() {
            let faint = Stroke::new(1.0, line.color.gamma_multiply(0.5));
            for db in self.levels.iter().filter(|db| **db != 0.0) {
                painter.hline(rect.x_range(), axes.y(*db), faint);
            }
        }
    }

    /// Paint the numbers of the grid, over the spectrum.
    fn numbers(&self, ui: &Ui, painter: &Painter, axes: &FrequencyAxes) {
        let Some(font) = &self.labels else {
            return;
        };
        let (rect, color) = (axes.rect, ui.visuals().text_color().gamma_multiply(0.8));
        for (hz, text) in GRID_HZ {
            let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
            // The last number stays in a narrow picture.
            let size = galley.size();
            let left = (axes.x(hz) + 3.0).min(rect.right() - size.x - 1.0);
            let top = rect.bottom() - 1.0 - self.foot - size.y;
            painter.galley(pos2(left, top), galley, color);
        }
        for &db in self.levels {
            let text = (self.level_text)(db);
            let at = pos2(rect.left() + 3.0, axes.y(db));
            painter.text(at, Align2::LEFT_CENTER, text, font.clone(), color);
        }
    }
}

/// The axes of a time plot: the rectangle, the time and the dB range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeAxes {
    /// The plot area, without the row of the times.
    pub rect: Rect,
    /// The time at the right edge in seconds.
    pub seconds: f32,
    /// The bend of the time axis: 1 is linear, 0.5 gives short times more room.
    pub bend: f32,
    /// The dB value at the top of the plot.
    pub top_db: f32,
    /// The dB value at the bottom of the plot.
    pub bottom_db: f32,
}

impl TimeAxes {
    /// Give the x position of a time in seconds. A time after the right edge
    /// is outside the plot.
    pub fn x(&self, seconds: f32) -> f32 {
        let fraction = (seconds.max(0.0) / self.seconds).powf(self.bend);
        self.rect.left() + self.rect.width() * fraction
    }

    /// Give the time in seconds at an x position, also outside the right edge.
    pub fn seconds_at(&self, x: f32) -> f32 {
        let fraction = ((x - self.rect.left()) / self.rect.width()).max(0.0);
        self.seconds * fraction.powf(1.0 / self.bend)
    }

    /// Give the y position of a level in dB. Levels outside the range go to the edge.
    pub fn y(&self, db: f32) -> f32 {
        let fraction = (self.top_db - db) / (self.top_db - self.bottom_db);
        self.rect.top() + self.rect.height() * fraction.clamp(0.0, 1.0)
    }

    /// Give the times of the grid in seconds: round numbers with at least
    /// `space` points between them.
    pub fn times(&self, space: f32) -> Vec<f32> {
        let mut times: Vec<f32> = Vec::new();
        let mut last = 0.0;
        loop {
            // The smallest round step that is far enough on the axis.
            let next = (-4..5)
                .flat_map(|power| [1.0, 2.0, 5.0].map(|n| n * 10.0_f32.powi(power)))
                .map(|step| ((last / step + 1e-3).floor() + 1.0) * step)
                .find(|time| self.x(*time) - self.x(last) >= space);
            match next {
                Some(time) if time <= self.seconds => times.push(time),
                _ => return times,
            }
            last = times[times.len() - 1];
        }
    }
}

/// A plot over the time: a grid with times under it and levels in dB. The
/// caller paints the sound.
pub struct TimePlot<'a> {
    /// The size in points, with the row of the times.
    pub size: Vec2,
    /// The time at the right edge in seconds.
    pub seconds: f32,
    /// The bend of the time axis (see [`TimeAxes::bend`]).
    pub bend: f32,
    /// The level in dB at the top and at the bottom.
    pub range_db: (f32, f32),
    /// The levels in dB with a line and a number.
    pub levels: &'a [f32],
    /// The times of the grid in seconds with their texts, or `None` for round numbers.
    pub grid: Option<&'a [(f32, String)]>,
    /// The input that the plot takes.
    pub sense: Sense,
    /// The font of the numbers.
    pub font: FontId,
}

impl TimePlot<'_> {
    /// Show the grid. Give the response and the axes for the sound and the
    /// handles of the caller.
    pub fn show(self, ui: &mut Ui) -> (Response, TimeAxes) {
        let (whole, response) = ui.allocate_exact_size(self.size, self.sense);
        let foot = self.font.size + 4.0;
        let mut rect = whole;
        rect.max.y -= foot;
        let axes = TimeAxes {
            rect,
            seconds: self.seconds,
            bend: self.bend,
            top_db: self.range_db.0,
            bottom_db: self.range_db.1,
        };
        if !ui.is_rect_visible(whole) {
            return (response, axes);
        }
        let visuals = ui.visuals();
        let painter = ui.painter_at(whole);
        painter.rect_filled(whole, 3.0, visuals.extreme_bg_color);
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let faint = Stroke::new(1.0, line.color.gamma_multiply(0.5));
        let color = visuals.text_color().gamma_multiply(0.8);
        let own = self.grid.is_none().then(|| {
            let times = axes.times(3.8 * self.font.size).into_iter();
            times
                .map(|time| (time, time_text(time)))
                .collect::<Vec<_>>()
        });
        for (time, text) in own.as_deref().or(self.grid).unwrap_or_default() {
            let x = axes.x(*time);
            painter.vline(x, rect.y_range(), faint);
            let galley = painter.layout_no_wrap(text.clone(), self.font.clone(), color);
            // The number at the right edge stays in the plot.
            let left = (x - galley.size().x / 2.0).min(whole.right() - galley.size().x - 2.0);
            painter.galley(pos2(left, rect.bottom() + 2.0), galley, color);
        }
        for &db in self.levels {
            let y = axes.y(db);
            painter.hline(rect.x_range(), y, faint);
            // The edge has room for a level bar of the caller.
            let at = pos2(rect.right() - 8.0, y);
            let text = format!("{db:.0}");
            painter.text(at, Align2::RIGHT_CENTER, text, self.font.clone(), color);
        }
        painter.hline(rect.x_range(), rect.bottom(), line);
        (response, axes)
    }
}

/// Give a time in seconds as a short text: `50 ms`, `0.5 s`, `2 s`.
fn time_text(seconds: f32) -> String {
    if seconds < 0.0995 {
        format!("{:.0} ms", seconds * 1_000.0)
    } else {
        format!("{} s", (seconds * 100.0).round() / 100.0)
    }
}

/// Fill the area between a line and the bottom of `rect`. The points of the
/// line go from left to right.
pub fn fill_below(painter: &Painter, rect: Rect, line: &[Pos2], color: Color32) {
    let line: Vec<Pos2> = line.iter().map(|point| point.min(rect.max)).collect();
    let bottom: Vec<Pos2> = line.iter().map(|at| pos2(at.x, rect.bottom())).collect();
    fill_between(painter, &line, &bottom, color);
}

/// Fill the area between two lines with the same x positions. The points go from left to right.
pub fn fill_between(painter: &Painter, above: &[Pos2], below: &[Pos2], color: Color32) {
    let mut mesh = egui::Mesh::default();
    for (n, (a, b)) in above.iter().zip(below).enumerate() {
        mesh.colored_vertex(*a, color);
        mesh.colored_vertex(*b, color);
        if n > 0 {
            let first = 2 * n as u32 - 2;
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first + 1, first + 2, first + 3);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Give a level in dB with its sign, for a grid.
fn db_text(db: f32) -> String {
    if db == 0.0 {
        "0".to_owned()
    } else {
        format!("{db:+.0}")
    }
}

/// Fill the pixel columns of `rect` from the first to the second y position
/// that `span` gives for a column.
fn fill_columns(painter: &Painter, rect: Rect, color: Color32, span: impl Fn(usize) -> (f32, f32)) {
    let mut mesh = egui::Mesh::default();
    for column in 0..rect.width().max(1.0) as usize {
        let left = rect.left() + column as f32;
        let (a, b) = span(column);
        if a != b {
            let area = Rect::from_x_y_ranges(left..=left + 1.0, a.min(b)..=a.max(b));
            mesh.add_colored_rect(area, color);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Show the shape of an ADSR envelope in `size`.
///
/// `stages` has the attack, decay, sustain and release as knob positions
/// from 0 to 1: the widths of the time stages follow the knob positions, so
/// the shape stays readable for short and long times.
pub fn envelope(ui: &mut Ui, size: Vec2, stages: [f32; 4]) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let [attack, decay, sustain, release] = stages.map(|s| s.clamp(0.0, 1.0));
    // Four parts: attack, decay, a fixed hold of the sustain level, release.
    let unit = rect.width() / 4.0;
    let level = |value: f32| rect.bottom() - 2.0 - (rect.height() - 4.0) * value;
    let x0 = rect.left() + 1.0;
    let x1 = x0 + unit * (0.05 + 0.95 * attack);
    let x2 = x1 + unit * (0.05 + 0.95 * decay);
    let x3 = x2 + unit * 0.8;
    let x4 = x3 + unit * (0.05 + 0.95 * release);
    let points = vec![
        pos2(x0, level(0.0)),
        pos2(x1, level(1.0)),
        pos2(x2, level(sustain)),
        pos2(x3, level(sustain)),
        pos2(x4, level(0.0)),
    ];
    let color = visuals.selection.stroke.color;
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    response
}

/// A change that the user makes on an envelope graph with handles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EnvelopeEdit {
    /// A new knob position (0 to 1) of a stage: 0 attack, 1 decay, 2 sustain, 3 release.
    Stage(usize, f32),
    /// A new curve value from -1 to 1.
    Curve(f32),
}

/// The handle that a drag on an envelope graph moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvelopeHandle {
    Attack,
    DecaySustain,
    Release,
    Curve,
}

/// The x positions of the corners of an envelope graph: start, peak, end of
/// the decay, end of the sustain hold, end of the release.
fn envelope_corners(rect: Rect, [attack, decay, _, release]: [f32; 4]) -> [f32; 5] {
    let unit = rect.width() / 4.0;
    let x0 = rect.left() + 1.0;
    let x1 = x0 + unit * (0.05 + 0.95 * attack);
    let x2 = x1 + unit * (0.05 + 0.95 * decay);
    let x3 = x2 + unit * 0.8;
    [x0, x1, x2, x3, x3 + unit * (0.05 + 0.95 * release)]
}

/// Give the stage position (0 to 1) of a corner at `x`, `from` the corner before it.
fn stage_at(rect: Rect, from: f32, x: f32) -> f32 {
    (((x - from) / (rect.width() / 4.0) - 0.05) / 0.95).clamp(0.0, 1.0)
}

/// Give the curve point at `t` (0 to 1) of a segment: a positive `curve`
/// bends the segment up (fast start), a negative one down.
fn bend(t: f32, curve: f32) -> f32 {
    t.powf(2.0_f32.powf(-2.0 * curve))
}

/// Show an envelope graph with handles: drag the peak for the attack, the
/// corner after the decay for the decay and the sustain, the end for the
/// release, and the inside of the graph up or down for the curve (if `curve`
/// is `Some`). Give the response and the change of this frame.
///
/// `stages` has the attack, decay, sustain and release as knob positions from 0 to 1.
pub fn envelope_editor(
    ui: &mut Ui,
    size: Vec2,
    stages: [f32; 4],
    curve: Option<f32>,
) -> (Response, Option<EnvelopeEdit>) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let stages = stages.map(|s| s.clamp(0.0, 1.0));
    let corners = envelope_corners(rect, stages);
    let level = |value: f32| rect.bottom() - 2.0 - (rect.height() - 4.0) * value;
    let sustain = stages[2];
    let handles = [
        (EnvelopeHandle::Attack, pos2(corners[1], level(1.0))),
        (
            EnvelopeHandle::DecaySustain,
            pos2(corners[2], level(sustain)),
        ),
        (EnvelopeHandle::Release, pos2(corners[4], level(0.0))),
    ];
    let id = response.id.with("handle");
    let pointer = response.interact_pointer_pos();
    if response.drag_started()
        && let Some(position) = ui.input(|i| i.pointer.press_origin()).or(pointer)
    {
        // The press tells the handle: a fast drag starts far from it.
        let near = handles
            .iter()
            .map(|(h, at)| (*h, at.distance(position)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, distance)| *distance < 12.0)
            .map(|(h, _)| h)
            .or(curve.map(|_| EnvelopeHandle::Curve));
        ui.data_mut(|d| d.insert_temp(id, near));
    }
    let active: Option<EnvelopeHandle> = ui.data(|d| d.get_temp(id)).flatten();
    let mut edit = None;
    let of_active = handles.iter().find(|(handle, _)| Some(*handle) == active);
    let at = of_active.map_or(rect.center(), |(_, at)| *at);
    if response.dragged()
        && let Some(handle) = active
        && let Some(position) = handle::drag_place(ui, &response, at)
    {
        edit = Some(match handle {
            EnvelopeHandle::Attack => {
                EnvelopeEdit::Stage(0, stage_at(rect, corners[0], position.x))
            }
            EnvelopeHandle::DecaySustain => {
                let decay = stage_at(rect, corners[1], position.x);
                let level =
                    ((rect.bottom() - 2.0 - position.y) / (rect.height() - 4.0)).clamp(0.0, 1.0);
                // One drag moves both: the axis with the larger move wins in this frame.
                let delta = response.drag_delta();
                if delta.x.abs() >= delta.y.abs() {
                    EnvelopeEdit::Stage(1, decay)
                } else {
                    EnvelopeEdit::Stage(2, level)
                }
            }
            EnvelopeHandle::Release => {
                EnvelopeEdit::Stage(3, stage_at(rect, corners[3], position.x))
            }
            EnvelopeHandle::Curve => {
                let value = curve.unwrap_or(0.0) - handle::drag_step(ui, &response).y / 80.0;
                EnvelopeEdit::Curve(value.clamp(-1.0, 1.0))
            }
        });
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<Option<EnvelopeHandle>>(id));
    }

    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let amount = curve.unwrap_or(0.0);
    let mut points = Vec::with_capacity(50);
    let segment = |points: &mut Vec<Pos2>, x: (f32, f32), y: (f32, f32), rising: bool| {
        for n in 0..=16 {
            let t = n as f32 / 16.0;
            // A rising segment bends the other way, so a positive curve is fast at both.
            let shaped = if rising {
                1.0 - bend(1.0 - t, amount)
            } else {
                bend(t, -amount)
            };
            points.push(pos2(x.0 + (x.1 - x.0) * t, y.0 + (y.1 - y.0) * shaped));
        }
    };
    segment(
        &mut points,
        (corners[0], corners[1]),
        (level(0.0), level(1.0)),
        true,
    );
    segment(
        &mut points,
        (corners[1], corners[2]),
        (level(1.0), level(sustain)),
        false,
    );
    points.push(pos2(corners[3], level(sustain)));
    segment(
        &mut points,
        (corners[3], corners[4]),
        (level(sustain), level(0.0)),
        false,
    );
    let color = visuals.selection.stroke.color;
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    if response.hovered() || response.dragged() {
        for (handle, at) in handles {
            painter.circle_filled(at, 4.0, handle_color(ui, active == Some(handle)));
        }
    }
    (response, edit)
}

/// Show one cycle of a wave in `size`: `samples` from -1 to 1 over the
/// width, a center line, and a dot at `marker` (0 to 1 of the width) if it
/// is `Some`. The response senses clicks and drags.
pub fn cycle(ui: &mut Ui, size: Vec2, samples: &[f32], marker: Option<f32>) -> Response {
    cycle_with(ui, size, samples, marker.as_slice(), &[])
}

/// Show one cycle of a wave like [`cycle`] with a dot at each of `markers`
/// (0 to 1 of the width) and, behind it, a thin line of `ghost` (samples
/// from -1 to 1 over the width, for example the live output). An empty
/// `ghost` draws no line.
pub fn cycle_with(
    ui: &mut Ui,
    size: Vec2,
    samples: &[f32],
    markers: &[f32],
    ghost: &[f32],
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let middle = rect.center().y;
    painter.line_segment(
        [pos2(rect.left(), middle), pos2(rect.right(), middle)],
        grid,
    );
    let half = rect.height() / 2.0 - 3.0;
    let y = |value: f32| middle - half * value.clamp(-1.2, 1.2) / 1.2;
    let line = |values: &[f32]| -> Vec<Pos2> {
        let last = (values.len() - 1).max(1) as f32;
        values
            .iter()
            .enumerate()
            .map(|(n, value)| pos2(rect.left() + rect.width() * n as f32 / last, y(*value)))
            .collect()
    };
    if !ghost.is_empty() {
        let color = crate::widgets::dim_color(visuals).gamma_multiply(0.6);
        painter.add(Shape::line(line(ghost), Stroke::new(1.0, color)));
    }
    if samples.is_empty() {
        return response;
    }
    let color = visuals.selection.stroke.color;
    painter.add(Shape::line(line(samples), Stroke::new(1.5, color)));
    let last = (samples.len() - 1).max(1) as f32;
    for at in markers {
        let at = at.rem_euclid(1.0);
        let index = ((at * last).round() as usize).min(samples.len() - 1);
        painter.circle_filled(
            pos2(rect.left() + rect.width() * at, y(samples[index])),
            3.5,
            visuals.strong_text_color(),
        );
    }
    response
}

/// Give the point of an envelope graph in `rect` (as [`envelope_editor`]
/// draws it with `stages` and `curve`) at `fraction` (0 to 1) of segment
/// `segment`: 0 attack, 1 decay, 2 the sustain hold, 3 release. A voice
/// playhead sits there.
pub fn envelope_point(
    rect: Rect,
    stages: [f32; 4],
    curve: Option<f32>,
    segment: usize,
    fraction: f32,
) -> Pos2 {
    let stages = stages.map(|s| s.clamp(0.0, 1.0));
    let corners = envelope_corners(rect, stages);
    let level = |value: f32| rect.bottom() - 2.0 - (rect.height() - 4.0) * value;
    let t = fraction.clamp(0.0, 1.0);
    let amount = curve.unwrap_or(0.0);
    let sustain = stages[2];
    let (x, y) = match segment.min(3) {
        0 => (
            (corners[0], corners[1]),
            (level(0.0), level(1.0), 1.0 - bend(1.0 - t, amount)),
        ),
        1 => (
            (corners[1], corners[2]),
            (level(1.0), level(sustain), bend(t, -amount)),
        ),
        2 => (
            (corners[2], corners[3]),
            (level(sustain), level(sustain), t),
        ),
        _ => (
            (corners[3], corners[4]),
            (level(sustain), level(0.0), bend(t, -amount)),
        ),
    };
    pos2(x.0 + (x.1 - x.0) * t, y.0 + (y.1 - y.0) * y.2)
}

/// Give a color for a filled handle of a plot: the selection color, or a
/// stronger one while the handle is active.
pub fn handle_color(ui: &Ui, active: bool) -> Color32 {
    if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().selection.stroke.color
    }
}

#[cfg(test)]
mod tests {
    use egui::vec2;

    use super::*;

    fn time_axes(seconds: f32, bend: f32) -> TimeAxes {
        TimeAxes {
            rect: Rect::from_min_size(pos2(10.0, 0.0), vec2(300.0, 60.0)),
            seconds,
            bend,
            top_db: 0.0,
            bottom_db: -60.0,
        }
    }

    #[test]
    fn a_time_axis_goes_both_ways_and_gives_short_times_more_room() {
        for bend in [1.0, 0.5] {
            let axes = time_axes(2.5, bend);
            for seconds in [0.0, 0.01, 0.4, 2.5, 6.0] {
                let back = axes.seconds_at(axes.x(seconds));
                assert!((back - seconds).abs() < 1e-3, "{bend}: {seconds} {back}");
            }
            assert_eq!(axes.x(2.5), 310.0);
            assert_eq!(axes.y(-30.0), 30.0);
        }
        assert!(time_axes(2.5, 0.5).x(0.01) > time_axes(2.5, 1.0).x(0.01) + 15.0);
    }

    #[test]
    fn the_times_of_the_grid_are_round_and_not_too_near() {
        let texts = |seconds: f32, bend: f32| -> Vec<String> {
            let axes = time_axes(seconds, bend);
            let times = axes.times(45.0);
            let places: Vec<f32> = times.iter().map(|time| axes.x(*time)).collect();
            assert!(places.windows(2).all(|x| x[1] - x[0] >= 45.0));
            times.into_iter().map(time_text).collect()
        };
        assert_eq!(texts(2.0, 1.0), ["0.5 s", "1 s", "1.5 s", "2 s"]);
        assert_eq!(
            texts(0.3, 1.0),
            ["50 ms", "0.1 s", "0.15 s", "0.2 s", "0.25 s", "0.3 s"]
        );
        for seconds in [0.5, 1.1, 2.5, 13.0, 38.0] {
            assert!(texts(seconds, 0.5).len() >= 3, "{seconds}");
        }
    }

    fn axes() -> FrequencyAxes {
        FrequencyAxes {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0)),
            top_db: 18.0,
            bottom_db: -18.0,
        }
    }

    #[test]
    fn frequency_axis_is_logarithmic_and_reversible() {
        let axes = axes();
        assert_eq!(axes.x(MIN_HZ), 0.0);
        assert!((axes.x(MAX_HZ) - 300.0).abs() < 1e-3);
        // 632 Hz is the geometric middle of 20 Hz and 20 kHz.
        assert!((axes.x(632.5) - 150.0).abs() < 0.1);
        for hz in [50.0, 440.0, 9_000.0] {
            assert!((axes.hz(axes.x(hz)) - hz).abs() / hz < 1e-3);
        }
    }

    #[test]
    fn envelope_stage_positions_come_back_from_corners() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 50.0));
        let stages = [0.3, 0.6, 0.5, 0.8];
        let corners = envelope_corners(rect, stages);
        assert!((stage_at(rect, corners[0], corners[1]) - 0.3).abs() < 1e-4);
        assert!((stage_at(rect, corners[1], corners[2]) - 0.6).abs() < 1e-4);
        assert!((stage_at(rect, corners[3], corners[4]) - 0.8).abs() < 1e-4);
        assert_eq!(stage_at(rect, corners[0], -50.0), 0.0);
        // A curve of 0 is a straight line, a positive curve is above it.
        assert!((bend(0.5, 0.0) - 0.5).abs() < 1e-6);
        assert!(bend(0.5, 1.0) > 0.5);
        // A playhead at the end of the attack is the peak, at the end of the release the end.
        let peak = envelope_point(rect, stages, None, 0, 1.0);
        assert!((peak.x - corners[1]).abs() < 1e-4 && (peak.y - 2.0).abs() < 1e-4);
        let end = envelope_point(rect, stages, Some(0.5), 3, 1.0);
        assert!((end.x - corners[4]).abs() < 1e-4 && (end.y - 48.0).abs() < 1e-4);
    }

    #[test]
    fn level_axis_is_linear_and_clamped() {
        let axes = axes();
        assert_eq!(axes.y(18.0), 0.0);
        assert_eq!(axes.y(0.0), 50.0);
        assert_eq!(axes.y(-40.0), 100.0);
        assert!((axes.db(25.0) - 9.0).abs() < 1e-4);
    }
}

//! The picture of the operator envelopes of FM6 (phase 186).
//!
//! The picture shows the envelope of each operator with the levels and the line
//! of the voice (see [`sounder_fm6::envelope`]). The selected operator is strong
//! and has a handle at the end of each stage: up and down for the level, left
//! and right for the rate. The width of a stage is linear in its rate, because the
//! times go from less than a millisecond to minutes: the text at a handle tells
//! the time.

use std::sync::Arc;

use eframe::egui::{self, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use egui::cache::{ComputerMut, FrameCache};
use sounder_fm6::envelope::{TOP, height, level_at, level_steps, stage_level, stage_seconds};
use sounder_fm6::index::{LEVEL1, RATE_SCALING, RATE1, op as param};
use sounder_fm6::tables::MIN_LEVEL;
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::actions::{Action, InstrumentAction};
use super::info::Hint;
use super::picture::{self, Spot};
use super::synth_hero::{OPERATORS, operator};
use super::synth_view::SynthView;
use super::theme::Palette;

/// The stages of an envelope. The last one is the release.
const STAGES: usize = 4;

/// The part of the width that a stage with the highest rate takes.
const SHORT: f32 = 0.082;

/// The part of the width that the rate adds to a stage.
const LONG: f32 = 0.148;

/// The part of the width between stage 3 and the release: the key is down.
const HOLD: f32 = 1.0 - STAGES as f32 * (SHORT + LONG);

/// The pieces of the line of one stage.
const PIECES: usize = 12;

/// The names of the handles for the accessibility tools.
const NAMES: [&str; STAGES] = [
    "Stage 1 handle",
    "Stage 2 handle",
    "Stage 3 handle",
    "Release handle",
];

/// The characters of the handles.
const TEXTS: [&str; STAGES] = ["1", "2", "3", "4"];

/// The line of an envelope with places from 0 to 1.
#[derive(Debug, Default)]
struct Line {
    /// The points from the left. The height grows up.
    points: Vec<Pos2>,
    /// The end of each stage.
    ends: [Pos2; STAGES],
    /// The time of each stage in seconds.
    seconds: [f32; STAGES],
}

/// Give the part of the width for a stage with the rate `rate`.
fn width_of(rate: f32) -> f32 {
    SHORT + LONG * (1.0 - rate / TOP)
}

/// Give the rate of a stage with the part `width` of the width.
fn rate_of(width: f32) -> f32 {
    ((1.0 - (width - SHORT) / LONG) * TOP).clamp(0.0, TOP)
}

impl Line {
    /// Calculate the line of the envelope with the rates, the levels and the
    /// keyboard rate scaling.
    fn new(rates: [f32; STAGES], levels: [f32; STAGES], scaling: f32) -> Self {
        let mut line = Self {
            points: vec![Pos2::ZERO],
            ..Self::default()
        };
        let (mut x, mut from) = (0.0, MIN_LEVEL);
        for stage in 0..STAGES {
            if stage == STAGES - 1 {
                x += HOLD;
                line.points.push(pos2(x, height(from)));
            }
            let (to, width) = (level_steps(levels[stage]), width_of(rates[stage]));
            line.points.extend((0..=PIECES).map(|n| {
                let part = n as f32 / PIECES as f32;
                pos2(x + width * part, height(stage_level(from, to, part)))
            }));
            x += width;
            line.ends[stage] = pos2(x, height(to));
            line.seconds[stage] = stage_seconds(from, to, rates[stage], scaling);
            from = to;
        }
        line
    }
}

/// The values of a line as bits: the rates, the levels and the rate scaling.
type Key = [u32; 2 * STAGES + 1];

/// Calculates a line. The cache calls it only for new values.
#[derive(Default)]
struct Lines;

impl ComputerMut<Key, Arc<Line>> for Lines {
    fn compute(&mut self, key: Key) -> Arc<Line> {
        let value = |n: usize| f32::from_bits(key[n]);
        let rates = std::array::from_fn(value);
        let levels = std::array::from_fn(|n| value(STAGES + n));
        Arc::new(Line::new(rates, levels, value(2 * STAGES)))
    }
}

/// The picture of one FM6.
struct Picture<'a> {
    synth: &'a SynthView<'a>,
    /// The area of the line: the handles stay in the picture around it.
    plot: Rect,
}

/// Show the envelopes of the operators of the FM6 `synth` in `size`.
pub fn show(ui: &mut Ui, synth: &SynthView<'_>, size: Vec2, actions: &mut Vec<Action>) {
    let track = synth.track;
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Operator envelopes"));
    if !ui.is_rect_visible(rect) {
        return;
    }
    response.hint(
        "The envelopes of the operators from silence (bottom) to the full level (top), in dB. \
         Strong: the selected operator. Drag a handle up and down for the level of the stage, \
         left and right for its rate. The output level is not in the picture.",
    );
    let picture = Picture {
        synth,
        plot: rect.shrink2(GRIP / 2.0 + vec2(1.0, 1.0)),
    };
    let selected = operator(ui.ctx(), track);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
    picture.paint_hold(ui, selected);
    // The selected operator is the last one: it is on top.
    for op in (1..=OPERATORS).filter(|op| *op != selected) {
        picture.paint(ui, op, false);
    }
    picture.paint(ui, selected, true);
    for stage in 0..STAGES {
        picture.handle(ui, rect, selected, stage, actions);
    }
}

impl Picture<'_> {
    /// Give the line of operator `op` (1 to 8) from the cache.
    fn line(&self, ui: &Ui, op: usize) -> Arc<Line> {
        let field = |field: usize| self.synth.value(param(op, field)).to_bits();
        let key: Key = std::array::from_fn(|n| match n {
            0..STAGES => field(RATE1 + n),
            _ if n < 2 * STAGES => field(LEVEL1 + n - STAGES),
            _ => field(RATE_SCALING),
        });
        ui.memory_mut(|memory| {
            let cache = memory.caches.cache::<FrameCache<Arc<Line>, Lines>>();
            Arc::clone(cache.get(key))
        })
    }

    /// Give the place on the screen of a point of a line.
    fn place(&self, at: Pos2) -> Pos2 {
        let plot = self.plot;
        pos2(
            plot.left() + plot.width() * at.x,
            plot.bottom() - plot.height() * at.y,
        )
    }

    /// Paint the line of operator `op`, `strong` for the selected one.
    fn paint(&self, ui: &Ui, op: usize, strong: bool) {
        let line = self.line(ui, op);
        let edge = Palette::of_ui(ui).line_width;
        let stroke = if strong {
            Stroke::new(edge.max(2.0), ui.visuals().selection.stroke.color)
        } else {
            Stroke::new(edge.max(1.0), dim_color(ui.visuals()))
        };
        let points = line.points.iter().map(|at| self.place(*at)).collect();
        ui.painter().add(Shape::line(points, stroke));
    }

    /// Paint the time between stage 3 and the release: the voice waits for the key.
    fn paint_hold(&self, ui: &Ui, op: usize) {
        let x = self.line(ui, op).ends[2].x;
        let from = self.place(pos2(x, 1.0));
        let to = self.place(pos2(x + HOLD, 0.0));
        let color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let area = Rect::from_min_max(from, to);
        ui.painter()
            .rect_filled(area, 0.0, color.gamma_multiply(0.5));
    }

    /// Show the handle at the end of `stage` of operator `op` in `room`.
    fn handle(&self, ui: &Ui, room: Rect, op: usize, stage: usize, actions: &mut Vec<Action>) {
        let (rate, level) = (param(op, RATE1 + stage), param(op, LEVEL1 + stage));
        let line = self.line(ui, op);
        let end = line.ends[stage];
        let at = self.place(end);
        let spot = Spot {
            name: NAMES[stage],
            text: TEXTS[stage],
            at,
            index: level,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let id = Id::unique(("fm6 envelope handle", self.synth.track.0, stage));
        let shown = picture::handle(ui, room, id, &spot, at, || end.y);
        (self.synth).learn_menu(ui, &shown.response, &[rate, level], actions);
        let mut set = |new_rate: f32, new_level: f32| {
            let values = vec![(rate, new_rate), (level, new_level)];
            actions.push(InstrumentAction::Params(self.synth.track, values).into());
        };
        if shown.response.double_clicked() {
            set(
                self.synth.infos[rate].default,
                self.synth.infos[level].default,
            );
        } else if let Some(place) = shown.place {
            let start = end.x - width_of(self.synth.value(rate));
            let x = (place.x - self.plot.left()) / self.plot.width();
            let y = (self.plot.bottom() - place.y) / self.plot.height();
            // A drag along one axis keeps the other value to the last digit.
            let new_rate = if (place.x - at.x).abs() < 0.01 {
                self.synth.value(rate)
            } else {
                rate_of(x - start)
            };
            let new_level = if (place.y - at.y).abs() < 0.01 {
                self.synth.value(level)
            } else {
                level_at(y)
            };
            set(
                self.synth.settle(ui, rate, new_rate),
                self.synth.settle(ui, level, new_level),
            );
        }
        if shown.hot {
            let time = seconds_text(line.seconds[stage]);
            // The knobs have the exact values: a short text fits into the picture.
            let (rate, level) = (self.synth.value(rate), self.synth.value(level));
            let text = format!("Rate {rate:.1} · Lvl {level:.1} · {time}");
            picture::tag(ui, room, shown.grip, text);
        }
        shown.response.hint_with(|| {
            format!(
                "The end of {} of operator {op}. Up and down: the level. Left and right: the rate, \
                 a slower stage is wider. The time is for middle C.\nShift: fine steps. \
                 Double-click: the default values.",
                if stage == STAGES - 1 {
                    "the release".into()
                } else {
                    format!("stage {}", stage + 1)
                }
            )
        });
    }
}

/// Give the text of a time: milliseconds under a second.
fn seconds_text(seconds: f32) -> String {
    if seconds < 0.01 {
        format!("{:.1} ms", seconds * 1000.0)
    } else if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{seconds:.1} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_of_a_stage_gives_its_rate_back() {
        for rate in [0.0, 12.0, 50.0, 99.0] {
            assert!((rate_of(width_of(rate)) - rate).abs() < 1e-3);
        }
        assert_eq!((rate_of(0.0), rate_of(1.0)), (TOP, 0.0));
        const { assert!(HOLD > 0.05) };
    }

    #[test]
    fn a_line_goes_through_the_ends_of_its_stages() {
        let line = Line::new([99.0, 50.0, 0.0, 70.0], [99.0, 60.0, 30.0, 0.0], 0.0);
        assert!(line.points.is_sorted_by(|a, b| a.x <= b.x));
        for (stage, end) in line.ends.iter().enumerate() {
            let nearest = line.points.iter().map(|p| p.distance(*end));
            assert!(nearest.fold(1.0, f32::min) < 1e-4, "stage {stage}");
        }
        assert_eq!((line.ends[0].y, line.ends[3].y), (1.0, 0.0));
        let slow = Line::new([0.0; 4], [99.0, 60.0, 30.0, 0.0], 0.0);
        assert!(
            (slow.ends[3].x - 1.0).abs() < 1e-5,
            "the slowest envelope fits"
        );
        assert!(slow.seconds[1] > line.seconds[1]);
    }

    #[test]
    fn a_time_has_a_short_text() {
        assert_eq!(seconds_text(0.0012), "1.2 ms");
        assert_eq!(seconds_text(0.32), "320 ms");
        assert_eq!(seconds_text(12.34), "12.3 s");
    }
}

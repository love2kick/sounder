//! The picture of an LFO over one cycle: the axes, the lines of both sides, the
//! dots of now and the handles.
//!
//! The auto filter ([`super::filter_panel`]), and the chorus, the phaser and the auto pan
//! ([`super::lfo_panel`]) use it.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    Vec2, pos2,
};
use sounder_dsp::lfo::Lfo;
use sounder_dsp::transport::TransportInfo;
use sounder_dsp::{LfoWave, Movement};
use sounder_ui::handle::GRIP;

use super::actions::Action;
use super::panel_parts::Parts;
use super::picture::Spot;
use super::small_mono;

/// The place of the handle of an amount in the cycle: the crest of a sine.
pub const CREST: f32 = 0.25;

/// The cycles of the example of a random shape.
const EXAMPLE: usize = 8;

/// The radius of the dots of now in points.
pub const DOT: f32 = 3.5;

/// The strength of the right side: its line and its dot are weaker.
pub const RIGHT: f32 = 0.5;

/// Give `count` values of the LFO over the picture: a cycle that starts at the phase `offset`,
/// or an example of a random shape.
fn cycle(wave: &LfoWave, offset: f32, count: usize) -> Vec<f32> {
    let mut lfo = Lfo::new(0.0, 5);
    let cycles = if wave.is_random() {
        EXAMPLE as f32
    } else {
        1.0
    };
    let still = TransportInfo::default();
    (0..count)
        .map(|_| {
            let value = wave.value(&lfo, offset);
            lfo.advance(cycles, None, &still, count as f32);
            value
        })
        .collect()
}

/// The axes of the picture: the cycle from left to right, a value from bottom to top.
#[derive(Clone, Copy)]
pub struct Axes {
    /// The area of the cycle.
    pub rect: Rect,
    /// The area of the whole picture.
    room: Rect,
    top: f32,
    bottom: f32,
}

impl Axes {
    /// Make the axes in `rect` with the values at its top and its bottom.
    pub fn new(rect: Rect, top: f32, bottom: f32) -> Self {
        Self {
            rect,
            room: rect,
            top,
            bottom,
        }
    }

    /// Set the area of the whole picture, if it has a space around the cycle.
    pub fn within(self, room: Rect) -> Self {
        Self { room, ..self }
    }

    /// The area in which the lines and the dots paint: a line and a dot at an edge of the cycle
    /// stay whole if there is a space.
    pub fn clip(self) -> Rect {
        self.rect.expand(DOT + 1.0).intersect(self.room)
    }

    /// Give the place of a value.
    pub fn y(self, value: f32) -> f32 {
        let part = (self.top - value) / (self.top - self.bottom);
        self.rect.top() + self.rect.height() * part
    }

    /// Give the value at a place.
    pub fn value(self, y: f32) -> f32 {
        let part = (y - self.rect.top()) / self.rect.height();
        self.top - (self.top - self.bottom) * part
    }

    /// Give the place of a part of the cycle.
    pub fn x(self, part: f32) -> f32 {
        self.rect.left() + self.rect.width() * part
    }

    /// Give the part of the cycle at a place.
    pub fn part(self, x: f32) -> f32 {
        (x - self.rect.left()) / self.rect.width()
    }
}

/// Take the room of a picture with a name for the accessibility tools.
pub fn area(ui: &mut Ui, size: Vec2, name: &'static str) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    (rect, response)
}

/// Paint the background of a picture in `rect` and a line for each value with its
/// text. An empty text is a line alone. The first line is the strong one.
pub fn paint_grid(ui: &Ui, rect: Rect, axes: Axes, lines: &[(f32, &str)]) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let faint = Stroke::new(1.0, line.color.gamma_multiply(0.5));
    let ink = visuals.text_color().gamma_multiply(0.8);
    for (n, (value, text)) in lines.iter().enumerate() {
        let y = axes.y(*value);
        painter.hline(axes.rect.x_range(), y, if n == 0 { line } else { faint });
        if !text.is_empty() {
            let at = pos2(rect.left() + 3.0, y);
            painter.text(at, Align2::LEFT_CENTER, *text, small_mono(ui.style()), ink);
        }
    }
}

/// An LFO of both sides on a picture.
pub struct Sides<'a> {
    /// The wave of the LFO.
    pub wave: &'a LfoWave,
    /// How far the right side runs ahead in cycles.
    pub ahead: f32,
    /// The movement of now, while the engine runs the device.
    pub now: Option<Movement>,
}

impl Sides<'_> {
    /// Paint the cycle of both sides and the dots of now. `scale` gives the value of
    /// the axis for an LFO value from -1 to 1.
    pub fn paint(&self, ui: &Ui, axes: Axes, scale: impl Fn(f32) -> f32) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(axes.clip());
        let accent = visuals.selection.stroke.color;
        let count = axes.rect.width().max(2.0) as usize;
        let paint = |offset: f32, stroke: Stroke| {
            let values = cycle(self.wave, offset, count).into_iter().enumerate();
            let points: Vec<Pos2> = values
                .map(|(n, lfo)| (axes.rect.left() + n as f32 + 0.5, axes.y(scale(lfo))))
                .map(|(x, y)| pos2(x, y))
                .collect();
            painter.add(Shape::line(points, stroke));
        };
        let is_random = self.wave.is_random();
        // The random shapes have the same value on both sides or an unknown one.
        if self.ahead.fract() != 0.0 && !is_random {
            paint(self.ahead, Stroke::new(1.0, accent.gamma_multiply(RIGHT)));
        }
        let part = if is_random { 0.5 } else { 1.0 };
        paint(0.0, Stroke::new(1.5, accent.gamma_multiply(part)));
        let Some(now) = self.now else {
            return;
        };
        for (lfo, part) in [(now.lfo[1], RIGHT), (now.lfo[0], 1.0)] {
            let y = axes.y(scale(lfo));
            if is_random {
                let color = visuals.strong_text_color().gamma_multiply(part);
                painter.hline(axes.rect.x_range(), y, Stroke::new(1.0, color));
            } else {
                paint_dot(ui, &painter, pos2(axes.x(now.phase), y), part);
            }
        }
    }
}

/// Paint a dot of now with a strength from 0 to 1.
pub fn paint_dot(ui: &Ui, painter: &Painter, at: Pos2, part: f32) {
    let color: Color32 = ui.visuals().strong_text_color().gamma_multiply(part);
    painter.circle_filled(at, DOT, color);
}

/// A handle that changes one value along one axis.
pub struct LfoHandle<'a> {
    /// The name for the accessibility tools.
    pub name: &'static str,
    /// The character in the box.
    pub text: &'static str,
    /// The parameter.
    pub index: usize,
    /// The place of the box.
    pub at: Pos2,
    /// Tells if the handle has no effect now.
    pub is_off: bool,
    /// What the value does, for the hint.
    pub help: &'static str,
    /// The direction of the drag.
    pub drag: Drag<'a>,
}

/// The direction of the drag of a handle, with the value at a place.
pub enum Drag<'a> {
    /// Left and right: the value at an `x`.
    Along(&'a dyn Fn(f32) -> f32),
    /// Up and down: the value at a `y`.
    Up(&'a dyn Fn(f32) -> f32),
}

/// Give the place of a handle at the bottom of a picture.
pub fn at_bottom(rect: Rect, x: f32) -> Pos2 {
    pos2(x, rect.bottom() - GRIP.y / 2.0)
}

/// Show the handles on the picture in `rect` and take their drags. The last one is on top.
pub fn handles(
    ui: &Ui,
    parts: &Parts<'_>,
    rect: Rect,
    list: &[LfoHandle<'_>],
    actions: &mut Vec<Action>,
    menu: impl Fn(&mut Ui, &mut Vec<Action>),
) {
    for handle in list {
        let cursor = match handle.drag {
            Drag::Along(_) => CursorIcon::ResizeHorizontal,
            Drag::Up(_) => CursorIcon::ResizeVertical,
        };
        let spot = Spot {
            name: handle.name,
            text: handle.text,
            at: handle.at,
            index: handle.index,
            is_off: handle.is_off,
            cursor,
        };
        let shown = parts.handle(ui, rect, &spot, handle.at, actions, &menu);
        if let Some(place) = shown.place {
            let value = match handle.drag {
                Drag::Along(value) => value(place.x),
                Drag::Up(value) => value(place.y),
            };
            actions.extend(parts.drag_to(ui, handle.index, value));
        }
        parts.explain(ui, rect, shown, &spot, handle.help);
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::LfoShape;

    use super::*;

    #[test]
    fn a_cycle_has_the_shape_and_the_phase() {
        let sine = LfoWave::Fixed(LfoShape::Sine);
        let values = cycle(&sine, 0.0, 100);
        assert!(values[0].abs() < 1e-3 && values[25] > 0.999 && values[75] < -0.999);
        let ahead = cycle(&sine, 0.25, 100);
        assert!(ahead[0] > 0.999);
        // The example of a random shape has a value for each of its cycles.
        let mut random = cycle(&LfoWave::Fixed(LfoShape::SampleHold), 0.0, 200);
        random.dedup();
        assert_eq!(random.len(), EXAMPLE);
    }

    #[test]
    fn the_axes_go_both_ways() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(200.0, 100.0));
        let axes = Axes::new(rect, 4.0, -1.0);
        assert_eq!(
            (axes.y(4.0), axes.y(-1.0), axes.x(0.5)),
            (20.0, 120.0, 110.0)
        );
        for value in [-1.0, 0.5, 3.0] {
            assert!((axes.value(axes.y(value)) - value).abs() < 1e-5);
            assert!((axes.part(axes.x(value)) - value).abs() < 1e-5);
        }
    }
}

//! A rotary knob for device parameters.
//!
//! The knob shows the parameter name above the dial and the value below it.
//! The arc fills from the left end, or from the top for a parameter with a
//! center (pan). A vertical drag turns the knob: up for more. The caller maps
//! the position from 0 to 1 to the parameter value, so a knob has the same
//! scale (linear or log) as any other control of the parameter.

use std::f32::consts::PI;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, FontFamily, FontId, Galley, Pos2, Rect, Response, Sense, Shape, Stroke,
    TextStyle, Ui, Vec2, vec2,
};

use sounder_dsp::ParamInfo;
use sounder_dsp::param::ON_MARK;

use crate::widgets::dim_color;

/// The size of one knob cell (name, dial and value) in points.
pub const KNOB_CELL: Vec2 = vec2(60.0, 64.0);

/// The vertical drag in points that moves a knob over its full range.
const DRAG_POINTS: f32 = 160.0;

/// The part of a normal drag that a fine drag (Shift) moves.
pub const FINE: f32 = 0.1;

/// The radius of the dial in points.
const RADIUS: f32 = 13.0;

/// The angle of the lowest position: down and to the left, in radians
/// (0 is to the right, the y axis goes down).
const START: f32 = 0.75 * PI;

/// The angle from the lowest to the highest position: three quarters of a turn.
const SWEEP: f32 = 1.5 * PI;

/// The look of a knob. All styles have the same cell, the same response and
/// the same dial center: only the paint differs. The rings of the
/// modulations ([`modulation_ring`]) fit all styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KnobStyle {
    /// An arc around the dial and a hand (the default).
    #[default]
    Ring,
    /// A filled hardware dial with a pointer line. The name is under the dial
    /// like a printed legend, the value is above it.
    Cap,
    /// A thin arc with a dot at the value and a large value text.
    Slim,
    /// A vertical level bar in place of the dial.
    Bar,
}

/// The text of a knob.
pub struct KnobText<'a> {
    /// The parameter name.
    pub name: &'a str,
    /// The value with its unit.
    pub value: &'a str,
    /// A short mark at the top right, for example `CC 74`, or empty.
    pub mark: &'a str,
}

/// Show a knob at `position` (0 to 1) in a cell of [`KNOB_CELL`]. Give the
/// response for the clicks and the drags.
///
/// `centered` fills the arc from the middle, for a parameter with a center
/// (for example pan). A disabled `ui` paints the knob gray.
pub fn knob(
    ui: &mut Ui,
    position: f32,
    text: &KnobText<'_>,
    centered: bool,
    style: &KnobStyle,
) -> Response {
    knob_scaled(ui, 1.0, position, text, centered, style)
}

/// Show a knob as [`knob`] does, in a cell of [`KNOB_CELL`] times `scale`.
pub fn knob_scaled(
    ui: &mut Ui,
    scale: f32,
    position: f32,
    text: &KnobText<'_>,
    centered: bool,
    style: &KnobStyle,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(KNOB_CELL * scale, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    // The name for screen readers and for the window tools of agents.
    response.widget_info(|| {
        egui::WidgetInfo::slider(enabled, f64::from(position.clamp(0.0, 1.0)), text.name)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals();
    let text_color = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    // A ring fills its arc with the selection fill, the thin styles take
    // the brighter selection line.
    let fill = match (enabled, style) {
        (false, _) => visuals.widgets.inactive.bg_fill,
        (true, KnobStyle::Ring) => visuals.selection.bg_fill,
        (true, _) => visuals.selection.stroke.color,
    };
    let painter = ui.painter_at(rect);
    let geometry = Geometry::of(rect);
    let (center, radius) = (geometry.center, geometry.radius);
    let position = position.clamp(0.0, 1.0);
    let from = if centered { 0.5 } else { 0.0 };
    let (low, high) = if position < from {
        (position, from)
    } else {
        (from, position)
    };

    // The name above the dial, or under it for a cap (a printed legend).
    let sizes = TextSizes::of(ui, geometry.scale);
    let name_font = sizes.fit(ui, text.name, FontFamily::Proportional, rect.width());
    let name = fitted(ui, text.name, name_font, rect.width(), text_color);
    let value_sizes = match style {
        KnobStyle::Slim => sizes.plus(1.0),
        KnobStyle::Cap => sizes.plus(-1.0),
        _ => sizes,
    };
    // Monospace digits: the value text does not jump while the knob turns.
    let value_font = value_sizes.fit(ui, text.value, FontFamily::Monospace, rect.width());
    let value = fitted(ui, text.value, value_font, rect.width(), text_color);
    let (top, bottom) = match style {
        KnobStyle::Cap => (value, name),
        _ => (name, value),
    };
    painter.galley(
        Pos2::new(rect.center().x - top.size().x / 2.0, rect.top()),
        top,
        text_color,
    );
    painter.galley(
        Pos2::new(
            rect.center().x - bottom.size().x / 2.0,
            rect.bottom() - bottom.size().y,
        ),
        bottom,
        text_color,
    );

    let dial = Dial {
        geometry: &geometry,
        position,
        range: (low, high),
        fill,
        text_color,
    };
    dial.paint(&painter, visuals, style);
    if response.hovered() || response.dragged() {
        painter.circle_stroke(
            center,
            radius + 3.0,
            Stroke::new(1.0, visuals.widgets.hovered.fg_stroke.color),
        );
    }
    if !text.mark.is_empty() {
        painter.text(
            rect.right_top() + vec2(0.0, 12.0 * geometry.scale + sizes.wish - sizes.least),
            Align2::RIGHT_TOP,
            text.mark,
            TextStyle::Small.resolve(ui.style()),
            visuals.warn_fg_color,
        );
    }
    response
}

/// The dial of a knob: its place, its value and its colors.
struct Dial<'a> {
    geometry: &'a Geometry,
    /// The position from 0 to 1.
    position: f32,
    /// The range of the filled part, from 0 to 1.
    range: (f32, f32),
    fill: Color32,
    text_color: Color32,
}

impl Dial<'_> {
    /// Paint the dial in the look of `style`.
    fn paint(&self, painter: &egui::Painter, visuals: &egui::Visuals, style: &KnobStyle) {
        let Self {
            geometry,
            position,
            range: (low, high),
            fill,
            text_color,
        } = *self;
        let (center, radius) = (geometry.center, geometry.radius);
        let track = visuals.widgets.inactive.bg_fill;
        let width = 3.0 * geometry.scale;
        let pointer = Vec2::angled(angle(position));
        match style {
            KnobStyle::Ring => {
                painter.add(arc(
                    center,
                    radius,
                    START,
                    START + SWEEP,
                    Stroke::new(width, track),
                ));
                painter.add(arc(
                    center,
                    radius,
                    angle(low),
                    angle(high),
                    Stroke::new(width, fill),
                ));
                painter.line_segment(
                    [center + pointer * 4.0, center + pointer * (radius - 2.0)],
                    Stroke::new(2.0, text_color),
                );
            }
            KnobStyle::Cap => {
                painter.add(arc(
                    center,
                    radius,
                    angle(low),
                    angle(high),
                    Stroke::new(2.0, fill),
                ));
                painter.circle(
                    center,
                    radius - 3.0,
                    visuals.widgets.inactive.weak_bg_fill,
                    Stroke::new(1.0, visuals.widgets.noninteractive.fg_stroke.color),
                );
                painter.line_segment(
                    [center + pointer * 2.0, center + pointer * (radius - 3.0)],
                    Stroke::new(2.0, text_color),
                );
            }
            KnobStyle::Slim => {
                painter.add(arc(
                    center,
                    radius,
                    START,
                    START + SWEEP,
                    Stroke::new(1.0, track),
                ));
                painter.add(arc(
                    center,
                    radius,
                    angle(low),
                    angle(high),
                    Stroke::new(2.0, fill),
                ));
                painter.circle_filled(center + pointer * radius, 2.5, text_color);
            }
            KnobStyle::Bar => {
                let bar = Rect::from_center_size(center, vec2(10.0 * geometry.scale, 2.0 * radius));
                painter.rect_filled(bar, 2.0, track);
                let y = |p: f32| bar.bottom() - bar.height() * p;
                let level = Rect::from_x_y_ranges(bar.x_range(), y(high)..=y(low));
                painter.rect_filled(level, 2.0, fill);
                painter.hline(bar.x_range(), y(position), Stroke::new(2.0, text_color));
            }
        }
    }
}

/// The dial of a knob cell: its center, its radius and the scale of the cell.
struct Geometry {
    center: Pos2,
    radius: f32,
    scale: f32,
}

impl Geometry {
    /// Give the dial of the knob cell `rect` (a cell of [`KNOB_CELL`] times a scale).
    fn of(rect: Rect) -> Self {
        let scale = rect.height() / KNOB_CELL.y;
        Self {
            center: Pos2::new(rect.center().x, rect.top() + (14.0 + RADIUS + 2.0) * scale),
            radius: RADIUS * scale,
            scale,
        }
    }

    /// Give the radius of modulation ring `ring` (from 0).
    fn ring_radius(&self, ring: usize) -> f32 {
        let (first, step) = RING_STEPS;
        self.radius + first + step * ring as f32
    }
}

/// The least way between two ticks along the arc in points.
const TICK_ROOM: f32 = 5.0;

/// The distances of the ends of a tick from the dial in points: between the arc and the
/// first modulation ring.
const TICK: (f32, f32) = (2.0, 3.5);

/// Paint the marks of a knob in `rect` with its value at `position` (0 to 1): a quiet tick
/// for each one, and a bright one under the value. Without room for all of them only the
/// strong mark has a tick.
pub fn ticks(ui: &Ui, rect: Rect, position: f32, info: &ParamInfo, style: &KnobStyle) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let dial = Geometry::of(rect);
    let marks = info.marks();
    let places = (marks.iter()).map(|mark| (info.to_normalized(mark.value), mark.strong));
    let places: Vec<(f32, bool)> = places.collect();
    let length = match style {
        KnobStyle::Bar => 2.0 * dial.radius,
        _ => SWEEP * dial.radius,
    };
    let is_near = |pair: &[(f32, bool)]| (pair[1].0 - pair[0].0) * length < TICK_ROOM;
    let has_room = !places.windows(2).any(is_near);
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    for (at, strong) in places {
        if !strong && !has_room {
            continue;
        }
        let stroke = if (at - position).abs() <= ON_MARK {
            Stroke::new(2.0, visuals.strong_text_color())
        } else {
            Stroke::new(if strong { 1.5 } else { 1.0 }, dim_color(visuals))
        };
        if *style == KnobStyle::Bar {
            let y = dial.center.y + dial.radius * (1.0 - 2.0 * at);
            let edge = dial.center.x + 5.0 * dial.scale;
            painter.hline(edge + 1.0..=edge + 1.0 + TICK.0, y, stroke);
        } else {
            let way = Vec2::angled(angle(at));
            let ends = [TICK.0, TICK.1].map(|far| dial.center + way * (dial.radius + far));
            painter.line_segment(ends, stroke);
        }
    }
}

/// The width of a modulation ring in points.
pub const RING_WIDTH: f32 = 2.0;

/// The width in points of the rings of a knob under the pointer.
pub const RING_WIDTH_HOVER: f32 = 3.0;

/// The distance of the first ring from the dial, and of each more ring, in points.
const RING_STEPS: (f32, f32) = (4.0, 2.5);

/// The distances from the dial, in points, between which a click is on a ring.
const RING_BAND: std::ops::RangeInclusive<f32> = 2.5..=12.0;

/// Paint the modulation range of a knob in `rect` (the rectangle of the
/// [`knob`] response): an arc outside the dial from `position` to `position +
/// amount`, `width` points wide in the color of the source. Each ring of the
/// same knob goes `ring` steps further out (from 0).
pub fn modulation_ring(
    ui: &Ui,
    rect: egui::Rect,
    (position, amount): (f32, f32),
    color: Color32,
    ring: usize,
    width: f32,
) {
    let dial = Geometry::of(rect);
    let from = position.clamp(0.0, 1.0);
    let to = (position + amount).clamp(0.0, 1.0);
    ui.painter_at(rect).add(arc(
        dial.center,
        dial.ring_radius(ring),
        angle(from),
        angle(to),
        Stroke::new(width, color),
    ));
}

/// Paint the modulated value of a knob in `rect`: a dot on modulation ring
/// `ring` (see [`modulation_ring`]) at `position` (0 to 1), with an edge in the
/// color of the source.
pub fn modulation_dot(ui: &Ui, rect: egui::Rect, position: f32, color: Color32, ring: usize) {
    let dial = Geometry::of(rect);
    let point = dial.center + Vec2::angled(angle(position)) * dial.ring_radius(ring);
    // The fill of the text color: a dot in the color of the ring does not show on it.
    let fill = ui.visuals().strong_text_color();
    ui.painter_at(rect)
        .circle(point, 3.0, fill, Stroke::new(1.0, color));
}

/// Give the ring under `pos` of a knob in `rect` with `rings` modulation
/// rings, or `None` for a place inside the dial, on the texts or outside
/// the band of the rings.
pub fn ring_at(rect: Rect, pos: Pos2, rings: usize) -> Option<usize> {
    let dial = Geometry::of(rect);
    let to = pos - dial.center;
    let distance = to.length() - dial.radius;
    // The gap at the bottom of the dial and the two text rows have no ring.
    let turned = (to.angle() - START).rem_euclid(2.0 * PI);
    let texts = 12.0 * dial.scale;
    let on_text = pos.y < rect.top() + texts || pos.y > rect.bottom() - texts;
    if rings == 0 || !RING_BAND.contains(&distance) || turned > SWEEP || on_text {
        return None;
    }
    let (first, step) = RING_STEPS;
    let ring = ((distance - first) / step).round().max(0.0) as usize;
    Some(ring.min(rings - 1))
}

/// Give the row of the value text of a knob in `rect` with the look `style`.
pub fn value_row(rect: Rect, style: &KnobStyle) -> Rect {
    let height = 14.0 * Geometry::of(rect).scale;
    match style {
        KnobStyle::Cap => rect.with_max_y(rect.top() + height),
        _ => rect.with_min_y(rect.bottom() - height),
    }
}

/// Give the change of the position (0 to 1) from the drag of this frame.
/// `fine` moves at [`FINE`] of the normal speed.
pub fn drag_delta(response: &Response, fine: bool) -> f32 {
    position_delta(response.drag_delta().y, fine)
}

/// Give the change of the position (0 to 1) for a movement of `down` points
/// (see [`drag_delta`]).
pub fn position_delta(down: f32, fine: bool) -> f32 {
    let speed = if fine { FINE } else { 1.0 };
    -down / DRAG_POINTS * speed
}

/// Give the angle of the hand for a position from 0 to 1.
fn angle(position: f32) -> f32 {
    START + SWEEP * position.clamp(0.0, 1.0)
}

/// Make an arc from angle `from` to angle `to` as a line.
fn arc(center: Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) -> Shape {
    // About one point for each 6 degrees: smooth at this size.
    let count = (((to - from).abs() / (PI / 30.0)).ceil() as usize).max(1);
    let points = (0..=count)
        .map(|n| center + Vec2::angled(from + (to - from) * n as f32 / count as f32) * radius)
        .collect();
    Shape::line(points, stroke)
}

/// The font sizes of the texts of a knob cell in points.
#[derive(Debug, Clone, Copy)]
struct TextSizes {
    /// The size at the default text size of the window. A smaller text is not readable.
    least: f32,
    /// The size at the text size of the window, as far as the cell has room over the dial.
    wish: f32,
}

impl TextSizes {
    /// Give the sizes for a cell of `scale`: 11 points at the default text size.
    fn of(ui: &Ui, scale: f32) -> Self {
        // The `Small` text style has 9 points at the default text size.
        let small = TextStyle::Small.resolve(ui.style()).size;
        let least = (11.0 * scale).max(9.0);
        let wish = ((small + 2.0) * scale).max(small);
        Self {
            least,
            wish: wish.min(LARGEST * scale).max(least),
        }
    }

    /// Give the sizes `points` larger.
    fn plus(self, points: f32) -> Self {
        Self {
            least: self.least + points,
            wish: self.wish + points,
        }
    }

    /// Give the font at which `text` fits into `width` points: the wished size, else a
    /// smaller one. A text that is too long at the least size gets the least size.
    fn fit(self, ui: &Ui, text: &str, family: FontFamily, width: f32) -> FontId {
        let mut font = FontId::new(self.wish, family);
        while font.size > self.least {
            let galley =
                ui.painter()
                    .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
            if galley.size().x <= width {
                break;
            }
            font.size = (font.size - FIT_STEP).max(self.least);
        }
        font
    }
}

/// The largest font size of a name in a cell of scale 1: its row ends at the dial.
const LARGEST: f32 = 13.3;

/// The difference between two font sizes that [`TextSizes::fit`] tries in points.
const FIT_STEP: f32 = 0.5;

/// Give the font of the name over a control in a cell of `width` points, the same as the
/// name of a knob: it follows the text size of the window as far as `name` fits.
pub fn name_font(ui: &Ui, name: &str, width: f32) -> FontId {
    TextSizes::of(ui, 1.0).fit(ui, name, FontFamily::Proportional, width)
}

/// Lay out one line of text that is cut with `…` at `width`.
fn fitted(ui: &Ui, text: &str, font: FontId, width: f32, color: Color32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_turns_three_quarters_from_down_left() {
        assert!((angle(0.0) - 0.75 * PI).abs() < 1e-6);
        assert!((angle(1.0) - 2.25 * PI).abs() < 1e-6);
        // The middle points straight up (the y axis goes down).
        let up = Vec2::angled(angle(0.5));
        assert!(up.x.abs() < 1e-5 && (up.y + 1.0).abs() < 1e-5);
        assert_eq!(angle(2.0), angle(1.0));
    }

    /// Call `check` in a frame whose texts are `extra` points larger.
    fn with_text(extra: f32, check: impl FnMut(&mut Ui)) {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| {
            for font in style.text_styles.values_mut() {
                font.size += extra;
            }
        });
        let mut output = ctx.run_ui(egui::RawInput::default(), check);
        output.textures_delta.clear();
    }

    #[test]
    fn the_sizes_follow_the_text_size_as_far_as_they_fit() {
        let sizes = |ui: &Ui, scale| {
            let sizes = TextSizes::of(ui, scale);
            (sizes.least, sizes.wish)
        };
        with_text(0.0, |ui| {
            for scale in [0.55, 0.9, 1.0, 1.15] {
                let size = f32::max(11.0 * scale, 9.0);
                assert_eq!(sizes(ui, scale), (size, size));
            }
            assert_eq!(name_font(ui, "Cutoff", 60.0).size, 11.0);
        });
        with_text(1.5, |ui| {
            assert_eq!(sizes(ui, 1.0), (11.0, 12.5));
            assert_eq!(sizes(ui, 0.55), (9.0, 9.0), "no room over the dial");
            assert_eq!(name_font(ui, "Cutoff", 60.0).size, 12.5);
            assert_eq!(name_font(ui, "A name that never fits", 60.0).size, 11.0);
        });
    }

    #[test]
    fn a_ring_is_hit_outside_the_dial_only() {
        let rect = Rect::from_min_size(Pos2::ZERO, KNOB_CELL);
        let dial = Geometry::of(rect);
        let right = |distance: f32| dial.center + vec2(dial.radius + distance, 0.0);
        assert_eq!(ring_at(rect, right(4.0), 2), Some(0));
        assert_eq!(ring_at(rect, right(7.0), 2), Some(1));
        assert_eq!(ring_at(rect, right(11.0), 2), Some(1), "the outermost ring");
        assert_eq!(ring_at(rect, dial.center, 2), None, "the dial");
        assert_eq!(ring_at(rect, right(4.0), 0), None, "no rings");
        let value = Pos2::new(rect.center().x, rect.bottom() - 4.0);
        assert_eq!(ring_at(rect, value, 2), None, "the value text");
        assert!(value_row(rect, &KnobStyle::Ring).contains(value));
    }
}

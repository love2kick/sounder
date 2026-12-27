//! The common parts of the panels with pictures of the time and of the
//! frequency: the handles, their texts, the line between two bands, the live
//! bars and the keys.

use eframe::egui::{
    self, Color32, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    pos2, vec2,
};
use sounder_engine::DeviceId;
use sounder_ui::graphs::{FrequencyAxes, MAX_HZ, MIN_HZ};
use sounder_ui::handle::{self, GRIP, Grip, Tag};

use super::theme::Palette;
use super::{label_font, label_mono};
use crate::controller::Controller;

/// The space around a handle that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The width of a live bar in points.
pub const BAR: f32 = 4.0;

/// The height of the bar of a range of frequencies in points, and the space over it.
pub const RANGE_BAR: (f32, f32) = (4.0, 2.0);

/// The part of a frequency under which a movement does not show.
const STILL: f32 = 0.003;

/// The space between two points of the curve of now in points.
const NOW_STEP: f32 = 2.0;

/// A handle on a picture.
pub struct Spot {
    /// The name for the accessibility tools.
    pub name: &'static str,
    /// The character in the box.
    pub text: &'static str,
    /// The place of the box, which stays in the picture.
    pub at: Pos2,
    /// The parameter that a double-click sets to its default.
    pub index: usize,
    /// Tells if the handle has no effect now: it is weak.
    pub is_off: bool,
    /// The pointer over the handle.
    pub cursor: CursorIcon,
}

/// The state of a handle in this frame.
pub struct Shown {
    /// The input of the handle.
    pub response: Response,
    /// The place of the box.
    pub grip: Rect,
    /// Tells if the pointer has the handle.
    pub hot: bool,
    /// The new place of a dragged handle.
    pub place: Option<Pos2>,
}

/// Show a handle in `room` and take its drag from `place`. `position` gives the
/// value from 0 to 1 for the accessibility tools.
pub fn handle(
    ui: &Ui,
    room: Rect,
    id: Id,
    spot: &Spot,
    place: Pos2,
    position: impl Fn() -> f32,
) -> Shown {
    let at = room.shrink2(GRIP / 2.0).clamp(spot.at);
    let grip = Rect::from_center_size(at, GRIP);
    let response = ui.interact(grip.expand(REACH), id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(position()), spot.name));
    let moves = response.dragged() && !response.double_clicked();
    let moved = moves.then(|| handle::drag_place(ui, &response, place));
    let hot = response.hovered() || response.dragged();
    let look = Grip {
        filled: hot,
        off: spot.is_off,
        edge: Palette::of_ui(ui)
            .line_width
            .max(if hot { 2.0 } else { 1.0 }),
    };
    let painter = ui.painter_at(room);
    handle::grip(ui, &painter, grip, spot.text, label_font(ui.style()), look);
    Shown {
        response: response.on_hover_and_drag_cursor(spot.cursor),
        grip,
        hot,
        place: moved.flatten(),
    }
}

/// The place of the handle of a filter on a picture of the frequencies: the cutoff from left to
/// right, the resonance from bottom to top.
pub struct FilterSpot;

impl FilterSpot {
    /// The places of the resonance 0 and 1 as parts of the height.
    const SPAN: (f32, f32) = (0.12, 0.88);

    /// Give the place for a cutoff in Hz and a resonance from 0 to 1.
    pub fn place(axes: &FrequencyAxes, (cutoff, resonance): (f32, f32)) -> Pos2 {
        let part = Self::SPAN.0 + (Self::SPAN.1 - Self::SPAN.0) * resonance;
        pos2(
            axes.x(cutoff),
            axes.rect.bottom() - axes.rect.height() * part,
        )
    }

    /// Give the cutoff and the resonance at `place`, without the limits of the resonance. A drag
    /// along one axis keeps the other one of the `values` to the last digit.
    pub fn values(axes: &FrequencyAxes, values: (f32, f32), place: Pos2) -> (f32, f32) {
        let at = Self::place(axes, values);
        let cutoff = if (place.x - at.x).abs() < 0.01 {
            values.0
        } else {
            axes.hz(place.x)
        };
        let resonance = if (place.y - at.y).abs() < 0.01 {
            values.1
        } else {
            let part = (axes.rect.bottom() - place.y) / axes.rect.height();
            (part - Self::SPAN.0) / (Self::SPAN.1 - Self::SPAN.0)
        };
        (cutoff, resonance)
    }
}

/// Paint a thin curve for each side of a filter that moves: the left one is stronger. `now`
/// has the frequency of each side, `still` the one without a movement, and
/// `db` gives the gain for a frequency of the filter at a frequency of the picture. A side that is
/// at its still place has no curve.
pub fn paint_now(
    ui: &Ui,
    axes: &FrequencyAxes,
    now: [f32; 2],
    still: f32,
    db: impl Fn(f32, f32) -> f32,
) {
    let is_far = |a: f32, b: f32| (a / b - 1.0).abs() > STILL;
    let [left, right] = now;
    let strong = ui.visuals().strong_text_color();
    let rect = axes.rect;
    let count = (rect.width() / NOW_STEP) as usize;
    for (at, part, is_shown) in [
        (right, 0.35, is_far(right, left)),
        (left, 0.7, is_far(left, still) || is_far(right, left)),
    ] {
        if is_shown && at > 0.0 {
            let line = (0..=count)
                .map(|n| rect.left() + n as f32 * NOW_STEP)
                .map(|x| pos2(x, axes.y(db(at, axes.hz(x)))));
            let stroke = Stroke::new(1.0, strong.gamma_multiply(part));
            ui.painter_at(rect).add(Shape::line(line.collect(), stroke));
        }
    }
}

/// Paint a bar from one frequency to another one, `foot` points over the bottom: how far
/// something moves a filter.
pub fn paint_range(ui: &Ui, axes: &FrequencyAxes, foot: f32, [from, to]: [f32; 2], color: Color32) {
    if from == to {
        return;
    }
    let x = |hz: f32| axes.x(hz.clamp(MIN_HZ, MAX_HZ));
    let bottom = axes.rect.bottom() - 1.0 - foot;
    let bar = Rect::from_min_max(pos2(x(from), bottom - RANGE_BAR.0), pos2(x(to), bottom));
    let painter = ui.painter_at(axes.rect);
    painter.rect_filled(bar, 1.0, color.gamma_multiply(0.7));
}

/// The state of a line between two bands in this frame.
pub struct SplitLine {
    /// The input of the line.
    pub response: Response,
    /// The place of its handle.
    pub grip: Rect,
    /// Tells if the pointer has the line.
    pub hot: bool,
    /// The new frequency of a dragged line in Hz, without the limits of the value.
    pub hz: Option<f32>,
}

/// Show the line between two bands at `hz` with its handle at the top, and
/// take its drag. `name` and `position` (from 0 to 1) are for the accessibility tools.
pub fn split_line(
    ui: &Ui,
    axes: &FrequencyAxes,
    id: Id,
    hz: f32,
    name: impl Fn() -> String,
    position: impl Fn() -> f32,
) -> SplitLine {
    let (rect, x) = (axes.rect, axes.x(hz));
    let top = pos2(x, rect.top() + GRIP.y / 2.0);
    let line = Rect::from_x_y_ranges(x - 3.0 - REACH..=x + 3.0 + REACH, rect.y_range());
    let response = ui.interact(line, id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(position()), name()));
    let moves = response.dragged() && !response.double_clicked();
    let place = moves.then(|| handle::drag_place(ui, &response, top));
    let hot = response.hovered() || response.dragged();
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    let color = if hot {
        visuals.selection.stroke.color
    } else {
        visuals.text_color()
    };
    let edge = Palette::of_ui(ui).line_width.max(1.0);
    painter.vline(x, rect.y_range(), Stroke::new(edge, color));
    // The handle: an arrow to each side.
    let grip = Rect::from_center_size(top, GRIP);
    let look = Grip {
        filled: hot,
        off: false,
        edge,
    };
    handle::grip(ui, &painter, grip, "", label_font(ui.style()), look);
    let ink = if hot {
        visuals.panel_fill
    } else {
        visuals.text_color()
    };
    for side in [-1.0, 1.0] {
        let at = |dx: f32, dy: f32| top + vec2(side * dx, dy);
        let arrow = vec![at(4.5, 0.0), at(1.5, -3.0), at(1.5, 3.0)];
        painter.add(Shape::convex_polygon(arrow, ink, Stroke::NONE));
    }
    SplitLine {
        response: response.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal),
        grip,
        hot,
        hz: place.flatten().map(|at| axes.hz(at.x)),
    }
}

/// Show a text over a handle, or under it near the top of the picture.
pub fn tag(ui: &Ui, room: Rect, grip: Rect, text: String) {
    let tag = Tag::new(ui, text, label_mono(ui.style()));
    let size = tag.size();
    let above = grip.top() - 5.0 - size.y;
    let y = if above >= room.top() {
        above
    } else {
        grip.bottom() + 5.0
    };
    let at = pos2(grip.center().x - size.x / 2.0, y);
    tag.paint(ui, &ui.painter_at(room), room, at);
}

/// Paint the live bars of a device: the level of the wet sound at the left edge of
/// `rect` and the ducking at the right edge. `y` gives the place of a level in dB.
pub fn live_bars(
    ui: &Ui,
    controller: &Controller,
    id: DeviceId,
    rect: Rect,
    y: impl Fn(f32) -> f32,
) {
    let status = controller.device_status(id);
    let Some(status) = status.filter(|status| status.display.is_finite()) else {
        return;
    };
    let painter = ui.painter_at(rect);
    let bar = |x: f32, from: f32, to: f32, color: Color32| {
        let bar = Rect::from_min_max(pos2(x, from), pos2(x + BAR, to));
        painter.rect_filled(bar, 0.0, color);
    };
    let accent = ui.visuals().selection.stroke.color;
    bar(rect.left(), y(status.display), rect.bottom(), accent);
    let warning = Palette::of_ui(ui).warning;
    bar(rect.right() - BAR, rect.top(), y(status.reduction), warning);
}

/// The keys of a panel in this frame.
pub struct Keys {
    /// Tells if the user pressed Enter.
    pub enter: bool,
    /// The steps of Left and Right, of Up and Down, and of Page Up and Page Down.
    pub steps: [f32; 3],
    /// Tells if Shift is down: fine steps.
    pub fine: bool,
}

/// Take the keys of a panel from the input.
pub fn keys(ui: &Ui) -> Keys {
    ui.input_mut(|input| {
        let mut count = |key| input.count_and_consume_key(Modifiers::NONE, key) as f32;
        Keys {
            enter: count(Key::Enter) > 0.0,
            steps: [
                count(Key::ArrowRight) - count(Key::ArrowLeft),
                count(Key::ArrowUp) - count(Key::ArrowDown),
                count(Key::PageUp) - count(Key::PageDown),
            ],
            fine: input.modifiers.shift,
        }
    })
}

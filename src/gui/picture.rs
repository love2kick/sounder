//! The common parts of the panels with pictures of the time and of the
//! frequency (reverb, delay): the handles, their texts, the live bars and the keys.

use eframe::egui::{
    self, Color32, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, pos2,
};
use sounder_engine::DeviceId;
use sounder_ui::handle::{self, GRIP, Grip, Tag};

use super::theme::Palette;
use super::{label_font, label_mono};
use crate::controller::Controller;

/// The space around a handle that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The width of a live bar in points.
pub const BAR: f32 = 4.0;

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

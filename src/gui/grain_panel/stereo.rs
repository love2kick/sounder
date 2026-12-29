//! The picture of the sides: the pan from left to right and the level from bottom to top, with a
//! line for each repeat and a dot for each grain that plays.

use eframe::egui::{Align2, CursorIcon, Rect, Stroke, Ui, Vec2, pos2, vec2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::grain_delay::{FEEDBACK, MIX, SPREAD};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::delay_panel::MIX_PER_DRAG;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, DOT};
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;

/// The top and the bottom of the picture in dB. Eight grains can be a little over 0 dB.
const RANGE_DB: (f32, f32) = (4.0, -50.0);

/// The levels with a line and a number.
const LINES: [(f32, &str); 5] = [
    (0.0, "0"),
    (-12.0, "-12"),
    (-24.0, "-24"),
    (-36.0, "-36"),
    (-48.0, ""),
];

/// The space at the left and at the right side of the pans in points.
const MARGIN: f32 = 24.0;

/// The least half of the width of the line of a repeat in points.
const LINE: f32 = 4.0;

/// The quietest first repeat that the handle of the feedback counts from in dB: without the
/// sound of the grains it still moves.
const LEAST_DB: f32 = -20.0;

/// Give the x position of a pan.
fn x(axes: Axes, pan: f32) -> f32 {
    axes.x((pan + 1.0) / 2.0)
}

impl Panel<'_> {
    /// Show the pan and the level, with the handles "M" (mix and spread) and "F" (feedback).
    pub(super) fn stereo_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Grain stereo picture");
        self.turn_feedback(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The place between the sides and the level. Lines: the repeats, as wide as the grains \
             go. The top line is the first repeat. Dots: the grains that play now.\nWheel: \
             feedback. Right-click for the menu.",
        );
        let pans = rect.shrink2(vec2(MARGIN, 0.0));
        let axes = Axes::new(pans, RANGE_DB.0, RANGE_DB.1).within(rect);
        if ui.is_rect_visible(rect) {
            self.paint_stereo(ui, rect, axes);
        }
        self.feedback_handle(ui, rect, axes, actions);
        self.mix_handle(ui, rect, axes, actions);
    }

    fn paint_stereo(&self, ui: &Ui, rect: Rect, axes: Axes) {
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let ink = visuals.text_color().gamma_multiply(0.8);
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let centre = Stroke::new(1.0, line.gamma_multiply(0.5));
        painter.vline(x(axes, 0.0), rect.y_range(), centre);
        for (name, pan) in [("L", -1.0), ("R", 1.0)] {
            let at = pos2(x(axes, pan), rect.bottom() - 2.0);
            let font = small_mono(ui.style());
            painter.text(at, Align2::CENTER_BOTTOM, name, font, ink);
        }
        let spread = self.response.spread();
        for repeat in self.response.repeats() {
            let y = axes.y(gain_to_db(repeat.gain));
            let ends = x(axes, -spread) - LINE..=x(axes, spread) + LINE;
            let part = if repeat.number == 1 { 1.0 } else { 0.5 };
            painter.hline(ends, y, Stroke::new(2.0, accent.gamma_multiply(part)));
        }
        let first = self.response.gain(1);
        for grain in self.grains() {
            let level = gain_to_db(first * grain.level());
            if level > RANGE_DB.1 {
                let at = pos2(x(axes, grain.pan), axes.y(level));
                painter.circle_filled(at, DOT, accent);
            }
        }
    }

    /// Show the handle at the right end of the first repeat: up and down moves the mix, left and
    /// right the spread.
    fn mix_handle(&self, ui: &Ui, rect: Rect, axes: Axes, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let (mix, spread) = (parts.values[MIX], parts.values[SPREAD]);
        let y = axes.y(gain_to_db(self.response.gain(1)).max(RANGE_DB.1));
        let end = x(axes, spread);
        let spot = Spot {
            name: "Mix handle",
            text: "M",
            at: pos2(end + LINE + GRIP.x / 2.0, y),
            index: MIX,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        // The mix has its own scale (see [`MIX_PER_DRAG`]).
        let place = pos2(end, -mix / MIX_PER_DRAG);
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let both = [MIX, SPREAD];
        let shown = parts.handle_of(ui, rect, &spot, (place, &both), actions, menu);
        if let Some(to) = shown.place {
            let mut changes = Vec::new();
            if (to.y - place.y).abs() > 0.01 {
                changes.push((MIX, parts.settle(ui, MIX, -to.y * MIX_PER_DRAG)));
            }
            if (to.x - place.x).abs() > 0.01 {
                let pan = 2.0 * axes.part(to.x) - 1.0;
                changes.push((SPREAD, parts.settle(ui, SPREAD, pan)));
            }
            if !changes.is_empty() {
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        self.turn_feedback(ui, &shown.response, actions);
        let text = format!("Mix {} · spread {}", parts.text(MIX), parts.text(SPREAD));
        if shown.hot {
            picture::tag(ui, rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "{text}\nDrag up and down for the mix, right for a wider random pan of the grains. \
                 Shift: fine steps. Wheel: feedback. Double-click: the default values."
            )
        });
    }

    /// Show the handle at the left end of the second repeat: up and down moves the feedback.
    fn feedback_handle(&self, ui: &Ui, rect: Rect, axes: Axes, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let first = gain_to_db(self.response.gain(1)).max(LEAST_DB);
        let second = (first + gain_to_db(parts.values[FEEDBACK])).max(RANGE_DB.1);
        let end = x(axes, -self.response.spread());
        let spot = Spot {
            name: "Feedback handle",
            text: "F",
            at: pos2(end - LINE - GRIP.x / 2.0, axes.y(second)),
            index: FEEDBACK,
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle(ui, rect, &spot, spot.at, actions, menu);
        if let Some(to) = shown.place {
            let level = axes.value(to.y);
            // The bottom of the picture is no repeat.
            let value = if level <= RANGE_DB.1 {
                0.0
            } else {
                db_to_gain(level - first)
            };
            actions.extend(parts.drag_to(ui, FEEDBACK, value));
        }
        self.turn_feedback(ui, &shown.response, actions);
        let help = "the level of each next repeat. Wheel: the same";
        parts.explain(ui, rect, shown, &spot, help);
    }
}

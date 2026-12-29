//! The picture of the repeats over the time, with its handles.

use eframe::egui::{self, CursorIcon, Rect, Ui, Vec2, pos2};
use sounder_core::level::db_to_gain;
use sounder_dsp::effects::echo::{self, Repeat};
use sounder_ui::graphs::TimeAxes;
use sounder_ui::handle::GRIP;

use super::note::Note;
use super::{FLOOR_DB, FROZEN, Panel, percent};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::time_grid::{self, Lanes};

/// The level in dB of the last repeat on the time axis.
const LAST_DB: f32 = -48.0;

/// The Mix for one point of a drag. The bars have a dB scale: there the
/// range from 30 % to 100 % is only a few points high.
pub const MIX_PER_DRAG: f32 = 0.01;

/// The factors of the right side at which the handle "R" stops.
const RATIOS: [f32; 7] = [0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0];

impl Panel<'_> {
    /// Give the time axis in seconds: the time to the last loud repeat.
    fn span(&self, ui: &Ui) -> f32 {
        let limit = db_to_gain(LAST_DB);
        let is_loud = |repeat: &&Repeat| repeat.gains.iter().any(|gain| *gain > limit);
        let last = self
            .repeats
            .iter()
            .rfind(is_loud)
            .map_or(0.0, |r| r.seconds);
        let [left, right] = self.response.times();
        // The handles of the shorter side stay apart.
        let span = (1.05 * last)
            .min(16.0 * left.min(right))
            .max(4.0 * left.max(right));
        time_grid::held_span(ui, self.parts.part_id("span"), span)
    }

    /// Show the repeats over the time, with the handles "T" (time and mix),
    /// "R" (time of the right side) and "F" (feedback).
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let seconds = self.span(ui);
        let bpm = self.note().map(|_| self.bpm);
        let (response, axes) = time_grid::show(ui, size, seconds, bpm);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Delay time picture")
        });
        let lanes = Lanes {
            rect: axes.rect,
            top_db: 0.0,
            floor_db: FLOOR_DB,
        };
        if ui.is_rect_visible(axes.rect) {
            self.paint_time(ui, &axes, lanes);
        }
        self.turn_feedback(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let bar = (response.hover_pos()).and_then(|at| self.repeat_at(&axes, at));
        response.hint_with(|| {
            bar.unwrap_or_else(|| {
                "The repeats of a short sound: the left side over the line, the right side under \
                 it. A long bar is loud, a weak bar is dull. Left edge: the wet level now. Right \
                 edge: the ducking now.\nWheel: feedback. Right-click for the menu."
                    .to_owned()
            })
        });
        let mut tags = Vec::new();
        self.right_handle(ui, &axes, &mut tags, actions);
        self.feedback_handle(ui, &axes, lanes, &mut tags, actions);
        self.time_handle(ui, &axes, lanes, &mut tags, actions);
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Show the handle at the first repeat: left and right moves the time,
    /// up and down the mix.
    fn time_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        lanes: Lanes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let mix = self.parts.values[echo::MIX];
        let time = self.response.times()[0];
        let at = pos2(axes.x(time), lanes.y(0, mix));
        let spot = Spot {
            name: "Time handle",
            text: "T",
            at,
            index: echo::TIME,
            is_off: self.is_on(echo::FREEZE),
            cursor: CursorIcon::Move,
        };
        // The mix has its own scale (see [`MIX_PER_DRAG`]).
        let place = pos2(at.x, -mix / MIX_PER_DRAG);
        let shown = self.handle(ui, axes.rect, &spot, place, actions);
        if let Some(place) = shown.place {
            let seconds = axes.seconds_at(place.x);
            let mut changes = if self.note().is_some() {
                let beats = f64::from(seconds) * self.bpm / 60.0;
                Note::all()[Note::nearest(beats)].changes()
            } else {
                vec![(echo::TIME, self.parts.settle(ui, echo::TIME, seconds))]
            };
            let mix = -place.y * MIX_PER_DRAG;
            changes.push((echo::MIX, self.parts.settle(ui, echo::MIX, mix)));
            actions.push(DeviceAction::Params(self.parts.id, changes).into());
        }
        let mix = self.parts.text(echo::MIX);
        let ms = format!("{:.0} ms", time * 1_000.0);
        let (name, long, reset) = match self.note() {
            Some(note) => {
                let name = note.name();
                let long = format!("{name} ({ms} at {:.0} BPM)", self.bpm);
                (format!("{name} · {ms}"), long, "1/8 dotted")
            }
            None => (
                self.parts.text(echo::TIME),
                self.parts.text(echo::TIME),
                "250 ms",
            ),
        };
        if shown.hot {
            tags.push((shown.grip, format!("{name} · mix {mix}")));
        }
        shown.response.hint_with(|| {
            self.or_frozen(format!(
                "Time {long}, Mix {mix}\nDrag: time and mix. Wheel: feedback. Shift: fine. \
                 Double-click: {reset}."
            ))
        });
    }

    /// Show the handle of the time of the right side, at its first repeat.
    fn right_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let [left, right] = self.response.times();
        // With Ping-pong the first repeat of the right side comes after both times.
        let before = if self.is_on(echo::PING_PONG) {
            left
        } else {
            0.0
        };
        let spot = Spot {
            name: "Right time handle",
            text: "R",
            at: pos2(axes.x(before + right), axes.rect.bottom()),
            index: echo::RIGHT_TIME,
            is_off: self.is_on(echo::FREEZE),
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, spot.at, actions);
        if let Some(place) = shown.place {
            let ratio = (axes.seconds_at(place.x) - before).max(0.0) / left;
            let ratio = if ui.input(|i| i.modifiers.shift) {
                ratio
            } else {
                let far = |x: &f32| (x / ratio.max(1e-3)).ln().abs();
                let near = RATIOS.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
                near.copied().unwrap_or(ratio)
            };
            actions.extend(self.parts.drag_to(ui, echo::RIGHT_TIME, ratio));
        }
        let value = self.parts.text(echo::RIGHT_TIME);
        let ms = right * 1_000.0;
        if shown.hot {
            tags.push((shown.grip, format!("Right {value} · {ms:.0} ms")));
        }
        shown.response.hint_with(|| {
            self.or_frozen(format!(
                "Right time {value} of the left side ({ms:.0} ms)\nDrag: the time of the right \
                 side, in simple ratios. Shift: free and fine. Wheel: feedback. Double-click: \
                 100 %."
            ))
        });
    }

    /// Show the handle at the end of the second repeat: up and down moves the feedback.
    fn feedback_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        lanes: Lanes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let [left, right] = self.response.times();
        let ping_pong = self.is_on(echo::PING_PONG);
        let (side, seconds) = if ping_pong {
            (1, left + right)
        } else {
            (0, 2.0 * left)
        };
        let level = |response: &echo::Response| second_gain(&response.repeats(), side, ping_pong);
        let gain = second_gain(&self.repeats, side, ping_pong);
        let place = pos2(axes.x(seconds), lanes.y(side, gain));
        let mut at = place;
        if ping_pong {
            // The handle "R" is at the end of this lane.
            at.y = at.y.min(axes.rect.bottom() - 1.6 * GRIP.y);
        }
        let spot = Spot {
            name: "Feedback handle",
            text: "F",
            at,
            index: echo::FEEDBACK,
            is_off: self.is_on(echo::FREEZE),
            cursor: CursorIcon::ResizeVertical,
        };
        let shown = self.handle(ui, axes.rect, &spot, place, actions);
        if let Some(place) = shown.place {
            let wanted = lanes.gain(side, place.y);
            let value = self.search(echo::FEEDBACK, |response| level(response) < wanted);
            actions.extend(self.parts.drag_to(ui, echo::FEEDBACK, value));
        }
        let value = percent(self.parts.values[echo::FEEDBACK]);
        if shown.hot {
            tags.push((shown.grip, format!("Feedback {value}")));
        }
        shown.response.hint_with(|| {
            self.or_frozen(format!(
                "Feedback {value}: the level of each next repeat\nDrag up: more repeats. Wheel: \
                 the same. Shift: fine. Double-click: 35 %."
            ))
        });
    }

    /// Give the text of a handle, or the reason why it has no effect.
    pub(super) fn or_frozen(&self, text: String) -> String {
        if self.is_on(echo::FREEZE) {
            FROZEN.to_owned()
        } else {
            text
        }
    }

    /// Give the value of the parameter `index` at which `under` changes from
    /// `true` to `false`.
    fn search(&self, index: usize, under: impl Fn(&echo::Response) -> bool) -> f32 {
        let info = &self.parts.infos[index];
        let mut values = self.parts.values.clone();
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            values[index] = info.from_normalized(middle);
            if under(&echo::Response::new(&values, self.bpm, self.rate)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        // The ends of the range are exact.
        if low == 0.0 {
            info.min
        } else if high == 1.0 {
            info.max
        } else {
            info.from_normalized((low + high) / 2.0)
        }
    }
}

/// Give the gain on `side` of the second repeat of the left side (of both sides
/// with Ping-pong), or 0 if there is none.
fn second_gain(repeats: &[Repeat], side: usize, ping_pong: bool) -> f32 {
    let is_wanted =
        |repeat: &&Repeat| repeat.number == 2 && (ping_pong || repeat.gains[0] >= repeat.gains[1]);
    (repeats.iter().find(is_wanted)).map_or(0.0, |repeat| repeat.gains[side])
}

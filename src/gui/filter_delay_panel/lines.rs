//! The picture of the time: the repeats of the three lines, up for the left side and down for the
//! right side, with the handles of the lines.

use eframe::egui::{self, Align2, CursorIcon, Pos2, Rect, Stroke, Ui, Vec2, pos2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::filter_delay::{FEEDBACK, LINES, PAN, Repeat, SYNC, TIME, VOLUME, param};
use sounder_dsp::pan::constant_power_pan;
use sounder_ui::graphs::TimeAxes;
use sounder_ui::handle::GRIP;

use super::{INPUTS, NAMES, Panel, select};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, BAR, Spot};
use crate::gui::time_grid::Lanes;
use crate::gui::{small_mono, time_grid};

/// The levels at the edges and at the centre line in dB. A narrow low-pass can be over 0 dB.
const LEVELS_DB: (f32, f32) = (6.0, -48.0);

/// The gain of the last repeat on the time axis (-40 dB).
const LAST: f32 = 0.01;

/// The width of the bar of a repeat in points.
const REPEAT: f32 = 3.0;

/// The part of the half height between the centre and the ends of the rail of the pan.
const RAIL: f32 = 0.7;

/// The quietest line that the handle of the feedback counts from: a line that is off still has it.
const LEAST: f32 = 0.1;

const HANDLES: [&str; LINES] = ["Line 1 handle", "Line 2 handle", "Line 3 handle"];

/// Give the louder one of two sides.
fn louder([left, right]: [f32; 2]) -> usize {
    usize::from(right > left)
}

impl Panel<'_> {
    /// Give the time axis in seconds: the time to the last loud repeat.
    fn span(&self, ui: &Ui) -> f32 {
        let last = (0..LINES)
            .flat_map(|line| self.response.repeats(line))
            .filter(|repeat| repeat.gains[louder(repeat.gains)] > LAST)
            .map(|repeat| repeat.seconds)
            .fold(0.0, f32::max);
        let longest = (0..LINES)
            .map(|line| self.response.time(line))
            .fold(0.0, f32::max);
        let own = self.response.time(self.line);
        let span = (1.05 * last).min(6.0 * longest).max(1.15 * longest);
        time_grid::held_span(ui, self.parts.part_id("span"), span.max(2.3 * own))
    }

    /// Give the gains of the sides of a line for the pan alone.
    fn sides(&self, line: usize) -> [f32; 2] {
        constant_power_pan(self.parts.values[param(line, PAN)]).into()
    }

    /// Show the repeats with the handles "1" to "3" (time and volume), and "F" (feedback) and "P"
    /// (pan) of the selected line.
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let seconds = self.span(ui);
        let bpm = self.is_synced(self.line).then_some(self.bpm);
        let (response, axes) = time_grid::show(ui, size, seconds, bpm);
        response.widget_info(|| {
            let text = "Filter delay time picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        let lanes = Lanes {
            rect: axes.rect,
            top_db: LEVELS_DB.0,
            floor_db: LEVELS_DB.1,
        };
        if ui.is_rect_visible(axes.rect) {
            self.paint_lines(ui, &axes, lanes);
        }
        self.turn_feedback(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let repeat = (response.hover_pos()).and_then(|at| self.repeat_at(&axes, at));
        response.hint_with(|| {
            repeat.unwrap_or_else(|| {
                "The repeats of a short sound: the left side over the line, the right side under \
                 it. The selected line has the strong color. Left edge: the level of each line \
                 now.\nWheel: feedback of the selected line. Right-click for the menu."
                    .to_owned()
            })
        });
        self.pan_handle(ui, axes.rect, actions);
        self.feedback_handle(ui, &axes, lanes, actions);
        // The selected line is on top.
        let others = (0..LINES).filter(|line| *line != self.line);
        for line in others.chain([self.line]) {
            self.line_handle(ui, &axes, lanes, line, actions);
        }
    }

    /// Give the text of the repeat under the pointer.
    fn repeat_at(&self, axes: &TimeAxes, at: Pos2) -> Option<String> {
        let far = |repeat: &Repeat| (axes.x(repeat.seconds) - at.x).abs();
        let repeat = (0..LINES)
            .flat_map(|line| self.response.repeats(line))
            .filter(|repeat| far(repeat) <= REPEAT)
            .min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let [left, right] = repeat.gains.map(|gain| {
            if gain > 0.0 {
                format!("{:.1} dB", gain_to_db(gain))
            } else {
                "off".to_owned()
            }
        });
        Some(format!(
            "Line {}, repeat {}: {:.3} s, left {left}, right {right}",
            repeat.line + 1,
            repeat.number,
            repeat.seconds,
        ))
    }

    /// Paint the repeats, the rail of the pan and the levels of now.
    fn paint_lines(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let ink = visuals.text_color();
        let line_color = visuals.widgets.noninteractive.bg_stroke.color;
        painter.hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, line_color),
        );
        let color = |line: usize| {
            if line == self.line {
                accent
            } else {
                ink.gamma_multiply(0.5)
            }
        };
        let bar = |x: f32, width: f32, gains: [f32; 2], color| {
            let bar = Rect::from_min_max(
                pos2(x, lanes.y(0, gains[0])),
                pos2(x + width, lanes.y(1, gains[1])),
            );
            painter.rect_filled(bar, 0.0, color);
        };
        let others = (0..LINES).filter(|line| *line != self.line);
        for line in others.chain([self.line]) {
            for repeat in self.response.repeats(line) {
                let x = axes.x(repeat.seconds) - REPEAT / 2.0;
                bar(x, REPEAT, repeat.gains, color(line));
            }
        }
        if let Some(now) = self.now {
            for (line, band) in now.bands.iter().take(LINES).enumerate() {
                let level = db_to_gain(band.level);
                let x = rect.left() + line as f32 * (BAR + 1.0);
                let gains = self.sides(line).map(|side| side * level);
                bar(x, BAR, gains, color(line));
            }
        }
        let x = rect.right() - GRIP.x / 2.0;
        let half = RAIL * rect.height() / 2.0;
        let ends = rect.center().y - half..=rect.center().y + half;
        painter.vline(x, ends, Stroke::new(1.0, line_color));
        let font = small_mono(ui.style());
        for (name, side) in [("L", -1.0), ("R", 1.0)] {
            let y = rect.center().y + side * (half + GRIP.y / 2.0 + 1.0);
            let align = if side < 0.0 {
                Align2::CENTER_BOTTOM
            } else {
                Align2::CENTER_TOP
            };
            painter.text(pos2(x, y), align, name, font.clone(), ink);
        }
    }

    /// Show the handle at the first repeat of a line: left and right moves the time, up and down
    /// the volume. A click selects the line.
    fn line_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        lanes: Lanes,
        line: usize,
        actions: &mut Vec<Action>,
    ) {
        let parts = &self.parts;
        let [sync, time, volume] = [SYNC, TIME, VOLUME].map(|offset| param(line, offset));
        let sides = self.sides(line);
        let side = louder(sides);
        // The gain of the first repeat at the volume 0 dB.
        let full = sides[side] * self.response.level(line, 1);
        let gain = self.response.gains(line)[side] * self.response.level(line, 1);
        let at = pos2(axes.x(self.response.time(line)), lanes.y(side, gain));
        let spot = Spot {
            name: HANDLES[line],
            text: NAMES[line],
            at,
            index: time,
            is_off: gain == 0.0,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let resets = [sync, time, volume];
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &resets), actions, menu);
        let response = &shown.response;
        if response.clicked() || response.drag_started() || response.secondary_clicked() {
            select(ui.ctx(), parts, line);
        }
        if let Some(place) = shown.place {
            let mut changes = Vec::new();
            if (place.x - at.x).abs() > 0.01 {
                let seconds = axes.seconds_at(place.x);
                changes.push(if self.is_synced(line) {
                    (sync, time_grid::nearest_step(seconds, self.bpm) as f32)
                } else {
                    (time, parts.settle(ui, time, seconds))
                });
            }
            if (place.y - at.y).abs() > 0.01 {
                let db = gain_to_db(lanes.gain(side, place.y) / full);
                changes.push((volume, parts.settle(ui, volume, db)));
            }
            if !changes.is_empty() {
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        if line == self.line {
            self.turn_feedback(ui, response, actions);
        }
        let ms = format!("{:.0} ms", self.response.time(line) * 1_000.0);
        let length = if self.is_synced(line) {
            format!("{} · {ms}", parts.text(sync))
        } else {
            ms
        };
        let text = format!("{length} · {}", parts.text(volume));
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Line {} ({}): {text}\nDrag left and right for the time, up and down for the \
                 volume. To the centre line: off. Click: select the line. Shift: fine steps. \
                 Double-click: the default values.",
                line + 1,
                INPUTS[line],
            )
        });
    }

    /// Give the number of the repeat with the handle of the feedback: the second one, or a later one
    /// if the handle of another line is there.
    fn feedback_repeat(&self, axes: &TimeAxes) -> usize {
        let x = |number: usize| axes.x(number as f32 * self.response.time(self.line));
        let is_free = |number: &usize| {
            let mut others = (0..LINES).filter(|line| *line != self.line);
            let far = |line| (axes.x(self.response.time(line)) - x(*number)).abs();
            x(*number) < axes.rect.right() - 2.0 * GRIP.x && others.all(|line| far(line) > GRIP.x)
        };
        (2..=4).find(is_free).unwrap_or(2)
    }

    /// Show the handle at a repeat of the selected line: up and down moves the feedback.
    fn feedback_handle(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let gains = self.response.gains(self.line);
        let side = louder(self.sides(self.line));
        let feedback = self.value(FEEDBACK);
        // The line shows only the part of the feedback in the level, not the one of the filter.
        let first = gains[side].max(LEAST) * self.response.level(self.line, 1);
        let number = self.feedback_repeat(axes);
        let turns = number as f32 - 1.0;
        let gain = first * feedback.powf(turns);
        let x = axes.x(number as f32 * self.response.time(self.line));
        let spot = Spot {
            name: "Line feedback handle",
            text: "F",
            at: pos2(x, lanes.y(side, gain)),
            index: self.index(FEEDBACK),
            is_off: gains[side] == 0.0,
            cursor: CursorIcon::ResizeVertical,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle(ui, axes.rect, &spot, spot.at, actions, menu);
        if let Some(place) = shown.place {
            let value = (lanes.gain(side, place.y) / first).powf(1.0 / turns);
            actions.extend(parts.drag_to(ui, spot.index, value));
        }
        self.turn_feedback(ui, &shown.response, actions);
        let help = "the level of each next repeat of the selected line. Wheel: the same";
        parts.explain(ui, axes.rect, shown, &spot, help);
    }

    /// Show the handle of the pan of the selected line on its rail at the right edge.
    fn pan_handle(&self, ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let half = RAIL * rect.height() / 2.0;
        let y = rect.center().y + half * self.value(PAN);
        let spot = Spot {
            name: "Line pan handle",
            text: "P",
            at: pos2(rect.right() - GRIP.x / 2.0, y),
            index: self.index(PAN),
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle(ui, rect, &spot, spot.at, actions, menu);
        if let Some(place) = shown.place {
            let value = (place.y - rect.center().y) / half;
            actions.extend(parts.drag_to(ui, spot.index, value));
        }
        let help = "up for the left side, down for the right side";
        parts.explain(ui, rect, shown, &spot, help);
    }
}

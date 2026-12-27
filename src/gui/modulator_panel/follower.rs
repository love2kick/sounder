//! The panel of the envelope follower: how it answers a short sound, and its input and output
//! over the last seconds.

use eframe::egui::{Align, Align2, Layout, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::modulator::follower::{ATTACK, FLOOR, GAIN, HIGH_CUT, LOW_CUT, RELEASE};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{Live, NUMBERS, ROW, history};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::{picture, small_mono};

/// The values with a line and a number.
const LINES: [(f32, &str); 5] = [(0.0, "0"), (0.25, ""), (0.5, "0.5"), (0.75, ""), (1.0, "1")];

/// The part of the width that the answer to a short sound takes, and its least width in points.
const ANSWER: (f32, f32) = (0.3, 150.0);

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The part of the way that the output has gone after the attack time and the release time.
const DONE: f32 = 0.632;

/// The times at both ends of a half of the answer, as factors of the range of the parameter: the
/// curve has room on both sides of the handle.
const SPAN: f32 = 4.0;

/// The panel of an envelope follower.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
}

/// One half of the answer: a time on a log scale.
#[derive(Clone, Copy)]
struct Half {
    index: usize,
    left: f32,
    width: f32,
    /// The logarithms of the shortest and the longest time.
    low: f32,
    high: f32,
}

impl Half {
    fn new(parts: &Parts<'_>, index: usize, left: f32, width: f32) -> Self {
        let info = &parts.infos[index];
        Self {
            index,
            left,
            width,
            low: (info.min / SPAN).ln(),
            high: (info.max * SPAN).ln(),
        }
    }

    fn x(self, seconds: f32) -> f32 {
        self.left + self.width * (seconds.ln() - self.low) / (self.high - self.low)
    }

    fn seconds(self, x: f32) -> f32 {
        (self.low + (self.high - self.low) * (x - self.left) / self.width).exp()
    }
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self { parts, live }
    }

    /// Show the panel.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        size: Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        // No buttons over the pictures: they have the room.
        let size = size + vec2(0.0, super::BUTTON_HEIGHT + ui.spacing().item_spacing.y);
        let left = (size.x * ANSWER.0).round().max(ANSWER.1);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            self.answer(ui, vec2(left, size.y), actions);
            self.history(ui, vec2(size.x - left - GAP, size.y), actions);
        });
        ui.horizontal_top(|ui| {
            ui.set_width(size.x);
            let list = [
                (GAIN, "Gain"),
                (FLOOR, "Floor"),
                (ATTACK, "Attack"),
                (RELEASE, "Release"),
            ];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            self.parts.mark(ui);
            let list = [(LOW_CUT, "Low cut"), (HIGH_CUT, "High cut")];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            let room = vec2(ui.available_width(), self.parts.knob_height());
            let layout = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(room, layout, |ui| self.parts.large_button(ui));
        });
    }

    /// Show the output after the start and after the end of a loud sound.
    fn answer(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Follower time picture");
        let room = Rect::from_min_max(rect.min + vec2(4.0, ROW), rect.max - vec2(4.0, ROW));
        let axes = Axes::new(room, 1.0, 0.0).within(rect);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The output for a loud sound that starts and stops. Left half: the attack. Right \
             half: the release. The time has a log scale.\nRight-click for the menu.",
        );
        let parts = self.parts;
        let half = room.width() / 2.0;
        let rise = Half::new(parts, ATTACK, room.left(), half);
        let fall = Half::new(parts, RELEASE, room.center().x, half);
        if ui.is_rect_visible(rect) {
            lfo_picture::paint_grid(ui, rect, axes, &LINES.map(|(value, _)| (value, "")));
            let painter = ui.painter_at(rect);
            let line = Stroke::new(1.0, dim_color(ui.visuals()));
            painter.vline(room.center().x, room.y_range(), line);
            let ink = ui.visuals().text_color().gamma_multiply(0.8);
            for (half, text) in [(rise, "Attack"), (fall, "Release")] {
                let at = pos2(half.left + half.width / 2.0, rect.top() + 2.0);
                let font = small_mono(ui.style());
                painter.text(at, Align2::CENTER_TOP, text, font, ink);
            }
            let line = (0..=room.width() as usize).map(|n| {
                let x = room.left() + n as f32;
                let y = if x < fall.left {
                    1.0 - (-rise.seconds(x) / parts.values[ATTACK]).exp()
                } else {
                    (-fall.seconds(x) / parts.values[RELEASE]).exp()
                };
                pos2(x, axes.y(y))
            });
            let accent = ui.visuals().selection.stroke.color;
            painter.add(Shape::line(line.collect(), Stroke::new(1.5, accent)));
        }
        let place = |half: Half, level: f32| pos2(half.x(parts.values[half.index]), axes.y(level));
        let list = [
            LfoHandle {
                name: "Attack handle",
                text: "A",
                index: ATTACK,
                at: place(rise, DONE),
                is_off: false,
                help: "how fast the output follows a louder input",
                drag: Drag::Along(&|x| rise.seconds(x)),
            },
            LfoHandle {
                name: "Release handle",
                text: "R",
                index: RELEASE,
                at: place(fall, 1.0 - DONE),
                is_off: false,
                help: "how fast the output falls after the sound",
                drag: Drag::Along(&|x| fall.seconds(x)),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
    }

    /// Show the input and the output of the last seconds with the floor and the gain.
    fn history(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Follower level picture");
        let mut room = super::room_of(rect);
        room.min.y = rect.top() + GRIP.y / 2.0 + 1.0;
        debug_assert!(room.left() >= rect.left() + NUMBERS);
        let axes = Axes::new(room, 1.0, 0.0).within(rect);
        response.context_menu(|ui| self.menu(ui, actions));
        super::turn(ui, self.parts, &response, GAIN, actions);
        response.hint(
            "The last 5 seconds. Area: the input after the cuts and the gain. Line: the output. \
             Dashed line: the floor.\nWheel: gain. Right-click for the menu.",
        );
        let parts = self.parts;
        let floor = parts.values[FLOOR];
        if ui.is_rect_visible(rect) {
            lfo_picture::paint_grid(ui, rect, axes, &LINES);
            history::paint_seconds(ui, rect, axes);
            history::paint(ui, axes, self.live, true);
            let line = Stroke::new(1.0, dim_color(ui.visuals()));
            let y = axes.y(floor);
            let ends = [pos2(room.left(), y), pos2(room.right(), y)];
            let dashes = Shape::dashed_line(&ends, line, 4.0, 4.0);
            ui.painter_at(rect).extend(dashes);
        }
        // The gain has its own scale: its whole range from the bottom to the top.
        let info = &parts.infos[GAIN];
        let gains = Axes::new(room, info.max, info.min);
        let list = [
            LfoHandle {
                name: "Floor handle",
                text: "F",
                index: FLOOR,
                at: pos2(room.left() + GRIP.x / 2.0, axes.y(floor)),
                is_off: false,
                help: "an input under this level counts as silence, for example the noise between \
                       two sounds",
                drag: Drag::Up(&|y| axes.value(y)),
            },
            LfoHandle {
                name: "Gain handle",
                text: "G",
                index: GAIN,
                at: pos2(
                    rect.right() - GRIP.x / 2.0 - 1.0,
                    gains.y(parts.values[GAIN]),
                ),
                is_off: false,
                help: "the gain of the input. Set it so that the loud parts come near 1",
                drag: Drag::Up(&|y| gains.value(y)),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, indices) in [
            ("Reset times", &[ATTACK, RELEASE][..]),
            ("Reset level", &[GAIN, FLOOR]),
            ("Reset cuts", &[LOW_CUT, HIGH_CUT]),
        ] {
            menu_item(ui, name, self.parts.reset(name, indices), actions);
        }
    }

    /// Do the keys of the panel: Left and Right move the attack, Page Up and Page Down the
    /// release, both by a sixth of an octave, Up and Down the gain by 1 dB. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        for (index, count) in [(ATTACK, along), (RELEASE, page)] {
            if count != 0.0 {
                let factor = (count * fine / 6.0).exp2();
                actions.push(parts.set(index, parts.values[index] * factor));
            }
        }
        if up != 0.0 {
            actions.push(parts.set(GAIN, parts.values[GAIN] + up * fine));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Gain" => "Gain: the gain of the input. Set it so that the loud parts come near 1",
        "Floor" => {
            "Floor: the input level that gives the output 0. An input under it counts as silence"
        }
        "Attack" => "Attack: how fast the output follows a louder input",
        "Release" => "Release: how fast the output falls after the sound",
        "Low cut" => {
            "Low cut: the follower does not hear the sound under this frequency. The lowest value \
             is off. The sound of the track does not change"
        }
        _ => {
            "High cut: the follower does not hear the sound over this frequency, for example to \
             follow only the kick of a drum loop. The highest value is off"
        }
    }
}

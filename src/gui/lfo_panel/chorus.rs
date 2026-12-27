//! The panel of the chorus-ensemble: the voices over the time, which move, and the delay of each
//! voice over one cycle of the LFO.

use eframe::egui::{Align2, CursorIcon, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::effects::ensemble::{
    AMOUNT, DELAY, ENSEMBLE_FAST, FEEDBACK, MAX_SWING_SECONDS, MIX, MODE, RATE, SHAPE, SPREAD,
    VOICES, Voices, WIDTH,
};
use sounder_ui::handle::GRIP;

use super::{Now, Steps, TwoParts, edit, faster};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, CREST, DOT, Drag, LfoHandle, RIGHT, paint_dot};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;

/// The time at the right edge of the picture of the voices in seconds.
const LONGEST: f32 = 0.036;

/// The space before the time 0 in points: the line of the dry sound is there.
const EDGE: f32 = 6.0;

/// The times with a line in seconds, and their numbers.
const TIMES: [(f32, &str); 3] = [(0.01, "10 ms"), (0.02, "20"), (0.03, "30")];

/// The level in dB that has no height on the picture of the voices.
const FLOOR_DB: f32 = -36.0;

/// The milliseconds at the top of the picture of the movement.
const TOP: f32 = 4.8;

/// The milliseconds with a line and a number. The handle of the spread is at the last one.
const LINES: [(f32, &str); 5] = [
    (0.0, "0"),
    (4.0, "+4"),
    (2.0, "+2"),
    (-2.0, "-2"),
    (-4.0, ""),
];

/// The space between two points of a line of the movement in points.
const STEP: f32 = 2.0;

const MODES: [(&str, &str); 3] = [
    ("Chorus", "Chorus: 2 voices for each side with a slow LFO"),
    (
        "Ensemble",
        "Ensemble: 3 voices for each side with a slow and a fast LFO",
    ),
    (
        "Vibrato",
        "Vibrato: 1 voice without the dry sound. The pitch goes up and down",
    ),
];

const COUNT_HINT: &str = "Voices of each side, evenly over the cycle. More voices sound wider and \
                          denser";

const COUNTS: [(&str, &str); 9] = [
    (
        "Auto",
        "Voices: the number of the mode, 2 for the chorus and 3 for the ensemble",
    ),
    ("1", COUNT_HINT),
    ("2", COUNT_HINT),
    ("3", COUNT_HINT),
    ("4", COUNT_HINT),
    ("5", COUNT_HINT),
    ("6", COUNT_HINT),
    ("7", COUNT_HINT),
    ("8", COUNT_HINT),
];

const SHAPES: [(&str, &str); 2] = [
    ("Sine", "Sine: the pitch of a voice moves softly"),
    (
        "Triangle",
        "Triangle: the pitch of a voice is a little high, then a little low, with no place between",
    ),
];

const ONE_VOICE: &str = "The vibrato has one voice. Choose Chorus or Ensemble first.";

const NO_MIX: &str = "The vibrato has no dry sound: Mix does nothing";

/// The panel of a chorus.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    /// The phases of the slow and of the fast LFO, while the engine runs the device.
    now: Option<(f32, f32)>,
    voices: Voices,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, now: Now) -> Self {
        let values = &parts.values;
        Self {
            parts,
            now: now.map(|now| (now.phase, now.fast_phase)),
            voices: Voices::new(values[MODE], values[VOICES], values[SHAPE]),
        }
    }

    /// Do the keys of the panel: Left and Right move the delay by 0.5 ms, Up and Down the amount,
    /// Page Up and Page Down the rate, Enter goes to the next mode. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let next = (parts.values[MODE] + 1.0) % MODES.len() as f32;
            actions.push(DeviceAction::Edit(parts.id, "Mode", vec![(MODE, next)]).into());
        }
        for (index, count, step) in [(DELAY, along, 0.000_5), (AMOUNT, up, 0.05)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * step * fine));
            }
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, None, (page, fine)));
        }
    }

    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, indices) in [
            ("Reset voices", &[MODE, VOICES, DELAY, FEEDBACK, WIDTH][..]),
            ("Reset movement", &[AMOUNT, SHAPE, RATE, SPREAD][..]),
        ] {
            menu_item(ui, name, self.parts.reset(name, indices), actions);
        }
        let still = edit(self.parts, "No movement", vec![(AMOUNT, 0.0)]);
        menu_item(ui, "No movement", still, actions);
    }

    /// Give the swing and the center of the delays in seconds, as the device uses them.
    fn delays(&self) -> (f32, f32) {
        let swing = self.parts.values[AMOUNT] * MAX_SWING_SECONDS;
        (swing, self.parts.values[DELAY].max(swing))
    }

    /// Give the place of each voice of a side (0 or 1) in the cycle.
    fn places(&self, side: usize) -> impl Iterator<Item = f32> + '_ {
        let offset = side as f32 * self.voices.ahead(self.parts.values[SPREAD]);
        (0..self.voices.count()).map(move |voice| self.voices.place(offset, voice))
    }

    /// Give the part of the wet sound in the output.
    fn wet(&self) -> f32 {
        if self.voices.is_vibrato() {
            1.0
        } else {
            self.parts.values[MIX]
        }
    }

    /// Paint the dry sound and each voice at its delay of now.
    fn paint_voices(&self, ui: &Ui, rect: Rect) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let ink = visuals.text_color().gamma_multiply(0.8);
        let font = small_mono(ui.style());
        for (time, text) in TIMES {
            let x = time_x(rect, time);
            painter.vline(x, rect.y_range(), line);
            let at = pos2(x + 2.0, rect.bottom() - 1.0);
            painter.text(at, Align2::LEFT_BOTTOM, text, font.clone(), ink);
        }
        for (side, text) in [(0, "L"), (1, "R")] {
            let at = pos2(
                rect.right() - 3.0,
                middle(rect) + direction(side) * font.size,
            );
            painter.text(at, Align2::RIGHT_CENTER, text, font.clone(), ink);
        }
        let accent = visuals.selection.stroke.color;
        let (swing, center) = self.delays();
        // How far the voices go.
        let span = [center - swing, center + swing].map(|time| time_x(rect, time));
        let band =
            Rect::from_x_y_ranges(span[0]..=span[1], middle(rect) - 3.0..=middle(rect) + 3.0);
        painter.rect_filled(band, 0.0, accent.gamma_multiply(0.3));
        painter.hline(rect.x_range(), middle(rect), line);
        let stem = |side: usize, time: f32, level: f32, stroke: Stroke| {
            let x = time_x(rect, time);
            let to = middle(rect) + direction(side) * stem_height(rect, level);
            painter.line_segment([pos2(x, middle(rect)), pos2(x, to)], stroke);
            pos2(x, to)
        };
        let phase = self.now.unwrap_or_default();
        let wet = self.wet();
        let level = wet * self.voices.gain() / self.voices.count() as f32;
        for side in [0, 1] {
            stem(side, 0.0, 1.0 - wet, Stroke::new(3.0, ink));
            for place in self.places(side) {
                let time = center + swing * self.voices.lfo(phase, place);
                let end = stem(side, time, level, Stroke::new(1.5, accent));
                painter.circle_filled(end, DOT - 1.0, accent);
            }
        }
    }

    /// Show the handle "D" of the delay (left and right) and the mix (up and down).
    fn delay_handle(&self, ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (delay, mix) = (parts.values[DELAY], parts.values[MIX]);
        let room = rect.shrink2(Vec2::new(0.0, GRIP.y / 2.0));
        let at = pos2(time_x(rect, delay), room.bottom() - room.height() * mix);
        let spot = Spot {
            name: "Delay handle",
            text: "D",
            at,
            index: DELAY,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let both = [DELAY, MIX];
        let shown = parts.handle_of(ui, rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            // A drag along one axis keeps the other value to the last digit.
            let keep = |moved: f32, old: f32, new: f32| if moved.abs() < 0.01 { old } else { new };
            let time = (place.x - rect.left() - EDGE) / (rect.width() - EDGE) * LONGEST;
            let part = (room.bottom() - place.y) / room.height();
            let changes = [
                (DELAY, keep(place.x - at.x, delay, time)),
                (MIX, keep(place.y - at.y, mix, part)),
            ];
            let changes = changes.map(|(index, value)| (index, parts.infos[index].clamp(value)));
            actions.push(DeviceAction::Params(parts.id, changes.to_vec()).into());
        }
        let text = format!("{} · Mix {}", parts.text(DELAY), parts.text(MIX));
        if shown.hot {
            picture::tag(ui, rect, shown.grip, text.clone());
        }
        let vibrato = if self.voices.is_vibrato() { NO_MIX } else { "" };
        shown.response.hint_with(|| {
            format!(
                "Delay and mix: {text}\nDrag left and right for the delay, up and down for the \
                 mix. Shift: fine steps. Double-click: the default values. {vibrato}"
            )
        });
    }

    /// Paint the delay of each voice over the cycle, and the dots of now.
    fn paint_cycle(&self, ui: &Ui, axes: Axes) {
        let accent = ui.visuals().selection.stroke.color;
        let painter = ui.painter_at(axes.clip());
        let swing = self.delays().0 * 1_000.0;
        let now = self.now.unwrap_or_default();
        // The fast LFO of an ensemble is at another place in each cycle: the lines have the
        // one of now, so the dots are on them.
        let phase = |part: f32| (part, now.1 + (part - now.0) * ENSEMBLE_FAST);
        let count = (axes.rect.width() / STEP) as usize;
        for (side, width, part) in [(1, 1.0, RIGHT), (0, 1.5, 1.0)] {
            let stroke = Stroke::new(width, accent.gamma_multiply(part));
            for place in self.places(side) {
                let line = (0..=count).map(|n| {
                    let x = n as f32 / count as f32;
                    pos2(axes.x(x), axes.y(swing * self.voices.lfo(phase(x), place)))
                });
                painter.add(Shape::line(line.collect::<Vec<Pos2>>(), stroke));
            }
        }
        if self.now.is_some() {
            for (side, part) in [(1, RIGHT), (0, 1.0)] {
                for place in self.places(side) {
                    let y = axes.y(swing * self.voices.lfo(now, place));
                    paint_dot(ui, &painter, pos2(axes.x(now.0), y), part);
                }
            }
        }
    }
}

/// The line between the two sides on the picture of the voices.
fn middle(rect: Rect) -> f32 {
    rect.center().y
}

/// The direction of the lines of a side: the left one goes up.
fn direction(side: usize) -> f32 {
    if side == 0 { -1.0 } else { 1.0 }
}

fn time_x(rect: Rect, seconds: f32) -> f32 {
    rect.left() + EDGE + (rect.width() - EDGE) * seconds / LONGEST
}

/// Give the height of the line of a level.
fn stem_height(rect: Rect, level: f32) -> f32 {
    let db = 20.0 * level.max(1e-6).log10();
    let part = (1.0 - db / FLOOR_DB).clamp(0.0, 1.0);
    part * (rect.height() / 2.0 - DOT)
}

impl TwoParts for Panel<'_> {
    fn sound_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let off = self.voices.is_vibrato().then_some(ONE_VOICE);
        let (auto, counts) = COUNTS.split_at(1);
        for (index, first, width, names, off) in [
            (MODE, 0, 62.0, &MODES[..], None),
            (VOICES, 0, 34.0, auto, off),
            (VOICES, 1, 18.0, counts, off),
        ] {
            let steps = Steps {
                index,
                first,
                width,
                names,
                off,
            };
            steps.show(ui, self.parts, knobs, actions);
        }
    }

    fn sound_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Chorus voices picture");
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The voices over the time in milliseconds, with their delays of now. Thick line at \
             the left: the dry sound. Lines with a dot: the voices, up for the left side and down \
             for the right side. The height is the level. Weak bar: how far they move. The \
             feedback and the width are not in the picture.\nRight-click for the menu.",
        );
        if ui.is_rect_visible(rect) {
            self.paint_voices(ui, rect);
        }
        self.delay_handle(ui, rect, actions);
    }

    fn move_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let shapes = Steps {
            index: SHAPE,
            first: 0,
            width: 62.0,
            names: &SHAPES,
            off: None,
        };
        shapes.show(ui, self.parts, knobs, actions);
    }

    fn move_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Chorus movement picture");
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "How far the delay of each voice moves in milliseconds, over one cycle of the LFO. \
             Strong lines: the left side. Weak lines: the right side. Dots: now. A steep line \
             changes the pitch more.\nRight-click for the menu.",
        );
        let axes = Axes::new(rect, TOP, -TOP);
        if ui.is_rect_visible(rect) {
            lfo_picture::paint_grid(ui, rect, axes, &LINES);
            self.paint_cycle(ui, axes);
        }
        let values = &self.parts.values;
        let (amount, spread) = (values[AMOUNT], values[SPREAD]);
        let longest = MAX_SWING_SECONDS * 1_000.0;
        let ahead = self.voices.ahead(1.0);
        let list = [
            LfoHandle {
                name: "Spread handle",
                text: "S",
                index: SPREAD,
                at: lfo_picture::at_bottom(rect, axes.x(ahead * spread)),
                is_off: amount == 0.0,
                help: "how far the voices of the right side run ahead",
                drag: Drag::Along(&|x| axes.part(x) / ahead),
            },
            LfoHandle {
                name: "Amount handle",
                text: "A",
                index: AMOUNT,
                at: pos2(axes.x(CREST), axes.y(amount * longest)),
                is_off: amount == 0.0,
                help: "how far the LFO moves the delays",
                drag: Drag::Up(&|y| axes.value(y) / longest),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lists(&self) -> [&'static [(usize, &'static str)]; 2] {
        [
            &[
                (DELAY, "Delay"),
                (FEEDBACK, "Feedback"),
                (WIDTH, "Width"),
                (MIX, "Mix"),
            ],
            &[(AMOUNT, "Amount"), (RATE, "Rate"), (SPREAD, "Spread")],
        ]
    }

    fn knob_hint(label: &str) -> &'static str {
        match label {
            "Delay" => "Delay: the time around which the voices move",
            "Feedback" => "Feedback: the voices go back into the delay. More of it sounds metallic",
            "Width" => "Width: 0 % is a mono wet sound, 100 % has the full sides",
            "Mix" => "Mix: the part of the voices in the sound. The vibrato has only its voice",
            "Amount" => "Amount: how far the LFO moves the delays. 100 % is 4 ms",
            "Rate" => "Rate: the speed of the LFO",
            _ => {
                "Spread: how far the voices of the right side run ahead. 0 % gives the same \
                 voices on both sides, 100 % is the usual width"
            }
        }
    }

    fn parts(&self) -> &Parts<'_> {
        self.parts
    }
}

//! The panel of the phaser-flanger: the curve with its notches, which moves, and the
//! movement in octaves.

use eframe::egui::{self, CursorIcon, Sense, Ui, Vec2, pos2};
use sounder_dsp::effects::phaser::{
    AMOUNT, CENTER, FEEDBACK, MIX, MODE, OCTAVES, RATE, Response, SHAPE, SPREAD, STAGES, SYNC,
};
use sounder_dsp::{LfoShape, LfoWave};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};

use super::{Now, Steps, TwoParts, edit, faster, step_menu};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, CREST, Drag, LfoHandle, Sides};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::{self, FilterSpot, RANGE_BAR, Spot};
use crate::gui::small_mono;

/// The top and the bottom of the picture of the frequencies in dB.
const RANGE_DB: (f32, f32) = (24.0, -36.0);

/// The octaves at the top of the picture of the movement.
const TOP: f32 = 2.4;

/// The octaves with a line and a number. The handle of the spread is at the last one.
const LINES: [(f32, &str); 5] = [
    (0.0, "0"),
    (2.0, "+2"),
    (1.0, "+1"),
    (-1.0, "-1"),
    (-2.0, ""),
];

const MODES: [(&str, &str); 2] = [
    (
        "Phaser",
        "Phaser: a row of all-pass stages. Each two stages make one notch",
    ),
    (
        "Flanger",
        "Flanger: a short delay. It makes a row of notches with equal distances, like a comb",
    ),
];

const STAGE_HINT: &str = "Stages: each two stages make one notch";

const COUNTS: [(&str, &str); 5] = [
    ("2", STAGE_HINT),
    ("4", STAGE_HINT),
    ("6", STAGE_HINT),
    ("8", STAGE_HINT),
    ("12", STAGE_HINT),
];

const NO_STAGES: &str = "The flanger is a delay: it has no stages. Choose Phaser first.";

/// The panel of a phaser.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Now,
    response: Response,
    rate: f32,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, now: Now) -> Self {
        let rate = parts.controller.sample_rate().unwrap_or(48_000) as f32;
        Self {
            parts,
            now,
            response: Response::new(&parts.values, rate),
            rate,
        }
    }

    /// Do the keys of the panel: Left and Right move the center by a semitone, Up and Down the
    /// feedback, Page Up and Page Down the speed, Enter changes the mode. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let changes = vec![(MODE, 1.0 - parts.values[MODE])];
            actions.push(DeviceAction::Edit(parts.id, "Mode", changes).into());
        }
        if along != 0.0 {
            let center = self.response.center * (along * fine / 12.0).exp2();
            actions.push(parts.set(CENTER, center));
        }
        if up != 0.0 {
            actions.push(parts.set(FEEDBACK, self.response.feedback + 0.05 * up * fine));
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, Some(SYNC), (page, fine)));
        }
    }

    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, indices) in [
            ("Reset sound", &[CENTER, FEEDBACK, STAGES][..]),
            ("Reset movement", &[AMOUNT, SHAPE, RATE, SYNC, SPREAD][..]),
        ] {
            menu_item(ui, name, self.parts.reset(name, indices), actions);
        }
        let still = edit(self.parts, "No movement", vec![(AMOUNT, 0.0)]);
        menu_item(ui, "No movement", still, actions);
    }

    /// Show the handle "C" of the center (left and right) and the feedback (up and down).
    fn center_handle(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let info = &parts.infos[FEEDBACK];
        let values = (
            self.response.center,
            info.to_normalized(self.response.feedback),
        );
        let at = FilterSpot::place(axes, values);
        let spot = Spot {
            name: "Center handle",
            text: "C",
            at,
            index: CENTER,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let both = [CENTER, FEEDBACK];
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            let (center, part) = FilterSpot::values(axes, values, place);
            // A drag along the other axis keeps the feedback to the last digit.
            let feedback = if part == values.1 {
                self.response.feedback
            } else {
                parts.settle(ui, FEEDBACK, info.from_normalized(part.clamp(0.0, 1.0)))
            };
            let center = parts.settle(ui, CENTER, center);
            let changes = vec![(CENTER, center), (FEEDBACK, feedback)];
            actions.push(DeviceAction::Params(parts.id, changes).into());
        }
        let text = format!("{} · {}", parts.text(CENTER), parts.text(FEEDBACK));
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Center and feedback: {text}\nDrag left and right for the center, up and down for \
                 the feedback. The middle is no feedback. Shift: fine steps. Double-click: the \
                 default values."
            )
        });
    }
}

impl TwoParts for Panel<'_> {
    fn sound_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let modes = Steps {
            index: MODE,
            first: 0,
            width: 64.0,
            names: &MODES,
            off: None,
        };
        modes.show(ui, self.parts, knobs, actions);
        ui.add_space(8.0);
        let stages = Steps {
            index: STAGES,
            first: 0,
            width: 28.0,
            names: &COUNTS,
            off: (self.parts.values[MODE] != 0.0).then_some(NO_STAGES),
        };
        stages.show(ui, self.parts, knobs, actions);
    }

    fn sound_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (parts, response) = (self.parts, self.response);
        let spectrum = parts.controller.spectrum(parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, self.rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[12.0, 0.0, -12.0, -24.0],
            foot: RANGE_BAR.0 + RANGE_BAR.1,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let (area, axes) = plot.show(ui, |hz| response.db(hz));
        area.widget_info(|| {
            let text = "Phaser frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        area.context_menu(|ui| self.menu(ui, actions));
        area.hint(
            "Line: the gain with its notches while the LFO is at 0. Thin lines: the gain of now, \
             the left and the right side. Filled area: the spectrum after the device. Bar at the \
             bottom: the range of the LFO.\nRight-click for the menu.",
        );
        if ui.is_rect_visible(axes.rect) {
            let far = OCTAVES * parts.values[AMOUNT];
            let ends = [-far, far].map(|octaves: f32| response.center * octaves.exp2());
            let accent = ui.visuals().selection.stroke.color;
            picture::paint_range(ui, &axes, 0.0, ends, accent);
            if let Some(now) = self.now {
                let db = |center: f32, hz: f32| response.at(center).db(hz);
                picture::paint_now(ui, &axes, now.cutoff, response.center, db);
            }
        }
        self.center_handle(ui, &axes, actions);
    }

    fn move_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let hint = "Shape of the LFO. The edges of a saw and of a square are soft";
        step_menu(ui, knobs, SHAPE, hint, actions);
        step_menu(ui, knobs, SYNC, super::SYNC, actions);
    }

    fn move_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Phaser movement picture");
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "How far the notches move in octaves, over one cycle of the LFO. Strong line: the left \
             side. Weak line: the right side, if Spread is not 0°. Dots: now. S&H and Random: an \
             example, and a line at the value of now.\nRight-click for the menu.",
        );
        let axes = Axes::new(rect, TOP, -TOP);
        let values = &self.parts.values;
        let (amount, spread) = (values[AMOUNT], values[SPREAD] / 360.0);
        if ui.is_rect_visible(rect) {
            lfo_picture::paint_grid(ui, rect, axes, &LINES);
            let sides = Sides {
                wave: &LfoWave::Fixed(LfoShape::from_step(values[SHAPE])),
                ahead: spread,
                now: self.now,
            };
            sides.paint(ui, axes, |lfo| OCTAVES * amount * lfo);
        }
        let list = [
            LfoHandle {
                name: "Spread handle",
                text: "S",
                index: SPREAD,
                at: lfo_picture::at_bottom(rect, axes.x(spread)),
                is_off: amount == 0.0,
                help: "how far the LFO of the right side runs ahead",
                drag: Drag::Along(&|x| axes.part(x) * 360.0),
            },
            LfoHandle {
                name: "Amount handle",
                text: "A",
                index: AMOUNT,
                at: pos2(axes.x(CREST), axes.y(OCTAVES * amount)),
                is_off: amount == 0.0,
                help: "how far the LFO moves the notches up and down",
                drag: Drag::Up(&|y| axes.value(y) / OCTAVES),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lists(&self) -> [&'static [(usize, &'static str)]; 2] {
        [
            &[(CENTER, "Center"), (FEEDBACK, "Feedback"), (MIX, "Mix")],
            &[(AMOUNT, "Amount"), (RATE, "Rate"), (SPREAD, "Spread")],
        ]
    }

    fn knob_hint(label: &str) -> &'static str {
        match label {
            "Center" => {
                "Center: the frequency around which the notches are. In the flanger the delay is \
                 one period of it"
            }
            "Feedback" => {
                "Feedback: more of it makes the peaks between the notches sharp. Under 0 it moves \
                 the peaks"
            }
            "Mix" => "Mix: the notches are the deepest at 50 %",
            "Amount" => "Amount: how far the LFO moves the notches. 100 % is 2 octaves up and down",
            "Rate" => super::RATE,
            _ => "Spread: the LFO of the right side runs ahead by this part of a cycle",
        }
    }

    fn parts(&self) -> &Parts<'_> {
        self.parts
    }
}

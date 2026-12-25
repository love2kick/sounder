//! The panel of the delay: the note value and the switches, two pictures and
//! the knobs.
//!
//! The picture of the time has two lanes: the left side over the centre line
//! and the right side under it. Each repeat is a bar: its length is the level
//! (0 to -60 dB, with the Mix), its shade is the tone. The picture of the filter
//! has the loop filter after one and after four turns. All numbers come from
//! the functions of the engine ([`echo::Response`]). The bars at the edges of
//! the time picture are the live level of the wet sound and the live ducking.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{
    self, Align2, Button, ComboBox, CursorIcon, Id, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    Vec2, pos2, vec2,
};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::echo::{self, Repeat};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, TimeAxes, TimePlot};
use sounder_ui::handle::GRIP;
use sounder_ui::wheel;

use super::actions::Action;
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::picture::{self, BAR, Shown, Spot};
use super::theme::Palette;
use super::{label_font, large_view, small_mono};
use crate::controller::Controller;

/// The width of the panel in points.
pub const WIDTH: f32 = 480.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.63;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The height of the buttons in points.
const ROW: f32 = 20.0;

/// The width of the menu of the note values in points.
const NOTE_WIDTH: f32 = 92.0;

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 880.0;

/// The level in dB at the centre line of the time picture.
const FLOOR_DB: f32 = -60.0;

/// The level in dB of the last repeat on the time axis.
const LAST_DB: f32 = -48.0;

/// The width of the bar of a repeat in points.
const REPEAT: f32 = 5.0;

/// The Mix for one point of a drag. The bars have a dB scale: there the
/// range from 30 % to 100 % is only a few points high.
const MIX_PER_DRAG: f32 = 0.01;

/// The feedback for one point of the wheel: 2 % for a step.
const FEEDBACK_PER_POINT: f32 = 0.0005;

/// The top and the bottom of the filter picture in dB.
const FILTER_DB: (f32, f32) = (3.0, -24.0);

/// The number of turns through the loop filter of the two curves. Repeat 1 has none.
const TURNS: [usize; 2] = [1, 4];

/// The factors of the right side at which the handle "R" stops.
const RATIOS: [f32; 7] = [0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0];

/// The first row of the knobs: the parameters and their labels.
const MAIN: [(usize, &str); 8] = [
    (echo::TIME, "Time"),
    (echo::RIGHT_TIME, "Right time"),
    (echo::FEEDBACK, "Feedback"),
    (echo::WIDTH, "Width"),
    (echo::LOW_CUT, "Low cut"),
    (echo::HIGH_CUT, "High cut"),
    (echo::DUCKING, "Ducking"),
    (echo::MIX, "Mix"),
];

/// The second row of the knobs.
const LOOP: [(usize, &str); 4] = [
    (echo::DRIVE, "Drive"),
    (echo::MODULATION, "Modulation"),
    (echo::MOD_RATE, "Mod rate"),
    (echo::DIFFUSION, "Diffusion"),
];

const FROZEN: &str = "Freeze holds the loop. Turn Freeze off.";
const SYNCED: &str = "Sync sets the time. Set Sync to Off.";
const NO_SYNC: &str = "Triplet needs Sync.";
const NO_MODULATION: &str = "Modulation is 0.";
const SHORT: &str = "The time is under 40 ms.";
const REVERSED: &str = "Reverse has no modulation and no diffusion.";

/// A note value: the step of Sync and the switch Triplet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Note {
    step: usize,
    is_triplet: bool,
}

impl Note {
    /// Give the 12 note values from the shortest to the longest one. A
    /// dotted triplet is as long as a straight note: it is not in the list.
    fn all() -> Vec<Self> {
        let mut notes: Vec<Self> = (1..echo::SYNC_STEPS.len())
            .flat_map(|step| [false, true].map(|is_triplet| Self { step, is_triplet }))
            .filter(|note| !(note.is_triplet && echo::SYNC_STEPS[note.step].ends_with("dotted")))
            .collect();
        notes.sort_by(|a, b| a.beats().total_cmp(&b.beats()));
        notes
    }

    fn beats(self) -> f64 {
        echo::note_beats(self.step, self.is_triplet)
    }

    fn name(self) -> String {
        let name = echo::SYNC_STEPS[self.step];
        if self.is_triplet {
            format!("{name} triplet")
        } else {
            name.to_owned()
        }
    }

    /// Give the place in [`Self::all`] of the note value that is nearest to a
    /// length in quarter notes.
    fn nearest(beats: f64) -> usize {
        let distance = |note: &Self| (note.beats() / beats.max(1e-6)).ln().abs();
        let notes = Self::all();
        let near =
            (0..notes.len()).min_by(|a, b| distance(&notes[*a]).total_cmp(&distance(&notes[*b])));
        near.unwrap_or(0)
    }

    /// Give the parameter changes that set the note value.
    fn changes(self) -> Vec<(usize, f32)> {
        vec![
            (echo::SYNC, self.step as f32),
            (echo::TRIPLET, f32::from(u8::from(self.is_triplet))),
        ]
    }
}

/// Show the panel of a delay. In the large view (`large`) the pictures fill
/// the window.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let infos = model_params(device);
    let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
    let values: Vec<f32> = (0..infos.len()).map(value).collect();
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let bpm = controller.tempo_at_position();
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let response = echo::Response::new(&values, bpm, rate);
    let panel = Panel {
        controller,
        id: device.id,
        infos,
        repeats: response.repeats(),
        response,
        values,
        bpm,
        rate,
        large,
        scale: match (large, one_row) {
            (false, _) => KNOB_SCALE,
            (true, false) => 1.0,
            (true, true) => (KNOB_SCALE * width / ONE_ROW_WIDTH).min(1.0),
        },
    };
    // The pictures take the room that the other rows leave.
    let gap = ui.spacing().item_spacing.y;
    let rows = if one_row { 1.0 } else { 2.0 };
    let rest = ROW + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.with_knobs(|knobs| {
            panel.switches(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.filter_picture(ui, vec2(width - time - GAP, height), actions);
            });
            if one_row {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = KNOB_GAP;
                    panel.knobs(ui, knobs, &MAIN, actions);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(MARK, panel.knob_height()), Sense::hover());
                    let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
                    ui.painter().vline(rect.center().x, rect.y_range(), line);
                    panel.knobs(ui, knobs, &LOOP, actions);
                });
            } else {
                for list in [&MAIN[..], &LOOP[..]] {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = KNOB_GAP;
                        panel.knobs(ui, knobs, list, actions);
                    });
                }
            }
        });
    });
    if large_view::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The knobs of the panel.
type PanelKnobs<'a> =
    Knobs<'a, &'a dyn Fn(usize) -> Option<LearnTarget>, &'a dyn Fn(usize, f32) -> Action>;

/// The things that the rows need.
struct Panel<'a> {
    controller: &'a Controller,
    id: DeviceId,
    infos: &'static [ParamInfo],
    /// The numbers of the pictures.
    response: echo::Response,
    repeats: Vec<Repeat>,
    /// All parameter values.
    values: Vec<f32>,
    /// The tempo at the position of the song in quarter notes per minute.
    bpm: f64,
    /// The sample rate in Hz.
    rate: f32,
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

/// The two lanes of the time picture.
#[derive(Clone, Copy)]
struct Lanes {
    rect: Rect,
}

impl Lanes {
    /// Give the y position of the end of a bar of a side (0: left, up) for a gain.
    fn y(self, side: usize, gain: f32) -> f32 {
        let part = (1.0 - gain_to_db(gain) / FLOOR_DB).clamp(0.0, 1.0);
        let up = if side == 0 { -1.0 } else { 1.0 };
        self.rect.center().y + up * part * self.rect.height() / 2.0
    }

    /// Give the gain at a y position. The centre line is silence.
    fn gain(self, side: usize, y: f32) -> f32 {
        let up = if side == 0 { -1.0 } else { 1.0 };
        let part = up * (y - self.rect.center().y) / (self.rect.height() / 2.0);
        if part <= 0.0 {
            0.0
        } else {
            db_to_gain(FLOOR_DB * (1.0 - part))
        }
    }
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("delay", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    fn is_on(&self, index: usize) -> bool {
        self.values[index] >= 0.5
    }

    /// Give the note value, or `None` if Sync is off.
    fn note(&self) -> Option<Note> {
        let step = self.values[echo::SYNC] as usize;
        (step > 0).then(|| Note {
            step: step.min(echo::SYNC_STEPS.len() - 1),
            is_triplet: self.is_on(echo::TRIPLET),
        })
    }

    /// Give a value as text, for example `35 %`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::DeviceParam(self.id, index, self.infos[index].clamp(value))
    }

    /// Give the action that sets some values in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Option<Action> {
        let is_new = |(index, value): &(usize, f32)| self.values[*index] != *value;
        (changes.iter().any(is_new)).then_some(Action::EditDevice(self.id, label, changes))
    }

    /// Give the action that turns a switch.
    fn toggle(&self, label: &'static str, index: usize) -> Option<Action> {
        let to = if self.is_on(index) { 0.0 } else { 1.0 };
        self.edit(label, vec![(index, to)])
    }

    /// Give the action of a double-click on the handle of a parameter.
    fn reset(&self, index: usize) -> Option<Action> {
        let default = |index: usize| (index, self.infos[index].default);
        let changes = if index == echo::TIME && self.note().is_some() {
            vec![default(echo::SYNC), default(echo::TRIPLET)]
        } else {
            vec![default(index)]
        };
        self.edit("Reset delay value", changes)
    }

    /// Give the action that sets the note value, or Sync off for `None`.
    fn set_note(&self, note: Option<Note>) -> Option<Action> {
        let changes = note.map_or_else(|| vec![(echo::SYNC, 0.0)], Note::changes);
        self.edit("Delay note value", changes)
    }

    /// Tell why a control is dim, or `None`.
    fn reason(&self, index: usize) -> Option<&'static str> {
        const FREE: [usize; 5] = [
            echo::FREEZE,
            echo::MIX,
            echo::DUCKING,
            echo::WIDTH,
            echo::PING_PONG,
        ];
        let is_blur = index == echo::DIFFUSION;
        let is_swing = index == echo::MODULATION || index == echo::MOD_RATE;
        if self.is_on(echo::FREEZE) && !FREE.contains(&index) {
            Some(FROZEN)
        } else if index == echo::TIME && self.note().is_some() {
            Some(SYNCED)
        } else if index == echo::TRIPLET && self.note().is_none() {
            Some(NO_SYNC)
        } else if (is_blur || is_swing) && self.is_on(echo::REVERSE) {
            Some(REVERSED)
        } else if index == echo::MOD_RATE && self.values[echo::MODULATION] == 0.0 {
            Some(NO_MODULATION)
        } else if is_blur && !self.response.has_diffusion() {
            Some(SHORT)
        } else {
            None
        }
    }

    /// Make the knobs and give them to `show`.
    fn with_knobs(&self, show: impl FnOnce(&PanelKnobs<'_>)) {
        let id = self.id;
        let learn = |index| Some(LearnTarget::Device(id, index));
        let action = |index, value| Action::DeviceParam(id, index, value);
        let target = ParamTarget {
            learn: &learn as &dyn Fn(usize) -> Option<LearnTarget>,
            action: &action as &dyn Fn(usize, f32) -> Action,
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let reasons = |index: usize| self.reason(index);
        let salt = self.part_id("knobs");
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        show(&knobs);
    }

    fn knobs(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        for (index, label) in list {
            let response = knobs.control_labeled(ui, *index, label, actions);
            if let Some(response) = response {
                response.hint(control_hint(*index));
            }
        }
    }

    /// Show the note value, the character, the switches and Large.
    fn switches(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            let spacing = ui.spacing_mut();
            spacing.item_spacing.x = 3.0;
            spacing.interact_size.y = ROW;
            spacing.button_padding.x = 3.0;
            self.note_menu(ui, knobs, actions);
            let is_on = |index| self.is_on(index);
            let digital = is_on(echo::CHARACTER);
            let to_digital = |value: f32| self.edit("Character", vec![(echo::CHARACTER, value)]);
            let buttons = [
                ("3", 20.0, echo::TRIPLET, is_on(echo::TRIPLET)),
                ("Tape", 40.0, echo::CHARACTER, !digital),
                ("Digital", 48.0, echo::CHARACTER, digital),
                ("Ping-pong", 68.0, echo::PING_PONG, is_on(echo::PING_PONG)),
                ("Reverse", 56.0, echo::REVERSE, is_on(echo::REVERSE)),
                ("Freeze", 52.0, echo::FREEZE, is_on(echo::FREEZE)),
            ];
            for (name, width, index, is_selected) in buttons {
                let reason = self.reason(index);
                let response = ui.add_enabled_ui(reason.is_none(), |ui| {
                    let button = Button::new(name).selected(is_selected);
                    ui.add_sized(vec2(width, ROW), button)
                });
                let response = response.inner.hint(control_hint(index));
                let response = response.why(reason.unwrap_or_default());
                if knobs.attach(ui, &response, index, actions) && response.clicked() {
                    actions.extend(match name {
                        "Tape" => to_digital(0.0),
                        "Digital" => to_digital(1.0),
                        "3" => self.toggle("Triplet", index),
                        _ => self.toggle(self.infos[index].name, index),
                    });
                }
            }
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the menu of the note values. It sets Sync and Triplet together.
    fn note_menu(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let reason = self.reason(echo::SYNC);
        let text = self
            .note()
            .map_or_else(|| "Sync off".to_owned(), Note::name);
        let shown = ui.add_enabled_ui(reason.is_none(), |ui| {
            // The box adds its icon and its margins to the width of the text.
            ui.set_width(NOTE_WIDTH);
            ComboBox::from_id_salt(self.part_id("note"))
                .width(NOTE_WIDTH)
                .height(320.0)
                .truncate()
                .selected_text(text.as_str())
                .show_ui(ui, |ui| self.notes(ui, "Off", actions))
                .response
        });
        let response = shown.inner;
        response.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Delay note value");
            info.current_text_value = Some(text.clone());
            info
        });
        let response = response.hint(control_hint(echo::SYNC));
        let response = response.why(reason.unwrap_or_default());
        knobs.attach(ui, &response, echo::SYNC, actions);
    }

    /// Show the items of the note values with `off` for the free time.
    fn notes(&self, ui: &mut Ui, off: &str, actions: &mut Vec<Action>) {
        let now = self.note();
        let items = std::iter::once(None).chain(Note::all().into_iter().map(Some));
        for note in items {
            let name = note.map_or_else(|| off.to_owned(), Note::name);
            if ui.selectable_label(note == now, name).clicked() {
                actions.extend(self.set_note(note));
                ui.close();
            }
        }
    }

    /// Give the time axis in seconds: the time to the last loud repeat. While a
    /// button of the mouse is down the axis stays, so a handle follows the pointer.
    fn span(&self, ui: &Ui) -> f32 {
        let id = self.part_id("span");
        let is_down = ui.input(|i| i.pointer.any_down());
        if is_down && let Some(span) = ui.data(|d| d.get_temp::<f32>(id)) {
            return span;
        }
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
        ui.data_mut(|d| d.insert_temp(id, span));
        span
    }

    /// Give the grid of the time picture in notes at the tempo of the song, or
    /// `None` for seconds.
    fn beat_grid(&self, seconds: f32, width: f32, space: f32) -> Option<Vec<(f32, String)>> {
        self.note()?;
        let beat = (60.0 / self.bpm) as f32;
        let step = (-3..8)
            .map(|power| 2.0_f32.powi(power))
            .find(|step| step * beat / seconds * width >= space)?;
        let count = (seconds / (step * beat)) as usize;
        let grid = (1..=count).map(|n| {
            let beats = n as f32 * step;
            (beats * beat, beats_text(beats))
        });
        Some(grid.collect())
    }

    /// Show the repeats over the time, with the handles "T" (time and mix),
    /// "R" (time of the right side) and "F" (feedback).
    fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let seconds = self.span(ui);
        let font = small_mono(ui.style());
        let grid = self.beat_grid(seconds, size.x, 3.8 * font.size);
        let plot = TimePlot {
            size,
            seconds,
            bend: 1.0,
            range_db: (0.0, FLOOR_DB),
            levels: &[],
            grid: grid.as_deref(),
            sense: Sense::click(),
            font,
        };
        let (response, axes) = plot.show(ui);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Delay time picture")
        });
        let lanes = Lanes { rect: axes.rect };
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
        let mix = self.values[echo::MIX];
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
                vec![(echo::TIME, self.infos[echo::TIME].clamp(seconds))]
            };
            let mix = -place.y * MIX_PER_DRAG;
            changes.push((echo::MIX, self.infos[echo::MIX].clamp(mix)));
            actions.push(Action::DeviceParams(self.id, changes));
        }
        let mix = self.text(echo::MIX);
        let ms = format!("{:.0} ms", time * 1_000.0);
        let (name, long, reset) = match self.note() {
            Some(note) => {
                let name = note.name();
                let long = format!("{name} ({ms} at {:.0} BPM)", self.bpm);
                (format!("{name} · {ms}"), long, "1/8 dotted")
            }
            None => (self.text(echo::TIME), self.text(echo::TIME), "250 ms"),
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
            actions.push(self.set(echo::RIGHT_TIME, ratio));
        }
        let value = self.text(echo::RIGHT_TIME);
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
            actions.push(self.set(echo::FEEDBACK, value));
        }
        let value = percent(self.values[echo::FEEDBACK]);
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
    fn or_frozen(&self, text: String) -> String {
        if self.is_on(echo::FREEZE) {
            FROZEN.to_owned()
        } else {
            text
        }
    }

    /// Give the value of the parameter `index` at which `under` changes from
    /// `true` to `false`.
    fn search(&self, index: usize, under: impl Fn(&echo::Response) -> bool) -> f32 {
        let info = &self.infos[index];
        let mut values = self.values.clone();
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

    /// Change the feedback with the wheel over `response`.
    fn turn_feedback(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = wheel::turn_points(ui, response, self.part_id("wheel"));
        if wheel != 0.0 && !self.is_on(echo::FREEZE) {
            let value = self.values[echo::FEEDBACK] + wheel * FEEDBACK_PER_POINT;
            actions.push(self.set(echo::FEEDBACK, value));
        }
    }

    /// Give the text of the repeat under the pointer.
    fn repeat_at(&self, axes: &TimeAxes, at: Pos2) -> Option<String> {
        if self.is_on(echo::FREEZE) || !axes.rect.contains(at) {
            return None;
        }
        let side = usize::from(at.y > axes.rect.center().y);
        let limit = db_to_gain(FLOOR_DB);
        let far = |repeat: &&Repeat| (axes.x(repeat.seconds) - at.x).abs();
        let repeat = (self.repeats.iter())
            .filter(|repeat| repeat.gains[side] > limit)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .filter(|repeat| far(repeat) < REPEAT)?;
        let place = if repeat.gains[0] == repeat.gains[1] {
            "both sides"
        } else {
            ["left", "right"][side]
        };
        Some(format!(
            "Repeat {}: {:.3} s, {:.1} dB, {place}, {} to {}",
            repeat.number,
            repeat.seconds,
            gain_to_db(repeat.gains[side]),
            hz_text(repeat.band.0),
            hz_text(repeat.band.1),
        ))
    }

    /// Paint the repeats, the dry sound, the names of the lanes and the live bars.
    fn paint_time(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let font = label_font(ui.style());
        let centre = rect.center().y;
        if self.is_on(echo::FREEZE) {
            let color = accent.gamma_multiply(0.25);
            let held = self.response.held();
            for (side, end) in held.map(|seconds| axes.x(seconds)).into_iter().enumerate() {
                let edge = [rect.top(), rect.bottom()][side];
                let y = centre + 0.7 * (edge - centre);
                let band = Rect::from_two_pos(pos2(rect.left(), y), pos2(end, centre));
                painter.rect_filled(band, 0.0, color);
                painter.hline(band.x_range(), y, Stroke::new(1.5, accent));
                painter.vline(end, band.y_range(), Stroke::new(1.5, accent));
            }
            let middle = (rect.left() + axes.x(held[0]).min(rect.right())) / 2.0;
            let at = pos2(middle, (centre + rect.top()) / 2.0);
            painter.text(at, Align2::CENTER_CENTER, "Frozen", font.clone(), ink);
        } else {
            let windows = (self.is_on(echo::REVERSE)).then(|| self.response.windows());
            for repeat in &self.repeats {
                for side in 0..2 {
                    let y = lanes.y(side, repeat.gains[side]);
                    if (y - centre).abs() < 0.5 {
                        continue;
                    }
                    let color = accent.gamma_multiply(brightness(repeat.band.1));
                    let x = axes.x(repeat.seconds);
                    let shape = if let Some(windows) = windows {
                        let end = axes.x(repeat.seconds + windows[side]);
                        // Each turn through the loop turns the sound around again.
                        let peak = if repeat.number % 2 == 1 { end } else { x };
                        vec![pos2(x, centre), pos2(peak, y), pos2(end, centre)]
                    } else {
                        let half = REPEAT / 2.0;
                        let soft = half + axes.x(2.0 * repeat.spread) - rect.left();
                        vec![
                            pos2(x - soft, centre),
                            pos2(x - half, y),
                            pos2(x + half, y),
                            pos2(x + soft, centre),
                        ]
                    };
                    painter.add(Shape::convex_polygon(shape, color, Stroke::NONE));
                }
            }
        }
        painter.hline(
            rect.x_range(),
            centre,
            Stroke::new(1.0, ink.gamma_multiply(0.5)),
        );
        // The dry sound is next to the live bar.
        let dry = lanes.y(0, self.response.dry())..=lanes.y(1, self.response.dry());
        painter.vline(rect.left() + BAR + 1.0, dry, Stroke::new(1.5, ink));
        let x = rect.right() - BAR - 4.0;
        for (name, y, align) in [
            ("L", rect.top() + 2.0, Align2::RIGHT_TOP),
            ("R", rect.bottom() - 2.0, Align2::RIGHT_BOTTOM),
        ] {
            painter.text(pos2(x, y), align, name, font.clone(), ink);
        }
        picture::live_bars(ui, self.controller, self.id, rect, |db| axes.y(db));
    }

    /// Show the filter of the loop for one and for four turns, with the
    /// handles of the two cuts.
    fn filter_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[-6.0, -12.0, -18.0],
            foot: GRIP.y + 1.0,
            ..FrequencyPlot::new(size, FILTER_DB)
        };
        let (response, axes) = plot.show(ui, |hz| self.response.loop_db(hz, TURNS[0]));
        response.widget_info(|| {
            let text = "Delay filter picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The filter of the loop: repeat 2 went through it once (2), repeat 5 four times \
             (5). Repeat 1 has no filter.\nRight-click for the menu.",
        );
        if ui.is_rect_visible(axes.rect) {
            self.paint_filter(ui, &axes);
        }
        let mut tags = Vec::new();
        for (index, name, text) in [
            (echo::LOW_CUT, "Low cut handle", "<"),
            (echo::HIGH_CUT, "High cut handle", ">"),
        ] {
            let info = &self.infos[index];
            let value = self.values[index];
            let edge = if index == echo::LOW_CUT {
                info.min
            } else {
                info.max
            };
            let at = pos2(axes.x(value), axes.rect.bottom() - GRIP.y / 2.0);
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off: value == edge || self.is_on(echo::FREEZE),
                cursor: CursorIcon::ResizeHorizontal,
            };
            let shown = self.handle(ui, axes.rect, &spot, at, actions);
            if let Some(place) = shown.place {
                actions.push(self.set(index, axes.hz(place.x)));
            }
            let text = format!("{} {}", info.name, self.text(index));
            if shown.hot {
                tags.push((shown.grip, text.clone()));
            }
            shown.response.hint_with(|| {
                self.or_frozen(format!(
                    "{text}: it acts on each turn through the loop\nDrag: frequency. Shift: \
                     fine. Double-click: {}.",
                    info.format(info.default)
                ))
            });
        }
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Paint the thin curve of four turns and the numbers of the repeats.
    fn paint_filter(&self, ui: &Ui, axes: &FrequencyAxes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let ink = ui.visuals().text_color();
        // Not limited to the picture: the line leaves it at its edge.
        let height = rect.height() / (axes.top_db - axes.bottom_db);
        let y = |db: f32| rect.top() + (axes.top_db - db) * height;
        let line: Vec<Pos2> = (0..=rect.width() as usize / 2)
            .map(|step| rect.left() + (step * 2) as f32)
            .map(|x| pos2(x, y(self.response.loop_db(axes.hz(x), TURNS[1]))))
            .collect();
        painter.add(Shape::line(line, Stroke::new(1.0, ink.gamma_multiply(0.7))));
        // The numbers are at the falling side of the high cut.
        let font = label_font(ui.style());
        let middle = axes.x(self.response.middle_hz());
        for (turns, db, align) in [
            (TURNS[0], -4.0, Align2::LEFT_BOTTOM),
            (TURNS[1], -10.0, Align2::RIGHT_TOP),
        ] {
            let level = |x: f32| self.response.loop_db(axes.hz(x), turns);
            let steps = (rect.right() - middle).max(0.0) as usize;
            let falls = (0..steps).map(|n| middle + n as f32);
            let x = falls.into_iter().find(|x| level(*x) < db);
            let x = x.unwrap_or(rect.right() - 10.0);
            let at = pos2(x, y(level(x)));
            painter.text(at, align, (turns + 1).to_string(), font.clone(), ink);
        }
    }

    /// Show a handle and take its drag from `place`, its wheel and its double-click.
    fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
    ) -> Shown {
        let mut shown = picture::handle(ui, room, self.part_id(spot.name), spot, place, || {
            self.infos[spot.index].to_normalized(self.values[spot.index])
        });
        if self.is_on(echo::FREEZE) {
            shown.place = None;
        } else if shown.response.double_clicked() {
            actions.extend(self.reset(spot.index));
        }
        let is_cut = spot.index == echo::LOW_CUT || spot.index == echo::HIGH_CUT;
        if !is_cut {
            self.turn_feedback(ui, &shown.response, actions);
        }
        shown.response.context_menu(|ui| self.menu(ui, actions));
        shown
    }

    /// Show the menu of the pictures: the note values, the character and the switches.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let is_free = !self.is_on(echo::FREEZE);
        ui.add_enabled_ui(is_free, |ui| {
            self.notes(ui, "Sync off", actions);
            ui.separator();
            for (name, value) in [("Tape", 0.0), ("Digital", 1.0)] {
                let is_now = self.values[echo::CHARACTER] == value;
                if ui.radio(is_now, name).clicked() {
                    actions.extend(self.edit("Character", vec![(echo::CHARACTER, value)]));
                    ui.close();
                }
            }
        });
        ui.separator();
        for index in [echo::PING_PONG, echo::REVERSE, echo::FREEZE] {
            let name = self.infos[index].name;
            let mut on = self.is_on(index);
            let is_enabled = self.reason(index).is_none();
            let item = ui.add_enabled(is_enabled, egui::Checkbox::new(&mut on, name));
            if item.clicked() {
                actions.extend(self.toggle(name, index));
                ui.close();
            }
        }
        ui.separator();
        let is_apart = is_free && self.values[echo::RIGHT_TIME] != 1.0;
        let link = Button::new("Link the right time");
        if ui.add_enabled(is_apart, link).clicked() {
            actions.extend(self.reset(echo::RIGHT_TIME));
            ui.close();
        }
    }

    /// Do the keys of the panel: Left and Right select the next note value
    /// or change the free time by a semitone step, Up and Down change the mix,
    /// Page Up and Page Down the feedback, Enter turns Freeze on or off.
    /// Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        if enter {
            actions.extend(self.toggle("Freeze", echo::FREEZE));
        }
        let is_free = !self.is_on(echo::FREEZE);
        if along != 0.0 && is_free {
            if let Some(note) = self.note() {
                let notes = Note::all();
                let to = Note::nearest(note.beats()) as f32 + along;
                let to = to.clamp(0.0, (notes.len() - 1) as f32) as usize;
                actions.extend(self.set_note(Some(notes[to])));
            } else {
                let step = along * if fine { 0.1 } else { 1.0 };
                let time = self.values[echo::TIME] * 2.0_f32.powf(step / 12.0);
                actions.push(self.set(echo::TIME, time));
            }
        }
        let step = if fine { 0.01 } else { 0.05 };
        if up != 0.0 {
            actions.push(self.set(echo::MIX, self.values[echo::MIX] + up * step));
        }
        if page != 0.0 && is_free {
            let value = self.values[echo::FEEDBACK] + page * step;
            actions.push(self.set(echo::FEEDBACK, value));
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

/// Give the strength of the color for the upper end of the band of a repeat:
/// 500 Hz is weak, 20 kHz is full.
fn brightness(hz: f32) -> f32 {
    let part = (hz / 500.0).ln() / 40.0_f32.ln();
    0.35 + 0.65 * part.clamp(0.0, 1.0)
}

/// Give a length in quarter notes as a short text: `1/8`, `3/4`, `2 bars`.
fn beats_text(beats: f32) -> String {
    if beats % 4.0 == 0.0 {
        let bars = beats / 4.0;
        return format!("{bars} bar{}", if bars == 1.0 { "" } else { "s" });
    }
    let (mut count, mut unit) = (beats, 4);
    while count.fract() != 0.0 && unit < 64 {
        count *= 2.0;
        unit *= 2;
    }
    format!("{count:.0}/{unit}")
}

/// Give a part of 1 as a text in percent.
fn percent(part: f32) -> String {
    format!("{:.0} %", part * 100.0)
}

/// Give a frequency as a short text: `150 Hz`, `5.7 kHz`.
fn hz_text(hz: f32) -> String {
    if hz < 1_000.0 {
        format!("{hz:.0} Hz")
    } else {
        format!("{:.1} kHz", hz / 1_000.0)
    }
}

/// Tell what a control does.
fn control_hint(index: usize) -> &'static str {
    match index {
        echo::SYNC => "The time as a note value at the tempo of the song, or Off for a free time",
        echo::TIME => "Time: the time between two repeats while Sync is off",
        echo::FEEDBACK => "Feedback: the level of each next repeat",
        echo::PING_PONG => "Ping-pong: the repeats go from the left side to the right side",
        echo::LOW_CUT => "Low cut: each turn through the loop removes more low sound",
        echo::HIGH_CUT => "High cut: each turn through the loop removes more high sound",
        echo::MIX => "Mix: the dry sound against the repeats",
        echo::TRIPLET => "Triplet: the time is 2/3 of the note value",
        echo::RIGHT_TIME => "Right time: the time of the right side, as a part of the left one",
        echo::WIDTH => "Width: 0 % is a mono echo",
        echo::CHARACTER => {
            "Tape: soft drive, wow and flutter, a time change bends the pitch. Digital: hard \
             drive, a sine, a time change has no pitch bend."
        }
        echo::DRIVE => "Drives the loop. Loud sounds get quieter repeats.",
        echo::MODULATION => "Moves the time a little, so the pitch of the repeats moves",
        echo::MOD_RATE => "Mod rate: the speed of the modulation",
        echo::DIFFUSION => "Diffusion: each repeat gets softer and wider. The beat stays",
        echo::REVERSE => "Reverse: each part of the sound comes back backwards",
        echo::FREEZE => {
            "Hold the loop without an end (Enter). New sound does not go into it. An export \
             ends after its tail time"
        }
        _ => "Ducking: the repeats go down while the input is loud",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_values_have_an_order_and_names() {
        let names: Vec<String> = Note::all().into_iter().map(Note::name).collect();
        let wanted = [
            "1/16 triplet",
            "1/16",
            "1/8 triplet",
            "1/8",
            "1/4 triplet",
            "1/8 dotted",
            "1/4",
            "1/2 triplet",
            "1/4 dotted",
            "1/2",
            "1 bar triplet",
            "1 bar",
        ];
        assert_eq!(names, wanted);
        for (n, note) in Note::all().into_iter().enumerate() {
            assert_eq!(Note::nearest(note.beats() * 1.04), n);
        }
        // A dotted triplet is the straight note.
        assert_eq!(Note::nearest(echo::note_beats(3, true)), 3);
    }

    #[test]
    fn the_grid_has_texts_in_notes_and_bars() {
        let texts = [0.125, 0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0].map(beats_text);
        let wanted = [
            "1/32", "1/16", "1/8", "1/4", "3/8", "2/4", "3/4", "1 bar", "6/4", "2 bars",
        ];
        assert_eq!(texts, wanted);
    }

    #[test]
    fn the_lanes_find_the_gain_of_a_place() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 120.0));
        let lanes = Lanes { rect };
        assert_eq!([lanes.y(0, 1.0), lanes.y(1, 1.0)], [20.0, 140.0]);
        assert_eq!(lanes.y(0, 0.0), 80.0);
        for side in 0..2 {
            let gain = lanes.gain(side, lanes.y(side, 0.2));
            assert!((gain - 0.2).abs() < 1e-3, "{gain}");
            assert_eq!(lanes.gain(side, 80.0), 0.0);
        }
    }

    #[test]
    fn a_dull_repeat_is_weak() {
        assert_eq!([400.0, 20_000.0].map(brightness), [0.35, 1.0]);
        assert_eq!([150.0, 5_700.0].map(hz_text), ["150 Hz", "5.7 kHz"]);
    }
}

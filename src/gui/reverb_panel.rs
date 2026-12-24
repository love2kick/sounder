//! The panel of the reverb: the type, two pictures and the knobs.
//!
//! The rows: the types with Freeze and Large, the two pictures, and the knobs
//! in two rows (one row in a wide large view). The picture of the time has the
//! early reflections as lines and the tail as an area that falls to -90 dB.
//! The picture of the frequency has the decay time over the frequency and the
//! two cuts. All numbers come from the tables, the gains and the filters of the
//! engine ([`reverb::Response`]). The bars at the edges of the time picture are
//! the live level of the wet sound and the live ducking.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Sense,
    Shape, Stroke, Ui, Vec2, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::reverb::{self, Kind};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::graphs::{self, FrequencyAxes, FrequencyPlot, TimeAxes, TimePlot};
use sounder_ui::handle::{self, GRIP, Grip, Tag};

use super::actions::Action;
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::theme::Palette;
use super::{label_font, label_mono, large_view, small_mono};
use crate::controller::Controller;

/// The width of the panel in points.
pub const WIDTH: f32 = 480.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.61;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a type in points.
const TYPE_BUTTON: Vec2 = vec2(60.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 880.0;

/// The space around a handle that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The width of a live bar in points.
const BAR: f32 = 4.0;

/// The level in dB at the bottom of the time picture. A tail starts at -10 to
/// -35 dB, so the end of its decay is in the picture.
const FLOOR_DB: f32 = -90.0;

/// The change of the level in dB in the decay time.
const DECAY_DB: f32 = -60.0;

/// The bend of the time axis: the early reflections get more room.
const BEND: f32 = 0.5;

/// The shortest time axis in seconds.
const SHORTEST_SPAN: f32 = 0.5;

/// The size of the room for one point of the wheel: 2 % for a step.
const SIZE_PER_POINT: f32 = 0.0005;

/// The size of the room for one point of a drag.
const SIZE_PER_DRAG: f32 = 0.005;

/// The points of the decay curve that the panel calculates.
const CURVE_POINTS: usize = 72;

/// The lowest and the highest frequency of the pictures in Hz.
const HZ: (f32, f32) = (20.0, 20_000.0);

/// The plot units for a factor of 2 of the decay time.
const OCTAVE: f32 = 6.0;

/// The top and the bottom of the frequency picture in plot units.
const FACTORS: (f32, f32) = (8.0, -18.0);

/// The cut in dB at the bottom of the frequency picture.
const CUT_FLOOR_DB: f32 = -24.0;

/// The frequencies in Hz of the lines "L", the tail and "H" of the time picture.
const LINES_HZ: [f32; 3] = [100.0, 1_000.0, 8_000.0];

/// The first row of the knobs: the parameters and their labels.
const SPACE: [(usize, &str); 8] = [
    (reverb::DECAY, "Decay"),
    (reverb::SIZE, "Size"),
    (reverb::PRE_DELAY, "Pre-delay"),
    (reverb::DIFFUSION, "Diffusion"),
    (reverb::MODULATION, "Modulation"),
    (reverb::BALANCE, "Balance"),
    (reverb::WIDTH, "Width"),
    (reverb::MIX, "Mix"),
];

/// The second row of the knobs.
const TONE: [(usize, &str); 7] = [
    (reverb::LOW_DECAY, "Low decay"),
    (reverb::LOW_FREQ, "Low freq"),
    (reverb::DAMPING, "Damping"),
    (reverb::HIGH_FREQ, "High freq"),
    (reverb::LOW_CUT, "Low cut"),
    (reverb::HIGH_CUT, "High cut"),
    (reverb::DUCKING, "Ducking"),
];

/// The parameters that act only on a tail that decays.
const TAIL_PARAMS: [usize; 7] = [
    reverb::DECAY,
    reverb::DIFFUSION,
    reverb::MODULATION,
    reverb::LOW_DECAY,
    reverb::LOW_FREQ,
    reverb::DAMPING,
    reverb::HIGH_FREQ,
];

const ONLY_CLASSIC: &str =
    "Classic has only Size, Damping, Width, Pre-delay and Mix. Select another type.";
const FROZEN: &str = "Freeze holds the tail. Turn Freeze off.";
const NO_TAIL: &str = "Balance is at early only: the tail is off.";
const NO_LOW: &str = "Low decay is 1.0x.";
const NO_HIGH: &str = "Damping is 0.";

/// Show the panel of a reverb. In the large view (`large`) the pictures fill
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
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let panel = Panel {
        controller,
        id: device.id,
        infos,
        kind: Kind::from_value(values[reverb::TYPE]),
        response: reverb::Response::new(&values, rate),
        values,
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
    let rest = TYPE_BUTTON.y + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.with_knobs(|knobs| {
            panel.types(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.tone_picture(ui, vec2(width - time - GAP, height), actions);
            });
            if one_row {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = KNOB_GAP;
                    panel.knobs(ui, knobs, &SPACE, actions);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(MARK, panel.knob_height()), Sense::hover());
                    let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
                    ui.painter().vline(rect.center().x, rect.y_range(), line);
                    panel.knobs(ui, knobs, &TONE, actions);
                });
            } else {
                for list in [&SPACE[..], &TONE[..]] {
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
    kind: Kind,
    /// The numbers of the pictures.
    response: reverb::Response,
    /// All parameter values.
    values: Vec<f32>,
    /// The sample rate in Hz.
    rate: f32,
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("reverb", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    fn is_classic(&self) -> bool {
        self.kind == Kind::Classic
    }

    fn is_frozen(&self) -> bool {
        !self.is_classic() && self.values[reverb::FREEZE] >= 0.5
    }

    /// Tell if the balance leaves no tail.
    fn is_early_only(&self) -> bool {
        !self.is_classic() && self.values[reverb::BALANCE] <= -1.0
    }

    /// Give a value as text, for example `2.00 s`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::DeviceParam(self.id, index, self.infos[index].clamp(value))
    }

    /// Give the action that sets one value in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, index: usize, value: f32) -> Option<Action> {
        (self.values[index] != value)
            .then(|| Action::EditDevice(self.id, label, vec![(index, value)]))
    }

    /// Give the action that sets one value to its default.
    fn reset(&self, index: usize) -> Option<Action> {
        self.edit("Reset reverb value", index, self.infos[index].default)
    }

    fn set_kind(&self, kind: Kind) -> Option<Action> {
        self.edit("Reverb type", reverb::TYPE, kind.value())
    }

    /// Give the action of the button Freeze and of Enter. Classic has no freeze.
    fn toggle_freeze(&self) -> Option<Action> {
        let to = if self.is_frozen() { 0.0 } else { 1.0 };
        (!self.is_classic()).then(|| self.edit("Freeze", reverb::FREEZE, to))?
    }

    /// Give the parameter that sets the length of the tail.
    fn length_param(&self) -> usize {
        if self.is_classic() {
            reverb::SIZE
        } else {
            reverb::DECAY
        }
    }

    /// Give the decay time in seconds of the tail on the picture (1 kHz).
    fn length(&self) -> f32 {
        self.response.decay_seconds(LINES_HZ[1])
    }

    /// Give the action that sets the decay time in seconds of the tail on the
    /// picture. The damping makes it a little shorter than Decay.
    fn set_length(&self, seconds: f32) -> Action {
        let index = self.length_param();
        let value = self.search(index, |response| {
            response.decay_seconds(LINES_HZ[1]) < seconds
        });
        self.set(index, value)
    }

    /// Give the value of the parameter `index` at which `under` changes from
    /// `true` to `false`.
    fn search(&self, index: usize, under: impl Fn(&reverb::Response) -> bool) -> f32 {
        let info = &self.infos[index];
        let mut values = self.values.clone();
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            values[index] = info.from_normalized(middle);
            if under(&reverb::Response::new(&values, self.rate)) {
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

    /// Tell why a control is dim, or `None`.
    fn reason(&self, index: usize) -> Option<&'static str> {
        if self.is_classic() {
            return (index >= reverb::DECAY).then_some(ONLY_CLASSIC);
        }
        let shapes_tail = TAIL_PARAMS.contains(&index);
        if shapes_tail && self.is_early_only() {
            Some(NO_TAIL)
        } else if shapes_tail && self.is_frozen() {
            Some(FROZEN)
        } else if index == reverb::LOW_FREQ && self.values[reverb::LOW_DECAY] == 1.0 {
            Some(NO_LOW)
        } else if index == reverb::HIGH_FREQ && self.values[reverb::DAMPING] == 0.0 {
            Some(NO_HIGH)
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
                response.hint(control_hint(self.kind, *index));
            }
        }
    }

    /// Show the buttons of the types, Freeze and Large.
    fn types(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = TYPE_BUTTON.y;
            for kind in Kind::ALL {
                let button = Button::selectable(kind == self.kind, kind.name());
                let response = ui.add_sized(TYPE_BUTTON, button).hint(kind_hint(kind));
                if knobs.attach(ui, &response, reverb::TYPE, actions) && response.clicked() {
                    actions.extend(self.set_kind(kind));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.large {
                    large_view::button(ui, self.id);
                }
                let button = Button::new("Freeze").selected(self.is_frozen());
                let response = ui.add_enabled_ui(!self.is_classic(), |ui| {
                    ui.add_sized(TYPE_BUTTON, button)
                        .hint(
                            "Hold the tail without an end (Enter). New sound gives only early \
                             reflections. An export ends after its tail time",
                        )
                        .on_disabled_hover_text(ONLY_CLASSIC)
                });
                let response = response.inner;
                if knobs.attach(ui, &response, reverb::FREEZE, actions) && response.clicked() {
                    actions.extend(self.toggle_freeze());
                }
            });
        });
    }

    /// Give the time axis in seconds. While a button of the mouse is down the
    /// axis stays, so a handle follows the pointer.
    fn span(&self, ui: &Ui) -> f32 {
        let id = self.part_id("span");
        let is_down = ui.input(|i| i.pointer.any_down());
        if is_down && let Some(span) = ui.data(|d| d.get_temp::<f32>(id)) {
            return span;
        }
        let decays = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
        let longest = decays.into_iter().fold(self.length(), f32::max);
        let span = (1.25 * (self.response.first_seconds() + longest)).max(SHORTEST_SPAN);
        ui.data_mut(|d| d.insert_temp(id, span));
        span
    }

    /// Show the reflections and the tail over the time, with the handles
    /// "P" (pre-delay), "B" (balance and size) and "D" (decay: here the tail has lost 60 dB).
    fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plot = TimePlot {
            size,
            seconds: self.span(ui),
            bend: BEND,
            range_db: (0.0, FLOOR_DB),
            levels: &[-20.0, -40.0, -60.0, -80.0],
            sense: Sense::click_and_drag(),
            font: small_mono(ui.style()),
        };
        let (response, axes) = plot.show(ui);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Reverb time picture")
        });
        if ui.is_rect_visible(axes.rect) {
            self.paint_time(ui, &axes);
        }
        self.turn_size(ui, &response, actions);
        if response.dragged() && ui.input(|i| i.modifiers.alt) {
            let step = handle::drag_step(ui, &response).x;
            if step != 0.0 {
                let size = self.values[reverb::SIZE] + step * SIZE_PER_DRAG;
                actions.push(self.set(reverb::SIZE, size));
            }
        }
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The sound of a short click. Lines: early reflections. Area: the tail. L and H: the \
             tail at 100 Hz and 8 kHz. Left bar: the wet level now. Right bar: the ducking now.\n\
             Wheel or Alt and drag: size. Right-click for the menu.",
        );

        let mut tags = Vec::new();
        // The length of the tail.
        let index = self.length_param();
        let start = self.response.first_seconds();
        // On the curve, where the tail has lost 60 dB.
        let level = self.response.tail_start().map_or(FLOOR_DB, |(_, db)| db);
        let at = pos2(axes.x(start + self.length()), axes.y(level + DECAY_DB));
        let spot = Spot {
            name: "Decay handle",
            text: "D",
            at,
            index,
            is_off: self.reason(index).is_some(),
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            let seconds = axes.seconds_at(place.x) - start;
            actions.push(self.set_length(seconds));
        }
        let [low, _, high] = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
        let length = self.length();
        let name = self.infos[index].name;
        let value = self.text(index);
        if shown.hot {
            let text = if self.is_classic() {
                format!("Size {value} · {length:.2} s")
            } else {
                format!("Decay {value}")
            };
            tags.push((shown.grip, text));
        }
        shown.response.hint_with(|| {
            format!(
                "{name} {value} (100 Hz {low:.1} s, 8 kHz {high:.1} s)\nDrag: {}. Wheel: size. \
                 Shift: fine steps. Double-click: {}.",
                name.to_lowercase(),
                self.infos[index].format(self.infos[index].default),
            )
        });

        if !self.is_classic() {
            self.balance_handle(ui, &axes, &mut tags, actions);
        }

        // The pre-delay.
        let index = reverb::PRE_DELAY;
        let at = pos2(axes.x(self.values[index]), axes.rect.top() + GRIP.y / 2.0);
        let spot = Spot {
            name: "Pre-delay handle",
            text: "P",
            at,
            index,
            is_off: false,
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            actions.push(self.set(index, axes.seconds_at(place.x)));
        }
        if shown.hot {
            tags.push((shown.grip, format!("Pre-delay {}", self.text(index))));
        }
        shown.response.hint_with(|| {
            format!(
                "Pre-delay {}: the time before the first reflection\nDrag: pre-delay. Wheel: \
                 size. Shift: fine steps. Double-click: {}.",
                self.text(index),
                self.infos[index].format(self.infos[index].default),
            )
        });
        for (grip, text) in tags {
            tag(ui, axes.rect, grip, text);
        }
    }

    /// Show the handle at the start of the tail: up and down moves the
    /// balance (the middle is 0 %), left and right the size.
    fn balance_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let (balance, size) = (self.values[reverb::BALANCE], self.values[reverb::SIZE]);
        // The range has a distance to the handles "P" and "D".
        let room = axes.rect.shrink2(vec2(0.0, 1.5 * GRIP.y));
        let y = room.center().y - balance * room.height() / 2.0;
        let spot = Spot {
            name: "Balance handle",
            text: "B",
            at: pos2(axes.x(self.response.first_seconds()), y),
            index: reverb::BALANCE,
            is_off: self.is_early_only(),
            cursor: CursorIcon::Move,
        };
        // The size moves the handle only a little: the drag has its own scale.
        let place = pos2(size / SIZE_PER_DRAG, y);
        let shown = self.handle(ui, axes.rect, &spot, place, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            let balance = (room.center().y - place.y) / (room.height() / 2.0);
            let changes = [
                (reverb::BALANCE, balance),
                (reverb::SIZE, place.x * SIZE_PER_DRAG),
            ]
            .map(|(index, value)| (index, self.infos[index].clamp(value)));
            actions.push(Action::DeviceParams(self.id, changes.to_vec()));
        }
        let [balance, size] = [reverb::BALANCE, reverb::SIZE].map(|index| self.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Balance {balance} · size {size}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Balance {balance}, size {size}\nDrag up: more tail, down: more early \
                 reflections, left and right: size. Wheel: size. Shift: fine steps. \
                 Double-click: balance 0 %."
            )
        });
    }

    /// Change the size with the wheel over `response`.
    fn turn_size(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = handle::take_wheel(ui, response);
        if wheel != 0.0 {
            let size = self.values[reverb::SIZE] + wheel * SIZE_PER_POINT;
            actions.push(self.set(reverb::SIZE, size));
        }
    }

    /// Paint the tail, the reflections and the live bars.
    fn paint_time(&self, ui: &Ui, axes: &TimeAxes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let font = label_font(ui.style());
        if let Some((start, level)) = self.response.tail_start() {
            let top = rect.top() - 10.0;
            // Not limited to the picture: a line leaves it at its edge.
            let y = |db: f32| (rect.top() + rect.height() * db / FLOOR_DB).max(top);
            let line = |seconds: f32| -> Vec<Pos2> {
                let first = axes.x(start);
                let steps = ((rect.right() - first) / 3.0).max(0.0) as usize + 1;
                (0..=steps)
                    .map(|step| first + (step * 3) as f32)
                    .map(|x| (x, level + DECAY_DB * (axes.seconds_at(x) - start) / seconds))
                    .map(|(x, db)| pos2(x, y(db)))
                    .collect()
            };
            if self.is_frozen() {
                let band = Rect::from_min_max(pos2(axes.x(start), y(level)), rect.max);
                painter.rect_filled(band, 0.0, accent.gamma_multiply(0.25));
                painter.hline(band.x_range(), band.top(), Stroke::new(1.5, accent));
                let at = band.intersect(rect).center();
                painter.text(at, Align2::CENTER_CENTER, "Frozen", font, ink);
            } else {
                let [low, middle, high] = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
                let tail = line(middle);
                let color = accent.gamma_multiply(0.25);
                graphs::fill_below(&painter, rect, &tail, color);
                painter.add(Shape::line(tail, Stroke::new(1.5, accent)));
                let thin = Stroke::new(1.0, ink.gamma_multiply(0.7));
                for (seconds, name, db) in [(low, "L", -65.0), (high, "H", -45.0)] {
                    // Two equal lines are one line.
                    if (seconds / middle - 1.0).abs() < 0.03 {
                        continue;
                    }
                    painter.add(Shape::line(line(seconds), thin));
                    let time = start + seconds * (level - db) / -DECAY_DB;
                    let (align, dx) = if seconds > middle {
                        (Align2::LEFT_BOTTOM, 2.0)
                    } else {
                        (Align2::RIGHT_TOP, -2.0)
                    };
                    let at = pos2(axes.x(time) + dx, y(db));
                    painter.text(at, align, name, font.clone(), ink);
                }
            }
        }
        for tap in self.response.early() {
            let x = axes.x(tap.seconds);
            let (width, color) = if tap.right {
                (1.0, ink.gamma_multiply(0.55))
            } else {
                (1.5, ink)
            };
            painter.vline(x, axes.y(tap.db)..=rect.bottom(), Stroke::new(width, color));
        }
        let status = self.controller.device_status(self.id);
        let Some(status) = status.filter(|status| status.display.is_finite()) else {
            return;
        };
        let palette = Palette::of_ui(ui);
        let bar = |x: f32, from: f32, to: f32, color: Color32| {
            let bar = Rect::from_min_max(pos2(x, from), pos2(x + BAR, to));
            painter.rect_filled(bar, 0.0, color);
        };
        bar(rect.left(), axes.y(status.display), rect.bottom(), accent);
        let end = axes.y(status.reduction);
        bar(rect.right() - BAR, rect.top(), end, palette.warning);
    }

    /// Show the decay time over the frequency and the cuts, with their handles.
    fn tone_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let unit = if self.is_classic() {
            self.length()
        } else {
            self.values[reverb::DECAY]
        };
        let factor = |hz: f32| OCTAVE * (self.response.decay_seconds(hz) / unit).log2();
        // The curve is smooth: some points and straight lines are enough.
        let ratio = (HZ.1 / HZ.0).ln();
        let points: Vec<f32> = (0..CURVE_POINTS)
            .map(|n| factor(HZ.0 * (ratio * n as f32 / (CURVE_POINTS - 1) as f32).exp()))
            .collect();
        let curve = |hz: f32| {
            let place = (hz / HZ.0).ln() / ratio * (CURVE_POINTS - 1) as f32;
            let place = place.clamp(0.0, (CURVE_POINTS - 1) as f32);
            let n = (place as usize).min(CURVE_POINTS - 2);
            points[n] + (points[n + 1] - points[n]) * (place - n as f32)
        };
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[OCTAVE, 0.0, -OCTAVE, -2.0 * OCTAVE],
            level_text: factor_text,
            foot: GRIP.y + 1.0,
            part: Some(&curve),
            ..FrequencyPlot::new(size, FACTORS)
        };
        let (response, axes) = plot.show(ui, curve);
        response.widget_info(|| {
            let text = "Reverb frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(if self.is_classic() {
            "The decay time at each frequency, as a factor of the time at 1 kHz.\n\
             Right-click for the menu."
        } else {
            "The decay time at each frequency, as a factor of Decay. The dotted line is the \
             response of the two cuts (0 to -24 dB).\nRight-click for the menu."
        });
        if self.is_classic() {
            return;
        }
        if ui.is_rect_visible(axes.rect) {
            self.paint_cuts(ui, &axes);
        }
        let mut tags = Vec::new();
        self.cut_handles(ui, &axes, &mut tags, actions);
        self.shelf_handles(ui, &axes, factor, &mut tags, actions);
        for (grip, text) in tags {
            tag(ui, axes.rect, grip, text);
        }
    }

    /// Paint the response of the two cuts as a dotted line.
    fn paint_cuts(&self, ui: &Ui, axes: &FrequencyAxes) {
        let is_off = |index: usize| self.reset_value(index) == self.values[index];
        if is_off(reverb::LOW_CUT) && is_off(reverb::HIGH_CUT) {
            return;
        }
        let rect = axes.rect;
        let line: Vec<Pos2> = (0..=rect.width() as usize / 2)
            .map(|step| rect.left() + (step * 2) as f32)
            .map(|x| (x, self.response.cut_db(axes.hz(x)) / CUT_FLOOR_DB))
            .filter(|(_, part)| *part <= 1.0)
            .map(|(x, part)| pos2(x, rect.top() + 1.0 + part * (rect.height() - 1.0)))
            .collect();
        let color = ui.visuals().text_color();
        let dots = Shape::dotted_line(&line, color, 4.0, 1.0);
        ui.painter_at(rect).extend(dots);
    }

    fn reset_value(&self, index: usize) -> f32 {
        self.infos[index].default
    }

    /// Show the handles of the two cuts at the bottom of the picture.
    fn cut_handles(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let cuts = [
            (reverb::LOW_CUT, "Low cut handle", "<"),
            (reverb::HIGH_CUT, "High cut handle", ">"),
        ];
        for (index, name, text) in cuts {
            let is_off = self.values[index] == self.reset_value(index);
            let at = pos2(
                axes.x(self.values[index]),
                axes.rect.bottom() - GRIP.y / 2.0,
            );
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off,
                cursor: CursorIcon::ResizeHorizontal,
            };
            let shown = self.handle(ui, axes.rect, &spot, at, actions);
            if let Some(place) = shown.place {
                actions.push(self.set(index, axes.hz(place.x)));
            }
            let value = if is_off {
                "off".to_owned()
            } else {
                self.text(index)
            };
            let name = self.infos[index].name;
            if shown.hot {
                tags.push((shown.grip, format!("{name} {value}")));
            }
            shown.response.hint_with(|| {
                format!(
                    "{name} of the wet sound: {value}\nDrag: frequency. At the edge of the \
                     picture it is off. Shift: fine steps. Double-click: off."
                )
            });
        }
    }

    /// Show the handles "L" (low decay) and "H" (damping).
    fn shelf_handles(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        factor: impl Fn(f32) -> f32,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let (freq, decay) = (reverb::LOW_FREQ, reverb::LOW_DECAY);
        let at = axes.point(self.values[freq], OCTAVE * self.values[decay].log2());
        let spot = Spot {
            name: "Low decay handle",
            text: "L",
            at,
            index: decay,
            is_off: self.reason(decay).is_some(),
            cursor: CursorIcon::Move,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let changes = [
                (freq, axes.hz(place.x)),
                (decay, 2.0_f32.powf(units(axes, place.y) / OCTAVE)),
            ];
            let changes = changes.map(|(index, value)| (index, self.infos[index].clamp(value)));
            actions.push(Action::DeviceParams(self.id, changes.to_vec()));
        }
        let [hz, value] = [freq, decay].map(|index| self.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Low decay {value} · {hz}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Low decay {value} under {hz}\nDrag: frequency and decay of the low sound. \
                 Shift: fine steps. Double-click: {}.",
                self.infos[decay].format(self.infos[decay].default)
            )
        });

        let (freq, damping) = (reverb::HIGH_FREQ, reverb::DAMPING);
        let at = axes.point(self.values[freq], factor(self.values[freq]));
        let spot = Spot {
            name: "Damping handle",
            text: "H",
            at,
            index: damping,
            is_off: self.reason(damping).is_some(),
            cursor: CursorIcon::Move,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let hz = self.infos[freq].clamp(axes.hz(place.x));
            let wanted = self.values[reverb::DECAY] * 2.0_f32.powf(units(axes, place.y) / OCTAVE);
            // The handle is on the curve: find the damping that brings the curve to it.
            let moved = Self {
                values: with_value(&self.values, freq, hz),
                response: self.response.clone(),
                ..*self
            };
            let value = moved.search(damping, |response| response.decay_seconds(hz) > wanted);
            let changes = vec![(freq, hz), (damping, value)];
            actions.push(Action::DeviceParams(self.id, changes));
        }
        let [hz, value] = [freq, damping].map(|index| self.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Damping {value} · {hz}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Damping {value} above {hz}\nDrag: frequency and decay of the high sound. \
                 Shift: fine steps. Double-click: {}.",
                self.infos[damping].format(self.infos[damping].default)
            )
        });
    }

    /// Show a handle and take its drag from `place` and its double-click.
    fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
    ) -> Shown {
        let at = room.shrink2(GRIP / 2.0).clamp(spot.at);
        let grip = Rect::from_center_size(at, GRIP);
        let id = self.part_id(spot.name);
        let response = ui.interact(grip.expand(REACH), id, Sense::click_and_drag());
        response.widget_info(|| {
            let info = &self.infos[spot.index];
            let position = f64::from(info.to_normalized(self.values[spot.index]));
            egui::WidgetInfo::slider(true, position, spot.name)
        });
        let mut moved = None;
        if response.double_clicked() {
            actions.extend(self.reset(spot.index));
        } else if response.dragged() {
            moved = handle::drag_place(ui, &response, place);
        }
        response.context_menu(|ui| self.menu(ui, actions));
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
            place: moved,
        }
    }

    /// Show the menu of the pictures: the types, Freeze and the balance.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for kind in Kind::ALL {
            if ui.radio(kind == self.kind, kind.name()).clicked() {
                actions.extend(self.set_kind(kind));
                ui.close();
            }
        }
        if self.is_classic() {
            return;
        }
        ui.separator();
        let mut frozen = self.is_frozen();
        if ui.checkbox(&mut frozen, "Freeze").clicked() {
            actions.extend(self.toggle_freeze());
            ui.close();
        }
        ui.separator();
        for (name, value) in [
            ("Early only", -1.0),
            ("Tail only", 1.0),
            ("Early and tail", 0.0),
        ] {
            let is_now = self.values[reverb::BALANCE] == value;
            if ui.radio(is_now, name).clicked() {
                actions.extend(self.edit("Reverb balance", reverb::BALANCE, value));
                ui.close();
            }
        }
    }

    /// Do the keys of the panel: Left and Right change the decay by a
    /// semitone step, Up and Down the mix, Page Up and Page Down the
    /// pre-delay, Enter turns Freeze on or off. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let (enter, [along, up, page], fine) = ui.input_mut(|input| {
            let mut count = |key| input.count_and_consume_key(Modifiers::NONE, key) as f32;
            let enter = count(Key::Enter);
            let steps = [
                count(Key::ArrowRight) - count(Key::ArrowLeft),
                count(Key::ArrowUp) - count(Key::ArrowDown),
                count(Key::PageUp) - count(Key::PageDown),
            ];
            (enter, steps, input.modifiers.shift)
        });
        if enter > 0.0 {
            actions.extend(self.toggle_freeze());
        }
        if along != 0.0 {
            let step = along * if fine { 0.1 } else { 1.0 };
            let ratio = 2.0_f32.powf(step / 12.0);
            actions.push(if self.is_classic() {
                self.set_length(self.length() * ratio)
            } else {
                self.set(reverb::DECAY, self.values[reverb::DECAY] * ratio)
            });
        }
        if up != 0.0 {
            let step = if fine { 0.01 } else { 0.05 };
            actions.push(self.set(reverb::MIX, self.values[reverb::MIX] + up * step));
        }
        if page != 0.0 {
            let step = if fine { 0.001 } else { 0.005 };
            let value = self.values[reverb::PRE_DELAY] + page * step;
            actions.push(self.set(reverb::PRE_DELAY, value));
        }
    }
}

/// A handle on a picture.
struct Spot {
    /// The name for the accessibility tools.
    name: &'static str,
    /// The character in the box.
    text: &'static str,
    /// The place of the box, which stays in the picture.
    at: Pos2,
    /// The parameter that a double-click sets to its default.
    index: usize,
    is_off: bool,
    cursor: CursorIcon,
}

/// The state of a handle in this frame.
struct Shown {
    response: Response,
    grip: Rect,
    /// Tells if the pointer has the handle.
    hot: bool,
    /// The new place of a dragged handle.
    place: Option<Pos2>,
}

/// Give the values with another one at `index`.
fn with_value(values: &[f32], index: usize, value: f32) -> Vec<f32> {
    let mut values = values.to_vec();
    values[index] = value;
    values
}

/// Give the plot units at a y position, also outside the picture.
fn units(axes: &FrequencyAxes, y: f32) -> f32 {
    axes.top_db - (y - axes.rect.top()) / axes.rect.height() * (axes.top_db - axes.bottom_db)
}

/// Give the text of a factor of the decay time at the grid.
fn factor_text(units: f32) -> String {
    let octaves = units / OCTAVE;
    if octaves >= 0.0 {
        format!("{:.0}x", octaves.exp2())
    } else {
        format!("1/{:.0}", (-octaves).exp2())
    }
}

/// Show a text over a handle, or under it near the top of the picture.
fn tag(ui: &Ui, room: Rect, grip: Rect, text: String) {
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

/// Tell what a type is for.
fn kind_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Classic => "Classic: the reverb of older projects. Size sets its decay time",
        Kind::Room => "Room: a small space with early walls, for drums and dry sounds",
        Kind::Hall => "Hall: a large space with a smooth, long tail",
        Kind::Plate => "Plate: a dense tail from the first moment, for vocals and snares",
        Kind::Ambience => "Ambience: a short space around a dry sound",
    }
}

/// Tell what a control does.
fn control_hint(kind: Kind, index: usize) -> &'static str {
    match index {
        reverb::SIZE if kind == Kind::Classic => "Size sets the decay time in Classic",
        reverb::SIZE => "Room size. The decay time is Decay",
        reverb::DAMPING => "Damping: the high sound decays faster",
        reverb::WIDTH => "Width: 0 % is a mono reverb",
        reverb::PRE_DELAY => "Pre-delay: the time before the first reflection",
        reverb::MIX => "Mix: the dry sound against the wet sound",
        reverb::DECAY => "Decay: the time in which the tail loses 60 dB",
        reverb::BALANCE => "Balance: -100 % is only the early reflections, 100 % only the tail",
        reverb::DIFFUSION => "Diffusion: more gives a softer, denser start of the tail",
        reverb::MODULATION => {
            "Moves the tail a little, so it does not ring. It shortens the decay above 8 kHz"
        }
        reverb::LOW_DECAY => "Low decay: the decay of the low sound, as a factor of Decay",
        reverb::LOW_FREQ => "Low freq: Low decay acts under this frequency",
        reverb::HIGH_FREQ => "High freq: Damping acts above this frequency",
        reverb::LOW_CUT => "Low cut of the wet sound. 20 Hz is off",
        reverb::HIGH_CUT => "High cut of the wet sound. 20 kHz is off",
        _ => "Ducking: the wet sound goes down while the input is loud",
    }
}

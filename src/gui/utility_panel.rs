//! The panel of the utility: the stereo picture with handles for the width and the pan, and the
//! correlation over the frequency with a handle for the bass mono frequency.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Rect, Response, Role, Ui, WidgetInfo, pos2, vec2};
use sounder_dsp::effects::utility::{
    BASS_FREQ, BASS_MONO, CHANNELS, DC_FILTER, GAIN, INVERT_LEFT, INVERT_RIGHT, PAN, WIDTH as WIDE,
};
use sounder_dsp::{SoundParts, StereoParts};
use sounder_model::DeviceModel;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::GRIP;

use super::actions::Action;
use super::info::Hint;
use super::lfo_panel::{button_row, edit, step_menu};
use super::lfo_picture::{self, Drag, LfoHandle};
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::KeyCommand;
use super::{history_picture, panel_window, picture, small_mono};
use crate::controller::Controller;

mod paint;

/// The width of the panel in points.
const WIDTH: f32 = 400.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The steps of the channels: both sides, and the sum of them.
const STEREO: f32 = 0.0;
const MID: f32 = 4.0;

/// The time of the sound that the numbers and the bands show in seconds.
const SHOWN_SECONDS: f32 = 0.3;

/// The switches over the picture: the parameter, the name with the width in points, and the hint.
const SWITCHES: [(usize, (&str, f32), &str); 4] = [
    (
        INVERT_LEFT,
        ("Inv L", 38.0),
        "Invert left: turns the polarity of the left side of the input. Use it when two sides \
         cancel each other in mono",
    ),
    (
        INVERT_RIGHT,
        ("Inv R", 38.0),
        "Invert right: turns the polarity of the right side of the input",
    ),
    (
        BASS_MONO,
        ("Bass mono", 66.0),
        "Bass mono: the sound under the frequency B is the same on both sides. The sound over it \
         keeps its places",
    ),
    (
        DC_FILTER,
        ("DC", 26.0),
        "DC filter: removes a constant offset of the wave and the sound under 5 Hz",
    ),
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 460.0], 300.0).quiet();

/// Show the panel of a utility. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "Utility panel", "Reset value");
    let panel = Panel {
        parts: &parts,
        sound: (!device.bypass).then(|| sound_of(controller, device)),
    };
    let height = parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.vertical(|ui| {
        parts.with_knobs(|knobs| panel.show(ui, vec2(width, height), knobs, actions));
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::watch(ui, controller, device.id);
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, actions);
    }
}

/// Give the sound of the last [`SHOWN_SECONDS`].
fn sound_of(controller: &Controller, device: &DeviceModel) -> StereoParts {
    let mut sum = StereoParts::SILENCE;
    let mut seconds = 0.0;
    let history = controller.level_history(device.id);
    for point in history.into_iter().flat_map(|h| h.newest_first()) {
        if seconds >= SHOWN_SECONDS {
            break;
        }
        seconds += point.seconds;
        if let SoundParts::Stereo(parts) = &point.parts {
            sum.join(parts);
        }
    }
    sum
}

struct Panel<'a> {
    parts: &'a Parts<'a>,
    /// The sound of now, or `None` while the device is off.
    sound: Option<StereoParts>,
}

impl Panel<'_> {
    fn show(
        &self,
        ui: &mut Ui,
        size: eframe::egui::Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        let parts = self.parts;
        button_row(ui, size.x, |ui| {
            let hint = "Channels: which sides come out. Left and Right put one side on both. \
                        Mid is the sum and Side the difference: a chain with Mid and a chain \
                        with Side in a rack add up to the full sound";
            step_menu(ui, knobs, CHANNELS, hint, actions);
            for (index, (name, width), hint) in SWITCHES {
                let is_on = parts.values[index] >= 0.5;
                let look = (vec2(width, BUTTON_HEIGHT), name, hint);
                parts.switch(ui, knobs, look, (index, f32::from(!is_on), is_on), actions);
            }
            parts.large_button(ui);
        });
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let left = ((size.x - gap) * 0.45).min(size.y * 1.5).round();
            self.stereo_picture(ui, vec2(left, size.y), actions);
            self.band_picture(ui, vec2(size.x - gap - left, size.y), actions);
        });
        ui.horizontal_top(|ui| {
            let list = [
                (GAIN, "Gain"),
                (PAN, "Pan"),
                (WIDE, "Width"),
                (BASS_FREQ, "Bass freq"),
            ];
            parts.knobs(ui, knobs, &list, knob_hint, actions);
        });
    }

    /// Show the sound as points: up is what both sides have in common.
    fn stereo_picture(&self, ui: &mut Ui, size: eframe::egui::Vec2, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (rect, response) = lfo_picture::area(ui, size, "Stereo picture");
        self.input(ui, &response, actions);
        response.hint(
            "The output: a line up is mono, a line to a side is only this side, a flat line is \
             a sound that cancels in mono.\nThe bar shows the correlation from -1 to 1.\n\
             Wheel: gain. Right-click for the menu.",
        );
        let areas = paint::Areas::new(rect);
        if ui.is_rect_visible(rect) {
            let history = parts.controller.level_history(parts.id);
            paint::stereo(ui, &areas, self.sound.as_ref(), history);
        }
        // The rows of the handles: the pan at the top, the width in the middle.
        let room = areas.field.shrink2(vec2(GRIP.x / 2.0, 0.0));
        let x = |part: f32| room.left() + room.width() * part;
        let part = |x: f32| (x - room.left()) / room.width();
        let pan = |x: f32| part(x) * 2.0 - 1.0;
        // The middle is the width 0: the handle is on the right half.
        let wide = |x: f32| (part(x) * 2.0 - 1.0) * 2.0;
        let list = [
            LfoHandle {
                name: "Pan handle",
                text: "P",
                index: PAN,
                at: pos2(
                    x((parts.values[PAN] + 1.0) / 2.0),
                    areas.field.top() + GRIP.y / 2.0,
                ),
                is_off: false,
                help: "the place of the sound between the left and the right side",
                drag: Drag::Along(&pan),
            },
            LfoHandle {
                name: "Width handle",
                text: "W",
                index: WIDE,
                at: pos2(x((parts.values[WIDE] / 2.0 + 1.0) / 2.0), areas.center().y),
                is_off: false,
                help: "the difference between the sides. In the middle the sound is mono, at the \
                       right end the difference is two times as large",
                drag: Drag::Along(&wide),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, areas.field, &list, actions, menu);
    }

    /// Show the correlation of each band of the frequency.
    fn band_picture(&self, ui: &mut Ui, size: eframe::egui::Vec2, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (response, axes) = FrequencyPlot {
            labels: Some(small_mono(ui.style())),
            levels: &[1.0, 0.0, -1.0],
            level_text: |value| format!("{value:.0}"),
            foot: GRIP.y,
            sense: eframe::egui::Sense::click(),
            ..FrequencyPlot::new(size, (1.15, -1.15))
        }
        // No curve: the line is outside the picture.
        .show(ui, |_| 10.0);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Button, ui.is_enabled(), "Correlation picture")
        });
        self.input(ui, &response, actions);
        response.hint(
            "The correlation of each band of the frequency. 1: the same sound on both sides. 0: \
             nothing in common. Under 0: the band gets quiet or goes away in mono.\nWheel: gain. \
             Right-click for the menu.",
        );
        let is_on = parts.values[BASS_MONO] >= 0.5;
        if ui.is_rect_visible(axes.rect) {
            let mono_to = is_on.then_some(parts.values[BASS_FREQ]);
            paint::bands(ui, &axes, self.sound.as_ref(), mono_to);
        }
        let hz = |x: f32| axes.hz(x);
        let list = [LfoHandle {
            name: "Bass mono handle",
            text: "B",
            index: BASS_FREQ,
            at: self.bass_place(&axes),
            is_off: !is_on,
            help: "the sound under this frequency is mono while Bass mono is on",
            drag: Drag::Along(&hz),
        }];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, axes.rect, &list, actions, menu);
    }

    fn bass_place(&self, axes: &FrequencyAxes) -> eframe::egui::Pos2 {
        let rect: Rect = axes.rect;
        lfo_picture::at_bottom(rect, axes.x(self.parts.values[BASS_FREQ]))
    }

    /// Take the wheel and the menu of a picture.
    fn input(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        response.context_menu(|ui| self.menu(ui, actions));
        self.parts.turn(ui, response, GAIN, actions);
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = self.parts;
        for (name, changes) in [
            ("Hear in mono", vec![(CHANNELS, MID)]),
            ("Hear in stereo", vec![(CHANNELS, STEREO)]),
            ("Swap sides", vec![(CHANNELS, 3.0)]),
            (
                "Bass mono under 120 Hz",
                vec![(BASS_MONO, 1.0), (BASS_FREQ, 120.0)],
            ),
        ] {
            // Enter goes to mono, or back to stereo.
            let is_stereo = parts.values[CHANNELS] == STEREO;
            let next = if is_stereo { MID } else { STEREO };
            let key = (changes == [(CHANNELS, next)]).then_some(KeyCommand::PanelSwitch);
            menu_item_with(ui, name, key, edit(parts, name, changes), actions);
        }
        ui.separator();
        let all: Vec<usize> = (0..parts.infos.len()).collect();
        let name = "Reset utility";
        menu_item(ui, name, parts.reset(name, &all), actions);
    }

    /// Do the keys of the panel: Left and Right move the pan by 5 %, Up and Down the width by 5 %,
    /// Page Up and Page Down the gain by 1 dB, Enter changes between mono and stereo. Shift gives
    /// fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let is_stereo = parts.values[CHANNELS] == STEREO;
            let to = if is_stereo { MID } else { STEREO };
            actions.extend(edit(parts, "Channels", vec![(CHANNELS, to)]));
        }
        for (index, count, step) in [(PAN, along, 0.05), (WIDE, up, 0.05), (GAIN, page, 1.0)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * step * fine));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Gain" => "Gain: the level of the output",
        "Pan" => "Pan: the place of the sound between the left and the right side",
        "Width" => "Width: the difference between the sides. 0 % is mono",
        _ => "Bass mono freq: the sound under this frequency is mono while Bass mono is on",
    }
}

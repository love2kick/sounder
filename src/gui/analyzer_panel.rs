//! The panel of the spectrum analyzer: the curves of the levels over the frequency, and a
//! spectrogram of the last seconds under them with the same frequency axis.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use std::time::Duration;

use eframe::egui::{Align2, Button, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo};
use eframe::egui::{pos2, vec2};
use sounder_dsp::effects::tools::{
    AVERAGE, CHANNELS, HOLD, RANGE, RESOLUTION, SPECTRUM_PARAMS, TILT, VIEW,
};
use sounder_model::DeviceModel;
use sounder_ui::analyzer::{Analyzer, FLOOR_DB};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, MAX_HZ, MIN_HZ};
use sounder_ui::handle::GRIP;

use super::actions::{Action, AnalyzerAction};
use super::info::Hint;
use super::lfo_panel::{button_row, step_menu};
use super::lfo_picture::{self, Drag, LfoHandle};
use super::modulator_panel::named;
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::KeyCommand;
use super::{history_picture, label_mono, panel_window, picture, scope_choice, small_mono};
use crate::controller::Controller;

mod curves;
mod pointer;
mod spectrogram;

/// The width of the panel in points.
const WIDTH: f32 = 420.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The part of the height that the curves take over a spectrogram.
const CURVE_PART: f32 = 0.5;

/// The steps of the view.
const SPECTROGRAM: usize = 1;
const BOTH: usize = 2;

/// The frequency at which the tilt changes nothing in Hz.
const TILT_HZ: f32 = 1_000.0;

/// The time to the next look for a new sound while there is none.
const WAIT: Duration = Duration::from_millis(100);

/// The characters of the text of the strongest frequency.
const PEAK_CHARS: usize = 30;

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1100.0, 640.0], 320.0).quiet();

/// Show the panel of a spectrum analyzer. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "Spectrum panel", "Reset value");
    let panel = Panel {
        parts: &parts,
        analyzer: controller.analyzer(device.id).filter(|_| !device.bypass),
    };
    let height = parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.vertical(|ui| {
        parts.with_knobs(|knobs| panel.show(ui, vec2(width, height), knobs, actions));
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

struct Panel<'a> {
    parts: &'a Parts<'a>,
    /// The analysis, or `None` while the samples of the device do not come.
    analyzer: Option<&'a Analyzer>,
}

impl Panel<'_> {
    fn step(&self, index: usize) -> usize {
        self.parts.values[index] as usize
    }

    fn is_frozen(&self) -> bool {
        self.analyzer.is_some_and(|analyzer| analyzer.is_frozen)
    }

    /// Give the change of the level by the tilt at a frequency in dB.
    fn tilt_db(&self, hz: f32) -> f32 {
        tilt_db(self.parts.values[TILT], hz)
    }

    fn show(&self, ui: &mut Ui, size: Vec2, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let parts = self.parts;
        button_row(ui, size.x, |ui| {
            let hint = "View: the curve of now, a spectrogram of the last 8 seconds, or both";
            step_menu(ui, knobs, VIEW, hint, actions);
            let hint = "Channels: the sum of both sides, or two curves to compare the left with \
                        the right side, or the mid with the side";
            step_menu(ui, knobs, CHANNELS, hint, actions);
            let is_on = parts.values[HOLD] >= 0.5;
            let hint = "Hold: a line at the highest level of each frequency. The menu of the \
                        picture starts it again";
            let look = (vec2(40.0, BUTTON_HEIGHT), "Hold", hint);
            parts.switch(ui, knobs, look, (HOLD, f32::from(!is_on), is_on), actions);
            let freeze = Button::selectable(self.is_frozen(), "Freeze");
            let freeze = ui
                .add_enabled(
                    self.analyzer.is_some(),
                    freeze.min_size(vec2(50.0, BUTTON_HEIGHT)),
                )
                .hint("Stop the picture to look at it (Enter). The sound goes on")
                .why("The analyzer has no sound now");
            if freeze.clicked() {
                actions.push(AnalyzerAction::Freeze(!self.is_frozen()).into());
            }
            parts.large_button(ui);
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let curve = match self.step(VIEW) {
                SPECTROGRAM => 0.0,
                BOTH => ((size.y - 2.0) * CURVE_PART).round(),
                _ => size.y,
            };
            let mut areas = Vec::new();
            if curve > 0.0 {
                areas.push(self.curve_picture(ui, vec2(size.x, curve), actions));
            }
            if curve < size.y {
                let rest = if curve > 0.0 { curve + 2.0 } else { 0.0 };
                areas.push(self.line_picture(ui, vec2(size.x, size.y - rest), actions));
            }
            self.watch(ui, areas[0].union(areas[areas.len() - 1]));
        });
        ui.horizontal_top(|ui| {
            let hint = "Average: the time over which the levels average. Peaks: the level goes \
                        up at once and falls slowly";
            named(ui, knobs, AVERAGE, hint, actions);
            let hint = "Resolution: a finer one parts low notes that are near each other, and \
                        follows the time more slowly";
            named(ui, knobs, RESOLUTION, hint, actions);
            parts.knobs(
                ui,
                knobs,
                &[(TILT, "Tilt"), (RANGE, "Range")],
                knob_hint,
                actions,
            );
            ui.vertical(|ui| {
                ui.small("Strongest");
                let peak = self
                    .analyzer
                    .and_then(|analyzer| analyzer.curves()[0].peak());
                let text =
                    peak.map_or_else(|| "—".to_owned(), |(hz, db)| pointer::text(hz, Some(db)));
                sounder_ui::cell::small_value_text(ui, &text, PEAK_CHARS)
                    .hint("The strongest frequency of the first curve, its nearest note and level");
            });
        });
    }

    /// Ask for the samples while the pictures are visible, and paint again while they move.
    fn watch(&self, ui: &Ui, rect: Rect) {
        let parts = self.parts;
        if !ui.is_rect_visible(rect) || parts.device.bypass {
            return;
        }
        scope_choice::ask(ui.ctx(), parts.id, parts.large);
        let has_lines = self.step(VIEW) != 0;
        if self
            .analyzer
            .is_some_and(|analyzer| analyzer.moves(has_lines))
        {
            history_picture::keep_moving(ui.ctx());
        } else if !self.is_frozen() {
            ui.ctx().request_repaint_after(WAIT);
        }
    }

    /// Show the curves. Give their area.
    fn curve_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) -> Rect {
        let parts = self.parts;
        let range = parts.values[RANGE];
        let step = if range > 70.0 { 20.0 } else { 10.0 };
        let levels: Vec<f32> = (1..)
            .map(|n| n as f32 * -step)
            .take_while(|db| *db > -range + 6.0)
            .collect();
        let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / size.x.max(1.0));
        let first = |hz: f32| {
            let level = self.analyzer.map(|a| a.curves()[0].level_at(hz, ratio));
            level.map_or(2.0 * FLOOR_DB, |db| db + self.tilt_db(hz))
        };
        let (response, axes) = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &levels,
            level_text: |db| format!("{db:.0}"),
            ..FrequencyPlot::new(size, (0.0, -range))
        }
        .show(ui, first);
        self.input(ui, &response, "Spectrum picture", actions);
        let pointer_at = response.hover_pos();
        response.hint(
            "The level of each frequency. The pointer shows the frequency, its note and the \
             level.\nWheel: range. Right-click for the menu.",
        );
        if ui.is_rect_visible(axes.rect) {
            self.paint_curves(ui, &axes, ratio);
            self.paint_state(ui, axes.rect);
        }
        self.tilt_handle(ui, &axes, actions);
        if let Some(at) = pointer_at {
            let hz = axes.hz(at.x);
            let level = self.analyzer.map(|a| a.curves()[0].level_at(hz, ratio));
            pointer::paint(ui, axes.rect, at, pointer::text(hz, level));
        }
        axes.rect
    }

    /// Show the handle of the tilt at the end of a line with its slope.
    fn tilt_handle(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let middle = -parts.values[RANGE] / 2.0;
        let end = axes.hz(axes.rect.right() - GRIP.x / 2.0);
        let octaves = (end / TILT_HZ).log2();
        if parts.values[TILT] > 0.0 && ui.is_rect_visible(axes.rect) {
            let at = |hz: f32| axes.point(hz, middle + self.tilt_db(hz));
            curves::dashes(ui, axes.rect, [at(MIN_HZ), at(end)]);
        }
        let tilt = |y: f32| (axes.db(y) - middle) / octaves;
        let list = [LfoHandle {
            name: "Tilt handle",
            text: "T",
            index: TILT,
            at: axes.point(end, middle + self.tilt_db(end)),
            is_off: parts.values[TILT] == 0.0,
            help: "makes the high frequencies higher in the picture. A mix often looks flat with \
                   3 to 4.5 dB for each octave. The numbers of the levels are right at 1 kHz",
            drag: Drag::Up(&tilt),
        }];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, axes.rect, &list, actions, menu);
    }

    /// Show the levels of the last seconds: now is at the top. Give its area.
    fn line_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) -> Rect {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        self.input(ui, &response, "Spectrogram picture", actions);
        let pointer_at = response.hover_pos();
        response.hint(
            "The levels of the last seconds: now is at the top. A loud frequency has a light \
             color.\nWheel: range. Right-click for the menu.",
        );
        let axes = FrequencyAxes {
            rect,
            top_db: 0.0,
            bottom_db: -1.0,
        };
        if ui.is_rect_visible(rect) {
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, super::theme::Palette::of_ui(ui).heat[0]);
            if let Some(analyzer) = self.analyzer {
                let look = (self.parts.values[RANGE], self.parts.values[TILT]);
                spectrogram::paint(ui, rect, (self.parts.id, analyzer), look);
                spectrogram::paint_times(ui, rect, analyzer);
            }
            if self.step(VIEW) == SPECTROGRAM {
                self.paint_state(ui, rect);
            }
        }
        if let Some(at) = pointer_at {
            let level = (self.analyzer).and_then(|a| spectrogram::level_at(rect, a, at));
            pointer::paint(ui, rect, at, pointer::text(axes.hz(at.x), level));
        }
        rect
    }

    fn paint_curves(&self, ui: &Ui, axes: &FrequencyAxes, ratio: f32) {
        let Some(analyzer) = self.analyzer else {
            return;
        };
        let kept = self.parts.controller.kept_curve();
        curves::Picture {
            axes,
            analyzer,
            ratio,
            channels: self.step(CHANNELS),
            has_hold: self.parts.values[HOLD] >= 0.5,
            kept,
            tilt: self.parts.values[TILT],
        }
        .paint(ui);
    }

    /// Tell why the picture is empty or stands still.
    fn paint_state(&self, ui: &Ui, rect: Rect) {
        let parts = self.parts;
        let scope = parts.controller.scope();
        let text = if parts.device.bypass {
            "The device is off"
        } else if self.is_frozen() {
            "Frozen"
        } else if scope.is_some() && scope != Some(parts.id) {
            "Click to use this analyzer"
        } else {
            return;
        };
        let at = pos2(rect.center().x, rect.top() + 4.0);
        let font = label_mono(ui.style());
        let ink = ui.visuals().strong_text_color();
        (ui.painter_at(rect)).text(at, Align2::CENTER_TOP, text, font, ink);
    }

    /// Take the click, the wheel and the menu of a picture.
    fn input(&self, ui: &Ui, response: &Response, name: &str, actions: &mut Vec<Action>) {
        response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
        if response.clicked() {
            scope_choice::choose(ui.ctx(), self.parts.id);
        }
        response.context_menu(|ui| self.menu(ui, actions));
        self.parts.turn(ui, response, RANGE, actions);
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let has_sound = self.analyzer.is_some();
        let item = |action: Action| has_sound.then_some(action);
        let name = if self.is_frozen() {
            "Run again"
        } else {
            "Freeze"
        };
        let freeze = Action::Analyzer(AnalyzerAction::Freeze(!self.is_frozen()));
        menu_item_with(ui, name, KeyCommand::PanelSwitch, item(freeze), actions);
        menu_item(
            ui,
            "Clear hold",
            item(Action::Analyzer(AnalyzerAction::ClearHeldLevels)),
            actions,
        );
        ui.separator();
        let place = self.place();
        let keep = Action::Analyzer(AnalyzerAction::KeepCurve(Some(place)));
        menu_item(ui, "Keep this curve", item(keep), actions);
        let kept = self.parts.controller.kept_curve();
        let forget = kept.map(|_| Action::Analyzer(AnalyzerAction::KeepCurve(None)));
        menu_item(ui, "Forget the kept curve", forget, actions);
        ui.separator();
        let all: Vec<usize> = (0..SPECTRUM_PARAMS.len()).collect();
        let name = "Reset spectrum";
        menu_item(ui, name, self.parts.reset(name, &all), actions);
    }

    /// Give the name of the track of the device: the name of a kept curve.
    fn place(&self) -> String {
        let project = self.parts.controller.project();
        let channel = project.device_channel(self.parts.id);
        channel.map_or_else(String::new, |channel| {
            super::devices::channel_name(project, channel)
        })
    }

    /// Do the keys of the panel: Left and Right move the tilt by 0.5 dB, Up and Down the range by
    /// 5 dB, Page Up and Page Down change the average, Enter stops the picture. Shift gives fine
    /// steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter && self.analyzer.is_some() {
            actions.push(AnalyzerAction::Freeze(!self.is_frozen()).into());
        }
        for (index, change) in [
            (TILT, along * 0.5 * fine),
            (RANGE, up * 5.0 * fine),
            (AVERAGE, page),
        ] {
            if change != 0.0 {
                actions.push(parts.set(index, parts.values[index] + change));
            }
        }
    }
}

/// Give the change of a level in dB at a frequency by a tilt in dB for each octave.
fn tilt_db(tilt: f32, hz: f32) -> f32 {
    tilt * (hz / TILT_HZ).log2()
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Tilt" => {
            "Tilt: makes the high frequencies higher in the picture, around 1 kHz. It does not \
             change the sound"
        }
        _ => "Range: the levels from the top (0 dB) to the bottom of the picture",
    }
}

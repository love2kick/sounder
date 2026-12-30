//! The panel of the tuner: the note in large letters, its error in cents and the error over the
//! last seconds.
//!
//! The mute is not in the project: it ends when nobody sees the tuner (see
//! [`super::scope_choice`]).

use eframe::egui::{Align2, Button, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use sounder_dsp::effects::tools::REFERENCE;
use sounder_model::DeviceModel;

use super::actions::Action;
use super::info::Hint;
use super::lfo_panel::{button_row, edit};
use super::lfo_picture;
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::KeyCommand;
use super::theme::Palette;
use super::{history_picture, label_mono, panel_window, picture, scope_choice, small_mono};
use crate::controller::Controller;
use crate::controller::analyzers::tuner::{HISTORY_SECONDS, Tuned, Tuner};

/// The width of the panel in points.
const WIDTH: f32 = 340.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The error in cents under which a note is in tune.
const IN_TUNE: f32 = 5.0;

/// The largest letters of the note in points.
const LARGEST: f32 = 220.0;

/// The time to the next look for a new sound while there is none, in milliseconds.
const WAIT_MS: u64 = 100;

/// The usual pitches of A4 in Hz with their uses.
const REFERENCES: [(f32, &str, &str); 4] = [
    (415.0, "415", "A4 = 415 Hz: old music"),
    (432.0, "432", "A4 = 432 Hz"),
    (440.0, "440", "A4 = 440 Hz: the standard"),
    (442.0, "442", "A4 = 442 Hz: many orchestras"),
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [800.0, 560.0], 300.0).quiet();

/// Show the panel of a tuner. In the large view (`large`) the picture fills the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "Tuner panel", "Reset value");
    let panel = Panel {
        parts: &parts,
        tuner: controller.tuner(device.id).filter(|_| !device.bypass),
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
    tuner: Option<&'a Tuner>,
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
            let mute = Button::selectable(parts.is_listening(), "Mute");
            let mute = ui
                .add_enabled(
                    !parts.device.bypass,
                    mute.min_size(vec2(46.0, BUTTON_HEIGHT)),
                )
                .hint(
                    "Mute the output while you tune (Enter). The tuner still hears the input. \
                     It ends when the tuner is not visible. An export is never silent",
                )
                .why("The device is off. Turn it on to mute its output.");
            if mute.clicked() {
                actions.push(parts.toggle_listen());
            }
            ui.add_space(6.0);
            for (hz, name, hint) in REFERENCES {
                let state = (REFERENCE, hz, parts.values[REFERENCE] == hz);
                let look = (vec2(34.0, BUTTON_HEIGHT), name, hint);
                parts.switch(ui, knobs, look, state, actions);
            }
            parts.large_button(ui);
        });
        self.picture(ui, size, actions);
        ui.horizontal_top(|ui| {
            let hint = |_: &str| "Reference: the pitch of the note A4";
            parts.knobs(ui, knobs, &[(REFERENCE, "Reference")], hint, actions);
        });
    }

    fn picture(&self, ui: &mut Ui, size: eframe::egui::Vec2, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (rect, response) = lfo_picture::area(ui, size, "Tuner picture");
        response.context_menu(|ui| self.menu(ui, actions));
        parts.turn(ui, &response, REFERENCE, actions);
        if response.clicked() {
            scope_choice::choose(ui.ctx(), parts.id);
        }
        response.hint(
            "The nearest note, its error in cents (100 cents are one semitone) and the error over \
             the last 10 seconds.\nWheel: reference pitch. Right-click for the menu.",
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        if !parts.device.bypass {
            scope_choice::ask(ui.ctx(), parts.id, parts.large);
            if self.tuner.is_some_and(Tuner::moves) {
                history_picture::keep_moving(ui.ctx());
            } else {
                let wait = std::time::Duration::from_millis(WAIT_MS);
                ui.ctx().request_repaint_after(wait);
            }
        }
        ui.painter_at(rect)
            .rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        // A wide picture has the history on the right, a high one has it at the bottom.
        let (note, history) = if rect.width() > rect.height() * 1.9 && !parts.large {
            rect.split_left_right_at_fraction(0.55)
        } else {
            rect.split_top_bottom_at_fraction(0.65)
        };
        let reference = parts.values[REFERENCE];
        let shown = self.tuner.and_then(Tuner::shown_pitch);
        self.paint_note(ui, note, shown, reference);
        self.paint_history(ui, history.shrink(4.0), reference);
    }

    /// Paint the note, the frequency and the scale of the cents.
    fn paint_note(&self, ui: &Ui, rect: Rect, pitch: Option<(f32, bool)>, reference: f32) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let palette = Palette::of_ui(ui);
        let font = label_mono(ui.style());
        let row = font.size + 6.0;
        let scale = Rect::from_min_max(
            pos2(rect.left() + 12.0, rect.bottom() - row - 14.0),
            pos2(rect.right() - 12.0, rect.bottom() - row - 2.0),
        );
        // The scale from -50 to 50 cents with the part that is in tune.
        let x = |cents: f32| scale.center().x + scale.width() * cents / 100.0;
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        painter.rect_filled(scale, 2.0, visuals.faint_bg_color);
        let good = Rect::from_x_y_ranges(x(-IN_TUNE)..=x(IN_TUNE), scale.y_range());
        painter.rect_filled(good, 0.0, palette.ok.gamma_multiply(0.35));
        for cents in [-50.0, -25.0, 0.0, 25.0, 50.0] {
            painter.vline(x(cents), scale.y_range(), Stroke::new(1.0, line));
        }
        let middle = rect.center().x;
        let top = Rect::from_min_max(rect.min, pos2(rect.right(), scale.top()));
        let text_y = rect.bottom() - row / 2.0 - 1.0;
        let letters = (top.height() * 0.8).min(rect.width() * 0.4).min(LARGEST);
        let Some((hz, is_now)) = pitch else {
            let text = if self.parts.device.bypass {
                "The device is off"
            } else if self.tuner.is_none() && self.parts.controller.scope() != Some(self.parts.id) {
                "Click to use this tuner"
            } else {
                "Play one note"
            };
            let ink = visuals.text_color();
            painter.text(top.center(), Align2::CENTER_CENTER, text, font, ink);
            return;
        };
        let tuned = Tuned::of(hz, reference);
        let is_good = tuned.cents.abs() < IN_TUNE;
        let color = match (is_now, is_good) {
            (false, _) => visuals.weak_text_color(),
            (true, true) => palette.ok,
            (true, false) => visuals.strong_text_color(),
        };
        let name = sounder_dsp::param::note_name(tuned.note);
        let letters = FontId::proportional(letters);
        painter.text(top.center(), Align2::CENTER_CENTER, name, letters, color);
        let mark = Rect::from_center_size(
            pos2(x(tuned.cents), scale.center().y),
            vec2(5.0, scale.height() + 6.0),
        );
        painter.rect_filled(mark, 1.0, color);
        let word = match tuned.cents {
            _ if is_good => "in tune",
            cents if cents < 0.0 => "too low",
            _ => "too high",
        };
        let ink = visuals.text_color();
        let text = |x: f32, align: Align2, text: String| {
            painter.text(pos2(x, text_y), align, text, font.clone(), ink);
        };
        text(
            scale.left(),
            Align2::LEFT_CENTER,
            format!("{:+.0} ct", tuned.cents),
        );
        text(middle, Align2::CENTER_CENTER, word.to_owned());
        text(scale.right(), Align2::RIGHT_CENTER, format!("{hz:.1} Hz"));
    }

    /// Paint the error in cents over the last seconds. Now is at the right edge.
    fn paint_history(&self, ui: &Ui, rect: Rect, reference: f32) {
        let painter = ui.painter_at(rect.expand(3.0));
        let visuals = ui.visuals();
        let palette = Palette::of_ui(ui);
        let y = |cents: f32| rect.center().y - rect.height() * cents / 100.0;
        let good = Rect::from_x_y_ranges(rect.x_range(), y(IN_TUNE)..=y(-IN_TUNE));
        painter.rect_filled(good, 0.0, palette.ok.gamma_multiply(0.2));
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let ink = visuals.text_color().gamma_multiply(0.8);
        for cents in [0.0, 50.0, -50.0] {
            painter.hline(rect.x_range(), y(cents), Stroke::new(1.0, line));
        }
        for (cents, align) in [(50.0, Align2::LEFT_TOP), (-50.0, Align2::LEFT_BOTTOM)] {
            let text = format!("{cents:+.0} ct");
            let at = pos2(rect.left(), y(cents));
            painter.text(at, align, text, small_mono(ui.style()), ink);
        }
        let Some(tuner) = self.tuner else {
            return;
        };
        let color: Color32 = visuals.selection.stroke.color;
        let mut run: Vec<Pos2> = Vec::new();
        let mut last_note = None;
        let paint = |run: &mut Vec<Pos2>| {
            if run.len() > 1 {
                painter.add(Shape::line(std::mem::take(run), Stroke::new(1.5, color)));
            }
            run.clear();
        };
        for (ago, hz) in tuner.history() {
            let tuned = hz.map(|hz| Tuned::of(hz, reference));
            // Another note starts a new line.
            if tuned.map(|tuned| tuned.note) != last_note {
                paint(&mut run);
                last_note = tuned.map(|tuned| tuned.note);
            }
            if let Some(tuned) = tuned {
                let x = rect.right() - rect.width() * ago / HISTORY_SECONDS;
                run.push(pos2(x, y(tuned.cents)));
            }
        }
        paint(&mut run);
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (hz, _, name) in REFERENCES {
            let action = edit(self.parts, "Reference", vec![(REFERENCE, hz)]);
            menu_item(ui, name, action, actions);
        }
        ui.separator();
        let name = if self.parts.is_listening() {
            "End mute"
        } else {
            "Mute the output"
        };
        let action = (!self.parts.device.bypass).then(|| self.parts.toggle_listen());
        menu_item_with(ui, name, KeyCommand::PanelSwitch, action, actions);
    }

    /// Do the keys of the panel: Up and Down move the reference by 1 Hz, with Shift by 0.1 Hz.
    /// Enter mutes the output.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let parts = self.parts;
        if keys.enter && !parts.device.bypass {
            actions.push(parts.toggle_listen());
        }
        let [_, up, _] = keys.steps;
        if up != 0.0 {
            let step = if keys.fine { 0.1 } else { 1.0 };
            actions.push(parts.set(REFERENCE, parts.values[REFERENCE] + up * step));
        }
    }
}

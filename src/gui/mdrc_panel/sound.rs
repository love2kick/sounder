//! The page "Sound": the oscillators, the filter, the chip and the notes side by side.

use eframe::egui::{Color32, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2};
use sounder_mdrc::index;

use super::{GAP, MARGIN, MdrcPanel, block, row, row_height, scope, split_bottom, title};
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The height of the lights of the chips in points.
const LIGHTS: f32 = 7.0;

impl<L, A> MdrcPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the page in `height` points.
    pub(super) fn sound(&self, ui: &mut Ui, height: f32, actions: &mut Vec<Action>) {
        // A block with one row of buttons and one row of knobs.
        let low = row_height(ui) + GAP + self.room.knob().y;
        let width = self.room.block;
        let high = height - low - GAP - 2.0 * MARGIN - 2.0;
        ui.horizontal_top(|ui| {
            for osc in 0..3 {
                self.oscillator(ui, osc, vec2(width, height), actions);
            }
            ui.vertical(|ui| {
                self.filter(ui, vec2(width, high), actions);
                self.vibrato(ui, vec2(width, low), actions);
            });
            ui.vertical(|ui| {
                self.chip(ui, vec2(width, high), actions);
                self.voice(ui, vec2(width, low), actions);
            });
        });
    }

    /// Show the vibrato in a block of `size`.
    fn vibrato(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        block(ui, size, |ui| {
            title(ui, size.x, "Vibrato");
            let knobs = [
                (index::VIBRATO_RATE, "Rate"),
                (index::VIBRATO_DEPTH, "Depth"),
                (index::VIBRATO_DELAY, "Delay"),
                (index::WHEEL_VIBRATO, "Wheel"),
            ];
            self.knob_row(ui, &knobs, actions);
        });
    }

    /// Show the voice mode, the number of notes and the pitch controls in a block of `size`.
    fn voice(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        block(ui, size, |ui| {
            row(ui, row_height(ui), |ui| {
                title(ui, self.room.wide(34.0), "Voice");
                self.steps(
                    ui,
                    (self.room.wide(84.0), "Mode"),
                    index::VOICE_MODE,
                    actions,
                );
                self.steps(ui, (self.room.wide(60.0), "Voices"), index::VOICES, actions);
            });
            let knobs = [
                (index::UNISON_DETUNE, "Detune"),
                (index::WIDTH, "Width"),
                (index::GLIDE, "Glide"),
                (index::BEND_RANGE, "Bend"),
            ];
            self.knob_row(ui, &knobs, actions);
        });
    }

    /// Show the version of the chip, its output and its lights in a block of `size`.
    fn chip(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let line = row_height(ui);
        let picture = size.y - 2.0 * line - self.room.knob().y - 3.0 * GAP;
        block(ui, size, |ui| {
            row(ui, line, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                title(ui, self.room.wide(30.0), "Chip");
                let versions = [
                    (
                        "6581",
                        "The first version of the chip: dark, with a filter that distorts",
                    ),
                    (
                        "8580",
                        "The later version of the chip: clean, with loud combined waves",
                    ),
                ];
                let clocks = [
                    ("PAL", "The clock of PAL: 985 kHz"),
                    ("NTSC", "The clock of NTSC: 1023 kHz"),
                ];
                for (place, names) in [(index::CHIP, versions), (index::CLOCK, clocks)] {
                    for (to, (text, hint)) in names.into_iter().enumerate() {
                        let is_on = self.is_on(place) == (to == 1);
                        let state = (place, to as f32, is_on);
                        self.button(ui, (self.room.wide(34.0), text, hint), state, actions);
                    }
                    ui.add_space(2.0);
                }
            });
            row(ui, line, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let clicks = "A change of the volume makes a click, as in the chip";
                self.switch(
                    ui,
                    (self.room.wide(38.0), "Clicks", clicks),
                    index::VOLUME_CLICKS,
                    actions,
                );
                let output = "The soft low-pass at the output of the computer";
                self.switch(
                    ui,
                    (self.room.wide(42.0), "Output", output),
                    index::COMPUTER_OUTPUT,
                    actions,
                );
                let fault =
                    "The delay fault of the envelopes: some notes start late, as in the chip";
                self.switch(
                    ui,
                    (self.room.wide(36.0), "Fault", fault),
                    index::ENVELOPE_FAULT,
                    actions,
                );
                self.steps(ui, (self.room.wide(62.0), "Volume"), index::VOLUME, actions);
            });
            self.output(ui, vec2(size.x, picture));
            let knobs = [
                (index::CHARACTER, "Character"),
                (index::NOISE_FLOOR, "Noise"),
                (index::LEVEL, "Level"),
                (index::VELOCITY_LEVEL, "Velocity"),
            ];
            self.knob_row(ui, &knobs, actions);
        });
    }

    /// Show the scope of the output with a light for each chip under it.
    fn output(&self, ui: &mut Ui, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Output scope"));
        response.hint(
            "The output of the chip with the newest note. The 8 lights: the chips that sound now and \
             their levels. Each note takes one chip; \"Voices\" sets their number.",
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        let (scope, lights) = split_bottom(rect, LIGHTS);
        let scope = scope.with_max_y(scope.bottom() - 2.0);
        match self.live.as_ref().filter(|live| live.sounding[3]) {
            Some(live) => {
                let points = &live.scopes[3];
                scope::paint(ui, scope, points, scope::gain(points), true);
            }
            None => scope::paint(ui, scope, &self.calculated_output(), 1.0, false),
        }
        self.lights(ui, lights);
    }

    /// Paint a light for each chip: brighter for a higher level, and only a frame for a chip that
    /// the synth does not use.
    fn lights(&self, ui: &Ui, rect: Rect) {
        let count = self.synth.value(index::VOICES) as usize + 1;
        let levels = self
            .live
            .as_ref()
            .map(|live| live.chips)
            .unwrap_or_default();
        let visuals = ui.visuals();
        let (dark, lit) = (visuals.extreme_bg_color, visuals.selection.stroke.color);
        let edge = visuals.widgets.noninteractive.bg_stroke;
        let step = (rect.width() + 2.0) / levels.len() as f32;
        for (n, level) in levels.into_iter().enumerate() {
            let left = rect.left() + step * n as f32;
            let light = Rect::from_min_max(
                pos2(left, rect.top()),
                pos2(left + step - 2.0, rect.bottom()),
            );
            let fill = if level > 0.0 {
                // A soft note still shows.
                dark.lerp_to_gamma(lit, 0.35 + 0.65 * level.min(1.0))
            } else if n < count {
                dark
            } else {
                Color32::TRANSPARENT
            };
            let kind = eframe::egui::StrokeKind::Inside;
            ui.painter().rect(light, 2.0, fill, edge, kind);
        }
    }
}

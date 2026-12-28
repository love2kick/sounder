//! The state of the window that goes into the settings file.

use eframe::egui;

use super::SounderApp;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::{mixer, settings, ui_driver};
use crate::settings::LightMode;

impl SounderApp {
    /// Keep a new width of the mixer strips in the settings, after the drag or
    /// the turn of the wheel: not in each frame of it.
    pub(super) fn save_strip_size(&mut self, ctx: &egui::Context) {
        let strips = self.mixer.strips;
        if strips == mixer::StripSize::of(self.settings.saved()) {
            return;
        }
        if ctx.input(|i| i.pointer.any_down() || i.zoom_delta() != 1.0) {
            ctx.request_repaint();
        } else {
            self.update_settings(move |s| strips.store(s));
        }
    }

    /// Keep the search, the selected row and the "Preview" switch of the browser in
    /// the settings, for the next start.
    pub(super) fn save_browser(&mut self) {
        let result = self.settings.update(|s| self.browser.save(s));
        if let Err(text) = result {
            self.add_error(text);
        }
    }

    /// Keep the choices of the monitor in the settings after a change, also from the
    /// console line of the palette or from a file that loaded.
    pub(super) fn keep_monitor_choices(&mut self, controller: &Controller) {
        let choices = controller.monitor_choices();
        if *choices != self.settings.saved().monitor_choices() {
            self.update_settings(|s| s.set_monitor_choices(choices));
        }
    }

    /// Keep the mappings of the program buttons in the settings after a change: they hold for all
    /// projects.
    pub(super) fn keep_program_mappings(&mut self, controller: &Controller) {
        let saved = self.settings.saved();
        if !controller
            .program_midi()
            .eq(saved.program_midi.iter().copied())
            || !controller
                .program_keys()
                .eq(saved.program_keys.iter().cloned())
        {
            self.update_settings(|s| {
                s.program_midi = controller.program_midi().collect();
                s.program_keys = controller.program_keys().collect();
            });
        }
    }

    /// Keep the MIDI input ports that the person opened and closed in the settings.
    pub(super) fn keep_midi_choices(&mut self, controller: &Controller) {
        let (ids, choices) = controller.midi_choices();
        let saved = self.settings.saved();
        if saved.midi_inputs != ids || saved.midi_choices != *choices {
            self.update_settings(|s| {
                s.midi_inputs = ids.to_vec();
                s.midi_choices = choices.clone();
            });
        }
    }

    /// Put changed candidates into the settings: a person, an agent or the console
    /// changed them.
    pub(super) fn keep_candidates(&mut self, controller: &Controller) {
        let keys = controller.candidates().keys();
        if self.settings.saved().candidates != keys {
            self.update_settings(|s| s.candidates = keys.to_vec());
        }
    }

    /// Change the saved settings (browser state) and show an error if the file cannot be written.
    pub(in crate::gui) fn update_settings(
        &mut self,
        change: impl Fn(&mut crate::settings::Settings),
    ) {
        if let Err(text) = self.settings.update(change) {
            self.add_error(text);
        }
    }

    /// Turn the moving lines on or off.
    pub(super) fn toggle_line_light(&mut self, ctx: &egui::Context) {
        // An agent must not change the settings of the user.
        if ui_driver::busy(ctx) {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text:
                    "Agents cannot change the settings. Turn the moving lines on or off yourself."
                        .into(),
            });
            return;
        }
        self.update_settings(|s| s.line_light.toggle());
        let on = self.settings.saved().line_light.mode != LightMode::Off;
        let text = if on {
            "The lines of the window move with the music."
        } else {
            "The lines of the window stand still."
        };
        self.add_notice(Notice {
            kind: NoticeKind::Info,
            text: text.into(),
        });
    }

    /// Change the interface size, use it in the window and save it.
    pub(super) fn set_zoom(&mut self, ctx: &egui::Context, change: impl Fn(f32) -> f32) {
        let zoom = crate::settings::clamp_zoom(change(self.settings.saved().zoom));
        self.update_settings(move |s| s.zoom = zoom);
        settings::apply_interface(ctx, self.settings.saved());
        self.add_notice(Notice {
            kind: NoticeKind::Info,
            text: format!("Interface size {:.0} %.", zoom * 100.0),
        });
    }
}

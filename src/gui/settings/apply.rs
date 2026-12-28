//! Use the settings: the program, the look and the sizes of the window.

use eframe::egui;
use sounder_io::audio::OutputRequest;

use super::SettingsUi;
use super::midi::apply_midi;
use crate::controller::Controller;
use crate::settings::{Settings, Theme, clamp_zoom};

impl SettingsUi {
    /// Apply the settings to the program and write the settings file.
    pub(super) fn apply(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let draft = self.draft.clone();
        let mut errors = Vec::new();
        // The MIDI ports and the clock change only with their own settings:
        // a change of the theme does not stop the clock output.
        let inputs_changed = draft.midi_inputs != self.applied.midi_inputs
            || draft.midi_choices != self.applied.midi_choices;
        let midi_changed = draft.midi_outputs != self.applied.midi_outputs
            || draft.clock_outputs != self.applied.clock_outputs
            || draft.clock_follow != self.applied.clock_follow;
        let surfaces_changed = draft.surfaces != self.applied.surfaces;
        self.applied = draft.clone();

        controller.set_output_request(OutputRequest {
            device_id: draft.output_device.clone(),
            block_size: draft.block_size,
            sample_rate: draft.sample_rate,
        });
        controller.set_input_device(draft.input_device.clone());
        if inputs_changed {
            controller.change_midi_choices(&draft.midi_inputs, &draft.midi_choices);
        }
        if midi_changed {
            errors.extend(apply_midi(controller, &draft));
        }
        // A surface without both ports waits for the user: no error yet.
        if surfaces_changed {
            let ready: Vec<_> = draft
                .surfaces
                .iter()
                .filter(|s| !s.input.is_empty() && !s.output.is_empty())
                .cloned()
                .collect();
            errors.extend(controller.set_surfaces(&ready));
        }
        controller.set_realtime(draft.realtime);
        if let Err(error) = controller.set_threads(draft.threads) {
            errors.push(error);
        }
        controller.set_stream_threshold(draft.stream_threshold);
        controller.set_warp_new_loops(draft.warp_new_loops);
        controller.set_cue(draft.cue_output.then_some(draft.cue_volume));
        controller.set_preview_loudness(draft.preview_loudness);
        controller.set_plugin_folders(draft.plugin_folders.clone());
        apply_look(ctx, &draft);
        apply_interface(ctx, &draft);

        if let Some(path) = &self.path
            && let Err(error) = draft.save(path)
        {
            errors.push(error);
        }
        self.saved = draft;
        self.message = Some(if errors.is_empty() {
            (false, "Applied and saved.".to_owned())
        } else {
            (true, errors.join(" "))
        });
    }
}

/// The points that "Larger text" adds to each text style.
pub const LARGER_TEXT: f32 = 1.5;

/// Use the theme, the accent color and the synth looks of `settings` in the
/// window. The high contrast theme replaces the visuals of egui's dark theme.
/// The visuals of each theme have the warning and error colors of the palette.
pub fn apply_look(ctx: &egui::Context, settings: &Settings) {
    let (theme, accent) = (settings.theme, settings.accent);
    let dark = match theme {
        Theme::HighContrast => theme,
        Theme::Dark | Theme::Light => Theme::Dark,
    };
    let light = crate::gui::theme::visuals(Theme::Light, accent);
    ctx.set_visuals_of(egui::Theme::Dark, crate::gui::theme::visuals(dark, accent));
    ctx.set_visuals_of(egui::Theme::Light, light);
    ctx.set_theme(match theme {
        Theme::Dark | Theme::HighContrast => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
    crate::gui::synth_skin::set_looks(ctx, &settings.synth_looks, accent);
}

/// Use `theme` with the default accent and the default synth looks.
#[cfg(test)]
pub fn apply_theme(ctx: &egui::Context, theme: Theme) {
    let mut settings = Settings::default();
    settings.theme = theme;
    apply_look(ctx, &settings);
}

/// Use the interface size and the text size of `settings` in the window.
///
/// egui's own zoom keys are off: Ctrl+=, Ctrl+- and Ctrl+0 zoom the timeline.
pub fn apply_interface(ctx: &egui::Context, settings: &Settings) {
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    ctx.set_zoom_factor(clamp_zoom(settings.zoom));
    let extra = if settings.larger_text {
        LARGER_TEXT
    } else {
        0.0
    };
    let defaults = egui::style::default_text_styles();
    ctx.all_styles_mut(|style| {
        for (text_style, font) in &defaults {
            let font = egui::FontId::new(font.size + extra, font.family.clone());
            style.text_styles.insert(text_style.clone(), font);
        }
    });
}

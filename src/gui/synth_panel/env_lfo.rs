//! The pages Env and LFO: the shapes of the envelopes and the LFOs with their dots and knobs.

use eframe::egui::{RichText, Ui, vec2};
use sounder_dsp::synth2 as s2;

use super::Panel;
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::synth_displays::{self, COLUMN, DISPLAY_HEIGHT, DISPLAY_POINTS};
use crate::gui::synth_voices::Voices;

/// Give the value from -1 to 1 of the two LFOs of the synth now for the
/// newest note. Nothing while no note sounds.
pub(super) fn own_lfos(values: &[f32], voices: &Voices) -> Vec<Option<f32>> {
    if voices.newest().is_none() {
        return Vec::new();
    }
    let (_, tempo) = voices.clock();
    (0..2)
        .map(|lfo| {
            let hz = s2::lfo_cycle_hz(values, lfo, tempo);
            let retrigger = values[s2::LFO1 + lfo * s2::LFO_PARAMS + s2::LFO_MODE] < 0.5;
            let phase = voices.lfo_phases(hz, retrigger).last().copied()?;
            Some(s2::lfo_value(values, lfo, phase))
        })
        .collect()
}

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the page of the envelopes: for each one its shape and its knobs.
    pub(super) fn env_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            for (n, (name, first, count)) in [
                ("Amp", s2::AMP_ENV, s2::ENV_PARAMS + 1),
                ("Filter env", s2::FILTER_ENV, s2::ENV_PARAMS),
                ("Mod env", s2::MOD_ENV, s2::ENV_PARAMS),
            ]
            .into_iter()
            .enumerate()
            {
                if n > 0 {
                    ui.separator();
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).small().strong());
                    synth_displays::envelope(
                        ui,
                        self.knobs,
                        vec2(COLUMN * 4.0, DISPLAY_HEIGHT),
                        [s2::ATTACK, s2::DECAY, s2::SUSTAIN, s2::RELEASE].map(|o| first + o),
                        &self.voices,
                        actions,
                    );
                    self.grid(ui, name, first..first + count, 4, actions);
                });
            }
        });
    }

    /// Show the page of the LFOs: for each one its cycle and its knobs.
    pub(super) fn lfo_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let tempo = self.controller.settings().tempo;
        ui.horizontal_top(|ui| {
            for lfo in 0..2 {
                if lfo > 0 {
                    ui.separator();
                }
                let name = format!("LFO {}", lfo + 1);
                let first = s2::LFO1 + lfo * s2::LFO_PARAMS;
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).small().strong());
                    let samples: Vec<f32> = (0..DISPLAY_POINTS)
                        .map(|n| s2::lfo_value(self.values, lfo, n as f32 / DISPLAY_POINTS as f32))
                        .collect();
                    let hz = s2::lfo_cycle_hz(self.values, lfo, tempo);
                    // The first mode starts the LFO again at each note: a dot for each voice.
                    let retrigger = self.values[first + s2::LFO_MODE] < 0.5;
                    let phases = self.voices.lfo_phases(hz, retrigger);
                    synth_displays::lfo(ui, vec2(COLUMN * 3.0, DISPLAY_HEIGHT), &samples, &phases);
                    self.grid(ui, &name, first..first + s2::LFO_PARAMS, 3, actions);
                });
            }
        });
    }
}

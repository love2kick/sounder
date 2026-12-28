//! The scope next to the piano strip: the output of the synth.

use eframe::egui::{Ui, vec2};
use sounder_engine::TrackId;
use sounder_ui::graphs;

use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::gui::synth_displays::{self, DISPLAY_POINTS};

/// The size of the scope in points.
const SCOPE_SIZE: [f32; 2] = [160.0, 32.0];

/// The number of samples that the scope shows (about 21 ms at 48 kHz).
const SCOPE_SAMPLES: usize = 1024;

/// Show the scope of the synth of `track`: about 20 ms of its output from a
/// rising zero crossing.
pub fn scope(ui: &mut Ui, controller: &Controller, track: TrackId) {
    let wave = controller.instrument_wave(track).unwrap_or_default();
    let (points, hint) = match synth_displays::one_period(wave) {
        Some(period) => (
            synth_displays::resample(period, DISPLAY_POINTS),
            "The output of the synth: one period of the wave",
        ),
        None => {
            let window = &wave[wave.len().saturating_sub(SCOPE_SAMPLES)..];
            let step = (window.len() / DISPLAY_POINTS).max(1);
            (
                window.iter().step_by(step).copied().collect(),
                "The output of the synth: about 20 ms (no clear period, for example noise or a chord)",
            )
        }
    };
    graphs::cycle(ui, vec2(SCOPE_SIZE[0], SCOPE_SIZE[1]), &points, None).hint(hint);
    // Draw again only while the synth sounds: zeros from a silent synth do
    // not change the picture. While the transport plays, the window draws
    // frames at the play frame rate.
    if !controller.settings().playing && controller.instrument_wave_live(track) {
        // 15 frames a second are enough for a picture of the wave.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(66));
    }
}

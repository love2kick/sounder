//! The displays of the synth panels that move with the sound.
//!
//! - The cycle of an oscillator with the live output behind it ([`wave`]).
//! - The filter curve with the curve that the filter envelope moves it to ([`filter`]).
//! - The envelope and LFO shapes with a dot for each voice that sounds ([`envelope`], [`lfo`]).
//!
//! The displays cost little while nothing plays: the dots need voices, and
//! only a voice that sounds makes the window draw again.

use eframe::egui::{self, Ui};
use sounder_ui::graphs;
use sounder_ui::knob::KNOB_CELL;

use super::actions::Action;
use super::params::Knobs;
use super::synth_voices::Voices;
use crate::controller::LearnTarget;
use crate::gui::info::Hint;

mod filter_view;
mod waves;

pub use self::filter_view::{FILTER_SIZE, FilterView, filter, moved_curve};
pub use self::waves::{live_cycle, named_wave, one_period, resample};

/// The width of a knob column in points (a knob and the grid spacing).
pub const COLUMN: f32 = KNOB_CELL.x + 4.0;

/// The height of the wave, envelope and LFO displays in points.
pub const DISPLAY_HEIGHT: f32 = 44.0;

/// The number of points of a wave or LFO display.
pub const DISPLAY_POINTS: usize = 128;

/// Show the envelope display with the handles of the attack, decay, sustain
/// and release parameters `stages` (see [`Knobs::envelope`]) in `size`,
/// and a dot for each voice of `voices`. The stage times are the values of
/// the parameters in seconds.
pub fn envelope<L, A>(
    ui: &mut Ui,
    knobs: &Knobs<'_, L, A>,
    size: egui::Vec2,
    stages: [usize; 4],
    voices: &Voices,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let (response, curve) = knobs.envelope(ui, size, stages, actions);
    let times = [stages[0], stages[1], stages[3]].map(|index| knobs.value(index));
    let places = voices.envelope_places(times);
    if places.is_empty() {
        return;
    }
    let positions = stages.map(|index| knobs.position(index));
    let painter = ui.painter_at(response.rect);
    let color = ui.visuals().strong_text_color();
    for (segment, part) in places {
        let at = graphs::envelope_point(response.rect, positions, curve, segment, part);
        painter.circle_filled(at, 3.0, color);
    }
}

/// Show the cycle of an LFO (`samples` from -1 to 1) in `size` with a dot
/// at each of `phases` (see [`Voices::lfo_phases`]).
pub fn lfo(ui: &mut Ui, size: egui::Vec2, samples: &[f32], phases: &[f32]) -> egui::Response {
    graphs::cycle_with(ui, size, samples, phases, &[])
        .hint("The shape of the LFO. A dot for each voice moves at its rate while a note sounds.")
}

/// Show the cycle of an oscillator (`samples` from -1 to 1) in `size` with
/// the live output of the synth behind it (see [`live_cycle`], empty for none).
pub fn wave(ui: &mut Ui, size: egui::Vec2, samples: &[f32], live: &[f32]) -> egui::Response {
    graphs::cycle_with(ui, size, samples, &[], live)
}

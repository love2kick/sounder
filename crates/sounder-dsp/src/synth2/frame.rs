//! The values that all voices read in a frame.

use std::sync::Arc;

use sounder_modkit::{Kit, Matrix};

use super::filters::FilterPlan;
use super::noise::NoiseTables;
use super::osc::{Copies, OscPlan};
use super::param_table::PARAMS;
use super::params::{OSCILLATORS, PARAM_COUNT, USER_TABLE};
use super::route::RouteView;
use super::warp::{Remap, TableRef};
use super::warp_over::Taps;
use crate::transport::TransportInfo;
use crate::wavebank::WaveBank;
use crate::wavetable::Wavetable;
use crate::{approx, wavetable};

/// A matrix without routes.
pub(super) static QUIET: Matrix = Matrix::new();

/// The parameter values of one frame with the modulation of one voice.
pub(super) struct Values<'a> {
    pub(super) base: &'a [f32; PARAM_COUNT],
    pub(super) spans: &'a [f32; PARAM_COUNT],
    pub(super) matrix: &'a Matrix,
    pub(super) mods: &'a [f32; PARAM_COUNT],
}

impl Values<'_> {
    /// Give the value of parameter `index` with its modulation.
    #[inline]
    pub(super) fn get(&self, index: usize) -> f32 {
        let base = self.base[index];
        if self.mods[index] == 0.0 || !self.matrix.modulates(index) {
            return base;
        }
        modulated_value(index, base, self.spans[index], self.mods[index])
    }
}

/// Give the value of parameter `index` at `base` with the modulation `m`
/// (the part of `span`: the octaves of a log parameter, the range of a linear one).
#[inline]
pub(super) fn modulated_value(index: usize, base: f32, span: f32, m: f32) -> f32 {
    if m == 0.0 {
        return base;
    }
    let info = &PARAMS[index];
    let value = if info.log {
        base * approx::exp2(m * span)
    } else {
        base + m * span
    };
    value.clamp(info.min, info.max)
}

/// The values that are the same for all voices in one frame.
pub(super) struct Frame<'a> {
    pub(super) base: &'a [f32; PARAM_COUNT],
    pub(super) spans: &'a [f32; PARAM_COUNT],
    pub(super) matrix: &'a Matrix,
    pub(super) rate: f32,
    pub(super) transport: &'a TransportInfo,
    pub(super) tables: &'static [Wavetable; wavetable::NAMES.len()],
    /// The pitch bend and the mod wheel vibrato in semitones.
    pub(super) bend: f32,
    /// The global sources: mod wheel, pitch bend, aftertouch.
    pub(super) mod_wheel: f32,
    pub(super) bend_source: f32,
    pub(super) aftertouch: f32,
    /// The values of the mono LFOs.
    pub(super) mono_lfos: [f32; 2],
    pub(super) note_pressure: &'a [f32; 128],
    pub(super) note_slide: &'a [f32; 128],
    /// The pitch bend of each note in semitones (MPE).
    pub(super) note_bend: &'a [f32; 128],
    /// The unison copies of each oscillator without modulation.
    pub(super) copies: &'a [Copies; OSCILLATORS],
    pub(super) oscs: &'a [OscPlan; OSCILLATORS],
    pub(super) filters: &'a [FilterPlan; 2],
    /// Tells if the filters run two steps for each sample.
    pub(super) oversample: bool,
    /// The rate of one filter step.
    pub(super) filter_rate: f32,
    /// Tells if the filters are parallel.
    pub(super) parallel: bool,
    /// The number of changes of the copies: a change tells the voices to make their caches again.
    pub(super) generation: u32,
    /// Tells if a voice can have a different left and right signal.
    pub(super) stereo: bool,
    /// The frames of one control block.
    pub(super) control_frames: u32,
    /// Tells if a route modulates an audio-rate target.
    pub(super) audio_rate: bool,
    /// The modulators and the routes of the patch.
    pub(super) kit: &'a Kit,
    /// Tells if the matrix modulates an envelope time or sustain.
    pub(super) envelopes: bool,
    /// The release velocity of each note, from 0 to 1.
    pub(super) release_velocity: &'a [f32; 128],
    /// The level of the audio follower.
    pub(super) follower: f32,
    /// The number of voices of the polyphony, for the voice source.
    pub(super) voice_count: usize,
    /// The user table of each oscillator.
    pub(super) banks: &'a [Option<Arc<WaveBank>>; OSCILLATORS],
    /// The remap curve of each oscillator.
    pub(super) remaps: &'a [Remap; OSCILLATORS],
    /// The loops of the noise oscillator.
    pub(super) noise_tables: &'static NoiseTables,
    /// The half-band filter of the oversampled warps.
    pub(super) warp_taps: &'a Taps,
    /// The schedule, the link gains and the drawn responses of the voice route.
    pub(super) route: RouteView<'a>,
    /// Tells if a filter is a comb filter: a new note clears its lines.
    pub(super) comb_filters: bool,
    /// Tells if a route modulates a knob of the effect chain: the voices keep its modulation.
    pub(super) fx_mods: bool,
}

impl Frame<'_> {
    /// Give the table with step `index` of [`TABLE_NAMES`] for oscillator `osc`.
    pub(super) fn table(&self, osc: usize, index: usize) -> TableRef<'_> {
        match (index, &self.banks[osc]) {
            (USER_TABLE, Some(bank)) => TableRef::User(bank),
            (USER_TABLE, None) => TableRef::Builtin(&self.tables[0]),
            (index, _) => TableRef::Builtin(&self.tables[index]),
        }
    }
}

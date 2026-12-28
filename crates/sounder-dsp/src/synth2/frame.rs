//! The values that all voices read in a frame.

use sounder_modkit::{Kit, Matrix};

use super::note_values::NoteValues;
use super::param_table::PARAMS;
use super::params::PARAM_COUNT;
use super::plans::{ModUses, Plans};
use super::route::RouteView;
use super::tables::Tables;
use crate::approx;
use crate::transport::TransportInfo;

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
    /// The parts that the matrix modulates.
    pub(super) uses: ModUses,
    /// The modulators and the routes of the patch.
    pub(super) kit: &'a Kit,
    pub(super) plans: &'a Plans,
    pub(super) tables: &'a Tables,
    /// The schedule, the link gains and the drawn responses of the voice route.
    pub(super) route: RouteView<'a>,
    pub(super) rate: f32,
    /// The rate of one filter step: twice the sample rate with oversampling.
    pub(super) filter_rate: f32,
    /// Tells if the filters run two steps for each sample.
    pub(super) oversample: bool,
    /// Tells if the filters are parallel.
    pub(super) parallel: bool,
    /// The frames of one control block.
    pub(super) control_frames: u32,
    /// The number of voices of the polyphony, for the voice source.
    pub(super) voice_count: usize,
    pub(super) transport: &'a TransportInfo,
    /// The pitch bend and the mod wheel vibrato in semitones.
    pub(super) bend: f32,
    /// The global sources: mod wheel and pitch bend.
    pub(super) mod_wheel: f32,
    pub(super) bend_source: f32,
    /// The controllers of each note and the aftertouch.
    pub(super) notes: &'a NoteValues,
    /// The values of the mono LFOs.
    pub(super) mono_lfos: [f32; 2],
    /// The level of the audio follower.
    pub(super) follower: f32,
}

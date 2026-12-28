//! The tables that the oscillators read: waves, remap curves, noise loops and
//! the half-band filter of the oversampled warps.

use std::sync::Arc;

use sounder_core::wave::WavePatch;

use super::noise::{self, NoiseTables};
use super::params::{OSCILLATORS, USER_TABLE};
use super::warp::{Remap, TableRef};
use super::warp_over::{self, Taps};
use crate::wavebank::{self, WaveBank};
use crate::wavetable::{self, Wavetable};

/// The tables of a synth. They stay the same for its life.
pub(super) struct Tables {
    builtin: &'static [Wavetable; wavetable::NAMES.len()],
    /// The user table of each oscillator.
    banks: [Option<Arc<WaveBank>>; OSCILLATORS],
    /// The remap curve of each oscillator.
    pub(super) remaps: [Remap; OSCILLATORS],
    /// The key of the [`WavePatch`]: 0 without one.
    key: u64,
    /// The loops of the noise oscillator.
    pub(super) noise: &'static NoiseTables,
    /// The half-band filter of the oversampled warps.
    pub(super) warp_taps: Taps,
}

impl Tables {
    /// Make the tables with the user tables and the remap curves of `waves`.
    /// This can take some time: call it outside the audio thread.
    pub(super) fn new(waves: &WavePatch) -> Self {
        Self {
            builtin: wavetable::tables(),
            banks: waves
                .tables
                .each_ref()
                .map(|table| table.as_deref().map(wavebank::bank)),
            remaps: waves.remaps.each_ref().map(|points| Remap::new(points)),
            key: waves.key(),
            noise: noise::tables(),
            warp_taps: warp_over::taps(),
        }
    }

    /// Give the key of the user tables and the remap curves.
    pub(super) fn key(&self) -> u64 {
        self.key
    }

    /// Give the basic table: sine, triangle, saw and square.
    #[inline]
    pub(super) fn basic(&self) -> TableRef<'_> {
        TableRef::Builtin(&self.builtin[0])
    }

    /// Give the table with step `index` of [`super::TABLE_NAMES`] for oscillator `osc`.
    #[inline]
    pub(super) fn table(&self, osc: usize, index: usize) -> TableRef<'_> {
        match (index, &self.banks[osc]) {
            (USER_TABLE, Some(bank)) => TableRef::User(bank),
            (USER_TABLE, None) => self.basic(),
            (index, _) => TableRef::Builtin(&self.builtin[index]),
        }
    }
}

//! What the window shows of the sound: the scopes, the levels, the cutoff and the table steps.

use crate::VOICES;
use crate::probe::{SCOPE_POINTS, SCOPES};

/// The most chips of the synth.
const CHIPS: usize = 8;

/// The number of the frame tables.
const TABLES: usize = 4;

/// The places of the values after the scopes.
const READY: usize = SCOPES * SCOPE_POINTS;
const ENVELOPES: usize = READY + SCOPES;
const FILTER: usize = ENVELOPES + VOICES;
const STEPS: usize = FILTER + 2;
const LEVELS: usize = STEPS + TABLES;

/// The live values of the synth in a moment. The scopes, the envelopes, the filter and the steps
/// belong to one chip: the one with the newest note, or another one that still sounds.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSound {
    /// Two periods of the oscillators 1 to 3 (-1 to 1) and of the output of the chip.
    pub scopes: [[f32; SCOPE_POINTS]; SCOPES],
    /// Tells which scopes have a wave that sounds.
    pub sounding: [bool; SCOPES],
    /// The levels of the three envelopes, 0 to 1.
    pub envelopes: [f32; VOICES],
    /// The cutoff in Hz, after the cutoff table, the Mod kit, the key and the velocity.
    pub cutoff: f32,
    /// The resonance, 0 to 1, after the Mod kit.
    pub resonance: f32,
    /// The steps (from 0) of the wave, pitch, pulse and cutoff table that play or hold.
    pub steps: [Option<u8>; TABLES],
    /// The highest envelope level of each chip, 0 to 1. A chip with 0 does not sound.
    pub chips: [f32; CHIPS],
}

impl Default for LiveSound {
    fn default() -> Self {
        Self {
            scopes: [[0.0; SCOPE_POINTS]; SCOPES],
            sounding: [false; SCOPES],
            envelopes: [0.0; VOICES],
            cutoff: 0.0,
            resonance: 0.0,
            steps: [None; TABLES],
            chips: [0.0; CHIPS],
        }
    }
}

impl LiveSound {
    /// The number of values of the list form.
    pub const VALUES: usize = LEVELS + CHIPS;

    /// Tell if a chip sounds.
    pub fn is_sounding(&self) -> bool {
        self.chips.iter().any(|level| *level > 0.0)
    }

    /// Read the list form. A list with another length gives `None`.
    pub fn from_values(values: &[f32]) -> Option<Self> {
        if values.len() != Self::VALUES {
            return None;
        }
        let mut live = Self::default();
        for (scope, points) in live.scopes.iter_mut().zip(values.chunks(SCOPE_POINTS)) {
            scope.copy_from_slice(points);
        }
        live.sounding = std::array::from_fn(|n| values[READY + n] > 0.0);
        live.envelopes = std::array::from_fn(|n| values[ENVELOPES + n]);
        [live.cutoff, live.resonance] = [values[FILTER], values[FILTER + 1]];
        live.steps = std::array::from_fn(|n| (values[STEPS + n] as u8).checked_sub(1));
        live.chips = std::array::from_fn(|n| values[LEVELS + n]);
        Some(live)
    }
}

/// The places of the values of a [`LiveSound`] in its list form, for the audio thread.
pub(crate) struct LiveWriter<'a>(&'a mut [f32]);

impl<'a> LiveWriter<'a> {
    /// Write into `out`, or give `None` for a list with another length.
    pub(crate) fn new(out: &'a mut [f32]) -> Option<Self> {
        (out.len() == LiveSound::VALUES).then_some(Self(out))
    }

    /// Write a scope, or tell that it has no wave.
    pub(crate) fn scope(&mut self, index: usize, points: Option<&[f32; SCOPE_POINTS]>) {
        if let Some(points) = points {
            self.0[index * SCOPE_POINTS..][..SCOPE_POINTS].copy_from_slice(points);
        }
        self.0[READY + index] = f32::from(u8::from(points.is_some()));
    }

    /// Write the envelope levels, and the cutoff in Hz with the resonance.
    pub(crate) fn levels(&mut self, envelopes: [f32; VOICES], filter: [f32; 2]) {
        self.0[ENVELOPES..][..VOICES].copy_from_slice(&envelopes);
        self.0[FILTER..][..2].copy_from_slice(&filter);
    }

    /// Write the steps of the tables.
    pub(crate) fn steps(&mut self, steps: [Option<u8>; TABLES]) {
        let codes = steps.map(|step| step.map_or(0.0, |step| f32::from(step) + 1.0));
        self.0[STEPS..][..TABLES].copy_from_slice(&codes);
    }

    /// Write the level of a chip.
    pub(crate) fn chip(&mut self, index: usize, level: f32) {
        self.0[LEVELS + index] = level;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_form_has_all_values() {
        let mut values = vec![0.0; LiveSound::VALUES];
        assert_eq!(LiveSound::from_values(&values), Some(LiveSound::default()));
        let mut writer = LiveWriter::new(&mut values).unwrap();
        writer.scope(1, Some(&[0.5; SCOPE_POINTS]));
        writer.scope(3, None);
        writer.levels([0.1, 0.2, 0.3], [440.0, 0.6]);
        writer.steps([None, Some(0), Some(63), None]);
        writer.chip(7, 0.9);
        let live = LiveSound::from_values(&values).unwrap();
        assert_eq!(live.scopes[1], [0.5; SCOPE_POINTS]);
        assert_eq!(live.sounding, [false, true, false, false]);
        assert_eq!(live.envelopes, [0.1, 0.2, 0.3]);
        assert_eq!((live.cutoff, live.resonance), (440.0, 0.6));
        assert_eq!(live.steps, [None, Some(0), Some(63), None]);
        assert_eq!(live.chips[7], 0.9);
        assert!(live.is_sounding());
        assert_eq!(LiveSound::from_values(&values[1..]), None);
        assert!(LiveWriter::new(&mut values[1..]).is_none());
    }
}

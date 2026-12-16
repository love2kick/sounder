//! An auto pan: an LFO changes the level of each side.
//!
//! The right side uses the same LFO with a phase offset: 180° moves the
//! sound from one side to the other, 0° gives a tremolo. The LFO runs free
//! or follows the tempo (see [`crate::lfo::sync_beats`]).

use super::Ramps;
use crate::device::Device;
use crate::lfo::{Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameter index of the amount.
pub const AMOUNT: usize = 0;
/// The parameter index of the LFO shape.
pub const SHAPE: usize = 1;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 2;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 3;
/// The parameter index of the phase offset of the right side.
pub const PHASE: usize = 4;
/// The parameter index of the phase offset of both sides.
pub const OFFSET: usize = 5;

/// The parameters of the auto pan.
pub static PARAMS: [ParamInfo; 6] = [
    ParamInfo::linear("Amount", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
    ParamInfo::log("Rate", 0.01, 20.0, 2.0, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
    ParamInfo::linear("Phase", 0.0, 360.0, 180.0, Unit::Suffix("°")),
    ParamInfo::linear("Offset", 0.0, 360.0, 0.0, Unit::Suffix("°")),
];

/// The auto pan.
#[derive(Debug, Clone)]
pub struct AutoPan {
    rate: f32,
    ramps: Ramps<6>,
    lfo: Lfo,
    transport: TransportInfo,
}

impl AutoPan {
    /// Make an auto pan for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            lfo: Lfo::new(0.0, 5),
            transport: TransportInfo::default(),
        }
    }
}

impl Device for AutoPan {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let shape = LfoShape::from_step(self.ramps.get(SHAPE));
        let offset = self.ramps.get(OFFSET) / 360.0;
        let phase = self.ramps.get(PHASE) / 360.0;
        let amount = self.ramps.get(AMOUNT);
        // The LFO goes from -1 to 1: the gain goes from 1 - amount to 1.
        let gain = |lfo: f32| 1.0 - amount * (0.5 - 0.5 * lfo);
        let gain_left = gain(self.lfo.value_at(shape, offset));
        let gain_right = gain(self.lfo.value_at(shape, offset + phase));
        let sync = sync_beats(self.ramps.get(SYNC));
        self.lfo.next_value(
            shape,
            self.ramps.get(RATE),
            sync,
            &self.transport,
            self.rate,
        );
        self.transport = self.transport.advanced(1);
        (left * gain_left, right * gain_right)
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE_HZ: f32 = 48_000.0;

    fn pan(changes: &[(usize, f32)]) -> AutoPan {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        AutoPan::new(RATE_HZ, &params)
    }

    #[test]
    fn sides_move_in_opposite_directions_at_180_degrees() {
        let mut device = pan(&[]);
        for _ in 0..48_000 {
            let (l, r) = device.process(1.0, 1.0);
            // A sine at 180°: the two gains add up to 1 + (1 - amount) = 1.
            assert!((l + r - 1.0).abs() < 1e-4, "{l} {r}");
        }
    }

    #[test]
    fn zero_amount_changes_nothing() {
        let mut device = pan(&[(AMOUNT, 0.0)]);
        for _ in 0..1_000 {
            assert_eq!(device.process(0.5, -0.5), (0.5, -0.5));
        }
    }

    #[test]
    fn synced_lfo_has_the_period_of_the_note_value() {
        // Sync 1/4 at 120 BPM: one cycle in 0.5 s = 24000 frames.
        let mut device = pan(&[(SYNC, 5.0), (SHAPE, 4.0)]);
        device.set_transport(&TransportInfo {
            playing: true,
            tempo: 120.0,
            beats_per_frame: 2.0 / RATE_HZ as f64,
            ..TransportInfo::default()
        });
        let left: Vec<f32> = (0..96_000).map(|_| device.process(1.0, 1.0).0).collect();
        let rises: Vec<usize> = left
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0] < 0.5 && w[1] > 0.5)
            .map(|(n, _)| n)
            .collect();
        assert_eq!(rises.len(), 3, "{rises:?}");
        for pair in rises.windows(2) {
            assert_eq!(pair[1] - pair[0], 24_000);
        }
    }
}

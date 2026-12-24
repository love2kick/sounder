//! A phaser and flanger with an LFO that runs free or follows the tempo.
//!
//! - Phaser: a row of first-order all-pass filters. Their common frequency
//!   moves up to two octaves around "Center". The mix with the dry signal
//!   gives the moving notches.
//! - Flanger: a short delay (the period of "Center") that the LFO moves.
//!
//! The feedback goes from the wet output back to the input. "Spread" shifts
//! the LFO of the right side.

use std::f32::consts::{LN_2, PI};

use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::lfo::{Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameter index of the mode.
pub const MODE: usize = 0;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 1;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 2;
/// The parameter index of the modulation amount.
pub const AMOUNT: usize = 3;
/// The parameter index of the center frequency.
pub const CENTER: usize = 4;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 5;
/// The parameter index of the number of all-pass stages.
pub const STAGES: usize = 6;
/// The parameter index of the phase offset of the right LFO.
pub const SPREAD: usize = 7;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 8;

/// The number of all-pass stages of each stage step.
const STAGE_COUNTS: [usize; 5] = [2, 4, 6, 8, 12];

/// The parameters of the phaser and flanger.
pub static PARAMS: [ParamInfo; 9] = [
    ParamInfo::stepped("Mode", &["Phaser", "Flanger"], 0),
    ParamInfo::log("Rate", 0.01, 10.0, 0.5, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
    ParamInfo::linear("Amount", 0.0, 1.0, 0.6, Unit::Percent),
    ParamInfo::log("Center", 100.0, 8_000.0, 800.0, Unit::Hertz),
    ParamInfo::linear("Feedback", -0.95, 0.95, 0.5, Unit::Percent),
    ParamInfo::stepped("Stages", &["2", "4", "6", "8", "12"], 1),
    ParamInfo::linear("Spread", 0.0, 180.0, 90.0, Unit::Suffix("°")),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The phaser and flanger.
#[derive(Debug, Clone)]
pub struct Phaser {
    rate: f32,
    ramps: Ramps<9>,
    /// The state of each all-pass stage of each side.
    stages: [[f32; 12]; 2],
    lines: [FractionalDelay; 2],
    feedback: [f32; 2],
    lfo: Lfo,
    transport: TransportInfo,
}

impl Phaser {
    /// Make a phaser and flanger for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        // The longest flanger delay: the period of the lowest center, two octaves down.
        let frames = (4.0 * rate / PARAMS[CENTER].min) as usize + 4;
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            stages: [[0.0; 12]; 2],
            lines: [FractionalDelay::new(frames), FractionalDelay::new(frames)],
            feedback: [0.0; 2],
            lfo: Lfo::new(0.0, 3),
            transport: TransportInfo::default(),
        }
    }

    /// Give the wet sample of one side for an LFO value.
    fn wet(&mut self, side: usize, input: f32, lfo: f32) -> f32 {
        let frequency = self.ramps.get(CENTER) * (2.0 * lfo * self.ramps.get(AMOUNT) * LN_2).exp();
        let x = input + self.ramps.get(FEEDBACK) * self.feedback[side];
        let out = if self.ramps.get(MODE) < 0.5 {
            // A first-order all-pass: y = a x + s, s = x - a y.
            let t = (PI * frequency.min(self.rate * 0.45) / self.rate).tan();
            let a = (t - 1.0) / (t + 1.0);
            let count = STAGE_COUNTS[(self.ramps.get(STAGES) as usize).min(4)];
            let mut signal = x;
            for state in &mut self.stages[side][..count] {
                let y = a * signal + *state;
                *state = flush_tiny(signal - a * y);
                signal = y;
            }
            signal
        } else {
            let delay = self.rate / frequency;
            let out = self.lines[side].read(delay).0;
            self.lines[side].write(x, 0.0);
            out
        };
        self.feedback[side] = flush_tiny(out);
        out
    }
}

impl Device for Phaser {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let shape = LfoShape::Sine;
        let spread = self.ramps.get(SPREAD) / 360.0;
        let lfo = (
            self.lfo.value_at(shape, 0.0),
            self.lfo.value_at(shape, spread),
        );
        let sync = sync_beats(self.ramps.get(SYNC));
        self.lfo.next_value(
            shape,
            self.ramps.get(RATE),
            sync,
            &self.transport,
            self.rate,
        );
        self.transport = self.transport.advanced(1);
        let wet = (self.wet(0, left, lfo.0), self.wet(1, right, lfo.1));
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn reset(&mut self) {
        self.stages = [[0.0; 12]; 2];
        for line in &mut self.lines {
            line.clear();
        }
        self.feedback = [0.0; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, magnitude, rms};
    use crate::param::defaults;

    const RATE_HZ: f32 = 48_000.0;

    fn run(changes: &[(usize, f32)], hz: f32) -> Vec<f32> {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = Phaser::new(RATE_HZ, &params);
        (0..48_000)
            .map(|n| {
                let x = 0.5 * (std::f32::consts::TAU * hz * n as f32 / RATE_HZ).sin();
                device.process(x, x).0
            })
            .collect()
    }

    #[test]
    fn all_pass_chain_keeps_the_level() {
        let out = run(&[(MIX, 1.0), (FEEDBACK, 0.0)], 1_000.0);
        assert!((rms(&out[4_800..]) - 0.5 / 2.0_f32.sqrt()).abs() < 0.005);
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn flanger_comb_has_a_notch_at_half_the_center() {
        // A fixed 1 ms delay mixed 50 % with the dry signal cancels 500 Hz and keeps 1 kHz.
        let fixed = [
            (MODE, 1.0),
            (AMOUNT, 0.0),
            (FEEDBACK, 0.0),
            (CENTER, 1_000.0),
        ];
        let notch = magnitude(&run(&fixed, 500.0)[4_800..], 500.0, RATE_HZ);
        let peak = magnitude(&run(&fixed, 1_000.0)[4_800..], 1_000.0, RATE_HZ);
        assert!(notch < 0.01, "{notch}");
        assert!((peak - 0.5).abs() < 0.01, "{peak}");
    }

    #[test]
    fn phaser_mix_makes_a_notch_that_moves() {
        let fixed = [
            (AMOUNT, 0.0),
            (FEEDBACK, 0.0),
            (CENTER, 1_000.0),
            (STAGES, 0.0),
        ];
        // Two stages give a 180° shift at the center: the 50 % mix cancels it.
        let notch = magnitude(&run(&fixed, 1_000.0)[4_800..], 1_000.0, RATE_HZ);
        assert!(notch < 0.01, "{notch}");
        let moving = [
            (AMOUNT, 1.0),
            (FEEDBACK, 0.0),
            (CENTER, 1_000.0),
            (STAGES, 0.0),
            (RATE, 2.0),
        ];
        assert!(magnitude(&run(&moving, 1_000.0)[4_800..], 1_000.0, RATE_HZ) > 0.05);
    }
}

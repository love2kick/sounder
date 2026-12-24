//! An auto filter: a resonant filter whose cutoff an LFO and an envelope follower move.
//!
//! The LFO runs free or follows the tempo (see [`crate::lfo::sync_beats`]).
//! "Phase" shifts the LFO of the right side, so the filter can move in
//! stereo. The envelope follower reads the louder side of the input. The
//! LFO and the envelope add their amounts in octaves to the cutoff. The
//! filter coefficients change every [`UPDATE_FRAMES`] frames.

use std::f32::consts::LN_2;

use super::{Ramps, mix, time_coefficient};
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients, damping};
use crate::lfo::{Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameter index of the filter type.
pub const TYPE: usize = 0;
/// The parameter index of the cutoff.
pub const CUTOFF: usize = 1;
/// The parameter index of the resonance.
pub const RESONANCE: usize = 2;
/// The parameter index of the LFO amount in octaves.
pub const LFO_AMOUNT: usize = 3;
/// The parameter index of the LFO shape.
pub const SHAPE: usize = 4;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 5;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 6;
/// The parameter index of the phase offset of the right LFO.
pub const PHASE: usize = 7;
/// The parameter index of the envelope amount in octaves.
pub const ENV_AMOUNT: usize = 8;
/// The parameter index of the envelope attack time.
pub const ENV_ATTACK: usize = 9;
/// The parameter index of the envelope release time.
pub const ENV_RELEASE: usize = 10;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 11;

/// The number of frames between two updates of the filter coefficients.
const UPDATE_FRAMES: u32 = 8;

/// The parameters of the auto filter.
pub static PARAMS: [ParamInfo; 12] = [
    ParamInfo::stepped("Type", &["Low-pass", "High-pass", "Band-pass", "Notch"], 0),
    ParamInfo::log("Cutoff", 20.0, 20_000.0, 1_000.0, Unit::Hertz),
    ParamInfo::linear("Resonance", 0.0, 1.0, 0.3, Unit::Percent),
    ParamInfo::linear("LFO amount", 0.0, 4.0, 1.0, Unit::Octaves),
    ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
    ParamInfo::log("Rate", 0.01, 20.0, 1.0, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
    ParamInfo::linear("Phase", 0.0, 360.0, 0.0, Unit::Suffix("°")),
    ParamInfo::linear("Env amount", -4.0, 4.0, 0.0, Unit::Octaves),
    ParamInfo::log("Env attack", 0.001, 0.5, 0.01, Unit::Seconds),
    ParamInfo::log("Env release", 0.01, 2.0, 0.2, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The auto filter.
#[derive(Debug, Clone)]
pub struct AutoFilter {
    rate: f32,
    ramps: Ramps<12>,
    filters: [Svf; 2],
    coefficients: [SvfCoefficients; 2],
    lfo: Lfo,
    transport: TransportInfo,
    envelope: f32,
    attack: f32,
    release: f32,
    /// The frames until the next coefficient update.
    countdown: u32,
    /// The cutoff of the left side at the last coefficient update, in Hz.
    current_cutoff: f32,
}

impl AutoFilter {
    /// Make an auto filter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            filters: [Svf::new(); 2],
            coefficients: [SvfCoefficients::new(1_000.0, 1.0, rate); 2],
            lfo: Lfo::new(0.0, 11),
            transport: TransportInfo::default(),
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            countdown: 0,
            current_cutoff: f32::NAN,
        };
        device.update_times();
        device
    }

    fn update_times(&mut self) {
        self.attack = time_coefficient(self.ramps.target(ENV_ATTACK), self.rate);
        self.release = time_coefficient(self.ramps.target(ENV_RELEASE), self.rate);
    }

    /// Give the cutoff in Hz for an LFO value and the envelope.
    fn cutoff(&self, lfo: f32) -> f32 {
        let octaves =
            lfo * self.ramps.get(LFO_AMOUNT) + self.envelope.min(1.0) * self.ramps.get(ENV_AMOUNT);
        self.ramps.get(CUTOFF) * (octaves * LN_2).exp()
    }
}

impl Device for AutoFilter {
    fn display_value(&self) -> f32 {
        self.current_cutoff
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, ENV_ATTACK | ENV_RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let level = left.abs().max(right.abs());
        let coefficient = if level > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = level + coefficient * (self.envelope - level);

        let shape = LfoShape::from_step(self.ramps.get(SHAPE));
        if self.countdown == 0 {
            self.countdown = UPDATE_FRAMES;
            let offset = self.ramps.get(PHASE) / 360.0;
            let k = damping(self.ramps.get(RESONANCE));
            for (side, phase) in [0.0, offset].into_iter().enumerate() {
                let cutoff = self.cutoff(self.lfo.value_at(shape, phase));
                if side == 0 {
                    self.current_cutoff = cutoff;
                }
                self.coefficients[side] = SvfCoefficients::new(cutoff, k, self.rate);
            }
        }
        self.countdown -= 1;
        let sync = sync_beats(self.ramps.get(SYNC));
        self.lfo.next_value(
            shape,
            self.ramps.get(RATE),
            sync,
            &self.transport,
            self.rate,
        );
        self.transport = self.transport.advanced(1);

        let kind = self.ramps.get(TYPE) as usize;
        let mut wet = [left, right];
        for (side, sample) in wet.iter_mut().enumerate() {
            let out = self.filters[side].process_with(*sample, &self.coefficients[side]);
            *sample = match kind {
                0 => out.low,
                1 => out.high,
                2 => out.band,
                _ => out.low + out.high,
            };
        }
        mix((left, right), (wet[0], wet[1]), self.ramps.get(MIX))
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn reset(&mut self) {
        self.filters = [Svf::new(); 2];
        self.envelope = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, rms};
    use crate::param::defaults;

    const RATE_HZ: f32 = 48_000.0;

    fn run(changes: &[(usize, f32)], hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = AutoFilter::new(RATE_HZ, &params);
        (0..frames)
            .map(|n| {
                let x = amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE_HZ).sin();
                device.process(x, x).0
            })
            .collect()
    }

    #[test]
    fn low_pass_without_modulation_cuts_high_frequencies() {
        let fixed = [(LFO_AMOUNT, 0.0), (RESONANCE, 0.0)];
        let high = rms(&run(&fixed, 8_000.0, 0.5, 9_600)[4_800..]);
        let low = rms(&run(&fixed, 200.0, 0.5, 9_600)[4_800..]);
        assert!(high < low * 0.05, "{high} {low}");
    }

    #[test]
    fn display_value_follows_the_lfo() {
        let mut params = defaults(&PARAMS);
        params[LFO_AMOUNT] = 2.0;
        params[RATE] = 2.0;
        let mut device = AutoFilter::new(RATE_HZ, &params);
        assert!(device.display_value().is_nan());
        let mut seen = Vec::new();
        for frame in 0..RATE_HZ as usize {
            device.process(0.0, 0.0);
            if frame % 2_400 == 0 {
                seen.push(device.display_value());
            }
        }
        let low = seen.iter().copied().fold(f32::MAX, f32::min);
        let high = seen.iter().copied().fold(0.0, f32::max);
        // Two octaves around the base cutoff: the value moves far up and down.
        assert!(high > 2.0 * low, "{low} {high}");
    }

    #[test]
    fn envelope_opens_the_filter_on_a_loud_signal() {
        let base = [(LFO_AMOUNT, 0.0), (CUTOFF, 200.0)];
        let closed = rms(&run(&base, 3_000.0, 0.8, 9_600)[4_800..]);
        let open = rms(&run(&[base[0], base[1], (ENV_AMOUNT, 4.0)], 3_000.0, 0.8, 9_600)[4_800..]);
        assert!(open > closed * 4.0, "{open} {closed}");
    }

    #[test]
    fn synced_lfo_follows_the_transport() {
        // 1 bar at 120 BPM is 2 s. A square LFO of 4 octaves around 1 kHz
        // switches the cutoff between 62 Hz and 16 kHz each second.
        let mut params = defaults(&PARAMS);
        params[SHAPE] = 4.0;
        params[SYNC] = 3.0;
        params[LFO_AMOUNT] = 4.0;
        let mut device = AutoFilter::new(RATE_HZ, &params);
        device.set_transport(&TransportInfo {
            playing: true,
            tempo: 120.0,
            beats_per_frame: 2.0 / RATE_HZ as f64,
            ..TransportInfo::default()
        });
        let out: Vec<f32> = (0..192_000)
            .map(|n| {
                let x = 0.5 * (std::f32::consts::TAU * 5_000.0 * n as f32 / RATE_HZ).sin();
                device.process(x, x).0
            })
            .collect();
        let open = rms(&out[4_800..43_200]);
        let closed = rms(&out[52_800..91_200]);
        let open_again = rms(&out[100_800..139_200]);
        assert!(
            open > closed * 10.0 && open_again > closed * 10.0,
            "{open} {closed}"
        );
        assert!(!has_subnormal(&out));
    }
}

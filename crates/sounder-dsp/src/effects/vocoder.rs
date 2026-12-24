//! A vocoder: the spectrum envelope of the input (the modulator) shapes a carrier.
//!
//! A bank of band-pass filters splits the modulator (the mono sum of the
//! input) and the carrier. Each band has two filters in a row (fourth
//! order), so a band takes little from the frequencies of the other bands. An envelope follower measures the level of each
//! modulator band, and that level sets the gain of the same carrier band.
//! The carrier is the side-chain input (for example a synth track), noise,
//! or "Pitch": a saw wave at the pitch of the modulator, so a voice keeps its
//! melody. Without a side-chain source, the "Side-chain" carrier is silent.
//!
//! The pitch follower low-passes the modulator and measures the time between
//! two rising zero crossings. A period from 60 Hz to 1 kHz moves the saw
//! there with a short glide. Other periods (noise, silence) keep the last pitch.

use std::f32::consts::LN_2;

use sounder_core::level::db_to_gain;

use super::{Ramps, mix, time_coefficient};
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients, damping};
use crate::oscillator::poly_blep;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the carrier source.
pub const CARRIER: usize = 0;
/// The parameter index of the band count step.
pub const BANDS: usize = 1;
/// The parameter index of the lowest band frequency.
pub const LOW: usize = 2;
/// The parameter index of the highest band frequency.
pub const HIGH: usize = 3;
/// The parameter index of the band width (the inverse of the resonance).
pub const WIDTH: usize = 4;
/// The parameter index of the envelope attack time.
pub const ATTACK: usize = 5;
/// The parameter index of the envelope release time.
pub const RELEASE: usize = 6;
/// The parameter index of the output gain.
pub const GAIN: usize = 7;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 8;

/// The band count of each band step.
const BAND_COUNTS: [usize; 4] = [8, 16, 24, 32];
/// The largest band count.
const MAX_BANDS: usize = 32;

/// The parameters of the vocoder.
pub static PARAMS: [ParamInfo; 9] = [
    ParamInfo::stepped("Carrier", &["Side-chain", "Noise", "Pitch"], 0),
    ParamInfo::stepped("Bands", &["8", "16", "24", "32"], 1),
    ParamInfo::log("Low", 50.0, 1_000.0, 100.0, Unit::Hertz),
    ParamInfo::log("High", 2_000.0, 18_000.0, 10_000.0, Unit::Hertz),
    ParamInfo::linear("Width", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::log("Attack", 0.000_5, 0.1, 0.005, Unit::Seconds),
    ParamInfo::log("Release", 0.005, 1.0, 0.08, Unit::Seconds),
    ParamInfo::linear("Gain", -12.0, 36.0, 12.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The lowest and the highest pitch of the "Pitch" carrier in Hz.
const PITCH_RANGE: (f32, f32) = (60.0, 1_000.0);

/// The pitch follower and the saw of the "Pitch" carrier.
#[derive(Debug, Clone, Copy)]
struct PitchCarrier {
    /// The state of the low-pass filter before the zero crossings.
    low: f32,
    /// The frames since the last rising zero crossing.
    since: u32,
    /// The frequency of the saw in Hz, and the frequency that it glides to.
    hz: f32,
    target: f32,
    /// The phase of the saw in cycles.
    phase: f32,
}

impl PitchCarrier {
    fn new() -> Self {
        Self {
            low: 0.0,
            since: 0,
            hz: 110.0,
            target: 110.0,
            phase: 0.0,
        }
    }

    /// Follow the pitch of `modulator` for one frame and give the next saw sample.
    fn next(&mut self, modulator: f32, rate: f32) -> f32 {
        // A one-pole low-pass at about 1 kHz keeps the fundamental.
        let last = self.low;
        self.low +=
            (1.0 - (-std::f32::consts::TAU * PITCH_RANGE.1 / rate).exp()) * (modulator - last);
        self.since = self.since.saturating_add(1);
        if last <= 0.0 && self.low > 0.0 {
            let hz = rate / self.since as f32;
            if (PITCH_RANGE.0..=PITCH_RANGE.1).contains(&hz) {
                self.target = hz;
            }
            self.since = 0;
        }
        // A glide of about 10 ms.
        self.hz += (self.target - self.hz) * (1.0 - (-1.0 / (0.01 * rate)).exp());
        let increment = (self.hz / rate).min(0.45);
        let value = 2.0 * self.phase - 1.0 - poly_blep(self.phase, increment);
        self.phase += increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        value * 0.5
    }
}

/// Two band-pass filters in a row, each with a gain of 1 at the center.
#[derive(Debug, Clone, Copy, Default)]
struct BandPass([Svf; 2]);

impl BandPass {
    fn process(&mut self, x: f32, c: &SvfCoefficients) -> f32 {
        let first = self.0[0].process_with(x, c).band * c.k;
        self.0[1].process_with(first, c).band * c.k
    }
}

/// The filters and the envelope of one band.
#[derive(Debug, Clone, Copy, Default)]
struct Band {
    modulator: BandPass,
    carrier: [BandPass; 2],
    envelope: f32,
}

/// The vocoder.
#[derive(Debug, Clone)]
pub struct Vocoder {
    rate: f32,
    ramps: Ramps<9>,
    bands: [Band; MAX_BANDS],
    coefficients: [SvfCoefficients; MAX_BANDS],
    attack: f32,
    release: f32,
    side: Option<(f32, f32)>,
    seed: u32,
    pitch: PitchCarrier,
}

impl Vocoder {
    /// Make a vocoder for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bands: [Band::default(); MAX_BANDS],
            coefficients: [SvfCoefficients::new(1_000.0, 1.0, rate); MAX_BANDS],
            attack: 0.0,
            release: 0.0,
            side: None,
            seed: 0x6A09_E667,
            pitch: PitchCarrier::new(),
        };
        device.update_bands();
        device.update_times();
        device
    }

    fn count(&self) -> usize {
        BAND_COUNTS[(self.ramps.get(BANDS) as usize).min(3)]
    }

    /// Place the band centers on a log scale from "Low" to "High".
    fn update_bands(&mut self) {
        let count = self.count();
        let low = self.ramps.get(LOW);
        let octaves = (self.ramps.get(HIGH) / low).log2();
        // A narrow band for "Width" 0, about one band spacing for 1.
        let resonance = 0.6 * (1.0 - self.ramps.get(WIDTH)) + 0.05;
        let k = damping(resonance);
        for (index, coefficient) in self.coefficients[..count].iter_mut().enumerate() {
            let position = index as f32 / (count - 1) as f32;
            let center = low * (position * octaves * LN_2).exp();
            *coefficient = SvfCoefficients::new(center, k, self.rate);
        }
    }

    fn update_times(&mut self) {
        self.attack = time_coefficient(self.ramps.target(ATTACK), self.rate);
        self.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
    }

    /// Give white noise from -1 to 1 (xorshift).
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

impl Device for Vocoder {
    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.update_bands();
        }
        let side = self.side.take();
        let modulator = 0.5 * (left + right);
        let carrier = match self.ramps.get(CARRIER).round() as usize {
            0 => side.unwrap_or((0.0, 0.0)),
            1 => {
                let noise = self.noise();
                (noise, noise)
            }
            _ => {
                let saw = self.pitch.next(modulator, self.rate);
                (saw, saw)
            }
        };
        let mut wet = (0.0, 0.0);
        let count = self.count();
        for (band, c) in self.bands[..count].iter_mut().zip(&self.coefficients) {
            let level = band.modulator.process(modulator, c).abs();
            let coefficient = if level > band.envelope {
                self.attack
            } else {
                self.release
            };
            band.envelope = level + coefficient * (band.envelope - level);
            wet.0 += band.carrier[0].process(carrier.0, c) * band.envelope;
            wet.1 += band.carrier[1].process(carrier.1, c) * band.envelope;
        }
        let gain = db_to_gain(self.ramps.get(GAIN));
        mix(
            (left, right),
            (wet.0 * gain, wet.1 * gain),
            self.ramps.get(MIX),
        )
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn reset(&mut self) {
        self.bands = [Band::default(); MAX_BANDS];
        self.pitch = PitchCarrier::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, magnitude, rms};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn sine(hz: f32, n: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * hz * n as f32 / RATE).sin()
    }

    #[test]
    fn silent_modulator_gives_silence() {
        let mut device = Vocoder::new(RATE, &defaults(&PARAMS));
        for n in 0..4_800 {
            device.set_sidechain(sine(300.0, n), sine(300.0, n));
            assert_eq!(device.process(0.0, 0.0), (0.0, 0.0));
        }
    }

    #[test]
    fn carrier_passes_where_the_modulator_has_energy() {
        // The modulator at the center of band 9 of 16 (1166 Hz), the carrier
        // with that frequency and 6 kHz: only the first passes.
        let center = 100.0 * 100.0_f32.powf(8.0 / 15.0);
        let mut device = Vocoder::new(RATE, &defaults(&PARAMS));
        let out: Vec<f32> = (0..48_000)
            .map(|n| {
                let carrier = sine(center, n) + sine(6_000.0, n);
                device.set_sidechain(carrier, carrier);
                let m = sine(center, n);
                device.process(m, m).0
            })
            .collect();
        let passed = magnitude(&out[9_600..], center, RATE);
        let blocked = magnitude(&out[9_600..], 6_000.0, RATE);
        assert!(passed > 10.0 * blocked, "{passed} {blocked}");
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn pitch_carrier_follows_the_pitch_of_the_modulator() {
        let mut params = defaults(&PARAMS);
        params[CARRIER] = 2.0;
        params[MIX] = 1.0;
        for hz in [110.0, 220.0, 330.0] {
            let mut device = Vocoder::new(RATE, &params);
            let out: Vec<f32> = (0..24_000)
                .map(|n| device.process(sine(hz, n), sine(hz, n)).0)
                .collect();
            assert!(
                (device.pitch.hz - hz).abs() < hz * 0.02,
                "{hz}: {}",
                device.pitch.hz
            );
            // The output has the fundamental of the modulator.
            let tail = &out[12_000..];
            assert!(magnitude(tail, hz, RATE) > 0.01, "{hz}");
        }
    }

    #[test]
    fn noise_carrier_needs_no_sidechain() {
        let mut params = defaults(&PARAMS);
        params[CARRIER] = 1.0;
        let mut device = Vocoder::new(RATE, &params);
        let out: Vec<f32> = (0..9_600)
            .map(|n| device.process(sine(500.0, n), 0.0).0)
            .collect();
        assert!(rms(&out[4_800..]) > 0.01);
    }
}

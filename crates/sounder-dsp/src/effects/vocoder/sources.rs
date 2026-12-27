//! The own sounds of the vocoder: the noise, and the saw at the pitch of the modulator.

use crate::oscillator::poly_blep;

/// White noise (xorshift).
#[derive(Debug, Clone, Copy)]
pub(super) struct NoiseSource(u32);

impl NoiseSource {
    pub(super) fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// Give the next sample from -1 to 1.
    #[inline]
    pub(super) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// The lowest and the highest pitch of the "Pitch" carrier in Hz.
const PITCH_RANGE: (f32, f32) = (60.0, 1_000.0);

/// The pitch follower and the saw of the "Pitch" carrier.
#[derive(Debug, Clone, Copy)]
pub(super) struct PitchCarrier {
    rate: f32,
    /// The part of the way of the low-pass filter and of the glide in each frame.
    low_part: f32,
    glide_part: f32,
    /// The state of the low-pass filter before the zero crossings.
    low: f32,
    /// The frames since the last rising zero crossing.
    since: u32,
    /// The frequency of the saw in Hz, and the frequency that it glides to.
    pub(super) hz: f32,
    target: f32,
    /// The phase of the saw in cycles.
    phase: f32,
}

impl PitchCarrier {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            rate,
            // A one-pole low-pass at about 1 kHz keeps the fundamental.
            low_part: 1.0 - (-std::f32::consts::TAU * PITCH_RANGE.1 / rate).exp(),
            // A glide of about 10 ms.
            glide_part: 1.0 - (-1.0 / (0.01 * rate)).exp(),
            low: 0.0,
            since: 0,
            hz: 110.0,
            target: 110.0,
            phase: 0.0,
        }
    }

    /// Follow the pitch of `modulator` for one frame and give the next saw sample.
    pub(super) fn next(&mut self, modulator: f32) -> f32 {
        let last = self.low;
        self.low += self.low_part * (modulator - last);
        self.since = self.since.saturating_add(1);
        if last <= 0.0 && self.low > 0.0 {
            let hz = self.rate / self.since as f32;
            if (PITCH_RANGE.0..=PITCH_RANGE.1).contains(&hz) {
                self.target = hz;
            }
            self.since = 0;
        }
        self.hz += (self.target - self.hz) * self.glide_part;
        let increment = (self.hz / self.rate).min(0.45);
        let value = 2.0 * self.phase - 1.0 - poly_blep(self.phase, increment);
        self.phase += increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        value * 0.5
    }
}

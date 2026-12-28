//! The output after the voices: the volume, the DC blocker, the effects and
//! their sleep.

use super::Synth2;
use super::params::DELAY_ON;

/// The gain of one voice before the volume. It leaves headroom for chords.
const VOICE_GAIN: f32 = 0.25;

/// The level under which the output with no voice counts as silence (-140 dBFS).
const QUIET_LEVEL: f32 = 1e-7;

/// The quiet time after which the effects with no voice sleep, in seconds.
const QUIET_SECONDS: f32 = 0.2;

/// The quiet time with the echo on: longer than the longest echo time (4 s).
const QUIET_SECONDS_ECHO: f32 = 4.5;

/// A high pass at about 10 Hz: hard sync and narrow pulses give a DC part.
pub(super) struct DcBlocker {
    /// The last input and output on each side.
    sides: [(f32, f32); 2],
    /// The feedback.
    pole: f32,
}

impl DcBlocker {
    /// Make the blocker for a sample rate in Hz.
    pub(super) fn new(rate: f32) -> Self {
        Self {
            sides: [(0.0, 0.0); 2],
            pole: 1.0 - std::f32::consts::TAU * 10.0 / rate,
        }
    }

    /// Give the next frame without its DC part.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut out = [left, right];
        for (sample, (input, output)) in out.iter_mut().zip(&mut self.sides) {
            *output = *sample - *input + self.pole * *output;
            *input = *sample;
            *sample = *output;
        }
        (out[0], out[1])
    }
}

impl Synth2 {
    /// The number of quiet frames with no voice after which the effects sleep.
    pub(super) fn sleep_after(&self) -> f32 {
        if self.base[DELAY_ON] > 0.0 {
            // An echo can be quiet between two repeats: wait longer than the longest delay.
            QUIET_SECONDS_ECHO * self.sample_rate
        } else {
            QUIET_SECONDS * self.sample_rate
        }
    }

    /// Finish a frame with no voice: the same steps as `next_frame` after the voices.
    ///
    /// When the tails of the effects are under [`QUIET_LEVEL`] for long enough, the
    /// effects sleep: the frame is silence and costs only the transport step.
    pub(super) fn voices_off(&mut self) -> (f32, f32) {
        if self.quiet_frames as f32 >= self.sleep_after() {
            self.transport = self.transport.advanced(1);
            return (0.0, 0.0);
        }
        let (left, right) = self.output(0.0, 0.0);
        if left.abs() < QUIET_LEVEL && right.abs() < QUIET_LEVEL {
            self.quiet_frames += 1;
        } else {
            self.quiet_frames = 0;
        }
        (left, right)
    }

    /// Finish a frame from the sum of the voices: the transport step, the
    /// volume, the DC filter and the effects.
    #[inline]
    pub(super) fn output(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.transport = self.transport.advanced(1);
        let gain = VOICE_GAIN * self.volume;
        let (left, right) = self.dc.process(left * gain, right * gain);
        self.chain.process(left, right, &self.base)
    }
}

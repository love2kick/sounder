//! The gain of the phaser and of the flanger over the frequency, for the pictures.

use std::f32::consts::TAU;

use super::{CENTER, FEEDBACK, Kind, MIX, MODE, PARAMS, STAGES, coefficient, line_frames};

/// A complex number.
type Complex = (f32, f32);

fn times(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn over(a: Complex, b: Complex) -> Complex {
    let power = b.0 * b.0 + b.1 * b.1;
    let (re, im) = times(a, (b.0, -b.1));
    (re / power, im / power)
}

/// The response at a fixed frequency of the stages, with the formulas of the device.
#[derive(Debug, Clone, Copy)]
pub struct Response {
    kind: Kind,
    /// The frequency of the stages or of the delay in Hz without a movement.
    pub center: f32,
    /// The feedback from -0.95 to 0.95.
    pub feedback: f32,
    mix: f32,
    rate: f32,
}

impl Response {
    /// Make the response of the values `params` at a sample rate in Hz.
    pub fn new(params: &[f32], rate: f32) -> Self {
        let value = |index: usize| {
            let info = &PARAMS[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        };
        Self {
            kind: Kind::new(value(MODE), value(STAGES)),
            center: value(CENTER),
            feedback: value(FEEDBACK),
            mix: value(MIX),
            rate,
        }
    }

    /// Give the response at another frequency of the stages in Hz.
    pub fn at(self, center: f32) -> Self {
        Self { center, ..self }
    }

    /// Give the gain in dB at a frequency in Hz.
    pub fn db(&self, hz: f32) -> f32 {
        let w = TAU * hz / self.rate;
        let turn = |frames: f32| -> Complex { ((w * frames).cos(), -(w * frames).sin()) };
        let back = turn(1.0);
        let path = match self.kind {
            Kind::Stages(count) => {
                // One stage is (a + 1/z) / (1 + a/z): it only turns the phase.
                let a = coefficient(self.center, self.rate);
                let one = over((a + back.0, back.1), (1.0 + a * back.0, a * back.1));
                let angle = one.1.atan2(one.0) * count as f32;
                (angle.cos(), angle.sin())
            }
            Kind::Flanger => {
                // The line has the interpolation of `FractionalDelay::read`.
                let longest = (line_frames(self.rate) - 2) as f32;
                let delay = (self.rate / self.center).clamp(1.0, longest);
                let (first, second) = (turn(delay.floor()), turn(delay.floor() + 1.0));
                let part = delay.fract();
                (
                    first.0 + (second.0 - first.0) * part,
                    first.1 + (second.1 - first.1) * part,
                )
            }
        };
        // The feedback comes back one frame later.
        let loop_gain = times(path, back);
        let input = (
            1.0 - self.feedback * loop_gain.0,
            -self.feedback * loop_gain.1,
        );
        let wet = over(path, input);
        let out = (1.0 + (wet.0 - 1.0) * self.mix, wet.1 * self.mix);
        10.0 * (out.0 * out.0 + out.1 * out.1).max(1e-12).log10()
    }
}

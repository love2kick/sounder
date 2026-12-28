//! The modules that calculate with signals: arithmetic, mixer, curves, comparison and logic.

use sounder_dsp::approx;

use super::{Dsp, Io, high, hz};

/// A function of inputs A and B.
pub(super) struct Binary(pub(super) fn(f32, f32) -> f32);

impl Dsp for Binary {
    fn process(&mut self, io: &mut Io<'_>) {
        let (a, b) = (io.input(0), io.input(1));
        let f = self.0;
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            *out = f(*a, *b);
        }
    }
}

/// In × gain + offset.
pub(super) struct Scale;

impl Dsp for Scale {
    fn process(&mut self, io: &mut Io<'_>) {
        let (gain, offset) = (io.param(0), io.param(1));
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = x * gain + offset;
        }
    }
}

/// A crossfade from A to B by the amount (the parameter plus the input).
pub(super) struct Mix;

impl Dsp for Mix {
    fn process(&mut self, io: &mut Io<'_>) {
        let amount = io.param(0);
        let (a, b, t) = (io.input(0), io.input(1), io.input(2));
        for (i, out) in io.out(0).iter_mut().enumerate() {
            let t = (amount + t[i]).clamp(0.0, 1.0);
            *out = a[i] + (b[i] - a[i]) * t;
        }
    }
}

/// A clip into the range from min to max.
pub(super) struct Clip;

impl Dsp for Clip {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (low, high) = (io.param(1).min(io.param(2)), io.param(1).max(io.param(2)));
        let center = 0.5 * (low + high);
        let half = (0.5 * (high - low)).max(1e-9);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = match mode {
                1 => center + half * approx::tanh_fine((x - center) / half),
                2 => {
                    // A triangle fold: the signal turns back at each edge.
                    let t = ((x - low) / (2.0 * half)).rem_euclid(2.0);
                    low + 2.0 * half * if t > 1.0 { 2.0 - t } else { t }
                }
                _ => x.clamp(low, high),
            };
        }
    }
}

/// A curve (see [`crate::library::CURVE_MODES`]).
pub(super) struct Curve;

impl Dsp for Curve {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let power = approx::exp2(io.param(1) * 3.0);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = match mode {
                1 => approx::exp2(x.clamp(-30.0, 30.0)),
                2 => hz(x.clamp(-200.0, 300.0)),
                3 if *x > 0.0 => 69.0 + 12.0 * (x / 440.0).log2(),
                3 => 0.0,
                4 => 10.0_f32.powf(x.clamp(-200.0, 60.0) / 20.0),
                _ => x.signum() * x.abs().powf(power),
            };
        }
    }
}

/// 1 if the comparison of A and B is true, else 0.
pub(super) struct Compare;

impl Dsp for Compare {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (a, b) = (io.input(0), io.input(1));
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            let true_ = match mode {
                1 => a < b,
                2 => a >= b,
                3 => a <= b,
                4 => a == b,
                5 => a != b,
                _ => a > b,
            };
            *out = if true_ { 1.0 } else { 0.0 };
        }
    }
}

/// B if the selector is above 0.5, else A.
pub(super) struct Select;

impl Dsp for Select {
    fn process(&mut self, io: &mut Io<'_>) {
        let (select, a, b) = (io.input(0), io.input(1), io.input(2));
        for (i, out) in io.out(0).iter_mut().enumerate() {
            *out = if select[i] > 0.5 { b[i] } else { a[i] };
        }
    }
}

/// The last value of the input in the block.
pub(super) struct ToControl;

impl Dsp for ToControl {
    fn process(&mut self, io: &mut Io<'_>) {
        let input = io.input(0);
        let value = input.last().copied().unwrap_or(0.0);
        io.set_values(&[value]);
    }
}

/// 1 if the input is above the threshold, else 0.
pub(super) struct Gate;

impl Dsp for Gate {
    fn process(&mut self, io: &mut Io<'_>) {
        let threshold = io.param(0);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = if *x > threshold { 1.0 } else { 0.0 };
        }
    }
}

/// AND, OR, XOR or NOT of gates.
pub(super) struct Logic;

impl Dsp for Logic {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (a, b) = (io.input(0), io.input(1));
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            let (a, b) = (high(*a), high(*b));
            let value = match mode {
                1 => a || b,
                2 => a != b,
                3 => !a,
                _ => a && b,
            };
            *out = if value { 1.0 } else { 0.0 };
        }
    }
}

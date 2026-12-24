//! A stereo biquad filter with the formulas of the RBJ Audio EQ Cookbook.

use std::f32::consts::PI;

/// The highest filter frequency as a part of the sample rate.
const MAX_FREQUENCY_RATIO: f32 = 0.49;

/// The shape of a biquad filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadShape {
    /// Boost or cut the frequencies below the frequency.
    LowShelf,
    /// Boost or cut a band around the frequency.
    Peak,
    /// Boost or cut the frequencies above the frequency.
    HighShelf,
    /// Keep the frequencies below the frequency (12 dB per octave).
    LowPass,
    /// Keep the frequencies above the frequency (12 dB per octave).
    HighPass,
    /// Keep a band around the frequency (0 dB at the frequency).
    BandPass,
    /// Remove a narrow band around the frequency.
    Notch,
}

/// The most sections of a [`cut_qs`] filter.
pub const CUT_SECTIONS: usize = 4;

/// Give the qualities of the biquads in series that make a Butterworth
/// low-pass or high-pass filter with 1, 2 or 4 `sections` (12, 24 or 48 dB
/// per octave), flat in its pass band. The last one has the highest quality.
///
/// # Panics
///
/// Panics for another number of sections.
pub fn cut_qs(sections: usize) -> &'static [f32] {
    match sections {
        1 => &[std::f32::consts::FRAC_1_SQRT_2],
        2 => &[0.541_196_1, 1.306_563],
        CUT_SECTIONS => &[0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4],
        _ => panic!("no cut filter with {sections} sections"),
    }
}

/// The coefficients of a biquad, normalized by `a0`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coefficients {
    /// The coefficients of a filter that changes nothing.
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };
}

/// A frequency as the turn of one and of two samples, for [`Biquad::power`].
#[derive(Debug, Clone, Copy)]
pub struct Turn {
    sin1: f64,
    cos1: f64,
    sin2: f64,
    cos2: f64,
}

impl Turn {
    /// Give the turn of a frequency in Hz for a sample rate in Hz.
    pub fn new(hz: f32, rate: f32) -> Self {
        let w = 2.0 * std::f64::consts::PI * f64::from(hz) / f64::from(rate);
        let (sin1, cos1) = w.sin_cos();
        let (sin2, cos2) = (2.0 * w).sin_cos();
        Self {
            sin1,
            cos1,
            sin2,
            cos2,
        }
    }
}

/// A stereo biquad filter (transposed direct form II).
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    coefficients: Coefficients,
    /// The filter memory of each channel.
    state: [[f32; 2]; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            coefficients: Coefficients::IDENTITY,
            state: [[0.0; 2]; 2],
        }
    }
}

impl Biquad {
    /// Make a filter that changes nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Calculate the coefficients. The filter memory stays, so a change has no click.
    ///
    /// `frequency` is in Hz, `q` is the quality (bandwidth) and `gain_db` is the
    /// boost or cut in dB.
    pub fn set(&mut self, shape: BiquadShape, frequency: f32, q: f32, gain_db: f32, rate: f32) {
        let frequency = frequency.clamp(10.0, rate * MAX_FREQUENCY_RATIO);
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * frequency / rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q.max(0.01));
        let (b0, b1, b2, a0, a1, a2) = match shape {
            BiquadShape::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            BiquadShape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            BiquadShape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
            BiquadShape::LowPass => {
                // 1 - cos without the rounding error near 0 Hz.
                let half = (w0 / 2.0).sin().powi(2);
                (half, 2.0 * half, half, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            BiquadShape::HighPass => {
                let half = (1.0 + cos) / 2.0;
                (
                    half,
                    -2.0 * half,
                    half,
                    1.0 + alpha,
                    -2.0 * cos,
                    1.0 - alpha,
                )
            }
            BiquadShape::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            BiquadShape::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        self.coefficients = Coefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        };
    }

    /// Filter one stereo frame.
    #[inline]
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        (self.channel(0, left), self.channel(1, right))
    }

    /// Give the gain of the filter in dB at a frequency in Hz, for a sample rate in Hz.
    ///
    /// The value comes from the coefficients, not from a signal: the user
    /// interface draws the response curve with it.
    pub fn response_db(&self, hz: f32, rate: f32) -> f32 {
        (10.0 * self.power(&Turn::new(hz, rate)).log10()) as f32
    }

    /// Give the gain of the filter as a power factor at a point of the
    /// frequency axis. The power of filters in series is the product.
    pub fn power(&self, turn: &Turn) -> f64 {
        let c = self.coefficients;
        // H(z) at z = e^jw: (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2).
        let part = |x0: f32, x1: f32, x2: f32| {
            let (x0, x1, x2) = (f64::from(x0), f64::from(x1), f64::from(x2));
            let re = x0 + x1 * turn.cos1 + x2 * turn.cos2;
            let im = -x1 * turn.sin1 - x2 * turn.sin2;
            re * re + im * im
        };
        part(c.b0, c.b1, c.b2) / part(1.0, c.a1, c.a2)
    }

    /// Tell if the filter memory is silence.
    pub fn is_clear(&self) -> bool {
        self.state
            .as_flattened()
            .iter()
            .all(|&z| crate::silence::is_silent(z))
    }

    /// Clear the filter memory.
    pub fn reset(&mut self) {
        self.state = [[0.0; 2]; 2];
    }

    #[inline]
    fn channel(&mut self, index: usize, input: f32) -> f32 {
        let c = self.coefficients;
        let [z1, z2] = &mut self.state[index];
        let output = c.b0 * input + *z1;
        // A decaying state can fall below the normal range: keep it at 0 so a
        // silent tail stays cheap also where flush-to-zero is off.
        *z1 = super::flush_tiny(c.b1 * input - c.a1 * output + *z2);
        *z2 = super::flush_tiny(c.b2 * input - c.a2 * output);
        output
    }
}

/// Filter stereo frames in place through the `filters` in series, with the
/// same result as [`Biquad::process`] of each filter for each frame.
pub fn process_series<'a>(
    mut filters: impl Iterator<Item = &'a mut Biquad>,
    frames: &mut [(f32, f32)],
) {
    // Four filters for each pass over the frames: the processor works on them
    // at the same time. A pass for one filter waits for its own last frame.
    loop {
        let group: [Option<&mut Biquad>; 4] = std::array::from_fn(|_| filters.next());
        match group {
            [Some(a), Some(b), Some(c), Some(d)] => process_group([a, b, c, d], frames),
            [Some(a), Some(b), Some(c), _] => return process_group([a, b, c], frames),
            [Some(a), Some(b), ..] => return process_group([a, b], frames),
            [Some(a), ..] => return process_group([a], frames),
            _ => return,
        }
    }
}

/// Filter stereo frames through a few filters in one pass.
fn process_group<const N: usize>(filters: [&mut Biquad; N], frames: &mut [(f32, f32)]) {
    // A local copy: the compiler keeps the values in registers.
    let mut group = filters.each_ref().map(|filter| **filter);
    for frame in frames {
        for filter in &mut group {
            *frame = filter.process(frame.0, frame.1);
        }
    }
    for (filter, done) in filters.into_iter().zip(group) {
        *filter = done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the gain in dB of a sine at `hz` after the filter settles.
    fn gain_db(filter: &mut Biquad, hz: f32) -> f32 {
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let (output, _) = filter.process(input, input);
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        20.0 * peak.log10()
    }

    #[test]
    fn identity_passes_signal() {
        let mut filter = Biquad::new();
        assert_eq!(filter.process(0.5, -0.25), (0.5, -0.25));
    }

    #[test]
    fn peak_boosts_its_frequency_only() {
        let mut filter = Biquad::new();
        filter.set(BiquadShape::Peak, 1_000.0, 1.0, 6.0, RATE);
        assert!((gain_db(&mut filter, 1_000.0) - 6.0).abs() < 0.2);
        assert!(gain_db(&mut filter, 50.0).abs() < 0.3);
    }

    #[test]
    fn response_matches_signal_gain() {
        let mut filter = Biquad::new();
        filter.set(BiquadShape::Peak, 1_000.0, 2.0, -9.0, RATE);
        for hz in [100.0, 800.0, 1_000.0, 5_000.0] {
            let calculated = filter.response_db(hz, RATE);
            assert!(
                (calculated - gain_db(&mut filter, hz)).abs() < 0.1,
                "{hz} Hz"
            );
        }
        assert!((filter.response_db(1_000.0, RATE) + 9.0).abs() < 0.01);
    }

    #[test]
    fn a_band_pass_keeps_and_a_notch_removes_its_frequency() {
        let mut filter = Biquad::new();
        filter.set(BiquadShape::BandPass, 1_000.0, 2.0, 0.0, RATE);
        assert!(gain_db(&mut filter, 1_000.0).abs() < 0.05);
        assert!(gain_db(&mut filter, 100.0) < -20.0);
        filter.set(BiquadShape::Notch, 1_000.0, 2.0, 0.0, RATE);
        assert!(gain_db(&mut filter, 1_000.0) < -60.0);
        assert!(gain_db(&mut filter, 100.0).abs() < 0.1);
    }

    /// The sections of a cut filter together have -3 dB at the frequency and
    /// no boost in the pass band.
    #[test]
    fn cut_sections_make_a_flat_pass_band() {
        for sections in [1, 2, CUT_SECTIONS] {
            let level = |hz: f32| -> f32 {
                let db = |q: &f32| {
                    let mut filter = Biquad::new();
                    filter.set(BiquadShape::HighPass, 200.0, *q, 0.0, RATE);
                    filter.response_db(hz, RATE)
                };
                cut_qs(sections).iter().map(db).sum()
            };
            assert!((level(200.0) + 3.01).abs() < 0.05, "{sections}");
            assert!((210..5_000).step_by(10).all(|hz| level(hz as f32) < 0.01));
        }
    }

    #[test]
    fn shelves_change_their_side_only() {
        let mut low = Biquad::new();
        low.set(BiquadShape::LowShelf, 200.0, 0.707, -12.0, RATE);
        assert!((gain_db(&mut low, 30.0) + 12.0).abs() < 0.5);
        assert!(gain_db(&mut low, 5_000.0).abs() < 0.3);

        let mut high = Biquad::new();
        high.set(BiquadShape::HighShelf, 4_000.0, 0.707, 9.0, RATE);
        assert!((gain_db(&mut high, 15_000.0) - 9.0).abs() < 0.5);
        assert!(gain_db(&mut high, 100.0).abs() < 0.3);
    }
}

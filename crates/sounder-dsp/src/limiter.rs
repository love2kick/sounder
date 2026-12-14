//! A peak limiter that protects the output.

/// The default ceiling as a linear gain (about -0.3 dBFS).
pub const DEFAULT_CEILING: f32 = 0.966;

/// The time for the gain to come back to unity, in seconds.
const RELEASE_SECONDS: f32 = 0.1;

/// A stereo peak limiter with instant attack and exponential release.
///
/// The limiter has no lookahead. A peak above the ceiling sets the gain at
/// once, so no sample goes above the ceiling. A final clamp catches values
/// that are not numbers or that are infinite.
#[derive(Debug, Clone, Copy)]
pub struct Limiter {
    ceiling: f32,
    gain: f32,
    release: f32,
}

impl Limiter {
    /// Make a limiter for a sample rate in Hz with the ceiling `ceiling` (linear gain).
    pub fn new(sample_rate: f32, ceiling: f32) -> Self {
        let release_samples = (RELEASE_SECONDS * sample_rate).max(1.0);
        Self {
            ceiling,
            gain: 1.0,
            // The gain moves 1 - 1/e of the way to unity in `RELEASE_SECONDS`.
            release: 1.0 - (-1.0 / release_samples).exp(),
        }
    }

    /// The current gain reduction as a linear gain. 1.0 means no reduction.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// Process one stereo frame.
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let left = sanitize(left);
        let right = sanitize(right);
        let peak = left.abs().max(right.abs());
        let needed = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        if needed < self.gain {
            self.gain = needed;
        } else {
            self.gain += (1.0 - self.gain) * self.release;
            self.gain = self.gain.min(needed);
        }
        let limit = |value: f32| (value * self.gain).clamp(-self.ceiling, self.ceiling);
        (limit(left), limit(right))
    }
}

/// Give 0 for a value that is not a number. Clamp infinite values.
fn sanitize(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-1.0e6, 1.0e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_signal_does_not_change() {
        let mut limiter = Limiter::new(48_000.0, DEFAULT_CEILING);
        for n in 0..1_000 {
            let value = (n as f32 * 0.01).sin() * 0.5;
            assert_eq!(limiter.process(value, -value), (value, -value));
        }
    }

    #[test]
    fn loud_signal_stays_below_ceiling() {
        let mut limiter = Limiter::new(48_000.0, DEFAULT_CEILING);
        for n in 0..10_000 {
            let value = (n as f32 * 0.05).sin() * 4.0;
            let (left, right) = limiter.process(value, value * 0.5);
            assert!(left.abs() <= DEFAULT_CEILING && right.abs() <= DEFAULT_CEILING);
        }
        assert!(limiter.gain() < 0.3);
    }

    #[test]
    fn gain_comes_back_after_peak() {
        let mut limiter = Limiter::new(48_000.0, DEFAULT_CEILING);
        limiter.process(2.0, 2.0);
        assert!(limiter.gain() < 0.5);
        for _ in 0..48_000 {
            limiter.process(0.0, 0.0);
        }
        assert!(limiter.gain() > 0.99);
    }

    #[test]
    fn not_a_number_becomes_silence() {
        let mut limiter = Limiter::new(48_000.0, DEFAULT_CEILING);
        assert_eq!(limiter.process(f32::NAN, f32::INFINITY).0, 0.0);
        assert!(limiter.process(0.0, f32::INFINITY).1 <= DEFAULT_CEILING);
    }
}

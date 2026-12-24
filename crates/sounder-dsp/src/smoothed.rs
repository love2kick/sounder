//! Smooth changes of parameter values.

/// A value that moves to its target in a linear ramp.
///
/// A sudden change of gain or frequency causes a click. This type spreads the
/// change over a fixed number of samples.
#[derive(Debug, Clone, Copy)]
pub struct SmoothedValue {
    current: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_samples: u32,
}

impl SmoothedValue {
    /// Make a value that starts at `initial` with no ramp in progress.
    ///
    /// `ramp_samples` is the length of each ramp in samples. 0 means no ramp.
    pub fn new(initial: f32, ramp_samples: u32) -> Self {
        Self {
            current: initial,
            target: initial,
            step: 0.0,
            remaining: 0,
            ramp_samples,
        }
    }

    /// Give the number of samples for a ramp of `seconds` at `sample_rate` Hz.
    pub fn ramp_samples_for(seconds: f32, sample_rate: f32) -> u32 {
        (seconds * sample_rate).round().max(0.0) as u32
    }

    /// Start a ramp from the current value to `target`.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
        if self.ramp_samples == 0 {
            self.current = target;
            self.remaining = 0;
            return;
        }
        self.step = (target - self.current) / self.ramp_samples as f32;
        self.remaining = self.ramp_samples;
    }

    /// Start a ramp from the current value to `target` in `samples` samples.
    ///
    /// The ramp length of the next [`SmoothedValue::set_target`] does not change.
    pub fn set_target_in(&mut self, target: f32, samples: u32) {
        let ramp = self.ramp_samples;
        self.ramp_samples = samples;
        self.set_target(target);
        self.ramp_samples = ramp;
    }

    /// Give the next value and move one sample along the ramp.
    pub fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            // The last step sets the exact target. Thus float errors do not add up.
            self.current = if self.remaining == 0 {
                self.target
            } else {
                self.current + self.step
            };
        }
        self.current
    }

    /// Move `frames` samples along the ramp, like `frames` calls of
    /// [`SmoothedValue::next_value`].
    pub fn skip(&mut self, frames: usize) {
        for _ in 0..frames.min(self.remaining as usize) {
            self.next_value();
        }
    }

    /// The current value.
    pub fn current(&self) -> f32 {
        self.current
    }

    /// The target value.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Tell if a ramp is in progress.
    pub fn is_smoothing(&self) -> bool {
        self.remaining > 0
    }

    /// Tell if the next samples give the current value, bit for bit: no ramp
    /// runs, or a ramp to the same value (a parameter was set again).
    pub fn is_still(&self) -> bool {
        self.remaining == 0 || (self.step == 0.0 && self.current == self.target)
    }

    /// Tell if the value changes in the next samples: a ramp runs and the
    /// value is not at the target. A ramp to the same value does not move.
    pub fn is_moving(&self) -> bool {
        self.remaining > 0 && self.current != self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_target_after_ramp() {
        let mut value = SmoothedValue::new(0.0, 4);
        value.set_target(1.0);
        let ramp: Vec<f32> = (0..4).map(|_| value.next_value()).collect();
        assert_eq!(ramp, [0.25, 0.5, 0.75, 1.0]);
        assert!(!value.is_smoothing());
        assert_eq!(value.next_value(), 1.0);
    }

    #[test]
    fn a_skip_moves_like_single_samples() {
        for frames in [0, 1, 3, 4, 9] {
            let mut single = SmoothedValue::new(0.1, 4);
            single.set_target(0.7);
            let mut skipped = single;
            for _ in 0..frames {
                single.next_value();
            }
            skipped.skip(frames);
            assert_eq!(skipped.current().to_bits(), single.current().to_bits());
            assert_eq!(skipped.is_smoothing(), single.is_smoothing());
        }
    }

    #[test]
    fn a_ramp_to_the_same_value_is_still() {
        let mut value = SmoothedValue::new(0.5, 4);
        assert!(value.is_still());
        value.set_target(0.5);
        assert!(value.is_still());
        value.set_target(0.6);
        assert!(!value.is_still());
        value.skip(4);
        assert!(value.is_still());
    }

    #[test]
    fn set_target_in_uses_given_length_once() {
        let mut value = SmoothedValue::new(0.0, 4);
        value.set_target_in(1.0, 2);
        let ramp: Vec<f32> = (0..2).map(|_| value.next_value()).collect();
        assert_eq!(ramp, [0.5, 1.0]);
        value.set_target(0.0);
        assert_eq!(
            value.next_value(),
            0.75,
            "the normal ramp is 4 samples again"
        );
    }

    #[test]
    fn new_target_during_ramp_starts_from_current_value() {
        let mut value = SmoothedValue::new(0.0, 4);
        value.set_target(1.0);
        value.next_value();
        value.next_value();
        value.set_target(0.0);
        assert!((value.next_value() - 0.375).abs() < 1e-6);
    }

    #[test]
    fn zero_ramp_sets_value_at_once() {
        let mut value = SmoothedValue::new(0.0, 0);
        value.set_target(0.7);
        assert_eq!(value.current(), 0.7);
        assert!(!value.is_smoothing());
    }

    #[test]
    fn ramp_samples_for_20_ms() {
        assert_eq!(SmoothedValue::ramp_samples_for(0.02, 48_000.0), 960);
    }
}

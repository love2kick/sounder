//! Smooth changes of parameter values.

use crate::oversample::PART;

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
    ///
    /// A value that rests at `target` stays at rest: automation and a new render graph set
    /// each value again, and a ramp to the same value costs time and changes nothing.
    pub fn set_target(&mut self, target: f32) {
        if self.remaining == 0 && self.current == target && self.target == target {
            return;
        }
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

/// The length of the fade of a [`Switch`] in seconds.
const SWITCH_SECONDS: f32 = 0.01;

/// A part of a device that goes on and off in a short linear fade (10 ms),
/// so the change has no click.
///
/// A part that changes its kind (the type of a filter) fades out, changes
/// while it is off, and fades in again.
#[derive(Debug, Clone, Copy)]
pub struct Switch {
    /// The level of the part: 0 is off, 1 is on.
    level: f32,
    step: f32,
    on: bool,
}

impl Switch {
    /// Make a switch that is on or off, with no fade in progress.
    pub fn new(on: bool, rate: f32) -> Self {
        Self {
            level: if on { 1.0 } else { 0.0 },
            step: 1.0 / (SWITCH_SECONDS * rate).max(1.0),
            on,
        }
    }

    /// Start a fade from the current level to on or off.
    pub fn set(&mut self, on: bool) {
        self.on = on;
    }

    /// Move one sample along the fade and give the level.
    pub fn next_level(&mut self) -> f32 {
        self.level = if self.on {
            (self.level + self.step).min(1.0)
        } else {
            (self.level - self.step).max(0.0)
        };
        self.level
    }

    /// Move `frames` samples along the fade and give the level at the end, like
    /// as many calls of [`Switch::next_level`].
    pub fn skip(&mut self, frames: usize) -> f32 {
        for _ in 0..frames {
            if !self.is_fading() {
                break;
            }
            self.next_level();
        }
        self.level
    }

    /// Tell if the part is off and no fade runs: it needs no work.
    pub fn is_off(&self) -> bool {
        !self.on && self.level <= 0.0
    }

    /// Tell if the part is on and no fade runs: its output is the full output.
    pub fn is_full(&self) -> bool {
        self.on && self.level >= 1.0
    }

    /// Tell if a fade runs.
    pub fn is_fading(&self) -> bool {
        !self.is_off() && !self.is_full()
    }
}

/// Give `now` after one step of at most `step` to `target`. The last step gives the exact target.
pub(crate) fn approach(now: f32, target: f32, step: f32) -> f32 {
    if (target - now).abs() <= step {
        target
    } else {
        now + step.copysign(target - now)
    }
}

/// A gain that goes from one value to another in a line over [`PART`] frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Glide {
    pub(crate) from: f32,
    pub(crate) to: f32,
}

impl Glide {
    /// Make a gain that stays at `value`.
    pub(crate) fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
        }
    }

    /// End the line: the value stays.
    pub(crate) fn settle(&mut self) {
        self.from = self.to;
    }

    /// Tell if the gain is 0 in the whole line.
    pub(crate) fn is_zero(&self) -> bool {
        self.from == 0.0 && self.to == 0.0
    }

    /// Give the value of each frame from `start` frames after the start of the line.
    #[inline]
    pub(crate) fn values(self, start: usize) -> impl Fn(usize) -> f32 {
        let step = (self.to - self.from) / PART as f32;
        // The processor changes four `i32` to `f32` at a time, but only one `usize`.
        move |frame| self.from + step * (start + frame + 1) as i32 as f32
    }

    /// Give the values of the frames from `start` frames after the start of the line.
    pub(crate) fn line(self, start: usize) -> [f32; PART] {
        if self.from == self.to {
            [self.to; PART]
        } else {
            std::array::from_fn(self.values(start))
        }
    }

    /// Multiply samples. The gain 1 does not change them.
    pub(crate) fn apply(self, start: usize, samples: &mut [f32]) {
        if self.from != self.to {
            let value = self.values(start);
            for (frame, x) in samples.iter_mut().enumerate() {
                *x *= value(frame);
            }
        } else if self.to != 1.0 {
            samples.iter_mut().for_each(|x| *x *= self.to);
        }
    }

    /// Add samples to `sum` with this gain.
    pub(crate) fn add(self, start: usize, samples: &[f32], sum: &mut [f32]) {
        if self.from != self.to {
            let value = self.values(start);
            for (frame, (sum, x)) in sum.iter_mut().zip(samples).enumerate() {
                *sum += x * value(frame);
            }
        } else if self.to != 0.0 {
            for (sum, x) in sum.iter_mut().zip(samples) {
                *sum += x * self.to;
            }
        }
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

    #[test]
    fn a_switch_fades_and_turns_back_from_its_level() {
        let mut switch = Switch::new(false, 1_000.0);
        assert!(switch.is_off() && !switch.is_fading());
        switch.set(true);
        let up: Vec<f32> = (0..5).map(|_| switch.next_level()).collect();
        assert!(up.windows(2).all(|w| (w[1] - w[0] - 0.1).abs() < 1e-6));
        assert!(switch.is_fading());
        switch.set(false);
        assert!((switch.next_level() - 0.4).abs() < 1e-6);
        switch.set(true);
        assert!((switch.skip(2) - 0.6).abs() < 1e-6);
        for _ in 0..10 {
            switch.next_level();
        }
        assert!(switch.is_full());
        assert_eq!(switch.next_level(), 1.0);
    }

    #[test]
    fn a_value_at_rest_stays_at_rest_when_it_is_set_again() {
        let mut value = SmoothedValue::new(0.5, 4);
        value.set_target(0.5);
        assert!(!value.is_smoothing() && value.next_value() == 0.5);
        // In the middle of a ramp the same target starts the ramp again.
        value.set_target(1.0);
        value.next_value();
        value.next_value();
        value.set_target(1.0);
        let rest: Vec<f32> = (0..4).map(|_| value.next_value()).collect();
        assert_eq!(rest, [0.8125, 0.875, 0.9375, 1.0]);
        assert!(!value.is_smoothing());
        value.set_target(1.0);
        assert!(!value.is_smoothing());
    }
}

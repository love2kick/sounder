//! Simple tone parts of the drive effects: a tilt around 1 kHz and a filter
//! that removes an offset (DC).

use sounder_core::level::db_to_gain;

use super::{OnePole, flush_tiny};
use crate::silence::is_silent;
use crate::smoothed::Switch;

/// The cutoff of the DC filters of the drive effects in Hz.
pub(super) const DC_CUTOFF: f32 = 10.0;

/// The frequency in Hz that a [`Tilt`] does not change.
const MIDDLE: f32 = 1_000.0;

/// A tilt: it lifts the high sound and lowers the low sound by the same
/// value, or the other way round. At 0 dB it is off and costs nothing. Two
/// tilts with opposite values take each other back.
///
/// The analog form is `(k s + 1) / (s + k)`, where `k` is the gain of the high
/// sound and `s` is 1 at [`MIDDLE`].
#[derive(Debug, Clone)]
pub(super) struct Tilt {
    /// [`MIDDLE`] in the units of the filter.
    middle: f32,
    /// The part of a step that goes into the low-pass filter.
    a: f32,
    low: f32,
    high: f32,
    is_on: bool,
    states: [f32; 2],
}

impl Tilt {
    /// Make a tilt with the gain `db` of the high sound for a sample rate in Hz.
    pub(super) fn new(db: f32, rate: f32) -> Self {
        let mut tilt = Self {
            middle: (std::f32::consts::PI * MIDDLE / rate).tan(),
            a: 0.0,
            low: 1.0,
            high: 1.0,
            is_on: false,
            states: [0.0; 2],
        };
        tilt.set(db);
        tilt
    }

    /// Set the gain of the high sound in dB. Near 0 dB the output is the
    /// input, so the tilt goes on and off without a click.
    pub(super) fn set(&mut self, db: f32) {
        self.is_on = db != 0.0;
        if self.is_on {
            (self.low, self.high) = (db_to_gain(-db), db_to_gain(db));
            let g = self.middle * self.high;
            self.a = g / (1.0 + g);
        } else {
            self.reset();
        }
    }

    pub(super) fn is_on(&self) -> bool {
        self.is_on
    }

    /// Filter a sample of a side.
    #[inline]
    pub(super) fn process(&mut self, side: usize, x: f32) -> f32 {
        let state = &mut self.states[side];
        let step = (x - *state) * self.a;
        let low = *state + step;
        *state = flush_tiny(low + step);
        low * self.low + (x - low) * self.high
    }

    /// Start the right side with the sound of the left side.
    pub(super) fn copy_left(&mut self) {
        self.states[1] = self.states[0];
    }

    pub(super) fn is_clear(&self) -> bool {
        self.states.iter().all(|state| is_silent(*state))
    }

    pub(super) fn reset(&mut self) {
        self.states = [0.0; 2];
    }
}

/// A filter that removes an offset. It goes on and off in a short fade.
#[derive(Debug, Clone)]
pub(super) struct DcFilter {
    a: f32,
    on: Switch,
    level: f32,
    states: [OnePole; 2],
}

impl DcFilter {
    pub(super) fn new(is_on: bool, rate: f32) -> Self {
        Self {
            a: OnePole::coefficient(DC_CUTOFF, rate),
            on: Switch::new(is_on, rate),
            level: if is_on { 1.0 } else { 0.0 },
            states: [OnePole::default(); 2],
        }
    }

    pub(super) fn set(&mut self, is_on: bool) {
        self.on.set(is_on);
    }

    /// Go to the next frame. Give `false` while the filter has no work.
    #[inline]
    pub(super) fn advance(&mut self) -> bool {
        if self.on.is_full() {
            return true;
        }
        if self.on.is_off() {
            return false;
        }
        self.level = self.on.next_level();
        if self.on.is_off() {
            self.reset();
            return false;
        }
        true
    }

    /// Filter a sample of a side.
    #[inline]
    pub(super) fn process(&mut self, side: usize, x: f32) -> f32 {
        x - self.states[side].low(x, self.a) * self.level
    }

    /// Start the right side with the sound of the left side.
    pub(super) fn copy_left(&mut self) {
        self.states[1] = self.states[0];
    }

    /// Tell if the filter is off and no fade runs.
    pub(super) fn is_off(&self) -> bool {
        self.on.is_off()
    }

    /// Tell if no sound is in the filter and no fade runs.
    pub(super) fn is_clear(&self) -> bool {
        !self.on.is_fading() && self.states.iter().all(OnePole::is_clear)
    }

    pub(super) fn reset(&mut self) {
        self.states = [OnePole::default(); 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::magnitude;

    const RATE: f32 = 48_000.0;

    #[test]
    fn a_tilt_turns_the_sound_around_its_middle() {
        for db in [-12.0, 4.0, 12.0] {
            let gain = |hz: f32| {
                let mut tilt = Tilt::new(db, RATE);
                let sine = |n: usize| (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
                let out: Vec<f32> = (0..48_000).map(|n| tilt.process(1, sine(n))).collect();
                20.0 * magnitude(&out[9_600..], hz, RATE).log10()
            };
            assert!((gain(20.0) + db).abs() < 0.1, "{db}: {}", gain(20.0));
            assert!(
                (gain(12_000.0) - db).abs() < 0.7,
                "{db}: {}",
                gain(12_000.0)
            );
            assert!(gain(MIDDLE).abs() < 0.05, "{db}: {}", gain(MIDDLE));
            let step = gain(4_000.0) - gain(250.0);
            assert!(step * db > 0.0, "{db}: {step}");
        }
        assert!(!Tilt::new(0.0, RATE).is_on());
    }

    #[test]
    fn the_dc_filter_removes_an_offset_and_keeps_the_sound() {
        let mut filter = DcFilter::new(true, RATE);
        let mut out = Vec::new();
        for n in 0..96_000 {
            let x = 0.4 + 0.5 * (std::f32::consts::TAU * 200.0 * n as f32 / RATE).sin();
            assert!(filter.advance());
            out.push(filter.process(0, x));
        }
        let end = &out[48_000..];
        let mean = end.iter().sum::<f32>() / end.len() as f32;
        assert!(mean.abs() < 1e-3, "{mean}");
        assert!((magnitude(end, 200.0, RATE) - 0.5).abs() < 2e-3);
    }

    /// The filter goes on and off without a jump, and then it holds nothing.
    #[test]
    fn the_dc_filter_has_a_fade() {
        let mut filter = DcFilter::new(false, RATE);
        assert!(!filter.advance());
        let mut last = 0.5;
        for n in 0..9_600 {
            match n {
                0 => filter.set(true),
                4_800 => filter.set(false),
                _ => {}
            }
            let y = if filter.advance() {
                filter.process(0, 0.5)
            } else {
                0.5
            };
            assert!((y - last).abs() < 2e-3, "{n}: {last} {y}");
            last = y;
        }
        assert_eq!(last, 0.5);
        assert!(filter.is_clear());
    }
}

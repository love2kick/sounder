//! The parts of the utility that need a state: the choice of the sides, the DC filter and the
//! mono sound under a frequency. Each part goes on and off without a click.

use std::f32::consts::SQRT_2;

use crate::effects::OnePole;
use crate::filter::{Svf, SvfCoefficients};
use crate::smoothed::{SmoothedValue, Switch};

/// The time in which a new choice of the sides comes in seconds.
const FADE_SECONDS: f32 = 0.01;

/// The cutoff of the DC filter in Hz: under all that a person hears.
const DC_HZ: f32 = 5.0;

/// The frames between two calculations of the filters while the frequency moves.
const STEP_FRAMES: u32 = 8;

/// The gains that change nothing: left to left, right to left, left to right, right to right.
const NEUTRAL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// The gains from both inputs to both sides, which move in a short line.
#[derive(Debug, Clone)]
pub(super) struct Matrix {
    gains: [SmoothedValue; 4],
    is_moving: bool,
    is_neutral: bool,
}

impl Matrix {
    pub(super) fn new(gains: [f32; 4], rate: f32) -> Self {
        let ramp = SmoothedValue::ramp_samples_for(FADE_SECONDS, rate);
        Self {
            gains: gains.map(|gain| SmoothedValue::new(gain, ramp)),
            is_moving: false,
            is_neutral: gains == NEUTRAL,
        }
    }

    /// Go to new gains. The gains of now change nothing: automation sets them again and again.
    pub(super) fn set(&mut self, gains: [f32; 4]) {
        if (self.gains.iter().zip(gains)).all(|(now, wanted)| now.target() == wanted) {
            return;
        }
        for (gain, wanted) in self.gains.iter_mut().zip(gains) {
            gain.set_target(wanted);
        }
        (self.is_moving, self.is_neutral) = (true, false);
    }

    /// Tell if the sides stay as they are.
    #[inline]
    pub(super) fn is_neutral(&self) -> bool {
        self.is_neutral
    }

    /// Tell if no gain moves.
    pub(super) fn is_still(&self) -> bool {
        !self.is_moving
    }

    #[inline]
    pub(super) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.is_moving {
            for gain in &mut self.gains {
                gain.next_value();
            }
            self.is_moving = self.gains.iter().any(SmoothedValue::is_smoothing);
            self.is_neutral = !self.is_moving && self.gains.map(|gain| gain.current()) == NEUTRAL;
        }
        let [a, b, c, d] = self.gains.each_ref().map(SmoothedValue::current);
        (left * a + right * b, left * c + right * d)
    }
}

/// A high-pass at [`DC_HZ`] for both sides.
#[derive(Debug, Clone)]
pub(super) struct DcFilter {
    on: Switch,
    sides: [OnePole; 2],
    a: f32,
}

impl DcFilter {
    pub(super) fn new(on: bool, rate: f32) -> Self {
        Self {
            on: Switch::new(on, rate),
            sides: [OnePole::default(); 2],
            a: OnePole::coefficient(DC_HZ, rate),
        }
    }

    pub(super) fn set_on(&mut self, on: bool) {
        self.on.set(on);
    }

    #[inline]
    pub(super) fn is_off(&self) -> bool {
        self.on.is_off()
    }

    /// Tell if no fade runs.
    pub(super) fn is_still(&self) -> bool {
        !self.on.is_fading()
    }

    pub(super) fn is_clear(&self) -> bool {
        self.sides.iter().all(OnePole::is_clear)
    }

    pub(super) fn reset(&mut self) {
        self.sides = [OnePole::default(); 2];
    }

    #[inline]
    pub(super) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.on.is_off() {
            return (left, right);
        }
        let level = self.on.next_level();
        let [l, r] = &mut self.sides;
        let out = (
            left - l.low(left, self.a) * level,
            right - r.low(right, self.a) * level,
        );
        if self.on.is_off() {
            self.reset();
        }
        out
    }
}

/// The mono sound under a frequency: the side signal goes through a high-pass of 24 dB per octave.
/// The mid signal goes through an all-pass with the same phase, so the sound over the frequency
/// keeps its place between the speakers.
#[derive(Debug, Clone)]
pub(super) struct BassMono {
    on: Switch,
    hz: f32,
    filter: SvfCoefficients,
    /// Tells if `filter` is not the one for `hz`.
    is_stale: bool,
    countdown: u32,
    mid: Svf,
    side: [Svf; 2],
    rate: f32,
}

impl BassMono {
    pub(super) fn new(on: bool, hz: f32, rate: f32) -> Self {
        Self {
            on: Switch::new(on, rate),
            hz,
            filter: SvfCoefficients::new(hz, SQRT_2, rate),
            is_stale: false,
            countdown: 0,
            mid: Svf::new(),
            side: [Svf::new(); 2],
            rate,
        }
    }

    pub(super) fn set_on(&mut self, on: bool) {
        self.on.set(on);
    }

    pub(super) fn set_frequency(&mut self, hz: f32) {
        self.is_stale |= hz != self.hz;
        self.hz = hz;
    }

    #[inline]
    pub(super) fn is_off(&self) -> bool {
        self.on.is_off()
    }

    /// Tell if no fade runs and the frequency does not move.
    pub(super) fn is_still(&self) -> bool {
        !self.on.is_fading() && !self.is_stale
    }

    pub(super) fn is_clear(&self) -> bool {
        self.mid.is_clear() && self.side.iter().all(Svf::is_clear)
    }

    pub(super) fn reset(&mut self) {
        self.mid = Svf::new();
        self.side = [Svf::new(); 2];
    }

    /// Process one frame of the mid and the side signal.
    #[inline]
    pub(super) fn process(&mut self, mid: f32, side: f32) -> (f32, f32) {
        if self.on.is_off() {
            return (mid, side);
        }
        self.countdown = self.countdown.saturating_sub(1);
        if self.is_stale && self.countdown == 0 {
            self.filter = SvfCoefficients::new(self.hz, SQRT_2, self.rate);
            (self.is_stale, self.countdown) = (false, STEP_FRAMES);
        }
        let level = self.on.next_level();
        let c = &self.filter;
        let turned = mid - 2.0 * c.k * self.mid.process_with(mid, c).band;
        let first = self.side[0].process_with(side, c).high;
        let high = self.side[1].process_with(first, c).high;
        let out = (mid + (turned - mid) * level, side + (high - side) * level);
        if self.on.is_off() {
            self.reset();
        }
        out
    }
}

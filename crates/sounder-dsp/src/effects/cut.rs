//! The cut filters of a wet sound (reverb, convolution reverb).

use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::PART;
use crate::smoothed::{Glide, Switch};

/// The samples of both channels of a part of a block.
pub(super) type Stereo = [[f32; PART]; 2];

/// The largest factor of the frequency of a cut for each part: 10 octaves in 20 ms at 48 kHz.
const SWEEP: f32 = 1.26;

/// Give the filter of a cut at a frequency in Hz (12 dB per octave, flat in
/// its pass band). A biquad clicks when its frequency moves far.
pub(super) fn cut_filter(hz: f32, rate: f32) -> SvfCoefficients {
    SvfCoefficients::new(hz, std::f32::consts::SQRT_2, rate)
}

/// A low cut or a high cut that is off at the end of its range.
#[derive(Debug, Clone)]
pub(super) struct Cut {
    /// Tells if it removes the low frequencies.
    is_low: bool,
    /// The frequency in Hz that turns the cut off.
    off_at: f32,
    on: Switch,
    /// The part of the filtered sound.
    level: Glide,
    states: [Svf; 2],
    filter: SvfCoefficients,
    /// The frequency in Hz of the filter now.
    hz: f32,
}

impl Cut {
    pub(super) fn new(is_low: bool, off_at: f32, hz: f32, rate: f32) -> Self {
        let on = hz != off_at;
        Self {
            is_low,
            off_at,
            on: Switch::new(on, rate),
            level: Glide::at(if on { 1.0 } else { 0.0 }),
            states: [Svf::new(); 2],
            filter: cut_filter(hz, rate),
            hz,
        }
    }

    /// Start again at a frequency, without a sound and without a fade.
    pub(super) fn restart(&mut self, hz: f32, rate: f32) {
        *self = Self::new(self.is_low, self.off_at, hz, rate);
    }

    /// Go one part towards the frequency `target` in Hz. A cut goes on and off
    /// at one frequency, not in a sweep from the end of the range.
    pub(super) fn plan(&mut self, target: f32, rate: f32) {
        self.level.settle();
        let was_off = self.on.is_off();
        self.on.set(target != self.off_at);
        if self.on.is_off() {
            self.reset();
            return;
        }
        if target != self.off_at && target != self.hz {
            self.hz = if was_off {
                target
            } else {
                target.clamp(self.hz / SWEEP, self.hz * SWEEP)
            };
            self.filter = cut_filter(self.hz, rate);
        }
        self.level.to = self.on.skip(PART);
    }

    /// Tell if no fade and no sweep to `target` runs.
    pub(super) fn is_idle(&self, target: f32) -> bool {
        self.on.is_off() || self.on.is_full() && self.hz == target
    }

    /// Tell if no sound is in the filter.
    pub(super) fn is_clear(&self) -> bool {
        self.states.iter().all(Svf::is_clear)
    }

    pub(super) fn reset(&mut self) {
        self.states = [Svf::new(); 2];
    }

    /// Filter the first `count` frames in place.
    pub(super) fn process(&mut self, start: usize, count: usize, sides: &mut Stereo) {
        if self.level.is_zero() {
            return;
        }
        let level = self.level.line(start);
        for (state, side) in self.states.iter_mut().zip(sides) {
            for (x, level) in side[..count].iter_mut().zip(level) {
                let out = state.process_with(*x, &self.filter);
                let out = if self.is_low { out.high } else { out.low };
                *x += (out - *x) * level;
            }
        }
    }
}

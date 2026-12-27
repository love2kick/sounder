//! The bank of band filters: the modulator opens the bands of the carrier.
//!
//! Each band has two band-pass filters in a row for the modulator and for each side of the
//! carrier, and an envelope of the modulator. Eight bands run side by side.

use super::tuning::{GROUPS, Tuning};
use crate::filter::lanes::{LANES, LaneCoefficients, Lanes, SvfLanes};

/// One value for each band.
pub(super) type PerBand = [Lanes; GROUPS];

/// Two band-pass filters in a row for eight bands, each with a gain of 1 at the center.
type Pair = [SvfLanes; 2];

#[inline(always)]
fn filter(pair: &mut Pair, input: f32, c: &LaneCoefficients) -> Lanes {
    let first = pair[0].band(&[input; LANES], c);
    pair[1].band(&first, c)
}

/// How the envelopes of the bands follow the modulator in a frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Follow {
    /// The coefficients of the envelopes.
    pub(super) attack: f32,
    pub(super) release: f32,
    /// Tells if the envelopes stay.
    pub(super) is_held: bool,
    /// Tells if the modulator counts as silent.
    pub(super) is_shut: bool,
}

/// The gains of the bands on the two sides. They go to new values in a line.
#[derive(Debug, Clone)]
struct Gains {
    now: [PerBand; 2],
    to: [PerBand; 2],
    step: [PerBand; 2],
    /// The frames to the new values.
    left: u32,
}

impl Gains {
    #[inline]
    fn advance(&mut self) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        if self.left == 0 {
            self.now = self.to;
            return;
        }
        for (now, step) in self.now.iter_mut().zip(&self.step) {
            for (now, step) in now.iter_mut().flatten().zip(step.iter().flatten()) {
                *now += step;
            }
        }
    }
}

/// The filters, the envelopes and the gains of all bands.
#[derive(Debug, Clone)]
pub(super) struct Bank {
    modulator: [Pair; GROUPS],
    /// The filters of the left and of the right side of the carrier.
    carrier: [[Pair; GROUPS]; 2],
    /// Tells if both sides of the carrier have the same state. While both sides get the same
    /// sound, only the left one runs.
    is_mono: bool,
    envelopes: PerBand,
    gains: Gains,
    /// The highest output of each band since the last [`Bank::take_peaks`].
    peaks: PerBand,
}

impl Bank {
    /// Make a bank with a gain of 1 in each band.
    pub(super) fn new() -> Self {
        let ones = [[[1.0; LANES]; GROUPS]; 2];
        Self {
            modulator: Default::default(),
            carrier: Default::default(),
            is_mono: true,
            envelopes: Default::default(),
            gains: Gains {
                now: ones,
                to: ones,
                step: Default::default(),
                left: 0,
            },
            peaks: Default::default(),
        }
    }

    /// Forget the sound. The gains stay.
    pub(super) fn reset(&mut self) {
        let gains = self.gains.clone();
        *self = Self {
            gains,
            ..Self::new()
        };
    }

    /// Go to new gains for the left and the right side in `frames` frames, or at once for 0.
    pub(super) fn set_gains(&mut self, to: [PerBand; 2], frames: u32) {
        let gains = &mut self.gains;
        gains.to = to;
        gains.left = if gains.now == to { 0 } else { frames };
        if frames == 0 {
            gains.now = to;
            return;
        }
        let part = 1.0 / frames as f32;
        for side in 0..2 {
            for group in 0..GROUPS {
                let (now, to) = (&gains.now[side][group], &to[side][group]);
                gains.step[side][group] = std::array::from_fn(|n| (to[n] - now[n]) * part);
            }
        }
    }

    /// Give the envelopes another number of bands: the form over the frequency stays. The filters
    /// start again.
    pub(super) fn change_count(&mut self, from: usize, to: usize) {
        let old = self.envelopes;
        let old = old.as_flattened();
        self.reset();
        let new = self.envelopes.as_flattened_mut();
        for (band, envelope) in new[..to].iter_mut().enumerate() {
            let place = (band * (from - 1)) as f32 / (to - 1) as f32;
            let first = (place as usize).min(from - 2);
            let (a, b) = (old[first], old[first + 1]);
            *envelope = a + (b - a) * (place - first as f32);
        }
    }

    /// The envelopes of all bands.
    pub(super) fn envelopes(&self) -> &PerBand {
        &self.envelopes
    }

    /// Give both sides of the carrier the sound of the left one, while the output is silent.
    pub(super) fn join_sides(&mut self) {
        self.is_mono = true;
    }

    /// Give the highest output of each band since the last call.
    pub(super) fn take_peaks(&mut self) -> PerBand {
        std::mem::take(&mut self.peaks)
    }

    /// Process one frame with `count` bands. Give the carrier after the bands.
    #[inline]
    pub(super) fn process<const TRACED: bool>(
        &mut self,
        modulator: f32,
        carrier: (f32, f32),
        count: usize,
        tuning: &Tuning,
        follow: &Follow,
    ) -> (f32, f32) {
        self.gains.advance();
        let is_same = carrier.0.to_bits() == carrier.1.to_bits();
        if self.is_mono && !is_same {
            self.carrier[1] = self.carrier[0];
            self.is_mono = false;
        }
        let mut out = [[[0.0; LANES]; GROUPS]; 2];
        let filters = self.modulator[..count / LANES].iter_mut();
        for (group, states) in filters.enumerate() {
            let [own, moved] = tuning.group(group);
            let level = filter(states, modulator, own);
            let envelope = &mut self.envelopes[group];
            if !follow.is_held {
                follow_level(envelope, &level, follow);
            }
            let left = filter(&mut self.carrier[0][group], carrier.0, moved);
            let right = if self.is_mono {
                left
            } else {
                filter(&mut self.carrier[1][group], carrier.1, moved)
            };
            let gains = [&self.gains.now[0][group], &self.gains.now[1][group]];
            for n in 0..LANES {
                out[0][group][n] = left[n] * envelope[n] * gains[0][n];
                out[1][group][n] = right[n] * envelope[n] * gains[1][n];
            }
            if TRACED {
                let peaks = &mut self.peaks[group];
                for n in 0..LANES {
                    let level = out[0][group][n].abs().max(out[1][group][n].abs());
                    peaks[n] = peaks[n].max(level);
                }
            }
        }
        // The order of the sum is a part of the sound of old projects.
        let mut wet = (0.0, 0.0);
        let [left, right] = &out;
        for (left, right) in left[..count / LANES].iter().zip(right) {
            for n in 0..LANES {
                wet.0 += left[n];
                wet.1 += right[n];
            }
        }
        wet
    }
}

/// Move the envelopes of eight bands one frame to the levels of the modulator.
#[inline(always)]
fn follow_level(envelope: &mut Lanes, level: &Lanes, follow: &Follow) {
    let open = if follow.is_shut { 0.0 } else { 1.0 };
    for n in 0..LANES {
        let level = level[n].abs() * open;
        let coefficient = if level > envelope[n] {
            follow.attack
        } else {
            follow.release
        };
        envelope[n] = level + coefficient * (envelope[n] - level);
    }
}

//! The tables and the formulas of the types with a tank. The sound
//! ([`super::Reverb`]) and the pictures ([`super::Response`]) use the same ones.

use super::{DAMPING, DECAY, HIGH_FREQ, Kind, LOW_DECAY, LOW_FREQ};
use crate::approx;
use crate::effects::OnePole;
use crate::effects::line::{self, ALLPASSES, SHORTEST, frames};

/// The number of lines of the tank.
pub(super) const LINES: usize = 16;
/// The number of early reflections of one side.
pub(super) const TAPS: usize = 6;

/// The loudest sound of the wet signal is as loud as in the type `Classic`.
const LEVEL: f32 = 2.0;

/// The gain of the input in each line: the 8 lines of a side get its energy.
pub(super) const INJECT: f32 = 0.353_553_4;

/// Small steps away from a geometric row, so the lines have no common pattern.
const JITTER: [f32; LINES] = [
    0.0, 0.6, -0.4, 0.9, -0.7, 0.3, -0.9, 0.5, -0.2, 0.8, -0.6, 0.1, -0.8, 0.4, -0.3, 0.0,
];

/// The times of a type in ms at Size 1.
struct Table {
    /// The shortest and the longest line.
    lines: (f32, f32),
    /// The early reflections of each side.
    taps: [[f32; TAPS]; 2],
    /// The factor of the allpass filters.
    allpass: f32,
}

const ROOM: Table = Table {
    lines: (17.0, 53.0),
    taps: [
        [3.1, 7.9, 12.7, 19.1, 26.3, 35.9],
        [4.3, 9.7, 14.9, 21.7, 29.9, 39.1],
    ],
    allpass: 0.6,
};

const HALL: Table = Table {
    lines: (29.0, 109.0),
    taps: [
        [8.3, 17.9, 29.3, 43.1, 59.9, 81.7],
        [10.9, 21.1, 33.7, 48.7, 66.1, 88.3],
    ],
    allpass: 1.0,
};

const PLATE: Table = Table {
    lines: (19.0, 74.0),
    taps: [
        [1.3, 3.7, 6.1, 9.7, 13.1, 17.9],
        [2.1, 4.9, 7.3, 11.3, 15.1, 19.7],
    ],
    allpass: 0.5,
};

const AMBIENCE: Table = Table {
    lines: (7.0, 31.0),
    taps: [
        [2.9, 6.7, 11.9, 18.1, 26.9, 38.3],
        [4.1, 8.9, 14.3, 21.7, 31.1, 43.7],
    ],
    allpass: 0.4,
};

/// Give the table of a type. `Classic` has none: it gives the one of `Hall`.
fn table(kind: Kind) -> &'static Table {
    match kind {
        Kind::Room => &ROOM,
        Kind::Classic | Kind::Hall => &HALL,
        Kind::Plate => &PLATE,
        Kind::Ambience => &AMBIENCE,
    }
}

/// Give the factor of all lengths for a value of Size.
fn scale(size: f32) -> f32 {
    2.0_f32.powf(1.5 * (size - 1.0))
}

/// Give the frames of the longest line `i` of all types.
pub(super) fn longest_line(i: usize, rate: f32) -> usize {
    (Kind::ALL.into_iter())
        .map(|kind| Geometry::new(kind, 1.0, 0.0, rate).lines[i])
        .max()
        .unwrap_or(SHORTEST)
}

/// Give the frames of the latest early reflection of all types.
pub(super) fn longest_tap(rate: f32) -> usize {
    (Kind::ALL.into_iter())
        .flat_map(|kind| Geometry::new(kind, 1.0, 0.0, rate).taps)
        .flatten()
        .max()
        .unwrap_or(0)
}

/// Give the frames of the allpass filters of each side.
pub(super) fn allpass_frames(kind: Kind, rate: f32) -> [[usize; ALLPASSES]; 2] {
    line::allpass_frames(table(kind).allpass, rate)
}

/// All lengths of a type in whole frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Geometry {
    /// The pre-delay.
    pub(super) pre_delay: usize,
    /// The early reflections of each side, with the pre-delay.
    pub(super) taps: [[usize; TAPS]; 2],
    /// The lines of the tank, from the shortest to the longest.
    pub(super) lines: [usize; LINES],
}

impl Geometry {
    /// Give the lengths for a type, a Size and a pre-delay in seconds.
    pub(super) fn new(kind: Kind, size: f32, pre_delay: f32, rate: f32) -> Self {
        let table = table(kind);
        let scale = scale(size);
        let pre_delay = (pre_delay * rate).round() as usize;
        let (first, last) = table.lines;
        let mut lines = [0_usize; LINES];
        for i in 0..LINES {
            let place = i as f32 / (LINES - 1) as f32;
            let ms = first * (last / first).powf(place) * (1.0 + 0.02 * JITTER[i]);
            let mut length = frames(ms * scale, rate).max(SHORTEST);
            // Lines with a common factor give their echoes at the same time.
            while lines[..i].iter().any(|line| gcd(*line, length) > 1) {
                length += 1;
            }
            lines[i] = length;
        }
        Self {
            pre_delay,
            taps: (table.taps).map(|side| side.map(|ms| pre_delay + frames(ms * scale, rate))),
            lines,
        }
    }
}

/// Give the greatest common divisor of two numbers above 0.
///
/// The binary form has no division: new lengths need it more than 120 times in
/// one part of a block on the audio thread.
pub(super) fn gcd(a: usize, b: usize) -> usize {
    let twos = (a | b).trailing_zeros();
    let (mut a, mut b) = (a >> a.trailing_zeros(), b);
    while b > 0 {
        b >>= b.trailing_zeros();
        (a, b) = (a.min(b), a.abs_diff(b));
    }
    a << twos
}

/// The gain of each early reflection: each one has 0.8 of the one before it.
/// The sum of the squares is 0.5 for one side.
pub(super) const TAP_GAINS: [f32; TAPS] = [
    0.439_639, 0.351_711, 0.281_369, 0.225_095, 0.180_076, 0.144_061,
];

/// Give the gains of the early reflections and of the tail for a value of Balance.
pub(super) fn balance(value: f32) -> (f32, f32) {
    (LEVEL * (1.0 - value).min(1.0), (1.0 + value).min(1.0))
}

/// The filter of each line for one pass. It is a low shelf and a high shelf
/// with one pole each, and a gain:
/// `y = x + low * lp1(x)`, `out = through * y + rest * lp2(y)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Loss {
    pub(super) low: [f32; LINES],
    pub(super) through: [f32; LINES],
    pub(super) rest: [f32; LINES],
}

impl Loss {
    /// The loop of a frozen tank: no loss.
    pub(super) const NONE: Self = Self {
        low: [0.0; LINES],
        through: [1.0; LINES],
        rest: [0.0; LINES],
    };

    /// Go from this loss to the one of a frozen tank: `hold` 1 is frozen.
    pub(super) fn held(&self, hold: f32) -> Self {
        let part = 1.0 - hold;
        Self {
            low: self.low.map(|x| x * part),
            through: self.through.map(|x| x * part + hold),
            rest: self.rest.map(|x| x * part),
        }
    }
}

/// The decay of the tank: the times in seconds and the coefficients of the shelves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Decay {
    /// Three over each decay time in log2: low, middle and high.
    slopes: [f32; 3],
    /// The one-pole coefficients of the low shelf and of the high shelf.
    pub(super) low: f32,
    pub(super) high: f32,
}

impl Decay {
    /// Give the decay for values of the parameters.
    pub(super) fn new(value: impl Fn(usize) -> f32, rate: f32) -> Self {
        let middle = value(DECAY);
        let times = [
            middle * value(LOW_DECAY),
            middle,
            middle * 10.0_f32.powf(-value(DAMPING)),
        ];
        Self {
            // -60 dB is a factor of 0.001 after the time.
            slopes: times.map(|time| -3.0 * std::f32::consts::LOG2_10 / (time * rate)),
            low: OnePole::coefficient(value(LOW_FREQ), rate),
            high: OnePole::coefficient(value(HIGH_FREQ), rate),
        }
    }

    /// Give the filter of each line for its length in frames, and the gain of its input.
    ///
    /// The gain keeps the energy of the tail for each length and each decay.
    pub(super) fn loss(&self, lengths: &[f32; LINES]) -> (Loss, f32) {
        let gains = |slope: f32| lengths.map(|frames| approx::exp2(slope * frames));
        let [low, middle, high] = self.slopes.map(gains);
        let mean = middle.iter().map(|g| g * g).sum::<f32>() / LINES as f32;
        let loss = Loss {
            low: std::array::from_fn(|i| low[i] / middle[i] - 1.0),
            through: high,
            rest: std::array::from_fn(|i| middle[i] - high[i]),
        };
        (loss, LEVEL * ((1.0 - mean) * 0.5).sqrt())
    }
}

/// The parameters that change the decay.
pub(super) const DECAY_PARAMS: [usize; 5] = [DECAY, LOW_DECAY, LOW_FREQ, DAMPING, HIGH_FREQ];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_divisor_is_the_largest_common_one() {
        for a in 1..60 {
            for b in 1..200 {
                let largest = (1..=a).rev().find(|n| a % n == 0 && b % n == 0);
                assert_eq!(Some(gcd(a, b)), largest, "{a} {b}");
            }
        }
    }
}

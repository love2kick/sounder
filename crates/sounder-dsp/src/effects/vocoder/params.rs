//! The parameters of the vocoder and the rules of its bands. The device and the window use the
//! same rules.

use std::f32::consts::LN_2;
use std::ops::Range;

use crate::param::{ParamInfo, Unit};

/// The parameter index of the carrier source.
pub const CARRIER: usize = 0;
/// The parameter index of the band count step.
pub const BANDS: usize = 1;
/// The parameter index of the lowest band frequency.
pub const LOW: usize = 2;
/// The parameter index of the highest band frequency.
pub const HIGH: usize = 3;
/// The parameter index of the band width (the inverse of the resonance).
pub const WIDTH: usize = 4;
/// The parameter index of the envelope attack time.
pub const ATTACK: usize = 5;
/// The parameter index of the envelope release time.
pub const RELEASE: usize = 6;
/// The parameter index of the output gain.
pub const GAIN: usize = 7;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 8;
/// The parameter index of the shift of the carrier bands in semitones.
pub const FORMANT: usize = 9;
/// The parameter index of the pan of each second band to the other side.
pub const SPREAD: usize = 10;
/// The parameter index of the level of the consonants.
pub const CONSONANTS: usize = 11;
/// The parameter index of the sound of the consonants: noise or the voice.
pub const CONSONANT_TYPE: usize = 12;
/// The parameter index of the frequency from which a sound counts as a consonant.
pub const CONSONANT_FREQ: usize = 13;
/// The parameter index of the level under which the modulator is silent.
pub const GATE: usize = 14;
/// The parameter index of the switch that holds the bands.
pub const FREEZE: usize = 15;
/// The parameter index of the first point of the curve of the band gains.
pub const FIRST_GAIN: usize = 16;

/// The number of points of the curve of the band gains: one for each of the most bands.
pub const GAIN_POINTS: usize = MAX_BANDS;

/// The band count of each band step.
pub const BAND_COUNTS: [usize; 4] = [8, 16, 24, 32];
/// The largest band count.
pub const MAX_BANDS: usize = 32;

/// The lowest gain of a band in dB: the band is silent.
pub const SILENT_DB: f32 = -36.0;
/// The highest gain of a band in dB.
pub const MAX_GAIN_DB: f32 = 12.0;
/// The gate level in dB that turns the gate off.
pub const GATE_OFF_DB: f32 = -80.0;

/// The number of parameters of the vocoder.
pub const COUNT: usize = FIRST_GAIN + GAIN_POINTS;

/// The parameters before the band gains.
pub(super) static HEAD: [ParamInfo; FIRST_GAIN] = [
    ParamInfo::stepped("Carrier", &["Side-chain", "Noise", "Pitch"], 0),
    ParamInfo::stepped("Bands", &["8", "16", "24", "32"], 1),
    ParamInfo::log("Low", 50.0, 1_000.0, 100.0, Unit::Hertz),
    ParamInfo::log("High", 2_000.0, 18_000.0, 10_000.0, Unit::Hertz),
    ParamInfo::linear("Width", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::log("Attack", 0.000_5, 0.1, 0.005, Unit::Seconds),
    ParamInfo::log("Release", 0.005, 1.0, 0.08, Unit::Seconds),
    ParamInfo::linear("Gain", -12.0, 36.0, 12.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Formant", -24.0, 24.0, 0.0, Unit::Suffix("st")),
    ParamInfo::linear("Spread", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Consonants", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::stepped("Consonant type", &["Noise", "Voice"], 0),
    ParamInfo::log("Consonant freq", 1_000.0, 10_000.0, 4_000.0, Unit::Hertz),
    ParamInfo::linear("Gate", GATE_OFF_DB, 0.0, GATE_OFF_DB, Unit::Decibels),
    ParamInfo::stepped("Freeze", &["Off", "On"], 0),
];

macro_rules! band_gains {
    ($($n:literal)*) => {
        [$(ParamInfo::linear(
            concat!("Band gain ", $n),
            SILENT_DB,
            MAX_GAIN_DB,
            0.0,
            Unit::Decibels,
        )
        .in_group("Band gains")),*]
    };
}

const GAINS: [ParamInfo; GAIN_POINTS] = band_gains!(
    1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32
);

/// The parameters of the vocoder.
pub static PARAMS: [ParamInfo; COUNT] = {
    let mut all = [GAINS[0]; COUNT];
    let mut n = 0;
    while n < COUNT {
        all[n] = if n < FIRST_GAIN {
            HEAD[n]
        } else {
            GAINS[n - FIRST_GAIN]
        };
        n += 1;
    }
    all
};

/// Give the number of bands of a value of [`BANDS`].
pub fn band_count(value: f32) -> usize {
    BAND_COUNTS[(value as usize).min(BAND_COUNTS.len() - 1)]
}

/// Give the center in Hz of band `band` (from 0) of `count` bands from `low` to `high` in Hz.
pub fn band_hz(low: f32, high: f32, count: usize, band: usize) -> f32 {
    band_center(low, (high / low).log2(), count, band)
}

/// Give the center like [`band_hz`] for bands over a range of `octaves`.
#[inline]
pub(super) fn band_center(low: f32, octaves: f32, count: usize, band: usize) -> f32 {
    let position = band as f32 / (count - 1) as f32;
    low * (position * octaves * LN_2).exp()
}

/// Give the band (from 0) of `count` bands that has the point `point` of the curve of the gains.
///
/// The points have fixed places from "Low" to "High", so the curve keeps its form with
/// another number of bands. A band has the points that are nearer to it than to another band.
pub fn band_of_point(point: usize, count: usize) -> usize {
    let last = GAIN_POINTS - 1;
    (2 * point * (count - 1) + last) / (2 * last)
}

/// Give the points of the curve of the gains that belong to band `band` of `count` bands.
pub fn points_of_band(band: usize, count: usize) -> Range<usize> {
    let first = |band: usize| {
        (0..GAIN_POINTS)
            .find(|point| band_of_point(*point, count) >= band)
            .unwrap_or(GAIN_POINTS)
    };
    first(band)..first(band + 1)
}

/// Give the gain in dB of each band from the points of the curve: a band has the mean of its
/// points. The bands from `count` on have 0 dB.
pub fn band_gains_db(points: &[f32; GAIN_POINTS], count: usize) -> [f32; MAX_BANDS] {
    let (mut sums, mut counts) = ([0.0; MAX_BANDS], [0_u32; MAX_BANDS]);
    for (point, db) in points.iter().enumerate() {
        let band = band_of_point(point, count);
        sums[band] += db;
        counts[band] += 1;
    }
    std::array::from_fn(|band| sums[band] / counts[band].max(1) as f32)
}

//! The parameters of the distortion and their indices.

use super::curve;
use super::curve::Kind;
use crate::effects::crossover::{MAX_BANDS, MAX_SPLITS};
use crate::param::{ParamInfo, Snap, Unit};

/// The highest number of bands.
pub const BANDS: usize = MAX_BANDS;

/// The parameter index of the gain before the crossover.
pub const INPUT: usize = 0;

/// The parameter index of the output gain.
pub const OUTPUT: usize = 1;

/// The parameter index of the dry and wet mix of the device.
pub const MIX: usize = 2;

/// The parameter index of the number of bands: value 0 is one band.
pub const COUNT: usize = 3;

/// The parameter index of the first split. The others follow it.
pub const SPLIT: usize = 4;

/// The number of parameters of one band in the first list: from the state to
/// the mix.
const SOUND_PARAMS: usize = 11;

/// The number of parameters of one band in the second list: from the gate to
/// the width. It comes after the first list of all bands: project files have the indices.
const SHAPING_PARAMS: usize = 8;

/// The number of parameters of one band.
const BAND_PARAMS: usize = SOUND_PARAMS + SHAPING_PARAMS;

/// The index of the first parameter of the second list.
const SHAPING: usize = SPLIT + MAX_SPLITS + BANDS * SOUND_PARAMS;

/// The parameter index of the oversampling of all bands: 0 is 2x, 1 is 4x.
/// It does not change the latency.
pub const OVERSAMPLING: usize = SHAPING + BANDS * SHAPING_PARAMS;

/// The number of parameters.
pub(super) const PARAM_COUNT: usize = OVERSAMPLING + 1;

/// The index that selects the band to listen to: 0 for the full sound, 1 to
/// [`BANDS`] for a band. It is not a parameter of [`PARAMS`]: no project has it.
pub const SOLO: usize = PARAM_COUNT;

/// The index that selects the band whose level
/// [`Device::display_value`](crate::device::Device::display_value)
/// gives: 0 for none, 1 to [`BANDS`] for a band. No project has it.
pub const WATCH: usize = PARAM_COUNT + 1;

/// The state of a band that distorts.
pub const STATE_ON: f32 = 0.0;

/// The state of a band that lets its part of the input through.
pub const STATE_BYPASS: f32 = 1.0;

/// The state of a band without a sound.
pub const STATE_MUTE: f32 = 2.0;

const COUNTS: &[&str] = &["1", "2", "3", "4"];

const STATES: &[&str] = &["On", "Bypass", "Mute"];

const RATES: &[&str] = &["2x", "4x"];

const FILTERS: &[&str] = &["Off", "Low pass", "High pass", "Band pass"];

/// The filter after the curve of a band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// No filter.
    Off,
    /// Keep the frequencies below the cutoff.
    LowPass,
    /// Keep the frequencies above the cutoff.
    HighPass,
    /// Keep a range around the cutoff (0 dB at the cutoff).
    BandPass,
}

impl FilterKind {
    /// Give the filter of a parameter value.
    pub fn from_value(value: f32) -> Self {
        match value.max(0.0).round() as usize {
            0 => Self::Off,
            1 => Self::LowPass,
            2 => Self::HighPass,
            _ => Self::BandPass,
        }
    }
}

/// The parameter indices of one band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandParams {
    /// The state ([`STATE_ON`], [`STATE_BYPASS`] or [`STATE_MUTE`]).
    pub state: usize,
    /// The type (see [`Kind`]).
    pub kind: usize,
    /// The gain before the curve in dB.
    pub drive: usize,
    /// The shape of the curve, from 0 to 1.
    pub shape: usize,
    /// The offset before the curve, from -1 to 1.
    pub bias: usize,
    /// The filter after the curve (see [`FilterKind`]).
    pub filter: usize,
    /// The cutoff of the filter in Hz.
    pub cutoff: usize,
    /// The quality of the filter.
    pub resonance: usize,
    /// The level in dB.
    pub level: usize,
    /// The pan, from -1 to 1.
    pub pan: usize,
    /// The dry and wet mix of the band.
    pub mix: usize,
    /// The threshold of the gate in dB. The lowest value turns the gate off.
    pub gate: usize,
    /// The amount of the gate, from -1 (removes the loud parts) to 1.
    pub gate_amount: usize,
    /// The time in seconds in which the gate closes.
    pub gate_release: usize,
    /// The dynamics before the curve, from -1 (lifts quiet parts) to 1 (sharp attacks).
    pub dynamics: usize,
    /// The part of the output that goes back to the input.
    pub feedback: usize,
    /// The frequency in Hz at which the feedback rings.
    pub feedback_freq: usize,
    /// The channels of the feedback, from -1 (crossed) over 0 (mono) to 1 (stereo).
    pub spread: usize,
    /// The width of the stereo image: 0 is mono, 1 leaves it as it is.
    pub width: usize,
}

impl BandParams {
    const fn new(n: usize) -> Self {
        let first = SPLIT + MAX_SPLITS + n * SOUND_PARAMS;
        let shaping = SHAPING + n * SHAPING_PARAMS;
        Self {
            state: first,
            kind: first + 1,
            drive: first + 2,
            shape: first + 3,
            bias: first + 4,
            filter: first + 5,
            cutoff: first + 6,
            resonance: first + 7,
            level: first + 8,
            pan: first + 9,
            mix: first + 10,
            gate: shaping,
            gate_amount: shaping + 1,
            gate_release: shaping + 2,
            dynamics: shaping + 3,
            feedback: shaping + 4,
            feedback_freq: shaping + 5,
            spread: shaping + 6,
            width: shaping + 7,
        }
    }

    /// All indices of the band.
    pub fn all(&self) -> [usize; BAND_PARAMS] {
        std::array::from_fn(|n| match n.checked_sub(SOUND_PARAMS) {
            None => self.state + n,
            Some(n) => self.gate + n,
        })
    }
}

/// The parameter indices of the bands 1 to 4.
pub const BAND: [BandParams; BANDS] = [
    BandParams::new(0),
    BandParams::new(1),
    BandParams::new(2),
    BandParams::new(3),
];

/// Give the band (from 0) that has parameter `index`, or `None` for a
/// parameter of the device.
pub fn band_of(index: usize) -> Option<usize> {
    BAND.iter().position(|band| band.all().contains(&index))
}

/// Give the number of bands of a value of [`COUNT`].
pub fn bands_of_value(value: f32) -> usize {
    (value.max(0.0).round() as usize + 1).min(BANDS)
}

/// Make the parameters of a band in the order of [`BandParams::all`].
macro_rules! band {
    ($n:literal, $kind:expr) => {{
        const GROUP: &str = concat!("Band ", $n);
        const fn dec(name: &'static str, min: f32, max: f32, default: f32) -> ParamInfo {
            ParamInfo::linear(name, min, max, default, Unit::Decibels).in_group(GROUP)
        }
        const fn part(name: &'static str, min: f32, default: f32) -> ParamInfo {
            ParamInfo::linear(name, min, 1.0, default, Unit::Percent).in_group(GROUP)
        }
        [
            ParamInfo::stepped(concat!("Band ", $n, " state"), STATES, 0).in_group(GROUP),
            ParamInfo::stepped(concat!("Band ", $n, " type"), curve::KINDS, $kind as u8)
                .in_group(GROUP),
            dec(concat!("Band ", $n, " drive"), -12.0, 48.0, 12.0),
            part(concat!("Band ", $n, " shape"), 0.0, 0.0),
            part(concat!("Band ", $n, " bias"), -1.0, 0.0),
            ParamInfo::stepped(concat!("Band ", $n, " filter"), FILTERS, 0).in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " cutoff"),
                20.0,
                20_000.0,
                8_000.0,
                Unit::Hertz,
            )
            .in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " resonance"),
                0.5,
                8.0,
                0.707,
                Unit::None,
            )
            .snapping(Snap::Q)
            .in_group(GROUP),
            dec(concat!("Band ", $n, " level"), -36.0, 12.0, 0.0),
            part(concat!("Band ", $n, " pan"), -1.0, 0.0),
            part(concat!("Band ", $n, " mix"), 0.0, 1.0),
            dec(concat!("Band ", $n, " gate"), -80.0, 0.0, -80.0),
            part(concat!("Band ", $n, " gate amount"), -1.0, 1.0),
            ParamInfo::log(
                concat!("Band ", $n, " gate release"),
                0.005,
                2.0,
                0.1,
                Unit::Seconds,
            )
            .in_group(GROUP),
            part(concat!("Band ", $n, " dynamics"), -1.0, 0.0),
            ParamInfo::linear(
                concat!("Band ", $n, " feedback"),
                0.0,
                0.95,
                0.0,
                Unit::Percent,
            )
            .in_group(GROUP),
            ParamInfo::log(
                concat!("Band ", $n, " feedback freq"),
                16.0,
                1_024.0,
                110.0,
                Unit::Hertz,
            )
            .in_group(GROUP),
            part(concat!("Band ", $n, " feedback spread"), -1.0, 0.0),
            ParamInfo::linear(concat!("Band ", $n, " width"), 0.0, 2.0, 1.0, Unit::Percent)
                .in_group(GROUP),
        ]
    }};
}

const fn split(name: &'static str, hz: f32) -> ParamInfo {
    ParamInfo::log(name, 40.0, 16_000.0, hz, Unit::Hertz).in_group(MAIN)
}

const fn gain(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -24.0, 24.0, 0.0, Unit::Decibels).in_group(MAIN)
}

/// The group of the parameters of the device.
const MAIN: &str = "Main";

/// The parameters of the distortion.
pub static PARAMS: [ParamInfo; PARAM_COUNT] = {
    let mut list = [gain("Input"); PARAM_COUNT];
    list[OUTPUT] = gain("Output");
    list[MIX] = ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent).in_group(MAIN);
    list[COUNT] = ParamInfo::stepped("Bands", COUNTS, 1).in_group(MAIN);
    list[SPLIT] = split("Split 1", 150.0);
    list[SPLIT + 1] = split("Split 2", 1_200.0);
    list[SPLIT + 2] = split("Split 3", 5_000.0);
    list[OVERSAMPLING] = ParamInfo::stepped("Oversampling", RATES, 0).in_group(MAIN);
    let bands = [
        band!(1, Kind::Clean),
        band!(2, Kind::Soft),
        band!(3, Kind::Soft),
        band!(4, Kind::Soft),
    ];
    let mut n = 0;
    while n < BANDS * BAND_PARAMS {
        let (band, place) = (n / BAND_PARAMS, n % BAND_PARAMS);
        let index = if place < SOUND_PARAMS {
            BAND[band].state + place
        } else {
            BAND[band].gate + place - SOUND_PARAMS
        };
        list[index] = bands[band][place];
        n += 1;
    }
    list
};

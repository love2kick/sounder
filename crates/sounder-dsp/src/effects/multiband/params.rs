//! The parameters of the multiband compressor and their places.

use crate::param::{ParamInfo, Snap, Unit};

/// The number of bands.
pub const BANDS: usize = 3;

/// The names of the bands, from low to high.
pub const BAND_NAMES: [&str; BANDS] = ["Low", "Mid", "High"];

/// The parameter index of the low and mid crossover frequency.
pub const LOW_SPLIT: usize = 0;
/// The parameter index of the mid and high crossover frequency.
pub const HIGH_SPLIT: usize = 1;
/// The parameter index of the attack time of all bands.
pub const ATTACK: usize = 11;
/// The parameter index of the release time of all bands.
pub const RELEASE: usize = 12;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 13;
/// The parameter index of the most gain that the compression up gives.
pub const UP_LIMIT: usize = 26;
/// The parameter index of the level under which nothing gets louder.
pub const UP_FLOOR: usize = 27;
/// The parameter index of the part of the gain changes that the bands get.
pub const AMOUNT: usize = 28;

/// The number of parameters.
pub(super) const COUNT: usize = 29;

/// The number of parameters of format 40 and older.
pub(super) const OLD_COUNT: usize = 14;

/// The index that lets one band sound alone: 0 for all bands, 1 to [`BANDS`]
/// for a band. It is no parameter: the project never has it.
pub const SOLO: usize = COUNT;

/// The parameter indices of one band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandPlaces {
    /// The threshold of the compression down.
    pub threshold: usize,
    /// The ratio of the compression down.
    pub ratio: usize,
    /// The gain of the band.
    pub gain: usize,
    /// The attack as a part of [`ATTACK`].
    pub attack: usize,
    /// The release as a part of [`RELEASE`].
    pub release: usize,
    /// The threshold of the compression up.
    pub up_threshold: usize,
    /// The ratio of the compression up. 1 is off.
    pub up_ratio: usize,
}

impl BandPlaces {
    const fn new(band: usize) -> Self {
        let (old, new) = (2 + 3 * band, OLD_COUNT + 4 * band);
        Self {
            threshold: old,
            ratio: old + 1,
            gain: old + 2,
            attack: new,
            release: new + 1,
            up_threshold: new + 2,
            up_ratio: new + 3,
        }
    }

    /// All indices of the band.
    pub fn all(&self) -> [usize; 7] {
        [
            self.threshold,
            self.ratio,
            self.gain,
            self.attack,
            self.release,
            self.up_threshold,
            self.up_ratio,
        ]
    }
}

/// The parameter indices of each band, from low to high.
pub const BAND: [BandPlaces; BANDS] = [BandPlaces::new(0), BandPlaces::new(1), BandPlaces::new(2)];

/// Give the band (from 0) of a parameter, or `None` for a parameter of all bands.
pub fn band_of(index: usize) -> Option<usize> {
    BAND.iter().position(|band| band.all().contains(&index))
}

/// Make the parameter of a time as a part of the time of all bands.
const fn time(name: &'static str) -> ParamInfo {
    ParamInfo::log(name, 0.1, 10.0, 1.0, Unit::Percent)
}

/// Make the parameter of a threshold of the compression up.
const fn up_threshold(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -80.0, 0.0, -40.0, Unit::Decibels)
}

/// Make the parameter of a ratio of the compression up.
const fn up_ratio(name: &'static str) -> ParamInfo {
    ParamInfo::log(name, 1.0, 20.0, 1.0, Unit::None).snapping(Snap::Ratio)
}

/// The parameters of the multiband compressor. The defaults of the ones after
/// the first 14 do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::log("Low split", 60.0, 1_000.0, 200.0, Unit::Hertz),
    ParamInfo::log("High split", 1_000.0, 12_000.0, 3_000.0, Unit::Hertz),
    ParamInfo::linear("Low threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("Low ratio", 1.0, 20.0, 3.0, Unit::None).snapping(Snap::Ratio),
    ParamInfo::linear("Low gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Mid threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("Mid ratio", 1.0, 20.0, 3.0, Unit::None).snapping(Snap::Ratio),
    ParamInfo::linear("Mid gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("High threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("High ratio", 1.0, 20.0, 3.0, Unit::None).snapping(Snap::Ratio),
    ParamInfo::linear("High gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::log("Attack", 0.000_1, 0.1, 0.005, Unit::Seconds),
    ParamInfo::log("Release", 0.01, 2.0, 0.15, Unit::Seconds),
    ParamInfo::linear("Output", -24.0, 24.0, 0.0, Unit::Decibels),
    time("Low attack"),
    time("Low release"),
    up_threshold("Low up threshold"),
    up_ratio("Low up ratio"),
    time("Mid attack"),
    time("Mid release"),
    up_threshold("Mid up threshold"),
    up_ratio("Mid up ratio"),
    time("High attack"),
    time("High release"),
    up_threshold("High up threshold"),
    up_ratio("High up ratio"),
    ParamInfo::linear("Up limit", 0.0, 36.0, 12.0, Unit::Decibels),
    ParamInfo::linear("Up floor", -90.0, -30.0, -70.0, Unit::Decibels),
    ParamInfo::linear("Amount", 0.0, 1.0, 1.0, Unit::Percent),
];

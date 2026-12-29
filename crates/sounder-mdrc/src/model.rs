//! The own numbers of the filter and of the output, all in one place.
//!
//! No free table of these parts of the chip exists, and two chips of the 6581 sound different.
//! So these numbers are set by calculation and by listening: change them here. The unit of a
//! signal is the peak of one full voice. In the early 6581 of the article "The C64 Digi" one voice
//! has a swing of 1.05 V, so the unit is 0.525 V.

use crate::tables::Version;

/// The voltage of the signal unit, from the voice swing in "The C64 Digi".
const UNIT_VOLTS: f64 = 1.05 / 2.0;

/// The lowest and the highest cutoff of both versions in Hz.
///
/// The filter must not come near half its sample rate. No curve of ours goes higher.
pub(crate) const CUTOFF_RANGE: (f64, f64) = (30.0, 20_000.0);

/// The smallest and the largest factor of the distortion on the speed of an integrator.
///
/// The filter is stable only while the factor is above 0.
pub(crate) const SPEED_RANGE: (f64, f64) = (0.1, 3.0);

/// The time of a volume change without "Volume clicks", in samples at a quarter of the clock:
/// 8.3 ms.
pub(crate) const VOLUME_GLIDE: u32 = 2_048;

/// The peak of the full noise floor before the output filter, in signal units.
///
/// With "Computer output" the part up to 20 kHz is 49 dB below the level of a full pulse voice.
pub(crate) const NOISE_PEAK: f64 = 0.018;

/// The low-pass of the computer in Hz: 10 kΩ and 1000 pF (service manual).
pub(crate) const COMPUTER_LOW_PASS: f64 = 15_915.5;

/// The high-pass of the computer in Hz: 10 µF (service manual) into a load of 1 kΩ (own value).
pub(crate) const COMPUTER_HIGH_PASS: f64 = 15.9;

/// The high-pass without the computer in Hz: it only takes away the constant part.
pub(crate) const PLAIN_HIGH_PASS: f64 = 5.0;

/// The level under which a filter goes to rest, in signal units (-140 dB).
pub(crate) const REST_LEVEL: f64 = 1e-7;

/// The way from the cutoff register to the cutoff in Hz.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Curve {
    /// A straight line from register 0 to 2047.
    Straight { floor: f64, top: f64 },
    /// A transistor that opens at a threshold, driven by the uneven ladder of the 6581.
    Transistor {
        /// The cutoff in Hz while the transistor is closed.
        floor: f64,
        /// The highest cutoff in Hz for the character -1, 0 and 1.
        tops: [f64; 3],
        /// The ladder voltage (0 to 1) at which the transistor opens, for the character 0.
        threshold: f64,
        /// The change of the threshold for the character 1.
        threshold_move: f64,
        /// The width of the bend around the threshold.
        bend: f64,
    },
}

/// The numbers of one chip version.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Model {
    pub(crate) curve: Curve,
    /// The damping of the filter at the resonance 0 and 15. At 1.41 there is no peak.
    pub(crate) damping: [f64; 2],
    /// How much a signal of 1 slows down its own integrator (β). 0: no distortion.
    pub(crate) distortion: f64,
    /// The signal at which an integrator with distortion gets no more current outward.
    pub(crate) saturation: f64,
    /// The hard limit of the integrators with distortion.
    pub(crate) limit: f64,
    /// The constant part of one voice. It moves the filter nearer to one end of its range.
    pub(crate) voice_offset: f64,
    /// The constant part at the volume: a volume change from 0 to 15 makes this step.
    pub(crate) volume_step: f64,
}

impl Model {
    /// The first version.
    const MOS_6581: Self = Self {
        // The floor and the range of the tops come from an article in the public domain ("about
        // 200 Hz", "the end of the hearing range"), all other numbers are own values.
        curve: Curve::Transistor {
            floor: 210.0,
            tops: [6_000.0, 12_600.0, 20_000.0],
            threshold: 0.42,
            threshold_move: -0.14,
            bend: 0.045,
        },
        // Own values. The resistors in the feedback add up, so the damping falls in equal steps.
        damping: [1.4, 0.5],
        distortion: 0.16,
        saturation: 7.0,
        limit: 12.0,
        // Both voltages are measured in "The C64 Digi".
        voice_offset: 0.26 / UNIT_VOLTS,
        volume_step: 0.72 / UNIT_VOLTS,
    };

    /// The later version.
    const MOS_8580: Self = Self {
        // The data sheet has the formula, two articles have the range.
        curve: Curve::Straight {
            floor: 30.0,
            top: 12_000.0,
        },
        // Own values: a larger range than the 6581.
        damping: [1.4, 0.25],
        distortion: 0.0,
        saturation: f64::INFINITY,
        limit: f64::INFINITY,
        // One article says that this version has no offset. A small rest is left (own values).
        voice_offset: 0.0,
        volume_step: 0.03,
    };

    /// Give the numbers of `version`.
    pub(crate) const fn of(version: Version) -> &'static Self {
        match version {
            Version::Mos6581 => &Self::MOS_6581,
            Version::Mos8580 => &Self::MOS_8580,
        }
    }
}

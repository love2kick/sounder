//! The measurement of the stereo picture of a utility. It runs only while a panel shows it.

use super::super::FLOOR_DB;
use crate::filter::lanes::{LANES, LaneCoefficients, SvfLanes, warped};
use crate::trace::{
    STEREO_BANDS, STEREO_POINTS, SoundParts, StereoParts, TracePoint, stereo_band_hz,
};

/// The time in which a device takes [`STEREO_POINTS`] points of the sound in seconds.
const POINTS_SECONDS: f32 = 0.005;

/// The damping of the band filters: a width of 1.25 octaves.
const DAMPING: f32 = 0.894;

/// The filters of the bands and what they found since the last point.
#[derive(Debug, Clone)]
pub(super) struct StereoMeter {
    filters: [SvfLanes; 2],
    coefficients: LaneCoefficients,
    parts: StereoParts,
    peak: f32,
    /// The frames between two points of the sound, and the frames until the next one.
    space: u32,
    countdown: u32,
}

impl StereoMeter {
    /// Make a measurement for a sample rate in Hz. Does not allocate.
    pub(super) fn new(rate: f32) -> Self {
        const { assert!(STEREO_BANDS == LANES) };
        let hz = std::array::from_fn(stereo_band_hz);
        Self {
            filters: [SvfLanes::default(); 2],
            coefficients: LaneCoefficients::new(&warped(&hz, rate), DAMPING),
            parts: StereoParts::SILENCE,
            peak: 0.0,
            space: ((POINTS_SECONDS * rate) as u32 / STEREO_POINTS as u32).max(1),
            countdown: 0,
        }
    }

    /// Add a frame of the output.
    #[inline]
    pub(super) fn add(&mut self, left: f32, right: f32) {
        self.peak = self.peak.max(left.abs()).max(right.abs());
        self.parts.total.add(left, right);
        let [l, r] = &mut self.filters;
        let l = l.band(&[left; LANES], &self.coefficients);
        let r = r.band(&[right; LANES], &self.coefficients);
        for (band, (l, r)) in self.parts.bands.iter_mut().zip(l.into_iter().zip(r)) {
            band.add(l, r);
        }
        if self.countdown == 0 {
            self.countdown = self.space;
            self.parts.points.push(left, right);
        }
        self.countdown -= 1;
    }

    /// Give the measurement of the last `seconds` seconds and start again.
    pub(super) fn take(&mut self, seconds: f32) -> TracePoint {
        let parts = std::mem::replace(&mut self.parts, StereoParts::SILENCE);
        let peak = std::mem::take(&mut self.peak);
        TracePoint {
            seconds,
            level: if peak > 0.0 {
                super::super::level_db(peak)
            } else {
                FLOOR_DB
            },
            parts: SoundParts::Stereo(parts),
            ..TracePoint::SILENCE
        }
    }
}

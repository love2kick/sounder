//! The drive before the filter: a soft clip with less aliasing and without latency.

use sounder_core::level::db_to_gain;

use crate::silence::is_silent;

/// The drive in dB from which the clip has its full part. Under it the clip
/// comes in slowly, so the drive goes on and off without a jump.
const FULL_DB: f32 = 3.0;

/// The part of the drive in dB that the gain after the clip takes back.
const BACK: f32 = 0.5;

/// A soft clip with the curve `x / sqrt(1 + x^2)`.
///
/// The output is the mean of the curve between the last sample and this one: the
/// difference of the integral `sqrt(1 + x^2)` divided by the step. This is
/// `(a + b) / (sqrt(1 + a^2) + sqrt(1 + b^2))`, which has no division by a small number.
/// The mean has much less aliasing than the curve itself. It delays the sound by half a frame.
#[derive(Debug, Clone)]
pub(super) struct SoftDrive {
    gain: f32,
    back: f32,
    /// The part of the clip in the output.
    part: f32,
    is_on: bool,
    /// The last sample of each side after the gain, and its integral.
    last: [(f32, f32); 2],
}

/// The state without a sound.
const REST: [(f32, f32); 2] = [(0.0, 1.0); 2];

impl SoftDrive {
    /// Make a drive in dB. 0 dB is off.
    pub(super) fn new(db: f32) -> Self {
        let mut drive = Self {
            gain: 1.0,
            back: 1.0,
            part: 0.0,
            is_on: false,
            last: REST,
        };
        drive.set(db);
        drive
    }

    /// Set the drive in dB.
    pub(super) fn set(&mut self, db: f32) {
        self.is_on = db > 0.0;
        if self.is_on {
            self.gain = db_to_gain(db);
            self.back = db_to_gain(-BACK * db);
            self.part = (db / FULL_DB).min(1.0);
        } else {
            self.reset();
        }
    }

    pub(super) fn is_on(&self) -> bool {
        self.is_on
    }

    #[inline]
    pub(super) fn process(&mut self, side: usize, input: f32) -> f32 {
        let x = input * self.gain;
        let root = (1.0 + x * x).sqrt();
        let (last, last_root) = std::mem::replace(&mut self.last[side], (x, root));
        let clipped = (x + last) / (root + last_root) * self.back;
        input + (clipped - input) * self.part
    }

    /// Tell if no sound is in the state.
    pub(super) fn is_clear(&self) -> bool {
        self.last.iter().all(|(x, _)| is_silent(*x))
    }

    pub(super) fn reset(&mut self) {
        self.last = REST;
    }
}

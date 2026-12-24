//! The formulas of the delay. The sound ([`super::Echo`]) and the pictures
//! ([`super::Response`]) use the same ones.

use sounder_core::level::db_to_gain;

use super::{MAX_SECONDS, RIGHT_TIME, SYNC, SYNC_BEATS, TIME, TRIPLET, note_beats};
use crate::approx;
use crate::effects::line::{self, ALLPASSES};

/// The gain before the curve at a drive of 1, in dB.
const DRIVE_DB: f32 = 18.0;
/// The drive at which the curve is complete. It fades in below it.
const DRIVE_FADE: f32 = 0.1;
/// The peak that keeps its level with each drive (-12 dB).
const DRIVE_LEVEL: f32 = 0.25;

/// The shortest time in seconds that has a diffusion.
const DIFFUSION_SECONDS: f32 = 0.04;

/// The time in seconds of the cross-fade between two reverse windows.
const EDGE_SECONDS: f32 = 0.01;

/// The largest change of the pitch in cents, at a modulation of 1.
pub(super) const SWING_CENTS: f32 = 30.0;
/// The longest way of the modulation in seconds, and the largest part of the time.
pub(super) const SWING_SECONDS: f32 = 0.008;
pub(super) const SWING_PART: f32 = 0.25;

/// Give the longest time in frames.
pub(super) fn longest(rate: f32) -> f32 {
    ((MAX_SECONDS * rate) as usize) as f32
}

/// Give the length of the synced time in quarter notes, or `None` if the sync is off.
pub(super) fn beats(value: impl Fn(usize) -> f32) -> Option<f64> {
    let step = (value(SYNC) as usize).min(SYNC_BEATS.len() - 1);
    (step > 0).then(|| note_beats(step, value(TRIPLET) > 0.5))
}

/// Give the time of the left and of the right side in frames.
pub(super) fn times(value: impl Fn(usize) -> f32, bpm: f64, rate: f32) -> [f32; 2] {
    let seconds = beats(&value).map_or(value(TIME), |beats| (beats * 60.0 / bpm) as f32);
    let left = (seconds * rate).clamp(1.0, longest(rate));
    [left, (left * value(RIGHT_TIME)).clamp(1.0, longest(rate))]
}

/// The gains around the curve for a drive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Drive {
    /// The gain of the input of the loop.
    pub(super) input: f32,
    /// The part of the curve, from 0 to 1.
    pub(super) blend: f32,
    /// The level after the curve.
    pub(super) level: f32,
}

impl Drive {
    pub(super) fn new(amount: f32) -> Self {
        let input = db_to_gain(DRIVE_DB * amount);
        Self {
            input,
            blend: (amount / DRIVE_FADE).min(1.0),
            level: approx::tanh(DRIVE_LEVEL) / approx::tanh(DRIVE_LEVEL * input),
        }
    }
}

/// Give the output of the curve: `tanh` (`digital` 0) or a hard limit (1).
/// Each has the slope 1 at 0, so a quiet repeat falls with the feedback.
#[inline]
pub(super) fn curve(x: f32, blend: f32, digital: f32) -> f32 {
    let soft = approx::tanh(x);
    let bent = soft + (x.clamp(-1.0, 1.0) - soft) * digital;
    x + (bent - x) * blend
}

/// Give the whole frames of the loop of each side that Freeze holds. With
/// Ping-pong a repeat comes back to its side after both times.
pub(super) fn held(times: [f32; 2], ping_pong: bool, rate: f32) -> [usize; 2] {
    let both = times[0] + times[1];
    let times = if ping_pong && both <= longest(rate) {
        [both; 2]
    } else {
        times
    };
    times.map(|time| time.round() as usize)
}

/// Give the frames of the diffusion filters of each side.
pub(super) fn blur_frames(rate: f32) -> [[usize; ALLPASSES]; 2] {
    line::allpass_frames(1.0, rate)
}

/// Tell if the times are long enough for the diffusion filters.
pub(super) fn has_blur(times: [f32; 2], rate: f32) -> bool {
    times.iter().all(|time| *time >= DIFFUSION_SECONDS * rate)
}

/// Give the frames of the cross-fade between two reverse windows.
pub(super) fn edge_frames(rate: f32) -> usize {
    (EDGE_SECONDS * rate) as usize
}

/// Give the length in frames of a reverse window for a time in frames, and
/// the number of windows in the time. A window reads the line over two
/// lengths, so a long time has two or four of them.
pub(super) fn window(time: f32, rate: f32) -> (f64, u32) {
    let edge = edge_frames(rate) as f32;
    let most = (longest(rate) - 1.0) / 2.0 - edge;
    let (mut length, mut parts) = (time, 1);
    while length > most {
        length /= 2.0;
        parts *= 2;
    }
    // A shorter window is only edges.
    (f64::from(length.max(2.0 * edge)), parts)
}

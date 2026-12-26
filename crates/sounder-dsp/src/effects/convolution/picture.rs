//! An impulse for the engine and for the window, from the same samples.

use super::Shape;
use super::kernel::{Kernel, longest};
use crate::effects::level_db;

/// The columns of an [`ImpulsePicture`].
pub const COLUMNS: usize = 512;

/// The levels of an impulse over its time, as the window draws them.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpulsePicture {
    /// The length of the whole impulse before the stretch, in seconds.
    pub source_seconds: f32,
    /// The length of the whole impulse after the stretch, in seconds.
    pub seconds: f32,
    /// The start and the end of the part that sounds, in seconds.
    pub range: (f32, f32),
    /// The peak of the whole impulse in each column for the left and the right
    /// side, in dB under its loudest frame. The columns divide [`Self::seconds`].
    pub whole: Vec<[f32; 2]>,
    /// The peak of the samples that the engine plays, in the same scale.
    pub sound: Vec<[f32; 2]>,
}

/// Change an impulse at a sample rate in Hz as `shape` tells, and make its
/// parts for the engine and its picture. Do not call this on the audio thread.
pub fn prepare(sides: [&[f32]; 2], shape: &Shape, sample_rate: f32) -> (Kernel, ImpulsePicture) {
    let changed = shape.apply(sides, sample_rate);
    let changed = [0, 1].map(|n| &changed[n][..changed[n].len().min(longest(sample_rate))]);
    let kernel = Kernel::new(changed, sample_rate);
    (kernel, picture(sides, changed, shape, sample_rate))
}

fn picture(
    sides: [&[f32]; 2],
    changed: [&[f32]; 2],
    shape: &Shape,
    sample_rate: f32,
) -> ImpulsePicture {
    let stretch = shape.stretch();
    let frames = sides[0].len().max(sides[1].len()).max(1);
    let range = shape.range(frames);
    // The stretch changes the level of all frames by this factor.
    let highest = |side: &[f32]| side.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let top = highest(sides[0]).max(highest(sides[1])).max(1e-9);
    let whole = columns(sides, 0.0, frames as f32, top);
    let start = range.start as f32 * stretch;
    let sound = columns(changed, start, frames as f32 * stretch, top / stretch);
    let end = start + changed[0].len().max(changed[1].len()) as f32;
    let seconds = |frames: f32| frames / sample_rate;
    ImpulsePicture {
        source_seconds: seconds(frames as f32),
        seconds: seconds(frames as f32 * stretch),
        range: (seconds(start), seconds(end)),
        whole,
        sound,
    }
}

/// Give the peaks of an impulse that starts at the frame `start` of a time of
/// `frames` frames, in dB under `top`.
fn columns(sides: [&[f32]; 2], start: f32, frames: f32, top: f32) -> Vec<[f32; 2]> {
    let mut peaks = vec![[0.0_f32; 2]; COLUMNS];
    let step = COLUMNS as f32 / frames;
    for (number, side) in sides.into_iter().enumerate() {
        for (n, x) in side.iter().enumerate() {
            let column = ((start + n as f32) * step) as usize;
            let peak = &mut peaks[column.min(COLUMNS - 1)][number];
            *peak = peak.max(x.abs());
        }
    }
    peaks
        .iter()
        .map(|sides| sides.map(|peak| level_db(peak / top)))
        .collect()
}

//! The end of the tail of an offline render.
//!
//! The tail has a fixed length. A sound without an end (a reverb or a delay
//! with Freeze, a delay with full feedback, a drone) still plays there, and the
//! end of the file cuts it. The last part of such a tail gets a fade out. A
//! tail that is silent at its end does not change.

use super::{BLOCK_FRAMES, CHANNELS, RenderSettings};

/// The longest fade in seconds. A tail shorter than two seconds fades in its second half.
const FADE_SECONDS: f64 = 1.0;

/// The part at the end of the tail that tells if the sound still plays, in seconds.
const CHECK_SECONDS: f64 = 0.05;

/// The level of a sound that people can hear at a cut: -70 dBFS.
const AUDIBLE: f32 = 3.162e-4;

/// Holds the last part of a render until it knows if this part needs a fade.
pub(super) struct TailEnd {
    /// The length of the fade in frames. 0 for a render without a tail.
    fade: usize,
    /// The length of the check in frames.
    check: usize,
    /// The first frame of the fade, from the start of the file.
    from: u64,
    /// The blocks from the one with frame `from` to the end.
    held: Vec<f32>,
}

impl TailEnd {
    /// Make the end of the render `render` with `range` frames before its tail.
    pub(super) fn new(render: &RenderSettings, range: u64) -> Self {
        let frames = |seconds: f64| (seconds * f64::from(render.sample_rate)) as u64;
        let tail = render.tail_frames();
        let fade = (tail / 2).min(frames(FADE_SECONDS));
        Self {
            fade: fade as usize,
            check: fade.min(frames(CHECK_SECONDS)) as usize,
            from: range + tail - fade,
            held: Vec::new(),
        }
    }

    /// Take the block that starts at frame `start` of the file: give it to `sink`, or hold it.
    pub(super) fn push<E>(
        &mut self,
        block: &[f32],
        start: u64,
        sink: &mut impl FnMut(&[f32]) -> Result<(), E>,
    ) -> Result<(), E> {
        if start + (block.len() / CHANNELS) as u64 <= self.from {
            return sink(block);
        }
        self.held.extend_from_slice(block);
        Ok(())
    }

    /// Fade the held part if it is audible at its end, and give it to `sink`
    /// in the blocks of the render.
    pub(super) fn finish<E>(
        mut self,
        sink: &mut impl FnMut(&[f32]) -> Result<(), E>,
    ) -> Result<(), E> {
        let end = self.held.len();
        let checked = &self.held[end.saturating_sub(self.check * CHANNELS)..];
        if checked.iter().any(|sample| sample.abs() > AUDIBLE) {
            let fade = &mut self.held[end.saturating_sub(self.fade * CHANNELS)..];
            let (frames, _) = fade.as_chunks_mut::<CHANNELS>();
            for (index, frame) in frames.iter_mut().enumerate() {
                let part = (index + 1) as f64 / self.fade as f64;
                let gain = (0.5 + 0.5 * (std::f64::consts::PI * part).cos()) as f32;
                frame.iter_mut().for_each(|sample| *sample *= gain);
            }
        }
        self.held.chunks(BLOCK_FRAMES * CHANNELS).try_for_each(sink)
    }
}

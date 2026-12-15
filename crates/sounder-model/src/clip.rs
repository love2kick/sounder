//! Clip data: the audio source and the clip settings.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::StreamCache;

/// The default fade at the clip start and the clip end, in seconds.
pub const DEFAULT_FADE_SECONDS: f32 = 0.004;

/// The audio that a clip plays.
#[derive(Clone)]
pub enum ClipSource {
    /// Audio in memory.
    Memory(Arc<AudioBuffer>),
    /// Audio that the disk thread streams into a cache.
    Stream(Arc<StreamCache>),
}

impl ClipSource {
    /// The length in frames.
    pub fn frames(&self) -> u64 {
        match self {
            Self::Memory(buffer) => buffer.frames() as u64,
            Self::Stream(cache) => cache.total_frames(),
        }
    }

    /// Make an empty source: a clip of a project file before its audio is loaded,
    /// or a clip with a missing file. It plays silence.
    pub fn placeholder(sample_rate: u32) -> Self {
        Self::Memory(Arc::new(AudioBuffer::new(sample_rate, Vec::new())))
    }

    /// Tell if the source has no audio: see [`ClipSource::placeholder`].
    pub fn is_placeholder(&self) -> bool {
        self.frames() == 0
    }

    /// Tell if both values use the same audio data.
    pub fn same_data(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Memory(a), Self::Memory(b)) => Arc::ptr_eq(a, b),
            (Self::Stream(a), Self::Stream(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl fmt::Debug for ClipSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Memory(_) => write!(f, "Memory({} frames)", self.frames()),
            Self::Stream(_) => write!(f, "Stream({} frames)", self.frames()),
        }
    }
}

/// The settings of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClipParams {
    /// The clip position on the timeline in ticks.
    pub start: f64,
    /// The first frame of the content in the source.
    pub source_start: u64,
    /// The frame after the last frame of the content in the source.
    pub source_end: u64,
    /// Tells if the content plays again and again for `loop_length`.
    pub looped: bool,
    /// The clip length on the timeline in ticks when `looped` is `true`.
    pub loop_length: f64,
    /// The content frame at the clip start when `looped` is `true`, from
    /// `source_start`. A clip that is split in a loop pass starts there.
    pub loop_offset: u64,
    /// The clip gain as a linear gain.
    pub gain: f32,
    /// The fade at the clip start in frames.
    pub fade_in: u32,
    /// The fade at the clip end in frames.
    pub fade_out: u32,
    /// Tells if the content plays backwards: from `source_end` to `source_start`.
    #[serde(default)]
    pub reverse: bool,
    /// The crossfade at the loop seam of a looped clip in frames: the end of
    /// the content fades into the audio before `source_start` (after
    /// `source_end` if `reverse`). Without that audio the seam has no fade.
    #[serde(default)]
    pub seam_fade: u32,
}

impl ClipParams {
    /// Make settings that play the full source one time from `start` ticks.
    ///
    /// The clip has the default fades for `sample_rate` Hz.
    pub fn full(source_frames: u64, start: f64, sample_rate: f32) -> Self {
        let fade = Self::default_fade(sample_rate);
        Self {
            start,
            source_start: 0,
            source_end: source_frames,
            looped: false,
            loop_length: 0.0,
            loop_offset: 0,
            gain: 1.0,
            fade_in: fade,
            fade_out: fade,
            reverse: false,
            seam_fade: fade,
        }
    }

    /// Give the default fade for `sample_rate` Hz in frames.
    pub fn default_fade(sample_rate: f32) -> u32 {
        (DEFAULT_FADE_SECONDS * sample_rate).round() as u32
    }

    /// Give the settings with the content range inside `0..source_frames`.
    pub fn clamped(mut self, source_frames: u64) -> Self {
        self.source_end = self.source_end.min(source_frames);
        self.source_start = self.source_start.min(self.source_end);
        self.loop_length = self.loop_length.max(0.0);
        self.loop_offset = self
            .loop_offset
            .checked_rem(self.content_frames())
            .unwrap_or(0);
        self
    }

    /// The content length in frames.
    pub fn content_frames(&self) -> u64 {
        self.source_end.saturating_sub(self.source_start)
    }

    /// Give the settings for the same content at a different sample rate.
    ///
    /// The frame values change by `ratio` (new rate / old rate). The positions
    /// in ticks do not change.
    pub fn rescaled(mut self, ratio: f64, source_frames: u64) -> Self {
        let scale = |frames: u64| (frames as f64 * ratio).round() as u64;
        self.source_start = scale(self.source_start);
        self.source_end = scale(self.source_end);
        self.loop_offset = scale(self.loop_offset);
        self.fade_in = scale(u64::from(self.fade_in)) as u32;
        self.fade_out = scale(u64::from(self.fade_out)) as u32;
        self.seam_fade = scale(u64::from(self.seam_fade)) as u32;
        self.clamped(source_frames)
    }
}

/// A clip in the project: the source, its sample rate and the settings.
#[derive(Debug, Clone)]
pub struct ClipModel {
    /// The audio data.
    pub source: ClipSource,
    /// The sample rate of the audio data in Hz.
    pub sample_rate: u32,
    /// The clip settings.
    pub params: ClipParams,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamped_keeps_range_in_source() {
        let params = ClipParams {
            source_start: 50,
            source_end: 5_000,
            ..ClipParams::full(100, 0.0, 48_000.0)
        }
        .clamped(100);
        assert_eq!((params.source_start, params.source_end), (50, 100));
        assert_eq!(params.content_frames(), 50);
    }

    #[test]
    fn rescaled_changes_frames_and_keeps_ticks() {
        let params = ClipParams {
            start: 3_840.0,
            source_start: 24_000,
            fade_in: 480,
            ..ClipParams::full(48_000, 0.0, 48_000.0)
        }
        .rescaled(44_100.0 / 48_000.0, 44_100);
        assert_eq!(params.start, 3_840.0);
        assert_eq!(params.source_start, 22_050);
        assert_eq!(params.source_end, 44_100);
        assert_eq!(params.fade_in, 441);
    }

    #[test]
    fn same_data_compares_pointers() {
        let buffer = Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]]));
        let a = ClipSource::Memory(Arc::clone(&buffer));
        let b = ClipSource::Memory(buffer);
        let c = ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]])));
        assert!(a.same_data(&b));
        assert!(!a.same_data(&c));
    }
}

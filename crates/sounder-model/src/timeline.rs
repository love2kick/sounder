//! The clips on the timeline (the Arrangement view) and their edits.
//!
//! A track has a list of timeline clips. Each clip has a start in ticks and a
//! length in ticks. The length of an audio clip that is not looped comes from
//! its content: frames at the clip sample rate, converted with the project
//! tempo, or with the original tempo of the file if warp is on.
//!
//! The edits (move, trim, split) keep the content in place on the timeline:
//! a trim of the start moves the content start by the same amount.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sounder_core::time::TICKS_PER_QUARTER;

use crate::clip::{ClipModel, ClipSource};
use crate::midi::MidiArrangementClip;

/// The shortest clip on the timeline in ticks (a 1/64 note).
pub const MIN_CLIP_TICKS: f64 = 60.0;

/// The ID of a timeline clip. Clip IDs start at 1 and are not used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClipId(pub u32);

impl fmt::Display for ClipId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "c{}", self.0)
    }
}

/// Give the number of frames in one tick at `sample_rate` Hz and `bpm` quarter notes per minute.
pub fn frames_per_tick(sample_rate: u32, bpm: f64) -> f64 {
    f64::from(sample_rate) * 60.0 / (bpm * f64::from(TICKS_PER_QUARTER))
}

/// Audio that the time-stretch made for one project tempo.
#[derive(Debug, Clone)]
pub struct Stretched {
    /// The project tempo of the render in BPM.
    pub tempo: f64,
    /// The stretched audio. Its sample rate is the sample rate of the clip.
    pub source: ClipSource,
}

/// An audio clip on the timeline.
#[derive(Debug, Clone)]
pub struct AudioTimelineClip {
    /// The source and the settings. The frame values are frames of the
    /// original source, also when warp is on.
    pub clip: ClipModel,
    /// The original tempo of the audio in BPM if warp is on, or `None`.
    ///
    /// With warp, the clip follows the project tempo: the time-stretch makes
    /// [`AudioTimelineClip::stretched`] for the current tempo.
    pub warp: Option<f64>,
    /// The stretched audio for the current tempo, or `None` while it is not ready.
    pub stretched: Option<Stretched>,
}

impl AudioTimelineClip {
    /// Make a clip without warp.
    pub fn new(clip: ClipModel) -> Self {
        Self {
            clip,
            warp: None,
            stretched: None,
        }
    }

    /// Give the source frames in one tick at the project tempo `tempo`.
    pub fn frames_per_tick(&self, tempo: f64) -> f64 {
        frames_per_tick(self.clip.sample_rate, self.warp.unwrap_or(tempo))
    }

    /// Give the clip that the engine plays: the stretched audio if it is
    /// ready, or else the original audio.
    ///
    /// The frame values of the settings change to the stretched audio.
    pub fn playback(&self) -> ClipModel {
        let (Some(bpm), Some(stretched)) = (self.warp, &self.stretched) else {
            return self.clip.clone();
        };
        let factor = bpm / stretched.tempo;
        let scale = |frames: u64| (frames as f64 * factor).round() as u64;
        let params = self.clip.params;
        let params = scaled_params(params, scale).clamped(stretched.source.frames());
        ClipModel {
            source: stretched.source.clone(),
            sample_rate: self.clip.sample_rate,
            params,
        }
    }
}

/// Give the settings with the content frame values changed by `scale`.
fn scaled_params(
    mut params: crate::clip::ClipParams,
    scale: impl Fn(u64) -> u64,
) -> crate::clip::ClipParams {
    params.source_start = scale(params.source_start);
    params.source_end = scale(params.source_end);
    params.loop_offset = scale(params.loop_offset);
    params
}

/// The content of a timeline clip.
#[derive(Debug, Clone)]
pub enum TimelineContent {
    /// An audio clip.
    Audio(AudioTimelineClip),
    /// A MIDI clip.
    Midi(MidiArrangementClip),
}

/// A clip on the timeline of a track.
#[derive(Debug, Clone)]
pub struct TimelineClip {
    /// The clip ID.
    pub id: ClipId,
    /// The name for people.
    pub name: String,
    /// The source audio file, or `None`. A sample rate change loads it again.
    pub file: Option<PathBuf>,
    /// The content.
    pub content: TimelineContent,
}

impl TimelineClip {
    /// The clip start on the timeline in ticks.
    pub fn start(&self) -> f64 {
        match &self.content {
            TimelineContent::Audio(audio) => audio.clip.params.start,
            TimelineContent::Midi(midi) => midi.start,
        }
    }

    /// Move the clip to `start` ticks. A negative value moves it to 0.
    pub fn set_start(&mut self, start: f64) {
        let start = start.max(0.0);
        match &mut self.content {
            TimelineContent::Audio(audio) => audio.clip.params.start = start,
            TimelineContent::Midi(midi) => midi.start = start,
        }
    }

    /// Tell if the content repeats in the clip length.
    pub fn is_looped(&self) -> bool {
        match &self.content {
            TimelineContent::Audio(audio) => audio.clip.params.looped,
            TimelineContent::Midi(midi) => midi.clip.looped,
        }
    }

    /// Give the clip length in ticks at the project tempo `tempo` (BPM).
    pub fn length(&self, tempo: f64) -> f64 {
        match &self.content {
            TimelineContent::Audio(audio) => {
                let params = &audio.clip.params;
                if params.looped {
                    params.loop_length
                } else {
                    params.content_frames() as f64 / audio.frames_per_tick(tempo)
                }
            }
            TimelineContent::Midi(midi) => {
                if midi.clip.looped {
                    midi.length
                } else {
                    midi.length.min(midi.clip.length() - midi.offset)
                }
            }
        }
    }

    /// Give the clip end in ticks at the project tempo `tempo` (BPM).
    pub fn end(&self, tempo: f64) -> f64 {
        self.start() + self.length(tempo)
    }

    /// Move the clip start to `new_start` ticks and keep the content in place.
    ///
    /// The clip end does not move. The start stays at least
    /// [`MIN_CLIP_TICKS`] before the end. A clip that is not looped cannot
    /// start before its content start.
    pub fn trim_start(&mut self, new_start: f64, tempo: f64) {
        let end = self.end(tempo);
        let new_start = new_start.max(0.0).min(end - MIN_CLIP_TICKS);
        let delta = new_start - self.start();
        match &mut self.content {
            TimelineContent::Audio(audio) => {
                let fpt = audio.frames_per_tick(tempo);
                let params = &mut audio.clip.params;
                let frames = (delta * fpt).round() as i64;
                if params.looped {
                    let content = params.content_frames().max(1) as i64;
                    params.loop_offset =
                        (params.loop_offset as i64 + frames).rem_euclid(content) as u64;
                    params.loop_length -= delta;
                    params.start = new_start;
                } else {
                    let first = (params.source_start as i64 + frames)
                        .clamp(0, params.source_end.saturating_sub(1) as i64)
                        as u64;
                    let moved = first as f64 - params.source_start as f64;
                    params.source_start = first;
                    params.start += moved / fpt;
                }
            }
            TimelineContent::Midi(midi) => {
                let content = midi.clip.length();
                if midi.clip.looped {
                    midi.offset = (midi.offset + delta).rem_euclid(content);
                    midi.length -= delta;
                    midi.start = new_start;
                } else {
                    let offset = (midi.offset + delta).clamp(0.0, content - MIN_CLIP_TICKS);
                    let moved = offset - midi.offset;
                    midi.offset = offset;
                    midi.length -= moved;
                    midi.start += moved;
                }
            }
        }
    }

    /// Move the clip end to `new_end` ticks. The start does not move.
    ///
    /// The clip stays at least [`MIN_CLIP_TICKS`] long. A clip that is not
    /// looped cannot end after its content end.
    pub fn trim_end(&mut self, new_end: f64, tempo: f64) {
        let length = (new_end - self.start()).max(MIN_CLIP_TICKS);
        match &mut self.content {
            TimelineContent::Audio(audio) => {
                let fpt = audio.frames_per_tick(tempo);
                let frames = audio.clip.source.frames();
                let params = &mut audio.clip.params;
                if params.looped {
                    params.loop_length = length;
                } else {
                    let end = params.source_start + (length * fpt).round().max(1.0) as u64;
                    params.source_end = end.min(frames);
                }
            }
            TimelineContent::Midi(midi) => {
                midi.length = if midi.clip.looped {
                    length
                } else {
                    length.min(midi.clip.length() - midi.offset)
                };
            }
        }
    }

    /// Split the clip at `at` ticks. Give the left and the right part.
    ///
    /// The left part keeps the clip ID. The caller gives the right part a new
    /// ID. Gives `None` if a part would be shorter than [`MIN_CLIP_TICKS`].
    pub fn split(&self, at: f64, tempo: f64) -> Option<(TimelineClip, TimelineClip)> {
        if at < self.start() + MIN_CLIP_TICKS || at > self.end(tempo) - MIN_CLIP_TICKS {
            return None;
        }
        let mut left = self.clone();
        left.trim_end(at, tempo);
        let mut right = self.clone();
        right.trim_start(at, tempo);
        Some((left, right))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;

    use super::*;
    use crate::clip::ClipParams;
    use crate::midi::{MidiClip, Note};

    /// At 48 kHz and 120 BPM, one tick is 25 frames.
    const RATE: u32 = 48_000;
    const TEMPO: f64 = 120.0;

    fn audio(frames: u64, start: f64, looped: Option<f64>) -> TimelineClip {
        let buffer = Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; frames as usize]]));
        let params = ClipParams {
            looped: looped.is_some(),
            loop_length: looped.unwrap_or(0.0),
            ..ClipParams::full(frames, start, RATE as f32)
        };
        TimelineClip {
            id: ClipId(1),
            name: "a".into(),
            file: None,
            content: TimelineContent::Audio(AudioTimelineClip::new(ClipModel {
                source: ClipSource::Memory(buffer),
                sample_rate: RATE,
                params,
            })),
        }
    }

    fn midi(length: f64, start: f64, looped: bool) -> TimelineClip {
        let note = Note {
            start: 0.0,
            length: 100.0,
            pitch: 60,
            velocity: 100,
            chance: crate::midi::FULL_CHANCE,
        };
        TimelineClip {
            id: ClipId(2),
            name: "m".into(),
            file: None,
            content: TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(MidiClip::new(vec![note], 960.0, looped)),
                start,
                length,
                offset: 0.0,
            }),
        }
    }

    fn params(clip: &TimelineClip) -> ClipParams {
        match &clip.content {
            TimelineContent::Audio(audio) => audio.clip.params,
            TimelineContent::Midi(_) => panic!("not an audio clip"),
        }
    }

    #[test]
    fn audio_length_follows_tempo_without_warp() {
        let clip = audio(48_000, 0.0, None);
        assert_eq!(clip.length(120.0), 1_920.0);
        assert_eq!(clip.length(60.0), 960.0);
    }

    #[test]
    fn warped_audio_length_does_not_follow_tempo() {
        let mut clip = audio(48_000, 0.0, None);
        if let TimelineContent::Audio(audio) = &mut clip.content {
            audio.warp = Some(120.0);
        }
        assert_eq!(clip.length(60.0), 1_920.0);
        assert_eq!(clip.length(140.0), 1_920.0);
    }

    #[test]
    fn trim_start_moves_content_start() {
        let mut clip = audio(48_000, 960.0, None);
        clip.trim_start(1_000.0, TEMPO);
        assert_eq!(clip.start(), 1_000.0);
        assert_eq!(params(&clip).source_start, 1_000);
        assert_eq!(clip.end(TEMPO), 960.0 + 1_920.0);
    }

    #[test]
    fn trim_start_stops_at_content_start() {
        let mut clip = audio(48_000, 960.0, None);
        clip.trim_start(0.0, TEMPO);
        assert_eq!(clip.start(), 960.0);
        assert_eq!(params(&clip).source_start, 0);
    }

    #[test]
    fn trim_end_of_looped_clip_changes_loop_length() {
        let mut clip = audio(48_000, 0.0, Some(3_840.0));
        clip.trim_end(5_000.0, TEMPO);
        assert_eq!(clip.length(TEMPO), 5_000.0);
        clip.trim_end(10.0, TEMPO);
        assert_eq!(clip.length(TEMPO), MIN_CLIP_TICKS);
    }

    #[test]
    fn trim_end_stops_at_content_end() {
        let mut clip = audio(48_000, 0.0, None);
        clip.trim_end(5_000.0, TEMPO);
        assert_eq!(params(&clip).source_end, 48_000);
        clip.trim_end(960.0, TEMPO);
        assert_eq!(params(&clip).source_end, 24_000);
    }

    #[test]
    fn split_audio_gives_contiguous_parts() {
        let clip = audio(48_000, 0.0, None);
        let (left, right) = clip.split(960.0, TEMPO).unwrap();
        assert_eq!(params(&left).source_end, 24_000);
        assert_eq!(params(&right).source_start, 24_000);
        assert_eq!(left.end(TEMPO), 960.0);
        assert_eq!(right.start(), 960.0);
        assert_eq!(right.end(TEMPO), 1_920.0);
    }

    #[test]
    fn split_looped_audio_keeps_loop_phase() {
        // The content is 12000 frames (480 ticks). A split at tick 600 is 120 ticks
        // (3000 frames) into the second pass.
        let clip = audio(12_000, 0.0, Some(1_920.0));
        let (left, right) = clip.split(600.0, TEMPO).unwrap();
        assert_eq!(left.length(TEMPO), 600.0);
        assert_eq!(right.length(TEMPO), 1_320.0);
        assert_eq!(params(&right).loop_offset, 3_000);
    }

    #[test]
    fn split_near_edge_is_rejected() {
        let clip = audio(48_000, 0.0, None);
        assert!(clip.split(10.0, TEMPO).is_none());
        assert!(clip.split(1_915.0, TEMPO).is_none());
        assert!(clip.split(5_000.0, TEMPO).is_none());
    }

    #[test]
    fn midi_trim_and_split() {
        let mut clip = midi(3_840.0, 0.0, true);
        let (left, right) = clip.split(1_200.0, TEMPO).unwrap();
        assert_eq!(left.length(TEMPO), 1_200.0);
        let TimelineContent::Midi(right_midi) = &right.content else {
            panic!()
        };
        assert_eq!(right_midi.offset, 240.0);
        assert_eq!(right.end(TEMPO), 3_840.0);

        clip.trim_start(-100.0, TEMPO);
        assert_eq!(clip.start(), 0.0);
        let one_time = midi(3_840.0, 0.0, false);
        assert_eq!(one_time.length(TEMPO), 960.0);
    }

    #[test]
    fn playback_uses_stretched_audio_with_scaled_frames() {
        let mut clip = audio(48_000, 0.0, None);
        let TimelineContent::Audio(audio_clip) = &mut clip.content else {
            panic!()
        };
        audio_clip.clip.params.source_start = 4_800;
        audio_clip.warp = Some(120.0);
        assert_eq!(audio_clip.playback().params.source_start, 4_800);
        let stretched = Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; 96_000]]));
        audio_clip.stretched = Some(Stretched {
            tempo: 60.0,
            source: ClipSource::Memory(stretched),
        });
        let played = audio_clip.playback();
        assert_eq!(played.params.source_start, 9_600);
        assert_eq!(played.params.source_end, 96_000);
        assert_eq!(played.source.frames(), 96_000);
    }
}

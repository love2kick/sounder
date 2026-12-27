//! The clips on the timeline (the Arrangement view) and their edits.
//!
//! A track has a list of timeline clips. Each clip has a start in ticks and a
//! length in ticks. The length of an audio clip that is not looped comes from
//! its content: frames at the clip sample rate, converted with the project
//! tempo, or with the original tempo of the file if warp is on.
//!
//! The edits (move, trim, split) keep the content in place on the timeline:
//! a trim of the start moves the content start by the same amount.

use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sounder_core::time::{TICKS_PER_QUARTER, TempoTimeline};
use sounder_core::warp::{WarpMarker, WarpMode, inverse, piecewise};

use crate::automation::AutomationLane;
use crate::clip::{ClipModel, ClipParams, ClipSource};
use crate::midi::MidiArrangementClip;

/// The shortest clip on the timeline in ticks (a 1/64 note).
pub const MIN_CLIP_TICKS: f64 = 60.0;

/// The highest bar number and the longest range in bars that a command can
/// give (loops, exports, clips). 10000 bars of 4/4 at 120 BPM are 5.5 hours.
pub const MAX_BARS: u64 = 10_000;

/// The original tempo that warp takes, in BPM.
pub const WARP_TEMPO_RANGE: std::ops::RangeInclusive<f64> = 20.0..=999.0;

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

/// The project tempo over a clip: the tempo at the clip start and the tempo
/// changes inside the clip. A warped clip renders for it, so the clip
/// follows each tempo change of the tempo map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipTempo {
    /// The tempo at the clip start in BPM.
    pub start: f64,
    /// The changes inside the clip: the ticks from the clip start (above 0,
    /// increasing) and the new tempo in BPM.
    pub changes: Vec<(f64, f64)>,
}

impl ClipTempo {
    /// A tempo without changes.
    pub fn constant(tempo: f64) -> Self {
        Self {
            start: tempo,
            changes: Vec::new(),
        }
    }

    /// The tempo of `timeline` over a clip from `start` for `length` ticks.
    pub fn of(timeline: &TempoTimeline, start: f64, length: f64) -> Self {
        Self {
            start: timeline.tempo_at(start),
            changes: timeline
                .changes()
                .iter()
                .filter(|c| c.tick > start && c.tick < start + length)
                .map(|c| (c.tick - start, c.state.tempo))
                .collect(),
        }
    }

    /// Give the frames at `sample_rate` Hz from the clip start to `tick` ticks after it.
    pub fn frames(&self, sample_rate: u32, tick: f64) -> f64 {
        let (mut frames, mut from, mut tempo) = (0.0, 0.0, self.start);
        for &(at, next) in self.changes.iter().take_while(|c| c.0 < tick) {
            frames += (at - from) * frames_per_tick(sample_rate, tempo);
            (from, tempo) = (at, next);
        }
        frames + (tick - from) * frames_per_tick(sample_rate, tempo)
    }

    /// The tempo at the end of the clip in BPM.
    fn end(&self) -> f64 {
        self.changes.last().map_or(self.start, |c| c.1)
    }

    /// The tempo at `tick` ticks from the clip start in BPM.
    fn at(&self, tick: f64) -> f64 {
        self.changes
            .iter()
            .take_while(|c| c.0 <= tick)
            .last()
            .map_or(self.start, |c| c.1)
    }

    /// Give a key of the tempo values.
    pub fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.start.to_bits().hash(&mut hasher);
        for (tick, tempo) in &self.changes {
            (tick.to_bits(), tempo.to_bits()).hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// Tell if the tempo map `map` has a change after `start` and before `end` (ticks).
fn changes_between(map: &TempoTimeline, start: f64, end: f64) -> bool {
    let next = map.changes().partition_point(|c| c.tick <= start);
    map.changes().get(next).is_some_and(|c| c.tick < end)
}

/// Audio that the warp render made for one project tempo.
#[derive(Debug, Clone)]
pub struct Stretched {
    /// The project tempo of the render.
    pub tempo: ClipTempo,
    /// The warp settings of the render: see [`AudioTimelineClip::render_key`].
    pub key: u64,
    /// The rendered audio. Its sample rate is the sample rate of the clip.
    pub source: ClipSource,
}

/// The input of a warp render: the map from output frames to source frames.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    /// `(output frame, source frame)` pairs, both increasing.
    pub points: Vec<(f64, f64)>,
    /// The source frames for each output frame after the last point.
    pub end_slope: f64,
    /// The length of the output in frames: the full source.
    pub frames: usize,
}

/// An audio clip on the timeline.
#[derive(Debug, Clone)]
pub struct AudioTimelineClip {
    /// The source and the settings. The frame values are frames of the
    /// original source, also when warp is on.
    pub clip: ClipModel,
    /// The original tempo of the audio in BPM if warp is on, or `None`.
    ///
    /// With warp, the clip follows the project tempo: the warp render makes
    /// [`AudioTimelineClip::stretched`] for the current tempo.
    pub warp: Option<f64>,
    /// The algorithm of the warp render.
    pub warp_mode: WarpMode,
    /// The warp markers, sorted, with frames and ticks that increase. They
    /// apply only when warp is on. The first source frame is always at tick 0.
    pub markers: Vec<WarpMarker>,
    /// The pitch change in semitones. A value other than 0 needs a render
    /// also without warp.
    pub transpose: f32,
    /// The rendered audio, or `None` while it is not ready.
    pub stretched: Option<Stretched>,
}

impl From<ClipModel> for AudioTimelineClip {
    fn from(clip: ClipModel) -> Self {
        Self::new(clip)
    }
}

impl AudioTimelineClip {
    /// Take the source `clip` of a reload at another sample rate. `ratio` is
    /// the new rate over the old rate and `frames` the new length. The
    /// settings and the warp markers keep their place in the audio (D76), and
    /// the render is made again.
    pub fn reload_at_rate(&mut self, clip: ClipModel, ratio: f64, frames: u64) {
        self.clip = ClipModel {
            params: self.clip.params.rescaled(ratio, frames),
            ..clip
        };
        for marker in &mut self.markers {
            // The cast is exact for the frames of a file.
            marker.frame = ((marker.frame as f64 * ratio).round() as u64).min(frames);
        }
        self.stretched = None;
    }

    /// Make a clip without warp.
    pub fn new(clip: ClipModel) -> Self {
        Self {
            clip,
            warp: None,
            warp_mode: WarpMode::default(),
            markers: Vec::new(),
            transpose: 0.0,
            stretched: None,
        }
    }

    /// The anchors of the warp map: `(source frame, tick)` with `(0, 0)` first.
    fn anchors(&self) -> Vec<(f64, f64)> {
        std::iter::once((0.0, 0.0))
            .chain(
                self.markers
                    .iter()
                    .filter(|m| m.frame > 0)
                    .map(|m| (m.frame as f64, m.tick)),
            )
            .collect()
    }

    /// Give the ticks from the first source frame to the source frame `frame`
    /// at the project tempo `tempo`.
    pub fn tick_of(&self, frame: f64, tempo: f64) -> f64 {
        match self.warp {
            Some(bpm) => {
                let slope = 1.0 / frames_per_tick(self.clip.sample_rate, bpm);
                piecewise(&self.anchors(), slope, frame)
            }
            None => frame / frames_per_tick(self.clip.sample_rate, tempo),
        }
    }

    /// Give the source frame at `tick` ticks from the first source frame: the
    /// inverse of [`AudioTimelineClip::tick_of`].
    pub fn frame_of(&self, tick: f64, tempo: f64) -> f64 {
        match self.warp {
            Some(bpm) => {
                let slope = frames_per_tick(self.clip.sample_rate, bpm);
                piecewise(&inverse(&self.anchors()), slope, tick)
            }
            None => tick * frames_per_tick(self.clip.sample_rate, tempo),
        }
    }

    /// Give the length in ticks of the content from `source_start` to
    /// `source_end` at the project tempo `tempo`. A warped clip uses its warp
    /// map and does not depend on `tempo`.
    pub fn content_ticks(&self, tempo: f64) -> f64 {
        let p = &self.clip.params;
        self.tick_of(p.source_end as f64, tempo) - self.tick_of(p.source_start as f64, tempo)
    }

    /// Give the tempo in BPM of the audio that [`AudioTimelineClip::playback`]
    /// gives for a warped clip: the tempo of the render, or the original
    /// tempo while no render fits. Gives `None` without warp and for a render
    /// of a tempo map with changes inside the clip.
    pub fn playback_tempo(&self) -> Option<f64> {
        let warp = self.warp?;
        match self
            .stretched
            .as_ref()
            .filter(|s| s.key == self.render_key_for(&s.tempo))
        {
            Some(stretched) => stretched
                .tempo
                .changes
                .is_empty()
                .then_some(stretched.tempo.start),
            None => Some(warp),
        }
    }

    /// Give one line for people about the warp of the clip: "Warp 120.0 BPM,
    /// Beats" or "No warp: plays at its own speed".
    pub fn warp_text(&self) -> String {
        match self.warp {
            Some(bpm) => format!("Warp {bpm:.1} BPM, {}", self.warp_mode.name()),
            None => "No warp: plays at its own speed".to_owned(),
        }
    }

    /// Tell if the clip plays rendered audio: with warp or with a transpose.
    pub fn needs_render(&self) -> bool {
        self.warp.is_some() || self.transpose != 0.0
    }

    /// Give a key of the settings that change the render: warp tempo, mode,
    /// markers and transpose.
    pub fn render_key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.warp.map(f64::to_bits).hash(&mut hasher);
        self.warp_mode.hash(&mut hasher);
        for marker in &self.markers {
            (marker.frame, marker.tick.to_bits()).hash(&mut hasher);
        }
        self.transpose.to_bits().hash(&mut hasher);
        hasher.finish()
    }

    /// Give the render key for the project tempo `tempo`: [`AudioTimelineClip::render_key`],
    /// plus the loop settings when the render repeats the loop content
    /// (see [`AudioTimelineClip::unrolls`]).
    pub fn render_key_for(&self, tempo: &ClipTempo) -> u64 {
        let key = self.render_key();
        if !self.unrolls(tempo) {
            return key;
        }
        let p = &self.clip.params;
        let mut hasher = DefaultHasher::new();
        (key, p.source_start, p.source_end, p.loop_offset).hash(&mut hasher);
        p.loop_length.to_bits().hash(&mut hasher);
        hasher.finish()
    }

    /// Tell if a render for `tempo` holds all loop passes one after the other:
    /// a looped warped clip with a tempo change inside it. Each pass then has
    /// the tempo of its own place. A clip that plays backwards keeps one pass.
    pub fn unrolls(&self, tempo: &ClipTempo) -> bool {
        let p = &self.clip.params;
        self.warp.is_some() && p.looped && !p.reverse && !tempo.changes.is_empty()
    }

    /// Tell if the rendered audio fits the settings and the project tempo `tempo`.
    pub fn is_rendered(&self, tempo: &ClipTempo) -> bool {
        self.stretched.as_ref().is_some_and(|s| {
            s.key == self.render_key_for(tempo) && (self.warp.is_none() || s.tempo == *tempo)
        })
    }

    /// Give the tempo of `timeline` over this clip when it starts at `start` ticks.
    ///
    /// A looped clip covers its loop length, other clips the full source.
    pub fn clip_tempo(&self, timeline: &TempoTimeline, start: f64) -> ClipTempo {
        if self.warp.is_none() {
            return ClipTempo::constant(timeline.tempo_at(start));
        }
        let length = if self.clip.params.looped {
            self.clip.params.loop_length
        } else {
            self.tick_of(self.clip.source.frames() as f64, timeline.tempo_at(start))
        };
        ClipTempo::of(timeline, start, length)
    }

    /// Give one render plan for each loop pass of an unrolled render (see
    /// [`AudioTimelineClip::unrolls`]). The output frames of each plan start at 0.
    pub fn pass_plans(&self, tempo: &ClipTempo) -> Vec<RenderPlan> {
        let (Some(bpm), true) = (self.warp, self.unrolls(tempo)) else {
            return Vec::new();
        };
        let p = &self.clip.params;
        let rate = self.clip.sample_rate;
        let content_start = self.tick_of(p.source_start as f64, bpm);
        let content = self.tick_of(p.source_end as f64, bpm) - content_start;
        if content <= 1.0 {
            return Vec::new();
        }
        let anchors: Vec<f64> = self.anchors().into_iter().map(|(_, tick)| tick).collect();
        let mut plans = Vec::new();
        let mut clip_tick = 0.0;
        let mut offset =
            (self.tick_of((p.source_start + p.loop_offset) as f64, bpm) - content_start) % content;
        while clip_tick < p.loop_length - 1e-6 {
            let length = (content - offset).min(p.loop_length - clip_tick);
            let first = content_start + offset;
            let out_start = tempo.frames(rate, clip_tick).round();
            // The content ticks of the pass: its ends, the warp anchors and the tempo changes.
            let mut ticks: Vec<f64> = anchors
                .iter()
                .copied()
                .filter(|&tick| tick > first && tick < first + length)
                .chain(
                    tempo
                        .changes
                        .iter()
                        .filter(|c| c.0 > clip_tick && c.0 < clip_tick + length)
                        .map(|c| first + c.0 - clip_tick),
                )
                .chain([first, first + length])
                .collect();
            ticks.sort_by(f64::total_cmp);
            ticks.dedup_by(|b, a| (*a - *b).abs() < 1e-9);
            let points = ticks
                .iter()
                .map(|&tick| {
                    let out = tempo.frames(rate, clip_tick + tick - first) - out_start;
                    (out, self.frame_of(tick, bpm))
                })
                .collect();
            let end = clip_tick + length;
            plans.push(RenderPlan {
                points,
                end_slope: frames_per_tick(rate, bpm) / frames_per_tick(rate, tempo.at(end)),
                frames: (tempo.frames(rate, end).round() - out_start).max(0.0) as usize,
            });
            clip_tick = end;
            offset = 0.0;
        }
        plans
    }

    /// Give the plan of a render for the project tempo `tempo` over the clip.
    pub fn render_plan(&self, tempo: &ClipTempo) -> RenderPlan {
        let rate = self.clip.sample_rate;
        let total = self.clip.source.frames() as f64;
        let (points, end_slope) =
            match self.warp {
                Some(bpm) => {
                    // The anchors and each tempo change are points of the map.
                    let mut points: Vec<(f64, f64)> =
                        self.anchors()
                            .into_iter()
                            .map(|(frame, tick)| (tempo.frames(rate, tick), frame))
                            .chain(tempo.changes.iter().map(|&(tick, _)| {
                                (tempo.frames(rate, tick), self.frame_of(tick, bpm))
                            }))
                            .collect();
                    points.sort_by(|a, b| a.0.total_cmp(&b.0));
                    points.dedup_by(|b, a| (a.0 - b.0).abs() < 1e-9);
                    let end_slope = frames_per_tick(rate, bpm) / frames_per_tick(rate, tempo.end());
                    (points, end_slope)
                }
                None => (vec![(0.0, 0.0)], 1.0),
            };
        let frames = tempo
            .frames(rate, self.tick_of(total, tempo.start))
            .round()
            .max(0.0) as usize;
        let frames = if self.warp.is_some() {
            frames
        } else {
            total as usize
        };
        RenderPlan {
            points,
            end_slope,
            frames,
        }
    }

    /// Give the clip that the engine plays: the rendered audio if it fits the
    /// settings, or else the original audio.
    ///
    /// The frame values of the settings change to the rendered audio. A
    /// render for an older tempo still plays until the new one is ready.
    pub fn playback(&self) -> ClipModel {
        let Some(stretched) = self
            .stretched
            .as_ref()
            .filter(|s| self.needs_render() && s.key == self.render_key_for(&s.tempo))
        else {
            return self.clip.clone();
        };
        let tempo = &stretched.tempo;
        if self.unrolls(tempo) {
            // The render holds all passes: it plays one time from its start.
            let frames = stretched.source.frames();
            let params = ClipParams {
                source_start: 0,
                source_end: frames,
                looped: false,
                loop_offset: 0,
                seam_fade: 0,
                ..self.clip.params
            };
            return ClipModel {
                source: stretched.source.clone(),
                sample_rate: self.clip.sample_rate,
                params: params.clamped(frames),
            };
        }
        let rate = self.clip.sample_rate;
        let scale = |frames: u64| {
            if self.warp.is_some() {
                tempo
                    .frames(rate, self.tick_of(frames as f64, tempo.start))
                    .round() as u64
            } else {
                frames
            }
        };
        let params = scaled_params(self.clip.params, scale).clamped(stretched.source.frames());
        ClipModel {
            source: stretched.source.clone(),
            sample_rate: self.clip.sample_rate,
            params,
        }
    }
}

/// Give the settings with the content frame values changed by `scale`.
fn scaled_params(mut params: ClipParams, scale: impl Fn(u64) -> u64) -> ClipParams {
    let start = params.source_start;
    params.source_start = scale(start);
    params.source_end = scale(params.source_end);
    params.loop_offset = scale(start + params.loop_offset) - params.source_start;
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
    /// The color index of the clip, or `None` for the color of the track.
    pub color: Option<u8>,
    /// The clip envelopes. The point positions are ticks from the clip
    /// start. While the clip plays, they replace the arrangement automation
    /// of the same parameters.
    pub envelopes: Vec<AutomationLane>,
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
                    audio.tick_of(params.source_end as f64, tempo)
                        - audio.tick_of(params.source_start as f64, tempo)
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
        let old_start = self.start();
        self.trim_start_content(new_start, tempo);
        // The clip envelopes keep their place on the timeline: the points
        // move by the change of the start.
        let moved = self.start() - old_start;
        for lane in &mut self.envelopes {
            if moved > 0.0 {
                lane.envelope.delete_time(0.0, moved);
            } else if moved < 0.0 {
                lane.envelope.insert_time(0.0, -moved);
            }
        }
    }

    /// Move the content and the start for [`Self::trim_start`].
    fn trim_start_content(&mut self, new_start: f64, tempo: f64) {
        let end = self.end(tempo);
        let new_start = new_start.max(0.0).min(end - MIN_CLIP_TICKS);
        let delta = new_start - self.start();
        match &mut self.content {
            TimelineContent::Audio(audio) => {
                let params = audio.clip.params;
                let first = params.source_start as f64;
                let first_tick = audio.tick_of(first, tempo);
                let new_params = if params.looped {
                    let content = params.content_frames().max(1);
                    let content_ticks = audio.tick_of(params.source_end as f64, tempo) - first_tick;
                    let offset_ticks =
                        audio.tick_of(first + params.loop_offset as f64, tempo) - first_tick;
                    let ticks = (offset_ticks + delta).rem_euclid(content_ticks.max(f64::EPSILON));
                    let frame = audio.frame_of(first_tick + ticks, tempo) - first;
                    ClipParams {
                        loop_offset: (frame.round().max(0.0) as u64) % content,
                        loop_length: params.loop_length - delta,
                        start: new_start,
                        ..params
                    }
                } else if params.reverse {
                    // The clip plays from the source end back.
                    let last_tick = audio.tick_of(params.source_end as f64, tempo);
                    let frame = audio.frame_of(last_tick - delta, tempo).round().clamp(
                        params.source_start as f64 + 1.0,
                        audio.clip.source.frames() as f64,
                    );
                    ClipParams {
                        source_end: frame as u64,
                        start: params.start + last_tick - audio.tick_of(frame, tempo),
                        ..params
                    }
                } else {
                    let frame = audio
                        .frame_of(first_tick + delta, tempo)
                        .round()
                        .clamp(0.0, params.source_end.saturating_sub(1) as f64);
                    let moved = audio.tick_of(frame, tempo) - first_tick;
                    ClipParams {
                        source_start: frame as u64,
                        start: params.start + moved,
                        ..params
                    }
                };
                audio.clip.params = new_params;
            }
            TimelineContent::Midi(midi) => {
                let content = midi.clip.length();
                if midi.clip.looped {
                    // An offset after the content end goes into the loop range:
                    // both play the same notes from there.
                    let offset = midi.offset + delta;
                    midi.offset = if offset < 0.0 {
                        offset.rem_euclid(content)
                    } else {
                        midi.clip.loop_position(offset).1
                    };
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
    /// The clip stays at least [`MIN_CLIP_TICKS`] long. An audio clip that is not
    /// looped cannot end after its file. A MIDI clip that is not looped gets empty
    /// room after its content (see [`MidiArrangementClip::trim_length`]).
    pub fn trim_end(&mut self, new_end: f64, tempo: f64) {
        let length = (new_end - self.start()).max(MIN_CLIP_TICKS);
        match &mut self.content {
            TimelineContent::Audio(audio) => {
                let frames = audio.clip.source.frames();
                let params = audio.clip.params;
                if params.looped {
                    audio.clip.params.loop_length = length;
                } else if params.reverse {
                    let last_tick = audio.tick_of(params.source_end as f64, tempo);
                    let start = audio.frame_of(last_tick - length, tempo).round().max(0.0) as u64;
                    audio.clip.params.source_start = start.min(params.source_end.saturating_sub(1));
                } else {
                    let first_tick = audio.tick_of(params.source_start as f64, tempo);
                    let end = audio.frame_of(first_tick + length, tempo).round() as u64;
                    audio.clip.params.source_end = end.max(params.source_start + 1).min(frames);
                }
            }
            TimelineContent::Midi(midi) => midi.trim_length(length),
        }
    }

    /// Give the constant tempo that plays as many frames from the clip start to
    /// `tick` as the tempo map `map`: the content position of a clip without
    /// warp depends on all tempo changes since its start.
    pub fn mean_tempo(&self, map: &TempoTimeline, tick: f64) -> f64 {
        let start = self.start();
        if !changes_between(map, start, tick) {
            return map.tempo_at(start);
        }
        let samples = map.ticks_to_samples(tick) - map.ticks_to_samples(start);
        (tick - start) * map.sample_rate() * 60.0 / (samples * f64::from(TICKS_PER_QUARTER))
    }

    /// Give the clip end in ticks on the tempo map `map`.
    pub fn end_on(&self, map: &TempoTimeline) -> f64 {
        match &self.content {
            TimelineContent::Audio(audio) if audio.warp.is_none() && !audio.clip.params.looped => {
                let seconds = audio.clip.params.content_frames() as f64
                    / f64::from(audio.clip.sample_rate.max(1));
                let end = self.end(map.tempo_at(self.start()));
                if !changes_between(map, self.start(), end) {
                    return end;
                }
                let start = map.ticks_to_samples(self.start());
                map.samples_to_ticks(start + seconds * map.sample_rate())
            }
            _ => self.end(map.start().tempo),
        }
    }

    /// Split the clip at `at` ticks. Give the left and the right part.
    ///
    /// The left part keeps the clip ID. The caller gives the right part a new
    /// ID. Gives `None` if a part would be shorter than [`MIN_CLIP_TICKS`].
    pub fn split(&self, at: f64, map: &TempoTimeline) -> Option<(TimelineClip, TimelineClip)> {
        let left = self.part(self.start(), at, map)?;
        let right = self.part(at, self.end_on(map), map)?;
        Some((left, right))
    }

    /// Give the part of the clip from `start` to `end` ticks, with the same ID.
    ///
    /// A new edge gets at most the short default fade: the long fade of the
    /// clip belongs to its own edge. A clip that sticks out by less than one
    /// tick is not cut. Gives `None` if a cut part is shorter than
    /// [`MIN_CLIP_TICKS`]: a trim cannot make a shorter clip, so the part would
    /// grow out of the range.
    pub fn part(&self, start: f64, end: f64, map: &TempoTimeline) -> Option<TimelineClip> {
        let clip_end = self.end_on(map);
        let (cut_start, cut_end) = (start > self.start() + 1.0, end < clip_end - 1.0);
        if !(cut_start || cut_end) {
            return Some(self.clone());
        }
        if end.min(clip_end) - start.max(self.start()) < MIN_CLIP_TICKS {
            return None;
        }
        let mut part = self.clone();
        if cut_end {
            part.trim_end(end, self.mean_tempo(map, end));
        }
        if cut_start {
            part.trim_start(start, self.mean_tempo(map, start));
        }
        if let TimelineContent::Audio(audio) = &mut part.content {
            let fade = ClipParams::default_fade(audio.clip.sample_rate as f32);
            let params = &mut audio.clip.params;
            if cut_start {
                params.fade_in = params.fade_in.min(fade);
            }
            if cut_end {
                params.fade_out = params.fade_out.min(fade);
            }
        }
        Some(part)
    }

    /// Stretch the clip to `factor` times its length. The start stays.
    ///
    /// A MIDI clip stretches its notes, its controller values and its loop, a
    /// warped audio clip its original tempo and its warp markers. An audio clip
    /// without warp gets warp with the tempo that it plays at now (`map`), so
    /// a factor of 1 changes nothing that a person hears. The clip envelopes
    /// stretch with the content.
    ///
    /// # Errors
    ///
    /// Gives a message if the factor is not valid, the clip gets shorter than
    /// [`MIN_CLIP_TICKS`], or its original tempo leaves [`WARP_TEMPO_RANGE`].
    /// Then the clip does not change.
    pub fn stretch(&mut self, factor: f64, map: &TempoTimeline) -> Result<(), String> {
        if !(factor.is_finite() && factor > 0.0) {
            return Err("The stretch factor must be a number above 0.".into());
        }
        let end = self.end_on(map);
        if (end - self.start()) * factor < MIN_CLIP_TICKS {
            return Err("The clip would be shorter than a 1/64 note.".into());
        }
        let bar = f64::from(4 * TICKS_PER_QUARTER);
        if self.start() + (end - self.start()) * factor > MAX_BARS as f64 * bar {
            return Err(format!("The clip would end after bar {MAX_BARS}."));
        }
        let tempo = self.mean_tempo(map, end);
        match &mut self.content {
            TimelineContent::Audio(audio) => {
                let bpm = audio.warp.unwrap_or(tempo) * factor;
                if !WARP_TEMPO_RANGE.contains(&bpm) {
                    return Err(format!(
                        "The stretch gives an original tempo of {bpm:.1} BPM. It must be 20 to \
                         999 BPM: stretch the clip less."
                    ));
                }
                if audio.warp.is_none() {
                    // Old markers of a time with warp on are not heard now.
                    audio.markers.clear();
                }
                audio.warp = Some(bpm);
                for marker in &mut audio.markers {
                    marker.tick *= factor;
                }
                audio.clip.params.loop_length *= factor;
            }
            TimelineContent::Midi(midi) => {
                midi.clip = std::sync::Arc::new(midi.clip.stretched(factor));
                midi.length *= factor;
                midi.offset *= factor;
            }
        }
        for lane in &mut self.envelopes {
            lane.envelope.stretch(factor);
        }
        Ok(())
    }
}

#[cfg(test)]
mod reload_tests {
    use super::*;
    use sounder_core::warp::WarpMarker;

    #[test]
    fn a_reload_at_another_rate_moves_the_warp_markers() {
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
        let clip = ClipModel {
            source: crate::ClipSource::Memory(std::sync::Arc::new(buffer)),
            sample_rate: 48_000,
            params: crate::ClipParams::full(96_000, 0.0, 48_000.0),
        };
        let mut audio = AudioTimelineClip::new(clip.clone());
        audio.markers.push(WarpMarker {
            frame: 48_000,
            tick: 960.0,
        });
        let reloaded = ClipModel {
            sample_rate: 44_100,
            ..clip
        };
        audio.reload_at_rate(reloaded, 44_100.0 / 48_000.0, 88_200);
        assert_eq!(audio.markers[0].frame, 44_100);
        assert_eq!(audio.markers[0].tick, 960.0);
    }
}

#[cfg(test)]
mod tests;

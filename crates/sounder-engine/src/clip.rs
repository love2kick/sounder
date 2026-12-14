//! Audio clips and the clip player.
//!
//! A clip is a part of an audio source at a position on the timeline. The
//! clip content plays at its original speed: the content does not follow the
//! tempo (warp comes later).
//!
//! The player has two voices. When the transport position jumps (locate, loop
//! wrap, play after stop), the old voice fades out and a new voice fades in at
//! the new position. Thus a jump has no click. When the transport stops, the
//! voice fades out and continues to read the content during the fade.

use std::fmt;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache, StreamHint};
use sounder_dsp::SmoothedValue;

/// The length of the fade for a jump or a stop, in seconds.
const DECLICK_SECONDS: f32 = 0.004;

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

    /// Give the left and right sample of a frame. A frame that is not in the stream cache is silent.
    fn read(&self, frame: u64, slot_hint: &mut usize) -> (f32, f32) {
        match self {
            Self::Memory(buffer) => buffer.stereo_frame(frame as usize),
            Self::Stream(cache) => cache.read_stereo(frame, slot_hint).unwrap_or((0.0, 0.0)),
        }
    }

    fn set_hint(&self, hint: StreamHint, frame: Option<u64>) {
        if let Self::Stream(cache) = self {
            cache.set_hint(hint, frame);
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// The clip gain as a linear gain.
    pub gain: f32,
    /// The fade at the clip start in frames.
    pub fade_in: u32,
    /// The fade at the clip end in frames.
    pub fade_out: u32,
}

impl ClipParams {
    /// Make settings that play the full source one time from `start` ticks.
    ///
    /// The clip has the default fades for `sample_rate` Hz.
    pub fn full(source_frames: u64, start: f64, sample_rate: f32) -> Self {
        let fade = (DEFAULT_FADE_SECONDS * sample_rate).round() as u32;
        Self {
            start,
            source_start: 0,
            source_end: source_frames,
            looped: false,
            loop_length: 0.0,
            gain: 1.0,
            fade_in: fade,
            fade_out: fade,
        }
    }

    /// Give the settings with the content range inside `0..source_frames`.
    fn clamped(mut self, source_frames: u64) -> Self {
        self.source_end = self.source_end.min(source_frames);
        self.source_start = self.source_start.min(self.source_end);
        self.loop_length = self.loop_length.max(0.0);
        self
    }

    /// The content length in frames.
    fn content_frames(&self) -> u64 {
        self.source_end - self.source_start
    }
}

/// The transport state at one sample, for the clip players.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportFrame {
    /// Tells if the transport plays.
    pub playing: bool,
    /// The position in ticks.
    pub position: f64,
    /// The anchor generation. See [`crate::Transport::generation`].
    pub generation: u64,
    /// The number of samples in one tick.
    pub samples_per_tick: f64,
    /// The loop start in ticks if the loop is on.
    pub loop_start: Option<f64>,
}

/// One read position with its own fade.
#[derive(Debug, Clone, Copy)]
struct Voice {
    /// The frame from the clip start. A negative frame is before the clip.
    frame: i64,
    envelope: SmoothedValue,
}

impl Voice {
    fn silent(ramp: u32) -> Self {
        Self {
            frame: 0,
            envelope: SmoothedValue::new(0.0, ramp),
        }
    }

    fn is_active(&self) -> bool {
        self.envelope.current() > 0.0 || self.envelope.target() > 0.0
    }
}

/// Plays one clip in time with the transport.
pub struct ClipPlayer {
    source: ClipSource,
    params: ClipParams,
    current: Voice,
    fading: Voice,
    /// The transport generation of the last sync, or `None` to force a sync.
    generation: Option<u64>,
    playing: bool,
    slot_hint: usize,
    /// The last chunk that the play hint points to.
    hinted_chunk: Option<u64>,
    declick: u32,
}

impl ClipPlayer {
    /// Make a player for `source` with the settings `params`.
    pub fn new(source: ClipSource, params: ClipParams, sample_rate: f32) -> Self {
        let declick = SmoothedValue::ramp_samples_for(DECLICK_SECONDS, sample_rate);
        let mut player = Self {
            source,
            params,
            current: Voice::silent(declick),
            fading: Voice::silent(declick),
            generation: None,
            playing: false,
            slot_hint: 0,
            hinted_chunk: None,
            declick,
        };
        player.set_params(params);
        player
    }

    /// The audio source.
    pub fn source(&self) -> &ClipSource {
        &self.source
    }

    /// The clip settings.
    pub fn params(&self) -> &ClipParams {
        &self.params
    }

    /// Change the clip settings. The player syncs to the transport again at the next sample.
    pub fn set_params(&mut self, params: ClipParams) {
        self.params = params.clamped(self.source.frames());
        self.source
            .set_hint(StreamHint::Start, Some(self.params.source_start));
        self.generation = None;
    }

    /// Give the left and right sample for the current transport sample.
    pub fn next_frame(&mut self, transport: &TransportFrame) -> (f32, f32) {
        if self.generation != Some(transport.generation) || self.playing != transport.playing {
            self.sync(transport);
        }

        let Self {
            source,
            params,
            current,
            fading,
            slot_hint,
            ..
        } = self;
        let mut out = (0.0, 0.0);
        for voice in [current, fading] {
            if !voice.is_active() {
                continue;
            }
            let level = voice.envelope.next_value();
            let (left, right) = sample_at(
                source,
                params,
                slot_hint,
                voice.frame,
                transport.samples_per_tick,
            );
            out.0 += left * level;
            out.1 += right * level;
            voice.frame += 1;
        }

        if transport.playing {
            self.update_play_hint(transport.samples_per_tick);
        }
        out
    }

    /// Follow a jump, a start or a stop of the transport.
    fn sync(&mut self, transport: &TransportFrame) {
        self.generation = Some(transport.generation);
        let target = self.frame_at(transport.position, transport.samples_per_tick);
        self.set_stream_hints(target, transport);

        if !transport.playing {
            // Fade out. The voice continues to read the content during the fade.
            self.current.envelope.set_target(0.0);
            self.playing = false;
            return;
        }

        let continuous =
            self.playing && self.current.is_active() && (self.current.frame - target).abs() <= 1;
        self.playing = true;
        if continuous {
            return;
        }
        if self.current.is_active() {
            self.fading = self.current;
            self.fading.envelope.set_target(0.0);
        }
        self.current = Voice::silent(self.declick);
        self.current.frame = target;
        self.current.envelope.set_target(1.0);
    }

    /// Give the frame from the clip start at the tick `position`.
    fn frame_at(&self, position: f64, samples_per_tick: f64) -> i64 {
        ((position - self.params.start) * samples_per_tick).round() as i64
    }

    /// Tell the disk thread the chunks that the next play and the loop wrap need.
    fn set_stream_hints(&mut self, target: i64, transport: &TransportFrame) {
        if !matches!(self.source, ClipSource::Stream(_)) {
            return;
        }
        let spt = transport.samples_per_tick;
        let play = if target < 0 {
            Some(self.params.source_start)
        } else {
            source_frame(&self.params, target as u64, spt)
        };
        self.source.set_hint(StreamHint::Play, play);
        self.hinted_chunk = play.map(|frame| frame / STREAM_CHUNK_FRAMES as u64);

        let loop_frame = transport.loop_start.map(|start| self.frame_at(start, spt));
        let loop_hint = loop_frame
            .filter(|frame| *frame >= 0)
            .and_then(|frame| source_frame(&self.params, frame as u64, spt));
        self.source.set_hint(StreamHint::Loop, loop_hint);
    }

    /// Move the play hint when the current voice goes into a new chunk.
    fn update_play_hint(&mut self, samples_per_tick: f64) {
        if !matches!(self.source, ClipSource::Stream(_)) || self.current.frame < 0 {
            return;
        }
        let Some(frame) = source_frame(&self.params, self.current.frame as u64, samples_per_tick)
        else {
            return;
        };
        let chunk = frame / STREAM_CHUNK_FRAMES as u64;
        if self.hinted_chunk != Some(chunk) {
            self.hinted_chunk = Some(chunk);
            self.source.set_hint(StreamHint::Play, Some(frame));
        }
    }
}

/// The clip length on the timeline in frames.
fn region_frames(params: &ClipParams, samples_per_tick: f64) -> u64 {
    if params.looped {
        (params.loop_length * samples_per_tick).round() as u64
    } else {
        params.content_frames()
    }
}

/// Give the source frame for `frame` from the clip start, or `None` after the clip end.
fn source_frame(params: &ClipParams, frame: u64, samples_per_tick: f64) -> Option<u64> {
    let content = params.content_frames();
    if content == 0 || frame >= region_frames(params, samples_per_tick) {
        return None;
    }
    let offset = if params.looped {
        frame % content
    } else {
        frame
    };
    Some(params.source_start + offset)
}

/// Give the clip output for `frame` from the clip start, with the clip fades and gain.
fn sample_at(
    source: &ClipSource,
    params: &ClipParams,
    slot_hint: &mut usize,
    frame: i64,
    samples_per_tick: f64,
) -> (f32, f32) {
    if frame < 0 {
        return (0.0, 0.0);
    }
    let frame = frame as u64;
    let Some(position) = source_frame(params, frame, samples_per_tick) else {
        return (0.0, 0.0);
    };
    let region = region_frames(params, samples_per_tick);
    let gain = params.gain * edge_gain(frame, region, params.fade_in, params.fade_out);
    let (left, right) = source.read(position, slot_hint);
    (left * gain, right * gain)
}

/// Give the fade gain at `frame` in a region of `region` frames. The first and last samples are 0.
fn edge_gain(frame: u64, region: u64, fade_in: u32, fade_out: u32) -> f32 {
    let mut gain = 1.0_f32;
    if frame < u64::from(fade_in) {
        gain = frame as f32 / fade_in as f32;
    }
    let remaining = region - frame - 1;
    if remaining < u64::from(fade_out) {
        gain = gain.min(remaining as f32 / fade_out as f32);
    }
    gain
}

#[cfg(test)]
mod tests {
    use sounder_core::time::{TempoMap, TimeSignature};

    use super::*;
    use crate::transport::{LoopRange, Transport};

    /// At 48 kHz and 120 BPM, one tick is exactly 25 samples.
    const SAMPLE_RATE: f32 = 48_000.0;

    fn transport() -> Transport {
        Transport::new(
            TempoMap::new(f64::from(SAMPLE_RATE), 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3840.0).unwrap(),
            false,
        )
    }

    fn frame_of(transport: &Transport) -> TransportFrame {
        TransportFrame {
            playing: transport.is_playing(),
            position: transport.position(),
            generation: transport.generation(),
            samples_per_tick: transport.samples_per_tick(),
            loop_start: transport.active_loop_start(),
        }
    }

    /// Run the player and the transport for `samples` samples. Give the left channel.
    fn run(player: &mut ClipPlayer, transport: &mut Transport, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|_| {
                let out = player.next_frame(&frame_of(transport));
                transport.step();
                out.0
            })
            .collect()
    }

    fn memory(samples: Vec<f32>) -> ClipSource {
        ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![samples])))
    }

    fn no_fades(params: ClipParams) -> ClipParams {
        ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..params
        }
    }

    fn max_step(samples: &[f32]) -> f32 {
        samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn plays_content_at_clip_position() {
        let params = no_fades(ClipParams::full(10_000, 960.0, SAMPLE_RATE));
        let mut player = ClipPlayer::new(memory(vec![0.5; 10_000]), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 40_000);
        // The clip starts at tick 960: sample 24000.
        assert_eq!(out[23_999], 0.0);
        assert_eq!(out[24_000], 0.5);
        assert_eq!(out[33_999], 0.5);
        assert_eq!(out[34_000], 0.0);
    }

    #[test]
    fn clip_fades_start_and_end_at_zero() {
        // The clip starts at tick 20 (sample 500): the declick ramp of the play start ends before.
        let params = ClipParams {
            fade_in: 100,
            fade_out: 100,
            ..ClipParams::full(1_000, 20.0, SAMPLE_RATE)
        };
        let mut player = ClipPlayer::new(memory(vec![1.0; 1_000]), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 2_000);
        let clip = &out[500..1_500];
        assert_eq!(clip[0], 0.0);
        assert!((clip[50] - 0.5).abs() < 1e-6);
        assert_eq!(clip[500], 1.0);
        assert_eq!(clip[999], 0.0);
    }

    #[test]
    fn looped_clip_repeats_content() {
        let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
        let params = no_fades(ClipParams {
            looped: true,
            loop_length: 40.0, // 1000 samples
            ..ClipParams::full(100, 0.0, SAMPLE_RATE)
        });
        let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 1_200);
        // Skip the declick ramp at the start of play.
        for n in 300..1_000 {
            assert_eq!(out[n], content[n % 100], "sample {n}");
        }
        assert!(out[1_000..].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn stop_fades_out_without_click() {
        let sine: Vec<f32> = (0..48_000).map(|n| (n as f32 * 0.05).sin()).collect();
        let params = ClipParams::full(48_000, 0.0, SAMPLE_RATE);
        let mut player = ClipPlayer::new(memory(sine), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let mut out = run(&mut player, &mut t, 10_000);
        t.stop();
        out.extend(run(&mut player, &mut t, 1_000));
        // The sine moves at most 0.05 for each sample.
        assert!(max_step(&out) < 0.06);
        assert!(out[10_500..].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn locate_crossfades_to_new_position() {
        let sine: Vec<f32> = (0..96_000).map(|n| (n as f32 * 0.01).sin()).collect();
        let params = ClipParams::full(96_000, 0.0, SAMPLE_RATE);
        let mut player = ClipPlayer::new(memory(sine.clone()), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let mut out = run(&mut player, &mut t, 10_000);
        t.locate(1_000.0); // sample 25000
        out.extend(run(&mut player, &mut t, 2_000));
        assert!(max_step(&out) < 0.02);
        // After the crossfade, the output is the content at the new position.
        assert_eq!(out[11_000], sine[26_000]);
    }

    #[test]
    fn new_anchor_at_same_position_has_no_crossfade() {
        let params = no_fades(ClipParams::full(48_000, 0.0, SAMPLE_RATE));
        let mut player = ClipPlayer::new(memory(vec![0.5; 48_000]), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 1_000);
        t.set_loop_enabled(true); // a new anchor at the same position
        let out = run(&mut player, &mut t, 100);
        assert!(out.iter().all(|&s| s == 0.5));
    }

    #[test]
    fn stream_source_is_silent_until_chunk_is_loaded() {
        let cache = Arc::new(StreamCache::new(1, 1_000, 2));
        let source = ClipSource::Stream(Arc::clone(&cache));
        let params = no_fades(ClipParams::full(1_000, 0.0, SAMPLE_RATE));
        let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);
        assert_eq!(cache.hint(StreamHint::Start), Some(0));

        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 500);
        assert!(out.iter().all(|&s| s == 0.0));
        assert!(cache.misses() > 0);
        assert_eq!(cache.hint(StreamHint::Play), Some(0));

        cache.write_chunk(0, 0, &[0.25; 1_000]);
        let out = run(&mut player, &mut t, 100);
        assert!(out.iter().all(|&s| s == 0.25));
    }

    #[test]
    fn loop_hint_points_to_loop_start_in_clip() {
        let cache = Arc::new(StreamCache::new(1, 48_000 * 10, 2));
        let source = ClipSource::Stream(Arc::clone(&cache));
        let params = ClipParams::full(48_000 * 10, 0.0, SAMPLE_RATE);
        let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);

        let mut t = transport();
        t.set_loop_range(LoopRange::new(3_840.0 * 4.0, 3_840.0 * 5.0).unwrap()); // 8 s
        t.set_loop_enabled(true);
        t.play();
        run(&mut player, &mut t, 1);
        assert_eq!(
            cache.hint(StreamHint::Loop),
            Some(48_000 * 8 / STREAM_CHUNK_FRAMES as u64)
        );
    }

    #[test]
    fn source_range_is_clamped() {
        let params = ClipParams {
            source_start: 50,
            source_end: 5_000,
            ..ClipParams::full(100, 0.0, SAMPLE_RATE)
        };
        let player = ClipPlayer::new(memory(vec![0.0; 100]), params, SAMPLE_RATE);
        assert_eq!(player.params().source_end, 100);
        assert_eq!(player.params().source_start, 50);
    }
}

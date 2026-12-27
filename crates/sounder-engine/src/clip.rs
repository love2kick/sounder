//! Audio clips and the clip player.
//!
//! A clip is a part of an audio source at a position on the timeline. The
//! content of a clip without warp plays at its original speed: it does not
//! follow the tempo. A warped clip plays the render of one tempo (see
//! [`ClipPlayer::set_render_tempo`]). At another tempo the player stretches
//! the render in real time until the render of the new tempo comes: the clip
//! stays on the grid and keeps its pitch.
//!
//! The real-time stretch is an overlap-add of grains (WSOLA): two grains with
//! Hann windows always overlap, each grain reads at speed 1, and the start of
//! each new grain follows the grid at the tempo ratio. A short search moves
//! the start to the place that joins best to the grain before it, so the two
//! grains do not cancel each other.
//!
//! The player has two voices. When the transport position jumps (locate, loop
//! wrap, play after stop), the old voice fades out and a new voice fades in at
//! the new position. Thus a jump has no click. When the transport stops, the
//! voice fades out and continues to read the content during the fade.

use std::sync::{Arc, LazyLock};

use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamHint};
use sounder_core::time::{TempoTimeline, samples_per_tick};
use sounder_dsp::SmoothedValue;
use sounder_model::{ClipParams, ClipSource};

mod waiting;

/// The length of the fade for a jump or a stop, in seconds.
const DECLICK_SECONDS: f32 = 0.004;

/// The length of the crossfade from the old audio of a clip to its new audio
/// (a new render), in seconds.
const HANDOVER_SECONDS: f32 = 0.02;

/// The frames of one grain of the real-time stretch: about 43 ms at 48 kHz.
const GRAIN: usize = 2048;

/// The frames between the starts of two grains: two grains always overlap.
const HOP: usize = GRAIN / 2;

/// The frames that a grain start can move from the grid to join the grain before it.
const SEARCH: usize = 400;

/// The frames that the search compares.
const COMPARE: usize = 256;

/// The step in frames of the first, coarse pass of the search.
const COARSE: usize = 4;

/// The frames of the scratch memory of the search: the reference part and
/// all places that the search compares.
const SCRATCH: usize = COMPARE + COMPARE + 2 * SEARCH + 1;

/// The fade in of the newer grain over one hop: `sin²(π n / GRAIN)`. The fade
/// out of the older grain is `1 - WINDOW[n]`, so the two gains add up to 1.
static WINDOW: LazyLock<[f32; HOP + 1]> = LazyLock::new(|| {
    std::array::from_fn(|n| {
        let x = (std::f64::consts::PI * n as f64 / GRAIN as f64).sin();
        (x * x) as f32
    })
});

/// Give the left and right sample of a frame. A frame that is not in the stream cache is silent.
fn read_source(source: &ClipSource, frame: u64, slot_hint: &mut usize) -> (f32, f32) {
    match source {
        ClipSource::Memory(buffer) => buffer.stereo_frame(frame as usize),
        ClipSource::Stream(cache) => cache.read_stereo(frame, slot_hint).unwrap_or((0.0, 0.0)),
    }
}

/// Set a stream hint. A source in memory has no hints.
fn set_source_hint(source: &ClipSource, hint: StreamHint, frame: Option<u64>) {
    if let ClipSource::Stream(cache) = source {
        cache.set_hint(hint, frame);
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
    /// The distance in ticks between `position` and the position that the
    /// listener hears now. It is the latency of the graph for the players
    /// that read ahead, else 0.
    pub read_ahead: f64,
    /// The tempo generation. See [`crate::Transport::tempo_generation`]. The
    /// tempo can change without a new generation, so a player that waits for
    /// its start finds the samples to its start again on a change.
    pub tempo_generation: u64,
}

/// One read position with its own fade.
#[derive(Debug, Clone, Copy)]
struct Voice {
    /// The frame from the clip start on the grid. A negative frame is before the clip.
    frame: i64,
    /// The part of a frame after `frame`, from 0 to 1, while the grid moves
    /// at a speed other than 1.
    frac: f64,
    envelope: SmoothedValue,
    /// The grains of the real-time stretch, or `None` for a direct read.
    stretch: Option<Stretch>,
}

/// The two grains of the real-time stretch of one voice.
#[derive(Debug, Clone, Copy)]
struct Stretch {
    /// The start frame of the grain that fades out.
    older: i64,
    /// The start frame of the grain that fades in.
    newer: i64,
    /// The frames since the start of `newer`, from 0 to [`HOP`].
    age: usize,
    /// Tells if `newer` starts on the grid at speed 1: the next hop ends the
    /// stretch and the voice reads directly again.
    landing: bool,
}

impl Voice {
    fn silent(ramp: u32) -> Self {
        Self {
            frame: 0,
            frac: 0.0,
            envelope: SmoothedValue::new(0.0, ramp),
            stretch: None,
        }
    }

    fn is_active(&self) -> bool {
        self.envelope.current() > 0.0 || self.envelope.target() > 0.0
    }
}

/// The old audio of a clip that fades out while its new audio fades in: the
/// player of a new render takes it from the player of the old render.
///
/// The source stays in the player after the fade: a drop of the last
/// reference would free memory in the audio thread.
#[derive(Clone)]
struct Handover {
    source: ClipSource,
    params: ClipParams,
    voice: Voice,
    /// The samples in one tick of the old audio without a tempo map, or `None`.
    content_samples_per_tick: Option<f64>,
    map_region: Option<u64>,
    stretches: bool,
    slot_hint: usize,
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
    /// Tells if the player fades out and ignores the transport. See [`ClipPlayer::release`].
    released: bool,
    slot_hint: usize,
    /// The last chunk that the play hint points to.
    hinted_chunk: Option<u64>,
    declick: u32,
    /// The tempo map of a timeline clip, or `None` without tempo changes.
    /// It gives the frame position after a jump.
    timeline: Option<Arc<TempoTimeline>>,
    /// The frames of a looped clip on the tempo map `timeline`, or `None`
    /// for the length at the tempo of the transport.
    map_region: Option<u64>,
    /// The samples in one tick at the tempo of the render of a warped clip,
    /// or `None` for a clip without warp.
    render_samples_per_tick: Option<f64>,
    /// Tells if the player stretches a warped clip at another tempo. A clip in
    /// the Re-Pitch mode reads faster or slower instead: its pitch follows the tempo.
    stretches: bool,
    /// The tempo generation of the last start search. See [`TransportFrame::tempo_generation`].
    tempo_generation: u64,
    sample_rate: f32,
    /// The old audio that fades out after a swap to new audio.
    handover: Option<Handover>,
    /// The ramp of the fade in of the next voice, or `None` for the declick ramp.
    next_fade_in: Option<u32>,
    /// The memory of the grain search. It is made with the player, not in the audio thread.
    scratch: Box<[f32]>,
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
            released: false,
            slot_hint: 0,
            hinted_chunk: None,
            declick,
            timeline: None,
            map_region: None,
            render_samples_per_tick: None,
            stretches: false,
            tempo_generation: 0,
            sample_rate,
            handover: None,
            next_fade_in: None,
            scratch: vec![0.0; SCRATCH].into_boxed_slice(),
        };
        player.set_params(params);
        player
    }

    /// Use the tempo map `timeline` for the frame position after a jump, or
    /// the tempo of the transport (`None`).
    pub(crate) fn set_tempo_timeline(&mut self, timeline: Option<Arc<TempoTimeline>>) {
        self.timeline = timeline;
        self.update_map_region();
    }

    /// Tell the player that its audio follows the tempo (a warped clip): the
    /// audio is a render for the constant tempo `tempo` in BPM. `None` is a
    /// clip without warp, or a render for a tempo map.
    ///
    /// At another transport tempo the player stretches the render in real
    /// time: a tempo change and the tempo nudge are heard at once, stay on the
    /// grid and keep the pitch. With `repitch` (the Re-Pitch warp mode) the
    /// player reads the render faster or slower, so the pitch follows the
    /// tempo. The render of the new tempo replaces the audio later.
    pub(crate) fn set_render_tempo(&mut self, tempo: Option<f64>, repitch: bool) {
        self.render_samples_per_tick = tempo
            .filter(|t| t.is_finite() && *t > 0.0)
            .map(|t| samples_per_tick(f64::from(self.sample_rate), t));
        self.stretches = self.render_samples_per_tick.is_some() && !repitch;
    }

    /// The samples in one tick of the content at the transport rate
    /// `samples_per_tick`: the render rate for a warped clip without a tempo map.
    pub(crate) fn content_samples_per_tick(&self, samples_per_tick: f64) -> f64 {
        match (self.render_samples_per_tick, &self.timeline) {
            (Some(render), None) => render,
            _ => samples_per_tick,
        }
    }

    /// Find the frames of a looped clip on the tempo map: the loop length can
    /// cross tempo changes.
    fn update_map_region(&mut self) {
        let p = &self.params;
        self.map_region = self.timeline.as_ref().filter(|_| p.looped).map(|map| {
            (map.ticks_to_samples(p.start + p.loop_length) - map.ticks_to_samples(p.start))
                .round()
                .max(0.0) as u64
        });
    }

    /// The audio source.
    pub fn source(&self) -> &ClipSource {
        &self.source
    }

    /// The sample rate of the output in Hz.
    pub(crate) fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// The clip settings.
    pub fn params(&self) -> &ClipParams {
        &self.params
    }

    /// Continue the play state of `old`: the voices, the fades and the sync state.
    ///
    /// A new render graph uses this, so a graph swap does not restart the clip.
    /// The state moves only if both players use the same audio data. If the
    /// settings changed, the player syncs to the transport again.
    pub(crate) fn take_state_from(&mut self, old: &ClipPlayer) {
        if self.declick != old.declick {
            return;
        }
        if !self.source.same_data(&old.source) {
            // New audio of the same clip (a new render): a crossfade from the old audio.
            self.take_handover_from(old);
            return;
        }
        self.current = old.current;
        self.fading = old.fading;
        // A second swap during the crossfade of a new render keeps the old
        // render fading out. The clone copies a reference, not the audio.
        self.handover.clone_from(&old.handover);
        self.next_fade_in = old.next_fade_in;
        self.playing = old.playing;
        self.released = old.released;
        self.slot_hint = old.slot_hint;
        self.hinted_chunk = old.hinted_chunk;
        self.generation = if self.params == old.params {
            old.generation
        } else {
            None
        };
    }

    /// Continue the full play state of `old`, with its clip settings.
    ///
    /// A session clip uses this on a graph swap: its start is the launch
    /// position, not the start in the model. Nothing moves if the audio data
    /// is different.
    pub(crate) fn take_play_state_from(&mut self, old: &ClipPlayer) {
        if self.source.same_data(&old.source) {
            // With the same settings, `take_state_from` also keeps the sync state.
            self.params = old.params;
            self.take_state_from(old);
        }
    }

    /// Continue the launch of `old`, a player of other audio data for the same
    /// clip: a new warp render of a session clip.
    ///
    /// The player takes the launch position, the loop length and the gain of
    /// `old` and syncs to the transport again, so it continues at the same
    /// place in the content.
    pub(crate) fn take_launch_from(&mut self, old: &ClipPlayer) {
        self.set_params(ClipParams {
            start: old.params.start,
            loop_length: old.params.loop_length,
            gain: old.params.gain,
            ..self.params
        });
        if old.released {
            self.release();
        } else {
            self.take_handover_from(old);
        }
    }

    /// Fade out the audio of `old` while this player fades in: the old
    /// render plays on in the new player for [`HANDOVER_SECONDS`].
    ///
    /// The audio thread calls this on a graph swap: a copy of the source is a
    /// new reference, not new memory.
    fn take_handover_from(&mut self, old: &ClipPlayer) {
        if old.released || !old.playing || !old.current.is_active() {
            return;
        }
        let ramp = SmoothedValue::ramp_samples_for(HANDOVER_SECONDS, self.sample_rate);
        let mut voice = old.current;
        voice.envelope.set_target_in(0.0, ramp);
        let content_samples_per_tick = match (old.render_samples_per_tick, &old.timeline) {
            (Some(render), None) => Some(render),
            _ => None,
        };
        self.handover = Some(Handover {
            source: old.source.clone(),
            params: old.params,
            voice,
            content_samples_per_tick,
            map_region: old.map_region,
            stretches: old.stretches,
            slot_hint: old.slot_hint,
        });
        self.next_fade_in = Some(ramp);
    }

    /// Fade from the sound of `old`, a player of the same audio whose state this player took, to
    /// the new settings of this player: a change of the repeats of a slot clip.
    pub(crate) fn fade_from(&mut self, old: &ClipPlayer) {
        self.current = Voice::silent(self.declick);
        self.take_handover_from(old);
    }

    /// Fade out now. The player reads the content during the fade and ignores
    /// the transport until the next [`ClipPlayer::set_params`].
    pub(crate) fn release(&mut self) {
        self.released = true;
        self.current.envelope.set_target(0.0);
        self.fading.envelope.set_target(0.0);
    }

    /// Tell if both voices and the old audio of a swap are silent.
    pub(crate) fn is_silent(&self) -> bool {
        !self.current.is_active()
            && !self.fading.is_active()
            && !self.handover.as_ref().is_some_and(|h| h.voice.is_active())
    }

    /// Tell if the clip played to its end and the fade of a jump is complete.
    pub(crate) fn has_ended(&self, samples_per_tick: f64) -> bool {
        let region = self.region(samples_per_tick);
        self.current.frame >= 0 && self.current.frame as u64 >= region && !self.fading.is_active()
    }

    /// Change the clip settings. The player syncs to the transport again at the next sample.
    pub fn set_params(&mut self, params: ClipParams) {
        self.params = params.clamped(self.source.frames());
        self.update_map_region();
        set_source_hint(
            &self.source,
            StreamHint::Start,
            Some(self.params.source_start),
        );
        self.generation = None;
        self.released = false;
    }

    /// Move the clip start by `shift` ticks without a jump: a player that
    /// plays continues in the transport generation `generation`.
    pub(crate) fn shift_start(&mut self, shift: f64, generation: u64) {
        self.params.start += shift;
        self.update_map_region();
        if self.generation.is_some() {
            self.generation = Some(generation);
        }
    }

    /// Give the left and right sample for the current transport sample.
    pub fn next_frame(&mut self, transport: &TransportFrame) -> (f32, f32) {
        if self.skip_silent_frame(transport) {
            return (0.0, 0.0);
        }
        self.full_frame(transport)
    }

    /// Do the full work of [`ClipPlayer::next_frame`].
    fn full_frame(&mut self, transport: &TransportFrame) -> (f32, f32) {
        let moved =
            self.generation != Some(transport.generation) || self.playing != transport.playing;
        if moved && !self.released {
            self.sync(transport);
        } else if self.tempo_generation != transport.tempo_generation
            && transport.playing
            && self.current.frame < 0
        {
            // Before the clip start, the samples to the start depend on the tempo.
            self.current.frame = self.frame_at(transport.position, transport.samples_per_tick);
        }
        self.tempo_generation = transport.tempo_generation;
        let speed = match (self.render_samples_per_tick, &self.timeline) {
            (Some(render), None) => render / transport.samples_per_tick,
            _ => 1.0,
        };
        let region = self.region(transport.samples_per_tick);

        let Self {
            source,
            params,
            current,
            fading,
            slot_hint,
            stretches,
            handover,
            scratch,
            ..
        } = self;
        let mut audio = ClipAudio {
            source,
            params,
            slot_hint,
            region,
        };
        let mut out = (0.0, 0.0);
        for voice in [current, fading] {
            let (left, right) = voice_frame(voice, &mut audio, speed, *stretches, scratch);
            out.0 += left;
            out.1 += right;
        }
        if let Some(old) = handover
            && old.voice.is_active()
        {
            let spt = transport.samples_per_tick;
            let content = old.content_samples_per_tick.unwrap_or(spt);
            let mut audio = ClipAudio {
                source: &old.source,
                params: &old.params,
                slot_hint: &mut old.slot_hint,
                region: region_frames(&old.params, content, old.map_region),
            };
            let speed = content / spt;
            let (left, right) =
                voice_frame(&mut old.voice, &mut audio, speed, old.stretches, scratch);
            out.0 += left;
            out.1 += right;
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
        match self.next_fade_in.take() {
            Some(ramp) => self.current.envelope.set_target_in(1.0, ramp),
            // A start at the clip start or before it plays the clip from its
            // first frame: the fade in of the clip is the ramp. A declick ramp
            // here softened the first hit of a frozen clip (phase 93).
            None if target <= 0 => self.current.envelope = SmoothedValue::new(1.0, self.declick),
            None => self.current.envelope.set_target(1.0),
        }
    }

    /// Give the frames of the clip region at `samples_per_tick`.
    fn region(&self, samples_per_tick: f64) -> u64 {
        region_frames(
            &self.params,
            self.content_samples_per_tick(samples_per_tick),
            self.map_region,
        )
    }

    /// Give the frame from the clip start at the tick `position`.
    fn frame_at(&self, position: f64, samples_per_tick: f64) -> i64 {
        let frames = match &self.timeline {
            Some(map) => map.ticks_to_samples(position) - map.ticks_to_samples(self.params.start),
            None => {
                (position - self.params.start) * self.content_samples_per_tick(samples_per_tick)
            }
        };
        frames.round() as i64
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
            source_frame(&self.params, target as u64, self.region(spt))
        };
        set_source_hint(&self.source, StreamHint::Play, play);
        self.hinted_chunk = play.map(|frame| frame / STREAM_CHUNK_FRAMES as u64);

        let loop_frame = transport.loop_start.map(|start| self.frame_at(start, spt));
        let loop_hint = loop_frame
            .filter(|frame| *frame >= 0)
            .and_then(|frame| source_frame(&self.params, frame as u64, self.region(spt)));
        set_source_hint(&self.source, StreamHint::Loop, loop_hint);
    }

    /// Move the play hint when the current voice goes into a new chunk.
    fn update_play_hint(&mut self, samples_per_tick: f64) {
        if !matches!(self.source, ClipSource::Stream(_)) || self.current.frame < 0 {
            return;
        }
        let Some(frame) = source_frame(
            &self.params,
            self.current.frame as u64,
            self.region(samples_per_tick),
        ) else {
            return;
        };
        let chunk = frame / STREAM_CHUNK_FRAMES as u64;
        if self.hinted_chunk != Some(chunk) {
            self.hinted_chunk = Some(chunk);
            set_source_hint(&self.source, StreamHint::Play, Some(frame));
        }
    }
}

/// The audio that a voice reads: the source, the clip settings and the clip
/// length in frames.
struct ClipAudio<'a> {
    source: &'a ClipSource,
    params: &'a ClipParams,
    slot_hint: &'a mut usize,
    region: u64,
}

impl ClipAudio<'_> {
    /// Give the clip output at `frame` from the clip start.
    fn sample(&mut self, frame: i64) -> (f32, f32) {
        sample_at(self.source, self.params, self.slot_hint, frame, self.region)
    }
}

/// Give the output of `voice` for one sample and move it on: the grid moves
/// `speed` frames. With `stretches` and a speed other than 1 the voice plays
/// grains at speed 1, else it reads the audio at the speed of the grid.
fn voice_frame(
    voice: &mut Voice,
    audio: &mut ClipAudio,
    speed: f64,
    stretches: bool,
    scratch: &mut [f32],
) -> (f32, f32) {
    if !voice.is_active() {
        return (0.0, 0.0);
    }
    let level = voice.envelope.next_value();
    let stretch = stretches && (voice.stretch.is_some() || speed != 1.0);
    let (left, right) = if stretch {
        grain_frame(voice, audio, speed, scratch)
    } else {
        voice.stretch = None;
        direct_frame(voice, audio)
    };
    advance(voice, speed);
    (left * level, right * level)
}

/// Read the audio at the grid position of `voice`, between two frames with a straight line.
fn direct_frame(voice: &Voice, audio: &mut ClipAudio) -> (f32, f32) {
    let (mut left, mut right) = audio.sample(voice.frame);
    if voice.frac > 0.0 {
        let (next_left, next_right) = audio.sample(voice.frame + 1);
        let frac = voice.frac as f32;
        left += (next_left - left) * frac;
        right += (next_right - right) * frac;
    }
    (left, right)
}

/// Move the grid position of `voice` by `speed` frames.
fn advance(voice: &mut Voice, speed: f64) {
    if speed == 1.0 && voice.frac == 0.0 {
        voice.frame += 1;
    } else {
        voice.frac += speed;
        let whole = voice.frac.floor();
        voice.frame += whole as i64;
        voice.frac -= whole;
    }
}

/// Give the sum of the two grains of the real-time stretch for one sample.
///
/// Each [`HOP`] frames the newer grain becomes the older grain, and a new
/// grain starts. Its window has the most weight one hop later: its start puts
/// that moment on the grid, then [`grain_start`] moves it to join the older
/// grain. At speed 1 the new grain starts on the grid without a search, and
/// one hop later the voice reads directly again.
fn grain_frame(
    voice: &mut Voice,
    audio: &mut ClipAudio,
    speed: f64,
    scratch: &mut [f32],
) -> (f32, f32) {
    // A start: one grain that reads on from the direct read, a hop is due.
    let mut stretch = voice.stretch.unwrap_or(Stretch {
        older: 0,
        newer: voice.frame - HOP as i64,
        age: HOP,
        landing: false,
    });
    if stretch.age == HOP {
        if stretch.landing && speed == 1.0 {
            // The newer grain is on the grid with the full weight: read directly.
            voice.frame = stretch.newer + HOP as i64;
            voice.frac = 0.0;
            voice.stretch = None;
            return direct_frame(voice, audio);
        }
        stretch.older = stretch.newer;
        stretch.age = 0;
        let grid = voice.frame as f64 + voice.frac;
        if speed == 1.0 {
            stretch.newer = grid.round() as i64;
            stretch.landing = true;
        } else {
            let target = (grid + HOP as f64 * (speed - 1.0)).round() as i64;
            stretch.newer = grain_start(audio, stretch.older + HOP as i64, target, scratch);
            stretch.landing = false;
        }
    }
    let gain = WINDOW[stretch.age];
    let (new_left, new_right) = audio.sample(stretch.newer + stretch.age as i64);
    let (old_left, old_right) = audio.sample(stretch.older + (HOP + stretch.age) as i64);
    stretch.age += 1;
    voice.stretch = Some(stretch);
    (
        new_left * gain + old_left * (1.0 - gain),
        new_right * gain + old_right * (1.0 - gain),
    )
}

/// Find the start of a new grain near `target` that joins best to the audio
/// from `natural`: the frames that the older grain reads next.
///
/// The search compares [`COMPARE`] frames (the mean of both channels) by the
/// normalized cross-correlation at each place in `target ± SEARCH`: first at
/// each [`COARSE`] frame with each second frame, then at each frame near the
/// best place. Silence gives `target`.
fn grain_start(audio: &mut ClipAudio, natural: i64, target: i64, scratch: &mut [f32]) -> i64 {
    let (reference, span) = scratch.split_at_mut(COMPARE);
    let mono = |audio: &mut ClipAudio, frame: i64| {
        let (left, right) = audio.sample(frame);
        (left + right) * 0.5
    };
    for (i, value) in reference.iter_mut().enumerate() {
        *value = mono(audio, natural + i as i64);
    }
    if reference.iter().map(|v| v * v).sum::<f32>() < 1e-9 {
        return target;
    }
    let first = target - SEARCH as i64;
    for (i, value) in span.iter_mut().enumerate() {
        *value = mono(audio, first + i as i64);
    }
    let score = |offset: usize, stride: usize| {
        let (mut dot, mut energy) = (0.0_f32, 0.0_f32);
        for i in (0..COMPARE).step_by(stride) {
            let value = span[offset + i];
            dot += reference[i] * value;
            energy += value * value;
        }
        dot / (energy + 1e-9).sqrt()
    };
    let best_of = |offsets: &mut dyn Iterator<Item = usize>, stride: usize| {
        offsets
            .map(|offset| (offset, score(offset, stride)))
            .fold((SEARCH, f32::MIN), |best, next| {
                if next.1 > best.1 { next } else { best }
            })
            .0
    };
    let coarse = best_of(&mut (0..=2 * SEARCH).step_by(COARSE), 2);
    let fine = best_of(
        &mut (coarse.saturating_sub(COARSE - 1)..=(coarse + COARSE - 1).min(2 * SEARCH)),
        1,
    );
    first + fine as i64
}

/// The clip length on the timeline in frames.
fn region_frames(params: &ClipParams, samples_per_tick: f64, map_region: Option<u64>) -> u64 {
    if params.looped {
        map_region.unwrap_or_else(|| (params.loop_length * samples_per_tick).round() as u64)
    } else {
        params.content_frames()
    }
}

/// Give the source frame for `frame` from the clip start, or `None` after the clip end.
fn source_frame(params: &ClipParams, frame: u64, region: u64) -> Option<u64> {
    let content = params.content_frames();
    if content == 0 || frame >= region {
        return None;
    }
    let offset = if params.looped {
        (frame + params.loop_offset) % content
    } else {
        frame
    };
    Some(content_frame(params, offset))
}

/// Give the source frame of the content frame `offset`: from the content start,
/// or from the content end if the clip plays backwards.
fn content_frame(params: &ClipParams, offset: u64) -> u64 {
    if params.reverse {
        params.source_end - 1 - offset
    } else {
        params.source_start + offset
    }
}

/// Give the clip output for `frame` from the clip start, with the clip fades,
/// the loop seam crossfade and the gain.
fn sample_at(
    source: &ClipSource,
    params: &ClipParams,
    slot_hint: &mut usize,
    frame: i64,
    region: u64,
) -> (f32, f32) {
    if frame < 0 {
        return (0.0, 0.0);
    }
    let frame = frame as u64;
    let Some(position) = source_frame(params, frame, region) else {
        return (0.0, 0.0);
    };
    let gain = params.gain * edge_gain(frame, region, params.fade_in, params.fade_out);
    let (left, right) = read_source(source, position, slot_hint);
    let content = params.content_frames();
    let seam = u64::from(params.seam_fade).min(content / 2);
    if !params.looped || seam == 0 {
        return (left * gain, right * gain);
    }

    // The audio that plays before the content start in play order: before
    // `source_start`, or after `source_end` if the clip plays backwards.
    // Without it the seam plays as it is: a loop of a full file is usually cut
    // to join well.
    let pre_roll = if params.reverse {
        params.source_end + seam <= source.frames()
    } else {
        params.source_start >= seam
    };
    let offset = (frame + params.loop_offset) % content;
    if pre_roll && offset >= content - seam {
        // The end of the content goes into the pre-roll, which joins the content start.
        let i = offset - (content - seam);
        let fade = (seam - i) as f32 / seam as f32;
        let pre = if params.reverse {
            params.source_end + seam - 1 - i
        } else {
            params.source_start - seam + i
        };
        let (pl, pr) = read_source(source, pre, slot_hint);
        return (
            (left * fade + pl * (1.0 - fade)) * gain,
            (right * fade + pr * (1.0 - fade)) * gain,
        );
    }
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
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::stream::StreamCache;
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
            read_ahead: 0.0,
            tempo_generation: transport.tempo_generation(),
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
            seam_fade: 0,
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
    fn a_jump_into_a_clip_after_a_tempo_change_uses_the_tempo_map() {
        // A ramp: the content value is its frame number.
        let content: Vec<f32> = (0..200_000).map(|i| i as f32).collect();
        let params = no_fades(ClipParams::full(200_000, 0.0, SAMPLE_RATE));
        let mut player = ClipPlayer::new(memory(content), params, SAMPLE_RATE);
        // 120 BPM up to tick 960 (24000 samples), then 60 BPM (50 samples a tick).
        let map = sounder_core::time::TempoTimeline::new(
            f64::from(SAMPLE_RATE),
            120.0,
            TimeSignature::default(),
            &[(960.0, 60.0)],
            &[],
        );
        player.set_tempo_timeline(Some(Arc::new(map.clone())));
        let mut t = transport();
        t.set_changes(map.changes());
        t.locate(1_920.0);
        t.play();
        let out = run(&mut player, &mut t, 2_000);
        // Tick 1920: 24000 samples to tick 960, then 960 ticks of 50 samples.
        assert_eq!(out[1_999], 72_000.0 + 1_999.0);
    }

    /// A player of a ramp from tick 0: the content value is its frame number.
    fn ramp_player() -> ClipPlayer {
        let content: Vec<f32> = (0..400_000).map(|i| i as f32).collect();
        let params = no_fades(ClipParams::full(400_000, 0.0, SAMPLE_RATE));
        ClipPlayer::new(memory(content), params, SAMPLE_RATE)
    }

    #[test]
    fn tempo_change_does_not_move_a_clip_without_warp() {
        let mut player = ramp_player();
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 96_000);
        t.set_tempo(140.0);
        assert_eq!(run(&mut player, &mut t, 2), [96_000.0, 96_001.0]);
    }

    /// The most frames that a grain of the stretch reads away from the grid at `speed`.
    fn stretch_bound(speed: f64) -> f32 {
        (HOP as f64 * (speed - 1.0).abs()) as f32 + SEARCH as f32 + 1.0
    }

    #[test]
    fn warped_clip_follows_the_tempo_before_the_render() {
        // The render is for 120 BPM: 25 frames for each tick.
        let mut player = ramp_player();
        player.set_render_tempo(Some(120.0), false);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 24_000);
        t.set_tempo(140.0);
        let out = run(&mut player, &mut t, 12_000);
        // At 140 BPM a tick is 21.43 samples: the grid moves 7/6 frames for
        // each sample, and the grains read near the grid.
        let speed = 140.0 / 120.0;
        let grid = 24_000.0 + 12_000.0 * speed;
        assert!((player.current.frame as f64 - grid).abs() < 1.0);
        for (n, value) in out.iter().enumerate() {
            let grid = 24_000.0 + n as f32 * speed as f32;
            assert!(
                (value - grid).abs() < stretch_bound(speed),
                "sample {n}: {value}, grid {grid}"
            );
        }
    }

    #[test]
    fn warped_clip_in_the_repitch_mode_reads_faster() {
        let mut player = ramp_player();
        player.set_render_tempo(Some(120.0), true);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 24_000);
        t.set_tempo(140.0);
        let out = run(&mut player, &mut t, 1_200);
        // At 140 BPM a tick is 21.43 samples: the player reads 7/6 frames for each sample.
        assert!(max_step(&out) < 1.2, "{}", max_step(&out));
        let expected = 24_000.0 + 1_199.0 * 140.0 / 120.0;
        assert!((out[1_199] - expected).abs() < 1.0, "{}", out[1_199]);
    }

    #[test]
    fn nudge_does_not_move_a_warped_clip() {
        let mut player = ramp_player();
        player.set_render_tempo(Some(120.0), false);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 48_000);
        // The nudge plays 3 % faster for a moment, then the set tempo comes back.
        t.set_tempo(120.0 * 1.03);
        let out = run(&mut player, &mut t, 4_800);
        assert!(player.current.stretch.is_some());
        let bound = stretch_bound(1.03);
        assert!(
            out.iter()
                .all(|v| (v - out[0]).abs() < 4_800.0 * 1.03 + bound)
        );
        t.set_tempo(120.0);
        // Two hops later the voice reads directly on the grid again.
        let out = run(&mut player, &mut t, 2 * HOP + 100);
        assert!(player.current.stretch.is_none());
        // The clip is on the grid: its frame is the tick position at 25 frames a tick.
        let position = t.position() - 1.0 / 25.0;
        assert!((out.last().unwrap() - (position * 25.0) as f32).abs() < 1.0);
    }

    /// A player of a 440 Hz sine of 4 s from `source` with a render for 120 BPM.
    fn sine_player(source: ClipSource) -> ClipPlayer {
        let params = no_fades(ClipParams {
            looped: true,
            loop_length: 7_680.0,
            ..ClipParams::full(192_000, 0.0, SAMPLE_RATE)
        });
        let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);
        player.set_render_tempo(Some(120.0), false);
        player
    }

    fn sine_samples() -> Vec<f32> {
        (0..192_000)
            .map(|n| (std::f32::consts::TAU * 440.0 * n as f32 / SAMPLE_RATE).sin() * 0.5)
            .collect()
    }

    /// Give the frequency in Hz from the rising zero crossings.
    fn frequency(samples: &[f32]) -> f64 {
        let rising: Vec<usize> = (1..samples.len())
            .filter(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0)
            .collect();
        let (first, last) = (rising[0], rising[rising.len() - 1]);
        (rising.len() - 1) as f64 * f64::from(SAMPLE_RATE) / (last - first) as f64
    }

    #[test]
    fn a_streamed_warped_clip_keeps_its_pitch() {
        // D51: a clip that streams from disk gets no render: it stretches all the time.
        let cache = Arc::new(StreamCache::new(1, 192_000, 64));
        let sine = sine_samples();
        for (chunk, part) in sine.chunks(STREAM_CHUNK_FRAMES).enumerate() {
            let mut data = part.to_vec();
            data.resize(STREAM_CHUNK_FRAMES, 0.0);
            cache.write_chunk(chunk % 64, chunk as u64, &data);
        }
        let mut player = sine_player(ClipSource::Stream(cache));
        let mut t = transport();
        t.set_tempo(140.0);
        t.play();
        let out = run(&mut player, &mut t, 48_000);
        let hz = frequency(&out[4_800..]);
        assert!((hz - 440.0).abs() < 4.4, "{hz} Hz");
    }

    #[test]
    fn a_new_render_crossfades_from_the_old_render() {
        let sine = sine_samples();
        let mut old = sine_player(memory(sine.clone()));
        let mut t = transport();
        t.set_tempo(140.0);
        t.play();
        let mut out = run(&mut old, &mut t, 20_000);
        // The render for 140 BPM: the same sine, other data.
        let mut new = sine_player(memory(sine));
        new.set_render_tempo(Some(140.0), false);
        new.take_state_from(&old);
        out.extend(run(&mut new, &mut t, 4_000));
        // A 440 Hz sine of amplitude 0.5 moves at most 0.029 for each sample.
        let step = max_step(&out[4_800..]);
        assert!(step < 0.06, "a step of {step} at the swap");
    }

    #[test]
    fn a_second_swap_during_the_crossfade_keeps_the_old_render() {
        // Play a render swap and give the 1000 samples 5 ms after it, with a
        // second graph swap at that time (another clip got its render) or not.
        let play = |second_swap: bool| {
            let sine = sine_samples();
            let mut old = sine_player(memory(sine.clone()));
            let mut t = transport();
            t.set_tempo(140.0);
            t.play();
            run(&mut old, &mut t, 20_000);
            let render = memory(sine);
            let mut new = sine_player(render.clone());
            new.set_render_tempo(Some(140.0), false);
            new.take_state_from(&old);
            run(&mut new, &mut t, 240);
            if second_swap {
                // The same data: the player continues with the fade of the old render.
                let mut again = sine_player(render);
                again.set_render_tempo(Some(140.0), false);
                again.take_state_from(&new);
                new = again;
            }
            run(&mut new, &mut t, 1_000)
        };
        let (kept, swapped) = (play(false), play(true));
        let difference = kept
            .iter()
            .zip(&swapped)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(
            difference < 1e-6,
            "the second swap changed the output by {difference}"
        );
    }

    #[test]
    fn a_looped_clip_ends_on_the_tempo_map() {
        let params = no_fades(ClipParams {
            looped: true,
            loop_length: 1_920.0,
            ..ClipParams::full(10_000, 0.0, SAMPLE_RATE)
        });
        let mut player = ClipPlayer::new(memory(vec![0.5; 10_000]), params, SAMPLE_RATE);
        // 120 BPM up to tick 960 (24000 samples), then 60 BPM: 48000 samples more.
        let map = sounder_core::time::TempoTimeline::new(
            f64::from(SAMPLE_RATE),
            120.0,
            TimeSignature::default(),
            &[(960.0, 60.0)],
            &[],
        );
        player.set_tempo_timeline(Some(Arc::new(map.clone())));
        let mut t = transport();
        t.set_changes(map.changes());
        t.play();
        let out = run(&mut player, &mut t, 80_000);
        assert_eq!(out[71_999], 0.5);
        assert_eq!(out[72_000], 0.0);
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
    fn reverse_plays_content_backwards() {
        let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
        let params = no_fades(ClipParams {
            source_start: 10,
            source_end: 90,
            reverse: true,
            ..ClipParams::full(100, 20.0, SAMPLE_RATE)
        });
        let mut player = ClipPlayer::new(memory(content), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 700);
        // The clip starts at sample 500 with the last content frame (89).
        assert_eq!(out[500], 0.89);
        assert_eq!(out[579], 0.10);
        assert_eq!(out[580], 0.0);
    }

    #[test]
    fn loop_seam_crossfades_into_pre_roll() {
        // A ramp: the jump at the seam from 0.99 back to 0.20 is large without a crossfade.
        let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
        let params = ClipParams {
            source_start: 20,
            looped: true,
            loop_length: 40.0,
            seam_fade: 10,
            ..no_fades(ClipParams::full(100, 0.0, SAMPLE_RATE))
        };
        let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 1_000);
        // At the seam the pre-roll (frames 10 to 19) joins the content start (frame 20).
        assert!(
            max_step(&out[300..900]) < 0.1,
            "{}",
            max_step(&out[300..900])
        );
        assert_eq!(out[400], content[20]);

        // Without pre-roll the seam plays as it is.
        let params = ClipParams {
            source_start: 0,
            ..params
        };
        let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 1_000);
        assert_eq!(out[399], content[99]);
        assert_eq!(out[400], content[0]);
    }

    #[test]
    fn looped_clip_starts_at_loop_offset() {
        let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
        let params = no_fades(ClipParams {
            looped: true,
            loop_length: 40.0,
            loop_offset: 30,
            ..ClipParams::full(100, 0.0, SAMPLE_RATE)
        });
        let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
        let mut t = transport();
        t.play();
        let out = run(&mut player, &mut t, 1_000);
        for n in 300..1_000 {
            assert_eq!(out[n], content[(n + 30) % 100], "sample {n}");
        }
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

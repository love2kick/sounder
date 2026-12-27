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
mod tests;

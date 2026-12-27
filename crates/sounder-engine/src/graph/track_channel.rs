//! The channel of a track: the delays, the sends, the volume and the pan.

use sounder_dsp::silence::{self, is_silence};
use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::Crossfade;

use super::TrackNode;
use super::block::TrackContext;
use crate::automation::{Automated, automate};
use crate::routing::TrackRoute;

/// The delays that bring the signals of a track to the same time.
pub(super) struct Delays {
    /// The delay of the own clips and instrument, so that they meet the members in time.
    pub(super) source: DelayLine,
    /// The delay that brings this track to the latency of the slowest track.
    pub(super) compensation: DelayLine,
    /// The delay of the direct path to the master: the latency of the slowest return chain.
    pub(super) direct: DelayLine,
    /// The delays that bring the pre-fader and the post-fader sends to the time of the master.
    pub(super) sends: (DelayLine, DelayLine),
    /// The delays that bring the separate outputs to the latency of the track.
    pub(super) aux: Box<[DelayLine]>,
}

impl Delays {
    /// Make the delays of a track with `aux` separate outputs. `returns` is the latency of the
    /// return tracks, `master` the latency of the tracks at the master.
    pub(super) fn new(route: &TrackRoute, aux: usize, returns: u32, master: u32) -> Self {
        let delay = |frames: u32| DelayLine::new(frames as usize);
        Self {
            source: delay(route.source_delay),
            compensation: delay(route.compensation),
            direct: delay(if route.output.is_none() { returns } else { 0 }),
            sends: (delay(route.send_delay), delay(route.send_delay)),
            aux: (0..aux).map(|_| delay(master)).collect(),
        }
    }
}

/// One send of a track. The index in [`TrackNode::sends`] is the index of the return track.
#[derive(Debug, Clone, Copy)]
pub(super) struct SendNode {
    pub(super) level: SmoothedValue,
    pub(super) pre_fader: bool,
    /// The automated level, while automation controls the send.
    pub(super) auto: Option<Automated>,
    /// The length of a level ramp in frames.
    pub(super) ramp: u32,
}

impl SendNode {
    fn next_level(&mut self) -> f32 {
        let level = self.level.next_value();
        match &mut self.auto {
            Some(auto) => auto.next_value(),
            None => level,
        }
    }

    pub(super) fn automate(&mut self, value: Option<f32>) {
        match value {
            Some(level) => automate(
                &mut self.auto,
                self.level.current(),
                level.max(0.0),
                self.ramp,
            ),
            None => {
                if let Some(auto) = self.auto.take() {
                    self.level = auto.release(self.level.target());
                }
            }
        }
    }
}

impl TrackNode {
    /// Tell if `frames` of the device chain output and of the separate outputs
    /// are exact silence, and the delays of the channel hold only silence.
    pub(super) fn channel_is_silent(&self, frames: std::ops::Range<usize>) -> bool {
        let count = self.delays.aux.len();
        silence::skips()
            && is_silence(&self.buffers.chain[frames.clone()])
            && (self.buffers.aux.is_empty()
                || is_silence(&self.buffers.aux[frames.start * count..frames.end * count]))
            && !self.channel_moves()
            && self.delays.compensation.is_clear()
            && self.delays.direct.is_clear()
            && self.delays.sends.0.is_clear()
            && self.delays.sends.1.is_clear()
            && self.delays.aux.iter().all(DelayLine::is_clear)
    }

    /// Give the silence of `frames` to the outputs of the channel (see
    /// [`TrackNode::channel_is_silent`]).
    pub(super) fn silent_part(
        &mut self,
        frames: std::ops::Range<usize>,
        context: &TrackContext<'_>,
    ) {
        let returns = context.returns;
        self.strip.skip_silence(frames.len());
        self.buffers.direct[frames.clone()].fill((0.0, 0.0));
        self.buffers.sends[frames.start * returns..frames.end * returns].fill((0.0, 0.0));
        if let Some(tap) = self.buffers.taps[2].get_mut(frames) {
            tap.fill((0.0, 0.0));
        }
    }

    /// Tell if a gain of the channel or of a send moves.
    fn channel_moves(&self) -> bool {
        self.strip.is_moving()
            || (self.crossfade != Crossfade::None && self.crossfade_gain.is_moving())
            || self
                .sends
                .iter()
                .any(|s| s.level.is_moving() || s.auto.as_ref().is_some_and(Automated::is_moving))
    }

    /// Tell if the channel of the track gives the same gains in each frame
    /// and has no delay: then [`TrackNode::channel_part`] processes a part.
    pub(super) fn channel_settled(&self) -> bool {
        !self.channel_moves()
            && self.delays.compensation.frames() == 0
            && self.delays.direct.frames() == 0
            && self.delays.sends.0.frames() == 0
            && self.delays.sends.1.frames() == 0
            && self.buffers.aux.is_empty()
    }

    /// Process `frames` of the device chain output through a settled channel
    /// (see [`TrackNode::channel_settled`]) with the same result as
    /// [`TrackNode::channel_frame`] for each frame.
    pub(super) fn channel_part(
        &mut self,
        frames: std::ops::Range<usize>,
        context: &TrackContext<'_>,
    ) {
        let returns = context.returns;
        let pre = &self.buffers.chain[frames.clone()];
        let post = &mut self.buffers.direct[frames.clone()];
        post.copy_from_slice(pre);
        self.strip.process_settled(post);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.current();
            for frame in post.iter_mut() {
                *frame = (frame.0 * gain, frame.1 * gain);
            }
        }
        if let Some(tap) = self.buffers.taps[2].get_mut(frames.clone()) {
            tap.copy_from_slice(post);
        }
        for (index, send) in self.sends.iter().enumerate() {
            let level = send.auto.map_or(send.level.current(), |a| a.current());
            let source = if send.pre_fader { pre } else { &*post };
            for (frame, source) in frames.clone().zip(source) {
                self.buffers.sends[frame * returns + index] = (source.0 * level, source.1 * level);
            }
        }
    }

    /// Process frame `frame` of the device chain output through the channel
    /// and the sends into the outputs of the block.
    pub(super) fn channel_frame(&mut self, frame: usize, context: &TrackContext<'_>) {
        let (left, right) = self.buffers.chain[frame];
        let (left, right) = self.delays.compensation.process(left, right);
        let (pre, mut post) = self.strip.process(left, right);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.next_value();
            post = (post.0 * gain, post.1 * gain);
        }
        if let Some(tap) = self.buffers.taps[2].get_mut(frame) {
            *tap = post;
        }
        let direct = post;
        let (pre, post) = if self.delays.sends.0.frames() > 0 {
            (
                self.delays.sends.0.process(pre.0, pre.1),
                self.delays.sends.1.process(post.0, post.1),
            )
        } else {
            (pre, post)
        };
        let sends = &mut self.buffers.sends[frame * context.returns..(frame + 1) * context.returns];
        for (send, out) in self.sends.iter_mut().zip(sends.iter_mut()) {
            let level = send.next_level();
            let source = if send.pre_fader { pre } else { post };
            *out = (source.0 * level, source.1 * level);
        }
        // The separate outputs skip the device chain and the channel of the track.
        let count = self.delays.aux.len();
        let aux = &self.buffers.aux[frame * count..(frame + 1) * count];
        for ((out, aux), delay) in sends.iter_mut().zip(aux).zip(&mut self.delays.aux) {
            let (left, right) = delay.process(aux.0, aux.1);
            out.0 += left;
            out.1 += right;
        }
        self.buffers.direct[frame] = self.delays.direct.process(direct.0, direct.1);
    }
}

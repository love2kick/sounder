//! The channel of a track: the delays, the sends, the volume and the pan.

use sounder_dsp::silence::{self, is_silence};
use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::Crossfade;

use super::TrackNode;
use super::block::TrackContext;
use crate::automation::{Automated, automate};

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
        let count = self.aux_delays.len();
        silence::skips()
            && is_silence(&self.chain[frames.clone()])
            && (self.aux.is_empty()
                || is_silence(&self.aux[frames.start * count..frames.end * count]))
            && !self.channel_moves()
            && self.compensation.is_clear()
            && self.direct.is_clear()
            && self.send_delays.0.is_clear()
            && self.send_delays.1.is_clear()
            && self.aux_delays.iter().all(DelayLine::is_clear)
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
        self.direct_out[frames.clone()].fill((0.0, 0.0));
        self.send_out[frames.start * returns..frames.end * returns].fill((0.0, 0.0));
        if let Some(tap) = self.taps[2].get_mut(frames) {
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
            && self.compensation.frames() == 0
            && self.direct.frames() == 0
            && self.send_delays.0.frames() == 0
            && self.send_delays.1.frames() == 0
            && self.aux.is_empty()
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
        let pre = &self.chain[frames.clone()];
        let post = &mut self.direct_out[frames.clone()];
        post.copy_from_slice(pre);
        self.strip.process_settled(post);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.current();
            for frame in post.iter_mut() {
                *frame = (frame.0 * gain, frame.1 * gain);
            }
        }
        if let Some(tap) = self.taps[2].get_mut(frames.clone()) {
            tap.copy_from_slice(post);
        }
        for (index, send) in self.sends.iter().enumerate() {
            let level = send.auto.map_or(send.level.current(), |a| a.current());
            let source = if send.pre_fader { pre } else { &*post };
            for (frame, source) in frames.clone().zip(source) {
                self.send_out[frame * returns + index] = (source.0 * level, source.1 * level);
            }
        }
    }

    /// Process frame `frame` of the device chain output through the channel
    /// and the sends into the outputs of the block.
    pub(super) fn channel_frame(&mut self, frame: usize, context: &TrackContext<'_>) {
        let (left, right) = self.chain[frame];
        let (left, right) = self.compensation.process(left, right);
        let (pre, mut post) = self.strip.process(left, right);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.next_value();
            post = (post.0 * gain, post.1 * gain);
        }
        if let Some(tap) = self.taps[2].get_mut(frame) {
            *tap = post;
        }
        let direct = post;
        let (pre, post) = if self.send_delays.0.frames() > 0 {
            (
                self.send_delays.0.process(pre.0, pre.1),
                self.send_delays.1.process(post.0, post.1),
            )
        } else {
            (pre, post)
        };
        let sends = &mut self.send_out[frame * context.returns..(frame + 1) * context.returns];
        for (send, out) in self.sends.iter_mut().zip(sends.iter_mut()) {
            let level = send.next_level();
            let source = if send.pre_fader { pre } else { post };
            *out = (source.0 * level, source.1 * level);
        }
        // The separate outputs skip the device chain and the channel of the track.
        let count = self.aux_delays.len();
        let aux = &self.aux[frame * count..(frame + 1) * count];
        for ((out, aux), delay) in sends.iter_mut().zip(aux).zip(&mut self.aux_delays) {
            let (left, right) = delay.process(aux.0, aux.1);
            out.0 += left;
            out.1 += right;
        }
        self.direct_out[frame] = self.direct.process(direct.0, direct.1);
    }
}

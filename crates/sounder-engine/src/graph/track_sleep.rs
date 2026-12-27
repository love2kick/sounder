//! The sleep of a track: when a track or a part of a block is silent and needs no work.

use sounder_dsp::DelayLine;
use sounder_dsp::silence;
use sounder_model::InstrumentKind;

use super::block::TrackContext;
use super::instrument::renders_blocks;
use super::{MAX_BLOCK, TrackNode};
use crate::automation::Automated;

impl TrackNode {
    /// Tell if the track can skip the block: the transport stops (or the play
    /// reaches no clip of the track, see [`TrackNode::plays_nothing`]),
    /// nothing comes in, nothing moves, and the track made no sound for longer
    /// than its delay lines are long.
    ///
    /// The output of a sleeping track is silence, the same as when it runs.
    /// The devices keep their state: a reverb tail that ended stays ended.
    pub(super) fn sleeps(&self, context: &TrackContext<'_>, frames: usize) -> bool {
        let input = context.input;
        let delays = self.delays.compensation.frames()
            + self.delays.direct.frames()
            + self.delays.source.frames()
            + self
                .delays
                .sends
                .0
                .frames()
                .max(self.delays.sends.1.frames())
            + self
                .delays
                .aux
                .iter()
                .map(DelayLine::frames)
                .max()
                .unwrap_or(0)
            + self.devices.latency() as usize;
        self.quiet_frames > delays + MAX_BLOCK
            && (input.transports[..frames].iter().all(|t| !t.playing)
                || self.plays_nothing(context, frames))
            && self.midi_in.pad_count == 0
            && self.notes.events().is_empty()
            && !self.midi_fx.is_busy()
            && self.lost_notes == 0
            && self.wires.instrument_device.is_none()
            && input.midi_in.is_empty()
            && self.midi_in.from_track.is_empty()
            && self.midi_in.repeat.is_idle()
            && !self.is_modulated()
            && self.devices.can_sleep()
            && self.buffers.aux.is_empty()
            && !self.wires.instrument_input
            && !(self.wires.device_input.is_some() && self.monitor.plays(self.armed))
            && self.buffers.input[..frames.min(self.buffers.input.len())]
                .iter()
                .all(|f| f.0 == 0.0 && f.1 == 0.0)
            && !self.strip.is_moving()
            && !self.crossfade_gain.is_moving()
            && !self
                .sends
                .iter()
                .any(|s| s.level.is_moving() || s.auto.as_ref().is_some_and(Automated::is_moving))
    }

    /// Tell if the playing transport reaches no clip of the track in this
    /// block. Then a silent track can sleep while the song plays: no note
    /// can start, and nothing reads automation or records.
    fn plays_nothing(&self, context: &TrackContext<'_>, frames: usize) -> bool {
        let transports = &context.input.transports[..frames];
        let (Some(first), Some(last)) = (transports.first(), transports.last()) else {
            return true;
        };
        // One frame of ticks after the last frame: the next block starts there.
        // A track of the grid reads no arrangement clip and no lane of the timeline.
        let grid = !self.session.is_arrangement();
        let from = context.ahead(first).position;
        let end = context.ahead(last);
        let to = end.position + 1.0 / end.samples_per_tick;
        first.generation == last.generation
            && last.position >= first.position
            && (self.players.is_empty()
                || grid && self.players.iter().all(|(_, player)| player.is_silent()))
            && self.session.is_idle()
            && (self.lanes.timeline.is_empty()
                || grid && !self.lanes.timeline.iter().any(|l| l.applied))
            && self.lanes.slots.iter().all(Vec::is_empty)
            && (self.lanes.clips.is_empty()
                || grid && !(self.lanes.clips.iter()).any(|c| c.lanes.iter().any(|l| l.applied)))
            && !(self.armed && self.wires.device_input.is_some())
            && self.devices.at_rest()
            && self.instrument.as_ref().is_none_or(|node| {
                matches!(
                    node.kind,
                    InstrumentKind::Synth | InstrumentKind::Synth2 | InstrumentKind::Sampler
                ) && node.instrument.can_sleep()
            })
            && self
                .midi_players
                .iter()
                .all(|(_, player)| player.is_quiet() && (grid || !player.reaches(from, to)))
    }

    /// Tell if the rest of a part needs only the arrangement clips: no
    /// instrument, no MIDI, no input, no session clip and no source delay.
    /// Then [`TrackNode::clip_frames`] makes the input of the device chain.
    pub(super) fn plays_clips_only(&self, context: &TrackContext<'_>) -> bool {
        self.instrument.is_none()
            && self.midi_players.is_empty()
            && self.midi_fx.is_empty()
            && self.lost_notes == 0
            && !self.midi_out.feeds_tracks
            && self.midi_in.repeat.is_idle()
            && self.midi_in.pad_count == 0
            && self.notes.events().is_empty()
            && self.midi_in.from_track.is_empty()
            && context.input.midi_in.is_empty()
            && self.buffers.input.is_empty()
            && self.delays.source.frames() == 0
            && !(self.wires.device_input.is_some() && self.monitor.plays(self.armed))
            && self.session.is_idle()
    }

    /// Make the input of the device chain for `frames` of a part that has
    /// only arrangement clips (see [`TrackNode::plays_clips_only`]).
    ///
    /// The result is the same as [`TrackNode::source_frame`] for each frame:
    /// the first frame of the part already read the automation and gave the
    /// transport to the devices. The idle session lane takes the last frame
    /// only.
    pub(super) fn clip_frames(
        &mut self,
        frames: std::ops::Range<usize>,
        context: &TrackContext<'_>,
    ) {
        if frames.is_empty() {
            return;
        }
        let input = context.input;
        let first = self.arrangement_frame(&context.ahead(&input.transports[frames.start]));
        let steady = frames.clone().all(|frame| {
            let ahead = context.ahead(&input.transports[frame]);
            self.arrangement_frame(&ahead).is_steady_with(&first)
        });
        self.buffers.chain[frames.clone()].fill((0.0, 0.0));
        // The players one after the other: a sum of each frame has the same order as in
        // `source_frame`. A clip that is silent in the full part costs one check.
        let arrangement = self.session.is_arrangement();
        for (_, player) in &mut self.players {
            if steady && player.skip_silent_frames(&first, frames.len()) {
                continue;
            }
            for frame in frames.clone() {
                let mut clips = context.ahead(&input.transports[frame]);
                clips.playing &= arrangement;
                let (left, right) = player.next_frame(&clips);
                self.buffers.chain[frame].0 += left;
                self.buffers.chain[frame].1 += right;
            }
        }
        for (left, right) in &self.buffers.chain[frames.clone()] {
            self.source_peak = self.source_peak.max(left.abs()).max(right.abs());
        }
        let last = context.ahead(&input.transports[frames.end - 1]);
        self.session
            .advance(&last, (input.grid, input.bar_origin), input.signature);
    }

    /// Tell if no clip, note or input reaches the frames after frame `start`
    /// up to the end of its part: only the instrument can still sound there.
    ///
    /// Frame `start` itself went through [`TrackNode::source_frame`], so the
    /// clips that ended before it gave their note ends.
    pub(super) fn part_is_empty(
        &self,
        start: usize,
        automated: bool,
        context: &TrackContext<'_>,
    ) -> bool {
        let transports = &context.input.transports[start..];
        let first = &transports[0];
        if !(silence::skips()
            && self.players.is_empty()
            && self.midi_fx.is_empty()
            && self.lost_notes == 0
            && self.midi_in.repeat.is_idle()
            && self.midi_in.pad_count == 0
            && self.notes.events().is_empty()
            && self.midi_in.from_track.is_empty()
            && context.input.midi_in.is_empty()
            && self.buffers.input.is_empty()
            && self.delays.source.frames() == 0
            && self.wires.device_input.is_none()
            && !self.wires.instrument_input
            && self.session.is_idle())
        {
            return false;
        }
        let from = context.ahead(first).position;
        // The quick test for a track that plays: it does not look at each frame.
        if !(self.midi_players.iter())
            .all(|(_, p)| p.is_quiet() && (!first.playing || !p.reaches(from, from)))
        {
            return false;
        }
        let len = (1..transports.len().min(MAX_BLOCK - start))
            .find(|n| self.part_ends_at(start + n, automated, context))
            .unwrap_or(transports.len().min(MAX_BLOCK - start));
        let rest = &transports[..len];
        if rest.iter().any(|t| t.playing != first.playing) {
            return false;
        }
        let last = context.ahead(&rest[len - 1]);
        // One frame of ticks after the last frame, for the rounding.
        let to = last.position + 1.0 / last.samples_per_tick;
        !first.playing
            || to >= from && !(self.midi_players.iter()).any(|(_, player)| player.reaches(from, to))
    }

    /// Make the input of the device chain for `frames` of a part without
    /// clips, notes and inputs (see [`TrackNode::part_is_empty`]), with the same
    /// result as [`TrackNode::source_frame`] for each frame.
    pub(super) fn empty_frames(
        &mut self,
        frames: std::ops::Range<usize>,
        context: &TrackContext<'_>,
    ) {
        if frames.is_empty() {
            return;
        }
        let input = context.input;
        // The idle session lane takes the last frame only, like `clip_frames`.
        let ahead = context.ahead(&input.transports[frames.end - 1]);
        self.session
            .advance(&ahead, (input.grid, input.bar_origin), input.signature);
        self.buffers.chain[frames.clone()].fill((0.0, 0.0));
        let count = self.delays.aux.len();
        if !self.buffers.aux.is_empty() {
            self.buffers.aux[frames.start * count..frames.end * count].fill((0.0, 0.0));
        }
        // `render_instrument` adds an instrument that renders in slices.
        let skipped = self.part.slicing
            || self.instrument.as_mut().is_none_or(|node| {
                renders_blocks(node.kind) && node.instrument.skip_silence_frames(frames.len())
            });
        if skipped {
            return;
        }
        for frame in frames {
            let Some(node) = &mut self.instrument else {
                return;
            };
            let output = if self.buffers.aux.is_empty() {
                node.instrument.next_frame()
            } else {
                let aux = &mut self.buffers.aux[frame * count..(frame + 1) * count];
                node.instrument.next_frame_aux(aux)
            };
            self.mix_source(frame, (0.0, 0.0), output, context);
        }
    }
}

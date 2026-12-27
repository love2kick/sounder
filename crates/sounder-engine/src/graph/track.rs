//! The processing of a block in one track.

use std::ops::Range;
use std::time::Instant;

use super::block::TrackContext;
use super::instrument::renders_blocks;
use super::process::{QUIET_LEVEL, is_quiet};
use super::{MAX_BLOCK, TrackNode};

impl TrackNode {
    /// Process one block into the direct output and the send outputs of the track.
    ///
    /// The track reads only its own data and the context, so tracks can run on
    /// different threads at the same time. Does not allocate.
    ///
    /// The block goes in parts that end before each transport jump and, if the track has
    /// automation lanes, before each automation read. In each part, the clips and the instrument
    /// make the input of the device chain frame by frame, the chain processes the part, and the
    /// channel processes the result frame by frame. No parameter changes inside a part, so the
    /// result is the same as frame by frame.
    pub(super) fn process_block(&mut self, context: &TrackContext<'_>) {
        let started = Instant::now();
        let input = context.input;
        let frames = input.transports.len().min(MAX_BLOCK);
        self.midi_out.routed.clear();
        self.midi_in.cursor = 0;
        self.follow_live_input(context);
        if self.sleeps(context, frames) {
            self.silent_block(frames, context.returns);
            self.reports.busy_nanos += started.elapsed().as_nanos() as u64;
            return;
        }
        self.source_peak = 0.0;
        let mut next_input = input
            .midi_in
            .partition_point(|m| m.frame < input.frame_offset);
        // Without lanes an automation read changes nothing: the parts can be longer.
        let automated = self.is_modulated() || !self.lanes.is_empty();
        let mut start = 0;
        while start < frames {
            // The clock read is only for the meter of the instrument.
            let sources = self.instrument.is_some().then(Instant::now);
            self.part.slicing = self.slices_instrument();
            self.part.instrument_from = start;
            self.part.start = start;
            let end = self.make_sources(start..frames, automated, &mut next_input, context);
            self.render_instrument(end, context);
            self.render_chains(start..end, sources);
            if let Some(tap) = self.buffers.taps[0].get_mut(start..end) {
                tap.copy_from_slice(&self.buffers.chain[start..end]);
            }
            self.devices
                .process_block(&mut self.buffers.chain[start..end]);
            if let Some(tap) = self.buffers.taps[1].get_mut(start..end) {
                tap.copy_from_slice(&self.buffers.chain[start..end]);
            }
            if self.channel_is_silent(start..end) {
                self.silent_part(start..end, context);
            } else if self.channel_settled() {
                self.channel_part(start..end, context);
            } else {
                for frame in start..end {
                    self.channel_frame(frame, context);
                }
            }
            start = end;
        }
        self.count_quiet_frames(frames, context.returns);
        self.reports.busy_nanos += started.elapsed().as_nanos() as u64;
    }

    /// Give silence for a whole block: the track sleeps.
    fn silent_block(&mut self, frames: usize, returns: usize) {
        self.buffers.direct[..frames].fill((0.0, 0.0));
        self.buffers.sends[..frames * returns].fill((0.0, 0.0));
        for tap in &mut self.buffers.taps {
            if let Some(tap) = tap.get_mut(..frames) {
                tap.fill((0.0, 0.0));
            }
        }
    }

    /// Make the input of the device chain from frame `range.start` on: the clips and the
    /// instrument. Give the end of the part: a frame of `range` or its end.
    fn make_sources(
        &mut self,
        range: Range<usize>,
        automated: bool,
        next_input: &mut usize,
        context: &TrackContext<'_>,
    ) -> usize {
        let Range { start, end: frames } = range;
        self.source_frame(start, next_input, context);
        let mut end = start + 1;
        if self.plays_clips_only(context) {
            while end < frames && !self.part_ends_at(end, automated, context) {
                end += 1;
            }
            self.clip_frames(start + 1..end, context);
        } else if self.part_is_empty(start, automated, context) {
            while end < frames && !self.part_ends_at(end, automated, context) {
                end += 1;
            }
            self.empty_frames(start + 1..end, context);
        } else {
            while end < frames && !self.part_ends_at(end, automated, context) {
                self.source_frame(end, next_input, context);
                end += 1;
            }
        }
        end
    }

    /// Render the chains of an instrument that renders in blocks: a rack, a drum machine or a
    /// patch. Measure its time from `started` on.
    fn render_chains(&mut self, range: Range<usize>, started: Option<Instant>) {
        if let Some(node) = &mut self.instrument {
            // A rack or a patch processes its chains over the part.
            let part = &mut self.buffers.chain[range];
            let blocks = renders_blocks(node.kind);
            if blocks {
                self.buffers.before[..part.len()].copy_from_slice(part);
            }
            node.instrument.render_block(part);
            if blocks {
                // Its frames gave silence: the meter and the scope take the block.
                let meter = &mut self.reports.instrument;
                for (after, before) in part.iter().zip(self.buffers.before.iter()) {
                    let (left, right) = (after.0 - before.0, after.1 - before.1);
                    meter.peak = meter.peak.max(left.abs()).max(right.abs());
                    if let Some(scope) = &mut self.reports.scope {
                        // A full queue drops the sample: the scope shows the newest samples.
                        let _ = scope.push(0.5 * (left + right));
                    }
                }
            }
            // The time of the clips and the instrument: the instrument uses most of it.
            if let Some(started) = started {
                self.reports.instrument.nanos += started.elapsed().as_nanos() as u64;
            }
        }
    }

    /// Count the frames without a sound (see [`TrackNode::sleeps`]).
    fn count_quiet_frames(&mut self, frames: usize, returns: usize) {
        let silent = |frames: &[(f32, f32)]| frames.iter().all(|&f| is_quiet(f));
        if self.source_peak <= QUIET_LEVEL
            && silent(&self.buffers.chain[..frames])
            && silent(&self.buffers.direct[..frames])
            && silent(&self.buffers.sends[..frames * returns])
        {
            self.quiet_frames = self.quiet_frames.saturating_add(frames);
        } else {
            self.quiet_frames = 0;
        }
    }

    /// Tell if a part of the block ends before frame `frame`: the frame reads
    /// the automation of an `automated` track, or the transport jumps at the frame.
    pub(super) fn part_ends_at(
        &self,
        frame: usize,
        automated: bool,
        context: &TrackContext<'_>,
    ) -> bool {
        (automated && context.reads_automation(frame))
            || context.input.transports[frame].generation != self.transport_generation
    }
}

//! The processing of a block in one track.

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
    /// The block goes in parts that end before each transport jump and, if
    /// the track has automation lanes, before each automation read. In each part, the clips and the instrument make the input
    /// of the device chain frame by frame, the chain processes the part, and the
    /// channel processes the result frame by frame. No parameter changes inside
    /// a part, so the result is the same as frame by frame.
    pub(super) fn process_block(&mut self, context: &TrackContext<'_>) {
        let started = Instant::now();
        let input = context.input;
        let frames = input.transports.len().min(MAX_BLOCK);
        self.routed.clear();
        self.track_midi_cursor = 0;
        self.follow_live_input(context);
        if self.sleeps(context, frames) {
            self.direct_out[..frames].fill((0.0, 0.0));
            self.send_out[..frames * context.returns].fill((0.0, 0.0));
            for tap in &mut self.taps {
                if let Some(tap) = tap.get_mut(..frames) {
                    tap.fill((0.0, 0.0));
                }
            }
            self.busy_nanos += started.elapsed().as_nanos() as u64;
            return;
        }
        self.source_peak = 0.0;
        let mut next_input = input
            .midi_in
            .partition_point(|m| m.frame < input.frame_offset);
        // Without lanes an automation read changes nothing: the parts can be longer.
        let automated = !self.automation.is_empty()
            || self.is_modulated()
            || self.slot_automation.iter().any(|l| !l.is_empty())
            || !self.clip_automation.is_empty();
        let mut start = 0;
        while start < frames {
            // The clock read is only for the meter of the instrument.
            let sources = self.instrument.is_some().then(Instant::now);
            self.slicing = self.slices_instrument();
            self.instrument_from = start;
            self.part_start = start;
            self.source_frame(start, &mut next_input, context);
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
                    self.source_frame(end, &mut next_input, context);
                    end += 1;
                }
            }
            self.render_instrument(end, context);
            if let Some(node) = &mut self.instrument {
                // A rack or a patch processes its chains over the part.
                let part = &mut self.chain[start..end];
                let blocks = renders_blocks(node.kind);
                if blocks {
                    self.before_block[..part.len()].copy_from_slice(part);
                }
                node.instrument.render_block(part);
                if blocks {
                    // Its frames gave silence: the meter and the scope take the block.
                    let meter = &mut self.instrument_meter;
                    for (after, before) in part.iter().zip(self.before_block.iter()) {
                        let (left, right) = (after.0 - before.0, after.1 - before.1);
                        meter.peak = meter.peak.max(left.abs()).max(right.abs());
                        if let Some(scope) = &mut self.instrument_scope {
                            // A full queue drops the sample: the scope shows the newest samples.
                            let _ = scope.push(0.5 * (left + right));
                        }
                    }
                }
                // The time of the clips and the instrument: the instrument uses most of it.
                if let Some(sources) = sources {
                    self.instrument_meter.nanos += sources.elapsed().as_nanos() as u64;
                }
            }
            if let Some(tap) = self.taps[0].get_mut(start..end) {
                tap.copy_from_slice(&self.chain[start..end]);
            }
            self.devices.process_block(&mut self.chain[start..end]);
            if let Some(tap) = self.taps[1].get_mut(start..end) {
                tap.copy_from_slice(&self.chain[start..end]);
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
        let silent = |frames: &[(f32, f32)]| frames.iter().all(|&f| is_quiet(f));
        if self.source_peak <= QUIET_LEVEL
            && silent(&self.chain[..frames])
            && silent(&self.direct_out[..frames])
            && silent(&self.send_out[..frames * context.returns])
        {
            self.quiet_frames = self.quiet_frames.saturating_add(frames);
        } else {
            self.quiet_frames = 0;
        }
        self.busy_nanos += started.elapsed().as_nanos() as u64;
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

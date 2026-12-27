//! The processing of a block: tracks, return tracks, master and MIDI output.

use rtrb::Producer;
use sounder_model::Crossfade;

use super::block::{BlockInput, TrackContext, transport_info};
use super::channel_lanes::Lanes;
use super::instrument::rack_of;
use super::{MAX_BLOCK, RenderGraph, TrackNode};
use crate::automation::AUTOMATION_STEP;
use crate::clip::TransportFrame;
use crate::devices::DeviceChain;
use crate::midi::TimedMidi;
use crate::routing::tap_slot;
use crate::workers::WorkerPool;

impl RenderGraph {
    /// Process one block. Write the output of the master channel into `mix`.
    ///
    /// `mix` must have one element for each frame of `input`. Note events of
    /// tracks with MIDI output go to `midi_out`. With `pool`, worker threads
    /// process the tracks; the result is the same as without it.
    pub(crate) fn process_block(
        &mut self,
        input: &BlockInput<'_>,
        mix: &mut [(f32, f32)],
        midi_out: &mut Producer<TimedMidi>,
        pool: Option<&WorkerPool>,
    ) {
        let frames = input.transports.len().min(MAX_BLOCK);
        let Some(first) = input.transports.first() else {
            return;
        };
        if first.samples_per_tick != self.tempo {
            self.tempo = first.samples_per_tick;
            let rate = f64::from(self.sample_rate);
            for chain in self.chains_mut() {
                chain.set_tempo(first.samples_per_tick, rate);
            }
        }
        let context = TrackContext {
            input,
            // The players read ahead by the graph latency. The delays bring them back in time.
            read_ahead: f64::from(self.latency) / first.samples_per_tick,
            automation_start: self.automation_countdown as usize,
            track_solo: self.tracks.iter().any(|t| t.strip.is_solo()),
            returns: self.returns.len(),
            record_midi: self.record_midi,
            overdub: self.overdub,
            keys: self.keys,
            slot_records: self.tracks.iter().any(|t| t.session.takes_record()),
            sample_rate: f64::from(self.sample_rate),
        };
        let info = transport_info(first, input, f64::from(self.sample_rate));
        for chain in self
            .returns
            .iter_mut()
            .map(|r| &mut r.devices)
            .chain(std::iter::once(&mut self.master_devices))
        {
            chain.set_transport(&info);
        }
        for _ in 0..frames {
            if self.automation_countdown == 0 {
                self.automation_countdown = AUTOMATION_STEP;
            }
            self.automation_countdown -= 1;
        }

        if self.tracks.iter().any(|t| t.crossfade != Crossfade::None) {
            let position = self.crossfader;
            for track in &mut self.tracks {
                let gain = track.crossfade.gain(position);
                // A new target restarts the ramp: set it only on a change.
                if track.crossfade_gain.target() != gain {
                    track.crossfade_gain.set_target(gain);
                }
            }
        }
        for level in 0..self.levels.len() {
            let Self { levels, tracks, .. } = &mut *self;
            let plan = &levels[level];
            if level > 0 {
                for index in plan.indices() {
                    gather_inputs(tracks, index, frames);
                }
            }
            plan.process(pool, tracks, &context, TrackNode::process_block);
        }
        let tracks = &self.tracks;
        for chain in self
            .returns
            .iter_mut()
            .map(|r| &mut r.devices)
            .chain(std::iter::once(&mut self.master_devices))
            .filter(|chain| chain.has_side_inputs())
        {
            chain.fill_side_inputs(frames, &|source, tap| {
                &tracks[source].buffers.taps[tap_slot(tap)]
            });
        }

        self.read_channel_automation(input.transports[0].position, true, Lanes::Returns);
        self.read_channel_automation(input.transports[0].position, true, Lanes::Master);
        self.mix_block(input.transports, frames, mix, pool);
        self.send_midi_output(input, frames, midi_out);
    }

    /// Mix the track outputs of the block through the return tracks and the master into `mix`.
    ///
    /// The sums add the tracks in their order and then the return tracks in
    /// their order, as frame by frame. The chains of the return tracks and the
    /// master process the whole block at once, the return tracks in an
    /// export also on the threads of `pool`. Their volume and pan
    /// automation is read every [`AUTOMATION_STEP`] frames.
    fn mix_block(
        &mut self,
        transports: &[TransportFrame],
        frames: usize,
        mix: &mut [(f32, f32)],
        pool: Option<&WorkerPool>,
    ) {
        let automated = self
            .returns
            .iter()
            .any(|r| !r.automation.is_empty() || r.is_modulated())
            || !self.master_automation.is_empty()
            || self.master_is_modulated();
        let returns = self.returns.len();
        // The sums go track by track over the block: the same order of the
        // additions as frame by frame, with reads in memory order.
        for (index, ret) in self.returns.iter_mut().enumerate() {
            let block = &mut ret.block[..frames];
            block.fill((0.0, 0.0));
            for track in &self.tracks {
                let sends = track.buffers.sends[index..].iter().step_by(returns.max(1));
                for (sum, send) in block.iter_mut().zip(sends) {
                    sum.0 += send.0;
                    sum.1 += send.1;
                }
            }
        }
        let master = &mut self.master_block[..frames];
        master.fill((0.0, 0.0));
        for track in self.tracks.iter().filter(|t| t.wires.output.is_none()) {
            for (sum, direct) in master.iter_mut().zip(&track.buffers.direct[..frames]) {
                sum.0 += direct.0;
                sum.1 += direct.1;
            }
        }
        let stopped = transports[..frames].iter().all(|t| !t.playing);
        self.process_returns(pool, frames, stopped, !automated);
        if automated {
            for (frame, transport) in transports.iter().enumerate().take(frames) {
                if frame > 0 && frame % AUTOMATION_STEP as usize == 0 {
                    self.read_channel_automation(transport.position, false, Lanes::Returns);
                }
                let mut sum = self.master_block[frame];
                for ret in &mut self.returns {
                    let input = ret.block[frame];
                    let (left, right) = ret.compensation.process(input.0, input.1);
                    let (_, post) = ret.strip.process(left, right);
                    sum.0 += post.0;
                    sum.1 += post.1;
                }
                self.master_block[frame] = sum;
            }
        } else {
            // No automation reads inside the block: each return channel ran
            // over the whole block. The sums add the returns in their
            // order for each frame, as above.
            for (frame, sum) in self.master_block[..frames].iter_mut().enumerate() {
                for ret in &self.returns {
                    let post = ret.block[frame];
                    sum.0 += post.0;
                    sum.1 += post.1;
                }
            }
        }
        let may_sleep = stopped && !self.master_is_modulated();
        self.master_quiet = run_or_sleep(
            &mut self.master_devices,
            &mut self.master_block[..frames],
            may_sleep,
            self.master_quiet,
        );
        for (frame, out) in mix.iter_mut().enumerate().take(frames) {
            if automated && frame > 0 && frame % AUTOMATION_STEP as usize == 0 {
                self.read_channel_automation(transports[frame].position, false, Lanes::Master);
            }
            let input = self.master_block[frame];
            *out = self.master.process(input.0, input.1).1;
        }
    }

    /// Send the MIDI output events of all tracks in frame order, then clear them.
    fn send_midi_output(
        &mut self,
        input: &BlockInput<'_>,
        frames: usize,
        midi_out: &mut Producer<TimedMidi>,
    ) {
        if input.clock.is_empty() && self.tracks.iter().all(|t| t.midi_out.events.is_empty()) {
            return;
        }
        let mut clock = input.clock.iter().peekable();
        for frame in 0..frames {
            let time = input.times[frame];
            while let Some(&(_, message)) = clock.next_if(|(at, _)| *at == frame) {
                for port in (0..32u8).filter(|p| input.clock_ports & (1 << p) != 0) {
                    // A full queue drops the message: the output thread is slow.
                    let _ = midi_out.push(TimedMidi {
                        time,
                        message,
                        port,
                    });
                }
            }
            for track in &mut self.tracks {
                while let Some(&(event_frame, port, message)) =
                    track.midi_out.events.get(track.midi_out.cursor)
                    && event_frame == frame
                {
                    let _ = midi_out.push(TimedMidi {
                        time,
                        message,
                        port,
                    });
                    track.midi_out.cursor += 1;
                }
            }
        }
        for track in &mut self.tracks {
            track.midi_out.events.clear();
            track.midi_out.cursor = 0;
        }
    }
}

/// Fill the inputs of track `index` from the tracks of lower levels: the
/// outputs of its members, its audio input and the side-chains of its devices.
///
/// Runs on the audio thread between two levels. Does not allocate: the
/// buffers move out of the track and back.
fn gather_inputs(tracks: &mut [TrackNode], index: usize, frames: usize) {
    if let Some(source) = tracks[index].midi_in.source {
        let mut events = std::mem::take(&mut tracks[index].midi_in.from_track);
        events.clear();
        // The capacity of both lists is the same: the copy does not allocate.
        events.extend_from_slice(&tracks[source].midi_out.routed);
        tracks[index].midi_in.from_track = events;
    }
    let mut external = std::mem::take(&mut tracks[index].buffers.input);
    if let Some(block) = external.get_mut(..frames) {
        block.fill((0.0, 0.0));
        let track = &tracks[index];
        for &member in track.wires.members.iter() {
            for (sum, out) in block
                .iter_mut()
                .zip(&tracks[member].buffers.direct[..frames])
            {
                sum.0 += out.0;
                sum.1 += out.1;
            }
        }
        if let Some((source, tap)) = track.wires.audio_input
            && track.monitor.plays(track.armed)
        {
            for (sum, out) in block
                .iter_mut()
                .zip(tracks[source].buffers.taps[tap_slot(tap)].iter())
            {
                sum.0 += out.0;
                sum.1 += out.1;
            }
        }
    }
    tracks[index].buffers.input = external;
    if tracks[index].devices.has_side_inputs() {
        let mut devices = std::mem::take(&mut tracks[index].devices);
        devices.fill_side_inputs(frames, &|source, tap| {
            &tracks[source].buffers.taps[tap_slot(tap)]
        });
        tracks[index].devices = devices;
    }
    // The instrument moves out of the track, so its rack chains can read the
    // other tracks. A move does not allocate.
    let mut instrument = tracks[index].instrument.take();
    if let Some(rack) = instrument.as_mut().and_then(rack_of) {
        for devices in rack.chain_devices_mut() {
            if devices.has_side_inputs() {
                devices.fill_side_inputs(frames, &|source, tap| {
                    &tracks[source].buffers.taps[tap_slot(tap)]
                });
            }
        }
    }
    tracks[index].instrument = instrument;
}

/// The level under which a frame counts as silence for the sleep of a track or
/// a chain: -140 dBFS. The filters of a drive or a compressor decay to a tiny
/// constant, not to an exact zero, so an exact test kept the tracks awake.
pub(super) const QUIET_LEVEL: f32 = 1e-7;

/// Tell if both sides of a frame are under [`QUIET_LEVEL`].
pub(super) fn is_quiet(frame: (f32, f32)) -> bool {
    frame.0.abs() <= QUIET_LEVEL && frame.1.abs() <= QUIET_LEVEL
}

/// Process `block` through the device chain of a return track or the master,
/// or skip it while the chain sleeps. Give the new count of quiet frames.
///
/// The chain sleeps if `may_sleep` (the transport stops and no modulator
/// runs), the input is silence and the chain gave only silence for longer than its latency and one block. The
/// output of a sleeping chain is the silence of the input.
pub(super) fn run_or_sleep(
    devices: &mut DeviceChain,
    block: &mut [(f32, f32)],
    may_sleep: bool,
    quiet_frames: usize,
) -> usize {
    let silent = |block: &[(f32, f32)]| block.iter().all(|&f| is_quiet(f));
    let input_silent = silent(block);
    if may_sleep
        && input_silent
        && quiet_frames > devices.latency() as usize + MAX_BLOCK
        && devices.can_sleep()
    {
        return quiet_frames;
    }
    devices.process_block(block);
    if input_silent && silent(block) {
        quiet_frames.saturating_add(block.len())
    } else {
        0
    }
}

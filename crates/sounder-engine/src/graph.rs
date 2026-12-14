//! The render graph and the compiler from the project model.
//!
//! The UI thread compiles the project model into a [`RenderGraph`] and sends it
//! to the engine. The graph is a flat structure: the audio thread processes it
//! without allocation. The signal flow for each frame:
//!
//! 1. Each track: (arrangement clip + session clips) → test device → latency
//!    compensation → channel. A session clip that plays mutes the arrangement
//!    clip of its track (see [`crate::session`]). On a MIDI track, the MIDI
//!    clips and the MIDI input (if the track is armed) give note events to the
//!    instrument, and the instrument output joins the track signal.
//! 2. Each track send adds the signal before the channel (pre-fader) or after
//!    it (post-fader) to the input of a return track.
//! 3. Each return track: input → channel.
//! 4. The master channel gets the sum of all tracks and return tracks.
//!
//! Latency compensation: each track gets a delay, so that all tracks have the
//! same total latency (the largest device latency). The clip players read that
//! many frames ahead of the transport, so the output stays in time with the
//! transport and the metronome.

use std::sync::Arc;

use rtrb::Producer;
use sounder_dsp::{DelayLine, Instrument, Sampler, SmoothedValue, Synth};
use sounder_model::{
    ChannelTarget, ClipParams, InstrumentKind, InstrumentModel, LaunchMode, Project, RecordedEvent,
    ReturnId, TrackId,
};

use crate::clip::{ClipPlayer, TransportFrame};
use crate::midi::{MidiMessage, NoteBuffer, TimedMidi};
use crate::midi_player::MidiPlayer;
use crate::mixer::{ChannelParam, ChannelStrip, MeterLevels, continued};
use crate::session::{FinishedRecording, LaneStatus, SessionLane};

/// The length of a send level ramp in seconds.
const SEND_RAMP_SECONDS: f32 = 0.02;

/// One send of a track. The index in [`TrackNode::sends`] is the index of the return track.
#[derive(Debug, Clone, Copy)]
struct SendNode {
    level: SmoothedValue,
    pre_fader: bool,
}

/// The instrument of a MIDI track in the render graph.
struct InstrumentNode {
    kind: InstrumentKind,
    /// The address of the sampler sample, to compare two nodes.
    sample: Option<usize>,
    /// The parameter values from the model.
    params: Vec<f32>,
    instrument: Box<dyn Instrument>,
}

/// The connections of the graph to the engine for one frame.
pub(crate) struct FrameIo<'a> {
    /// The queue to the MIDI output thread.
    pub midi_out: &'a mut Producer<TimedMidi>,
    /// The output time of the current frame in nanoseconds of the MIDI clock.
    pub time: u64,
}

/// A track in the render graph.
struct TrackNode {
    id: TrackId,
    /// The arrangement clip.
    player: Option<ClipPlayer>,
    /// The instrument of a MIDI track.
    instrument: Option<InstrumentNode>,
    /// The MIDI clip on the timeline.
    midi_player: Option<MidiPlayer>,
    /// Tells if the track gets the MIDI input.
    armed: bool,
    /// Tells if the notes of the track also go to the MIDI output.
    midi_out: bool,
    /// The note events of the current frame.
    notes: NoteBuffer,
    session: SessionLane,
    /// The test device: a pure delay that reports its latency.
    device: DelayLine,
    /// The delay that brings this track to the latency of the slowest track.
    compensation: DelayLine,
    strip: ChannelStrip,
    sends: Vec<SendNode>,
}

/// A return track in the render graph.
struct ReturnNode {
    id: ReturnId,
    strip: ChannelStrip,
    /// The sum of the sends for the current frame.
    input: (f32, f32),
}

/// The compiled mix. The engine processes it one frame at a time.
pub struct RenderGraph {
    sample_rate: u32,
    tracks: Vec<TrackNode>,
    returns: Vec<ReturnNode>,
    master: ChannelStrip,
    /// The largest track latency in frames.
    latency: u32,
}

impl std::fmt::Debug for RenderGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderGraph")
            .field("tracks", &self.tracks.len())
            .field("returns", &self.returns.len())
            .field("latency", &self.latency)
            .finish_non_exhaustive()
    }
}

/// Compile the project into a render graph for a sample rate in Hz.
///
/// Call this in the UI thread: it allocates. A clip with a different sample
/// rate does not play: its track is silent until the import for this rate is
/// ready.
pub fn compile(project: &Project, sample_rate: u32) -> Box<RenderGraph> {
    let rate = sample_rate as f32;
    let send_ramp = SmoothedValue::ramp_samples_for(SEND_RAMP_SECONDS, rate);
    let latency = project
        .tracks()
        .iter()
        .map(|t| t.test_latency)
        .max()
        .unwrap_or(0);

    let tracks = project
        .tracks()
        .iter()
        .map(|track| {
            let player = track
                .clip
                .as_ref()
                .filter(|clip| clip.sample_rate == sample_rate)
                .map(|clip| ClipPlayer::new(clip.source.clone(), clip.params, rate));
            let sends = project
                .returns()
                .iter()
                .map(|ret| {
                    let send = track.sends.iter().find(|s| s.target == ret.id);
                    SendNode {
                        level: SmoothedValue::new(
                            send.map_or(0.0, |s| s.level.max(0.0)),
                            send_ramp,
                        ),
                        pre_fader: send.is_some_and(|s| s.pre_fader),
                    }
                })
                .collect();
            TrackNode {
                id: track.id,
                player,
                instrument: track
                    .instrument
                    .as_ref()
                    .map(|model| instrument_node(model, sample_rate)),
                midi_player: track
                    .midi_clip
                    .as_ref()
                    .map(|clip| MidiPlayer::new(Arc::clone(&clip.clip), clip.start, clip.length)),
                armed: track.armed,
                midi_out: track.midi_out,
                notes: NoteBuffer::default(),
                session: SessionLane::new(track, sample_rate),
                device: DelayLine::new(track.test_latency as usize),
                compensation: DelayLine::new((latency - track.test_latency) as usize),
                strip: ChannelStrip::new(&track.channel, rate),
                sends,
            }
        })
        .collect();

    let returns = project
        .returns()
        .iter()
        .map(|ret| ReturnNode {
            id: ret.id,
            strip: ChannelStrip::new(&ret.channel, rate),
            input: (0.0, 0.0),
        })
        .collect();

    let mut graph = Box::new(RenderGraph {
        sample_rate,
        tracks,
        returns,
        master: ChannelStrip::new(project.master(), rate),
        latency,
    });
    graph.update_solo();
    graph
}

/// Make the instrument of a MIDI track. A sampler sample with a different
/// sample rate is not used: the sampler is silent until the import for this
/// rate is ready.
fn instrument_node(model: &InstrumentModel, sample_rate: u32) -> InstrumentNode {
    let rate = sample_rate as f32;
    let sample = model
        .sample
        .as_ref()
        .map(|s| &s.buffer)
        .filter(|buffer| buffer.sample_rate() == sample_rate)
        .cloned();
    let instrument: Box<dyn Instrument> = match model.kind {
        InstrumentKind::Synth => Box::new(Synth::new(rate, &model.params)),
        InstrumentKind::Sampler => Box::new(Sampler::new(rate, &model.params, sample.clone())),
    };
    InstrumentNode {
        kind: model.kind,
        sample: sample.map(|buffer| Arc::as_ptr(&buffer) as usize),
        params: model.params.clone(),
        instrument,
    }
}

impl RenderGraph {
    /// Make a graph without tracks and return tracks.
    pub fn empty(sample_rate: u32) -> Box<Self> {
        compile(&Project::new(), sample_rate)
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The number of tracks.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// The number of return tracks.
    pub fn return_count(&self) -> usize {
        self.returns.len()
    }

    /// The largest track latency in frames.
    pub fn latency(&self) -> u32 {
        self.latency
    }

    /// Continue the play state of `old`: clip voices, instrument voices, ramps,
    /// delay lines and meters.
    ///
    /// The audio thread calls this on a graph swap. It does not allocate. An
    /// instrument of the same kind (and the same sample) moves from `old` to
    /// this graph with its voices, and gets the new parameter values. The
    /// instrument of this graph goes to `old`, which the UI thread frees.
    pub(crate) fn take_state_from(&mut self, old: &mut RenderGraph) {
        for track in &mut self.tracks {
            let Some(previous) = old.tracks.iter_mut().find(|t| t.id == track.id) else {
                continue;
            };
            if let (Some(player), Some(old_player)) = (&mut track.player, &previous.player) {
                player.take_state_from(old_player);
            }
            let mut moved = false;
            if let (Some(node), Some(old_node)) = (&mut track.instrument, &mut previous.instrument)
                && node.kind == old_node.kind
                && node.sample == old_node.sample
            {
                std::mem::swap(&mut node.instrument, &mut old_node.instrument);
                for (index, value) in node.params.iter().enumerate() {
                    node.instrument.set_param(index, *value);
                }
                moved = true;
            }
            let mut kept_notes = match (&mut track.midi_player, &previous.midi_player) {
                (Some(player), Some(old_player)) => player.take_state_from(old_player),
                (None, Some(old_player)) => old_player.is_quiet(),
                _ => true,
            };
            kept_notes &= track.session.take_state_from(&previous.session);
            if moved
                && !kept_notes
                && let Some(node) = &mut track.instrument
            {
                // A clip that played notes is gone: end the notes, so none hangs.
                node.instrument.release_all();
            }
            track.device.copy_state_from(&previous.device);
            track.compensation.copy_state_from(&previous.compensation);
            track.strip.take_state_from(&previous.strip);
            for (send, ret) in track.sends.iter_mut().zip(&self.returns) {
                let old_index = old.returns.iter().position(|r| r.id == ret.id);
                if let Some(old_send) = old_index.and_then(|i| previous.sends.get(i)) {
                    send.level = continued(old_send.level, send.level.target());
                }
            }
        }
        for ret in &mut self.returns {
            if let Some(previous) = old.returns.iter().find(|r| r.id == ret.id) {
                ret.strip.take_state_from(&previous.strip);
            }
        }
        self.master.take_state_from(&old.master);
        self.update_solo();
    }

    /// Change a value of a mixer channel. Give `false` if the channel does not exist.
    pub(crate) fn set_channel(&mut self, target: ChannelTarget, param: ChannelParam) -> bool {
        let strip = match target {
            ChannelTarget::Track(id) => self
                .tracks
                .iter_mut()
                .find(|t| t.id == id)
                .map(|t| &mut t.strip),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.strip),
            ChannelTarget::Master => Some(&mut self.master),
        };
        let Some(strip) = strip else {
            return false;
        };
        strip.set(param);
        if matches!(param, ChannelParam::Mute(_) | ChannelParam::Solo(_)) {
            self.update_solo();
        }
        true
    }

    /// Change a send. Give `false` if the track or the return track is not in the graph.
    pub(crate) fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> bool {
        let Some(index) = self.returns.iter().position(|r| r.id == target) else {
            return false;
        };
        let Some(send) = self
            .tracks
            .iter_mut()
            .find(|t| t.id == track)
            .and_then(|t| t.sends.get_mut(index))
        else {
            return false;
        };
        send.level.set_target(level.max(0.0));
        send.pre_fader = pre_fader;
        true
    }

    /// Change the clip settings of a track. Give `false` if the track has no clip.
    pub(crate) fn set_clip_params(&mut self, track: TrackId, params: ClipParams) -> bool {
        match self
            .tracks
            .iter_mut()
            .find(|t| t.id == track)
            .and_then(|t| t.player.as_mut())
        {
            Some(player) => {
                player.set_params(params);
                true
            }
            None => false,
        }
    }

    fn track_mut(&mut self, track: TrackId) -> Option<&mut TrackNode> {
        self.tracks.iter_mut().find(|t| t.id == track)
    }

    /// Change a parameter of the instrument of a track.
    pub(crate) fn set_instrument_param(&mut self, track: TrackId, index: usize, value: f32) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut()) {
            if let Some(stored) = node.params.get_mut(index) {
                *stored = value;
            }
            node.instrument.set_param(index, value);
        }
    }

    /// Arm a track for the MIDI input, or disarm it. A disarmed track ends its input notes.
    pub(crate) fn set_armed(&mut self, track: TrackId, armed: bool) {
        if let Some(node) = self.track_mut(track) {
            if node.armed
                && !armed
                && let Some(instrument) = &mut node.instrument
            {
                instrument.instrument.release_all();
            }
            node.armed = armed;
        }
    }

    /// Send the notes of a track to the MIDI output, or stop it.
    pub(crate) fn set_midi_out(&mut self, track: TrackId, enabled: bool) {
        if let Some(node) = self.track_mut(track) {
            node.midi_out = enabled;
        }
    }

    /// Start to record into a slot of a track at the next grid step.
    pub(crate) fn record_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.record(slot, now);
        }
    }

    /// Play a slot clip at once, as if it started at `tick`.
    pub(crate) fn play_slot_from(&mut self, track: TrackId, slot: usize, tick: f64) {
        if let Some(lane) = self.session_mut(track) {
            lane.play_from(slot, tick);
        }
    }

    /// Give a MIDI input message to the armed tracks. `position` is the
    /// transport position in ticks. A track that records gives the note to
    /// `record`.
    pub(crate) fn midi_input(
        &mut self,
        message: MidiMessage,
        position: f64,
        mut record: impl FnMut(TrackId, RecordedEvent),
    ) {
        let (pitch, velocity) = match message {
            MidiMessage::NoteOn {
                pitch, velocity, ..
            } => (pitch, velocity),
            MidiMessage::NoteOff { pitch, .. } => (pitch, 0),
            MidiMessage::ControlChange { .. } => return,
        };
        for track in self
            .tracks
            .iter_mut()
            .filter(|t| t.armed && t.instrument.is_some())
        {
            if velocity > 0 {
                track.notes.note_on(pitch, velocity);
            } else {
                track.notes.note_off(pitch);
            }
            if track.session.recording_slot().is_some() {
                let tick = position;
                record(
                    track.id,
                    RecordedEvent {
                        tick,
                        pitch,
                        velocity,
                    },
                );
            }
        }
    }

    /// Give the recordings that ended. `report` gives `false` if it cannot take more now.
    pub(crate) fn take_recordings(
        &mut self,
        mut report: impl FnMut(TrackId, FinishedRecording) -> bool,
    ) {
        for track in &mut self.tracks {
            if let Some(finished) = track.session.take_finished()
                && !report(track.id, finished)
            {
                // Keep it for the next block: give it back to the lane.
                track.session.keep_finished(finished);
            }
        }
    }

    fn session_mut(&mut self, track: TrackId) -> Option<&mut SessionLane> {
        self.tracks
            .iter_mut()
            .find(|t| t.id == track)
            .map(|t| &mut t.session)
    }

    /// Handle a press on a clip slot. `now` fires the action at the next frame.
    pub(crate) fn press_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.press(slot, now);
        }
    }

    /// Handle the release of a clip slot.
    pub(crate) fn release_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.release(slot, now);
        }
    }

    /// Change the launch mode of a clip slot.
    pub(crate) fn set_slot_mode(&mut self, track: TrackId, slot: usize, mode: LaunchMode) {
        if let Some(lane) = self.session_mut(track) {
            lane.set_mode(slot, mode);
        }
    }

    /// Launch all slots of a scene. Tracks with an empty slot stop.
    pub(crate) fn launch_scene(&mut self, scene: usize, now: bool) {
        for track in &mut self.tracks {
            track.session.launch(scene, now);
        }
    }

    /// Stop the session clip of a track, or of all tracks for `None`.
    pub(crate) fn stop_clips(&mut self, track: Option<TrackId>, now: bool) {
        for node in &mut self.tracks {
            if track.is_none_or(|id| id == node.id) {
                node.session.stop(now);
            }
        }
    }

    /// Stop all session clips now and play the arrangement clips again.
    pub(crate) fn back_to_arrangement(&mut self) {
        for track in &mut self.tracks {
            track.session.back_to_arrangement();
        }
    }

    /// Give the session state of each track that changed. `report` gives `false`
    /// if it cannot take more now.
    pub(crate) fn report_session(&mut self, mut report: impl FnMut(TrackId, LaneStatus) -> bool) {
        for track in &mut self.tracks {
            let id = track.id;
            track.session.report_change(|status| report(id, status));
        }
    }

    /// Calculate the solo state of the tracks and of the return tracks again.
    ///
    /// A soloed track silences the tracks without solo. A soloed return track
    /// silences the return tracks without solo. The two groups are separate.
    fn update_solo(&mut self) {
        let track_solo = self.tracks.iter().any(|t| t.strip.is_solo());
        let return_solo = self.returns.iter().any(|r| r.strip.is_solo());
        for track in &mut self.tracks {
            track.strip.update_activity(track_solo);
        }
        for ret in &mut self.returns {
            ret.strip.update_activity(return_solo);
        }
        self.master.update_activity(false);
    }

    /// Give the meter levels of all channels to `report` and start new meter intervals.
    pub(crate) fn take_meters(&mut self, mut report: impl FnMut(ChannelTarget, MeterLevels)) {
        for track in &mut self.tracks {
            report(ChannelTarget::Track(track.id), track.strip.meter.take());
        }
        for ret in &mut self.returns {
            report(ChannelTarget::Return(ret.id), ret.strip.meter.take());
        }
        report(ChannelTarget::Master, self.master.meter.take());
    }

    /// Process one frame. Give the output of the master channel.
    ///
    /// `grid` is the launch grid step in ticks, or `None` for launches at once.
    /// Note events of tracks with MIDI output go to `io`.
    pub(crate) fn process_frame(
        &mut self,
        transport: &TransportFrame,
        grid: Option<f64>,
        io: &mut FrameIo<'_>,
    ) -> (f32, f32) {
        // The players read ahead by the graph latency. The delays bring them back in time.
        let ahead = TransportFrame {
            position: transport.position + f64::from(self.latency) / transport.samples_per_tick,
            ..*transport
        };
        for ret in &mut self.returns {
            ret.input = (0.0, 0.0);
        }

        let mut sum = (0.0, 0.0);
        for track in &mut self.tracks {
            let level = track.session.next_arrangement_level();
            let (arr_left, arr_right) = track
                .player
                .as_mut()
                .map_or((0.0, 0.0), |player| player.next_frame(&ahead));
            if let Some(player) = &mut track.midi_player {
                player.set_enabled(track.session.is_arrangement());
                player.next_frame(&ahead, &mut track.notes);
            }
            let (session_left, session_right) =
                track.session.process(&ahead, grid, &mut track.notes);
            let (inst_left, inst_right) = match &mut track.instrument {
                Some(node) => {
                    for event in track.notes.events() {
                        if event.velocity > 0 {
                            node.instrument.note_on(event.pitch, event.velocity);
                        } else {
                            node.instrument.note_off(event.pitch);
                        }
                        if track.midi_out {
                            let message = if event.velocity > 0 {
                                MidiMessage::NoteOn {
                                    channel: 0,
                                    pitch: event.pitch,
                                    velocity: event.velocity,
                                }
                            } else {
                                MidiMessage::NoteOff {
                                    channel: 0,
                                    pitch: event.pitch,
                                }
                            };
                            // A full queue drops the message: the output thread is slow.
                            let _ = io.midi_out.push(TimedMidi {
                                time: io.time,
                                message,
                            });
                        }
                    }
                    node.instrument.next_frame()
                }
                None => (0.0, 0.0),
            };
            track.notes.clear();
            let left = arr_left * level + session_left + inst_left;
            let right = arr_right * level + session_right + inst_right;
            let (left, right) = track.device.process(left, right);
            let (left, right) = track.compensation.process(left, right);
            let (pre, post) = track.strip.process(left, right);
            for (send, ret) in track.sends.iter_mut().zip(&mut self.returns) {
                let level = send.level.next_value();
                let source = if send.pre_fader { pre } else { post };
                ret.input.0 += source.0 * level;
                ret.input.1 += source.1 * level;
            }
            sum.0 += post.0;
            sum.1 += post.1;
        }
        for ret in &mut self.returns {
            let (_, post) = ret.strip.process(ret.input.0, ret.input.1);
            sum.0 += post.0;
            sum.1 += post.1;
        }
        self.master.process(sum.0, sum.1).1
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::{TempoMap, TimeSignature};
    use sounder_model::{ClipModel, ClipSource};

    use super::*;
    use crate::transport::{LoopRange, Transport};

    const RATE: u32 = 48_000;

    /// Add a track with a constant clip of `value` on both sides, without fades.
    fn add_constant_track(project: &mut Project, value: f32, start: f64) -> TrackId {
        let buffer = AudioBuffer::new(RATE, vec![vec![value; 48_000], vec![value; 48_000]]);
        let params = ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(48_000, start, RATE as f32)
        };
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: RATE,
            params,
        };
        project.add_track("t", None, Some(clip))
    }

    fn playing_transport() -> Transport {
        let mut transport = Transport::new(
            TempoMap::new(f64::from(RATE), 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3_840.0).unwrap(),
            false,
        );
        transport.play();
        transport
    }

    /// Run the graph with a transport for `frames` frames. Give the left output.
    fn run(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> Vec<f32> {
        let (mut midi_out, _midi_rx) = rtrb::RingBuffer::new(16);
        (0..frames)
            .map(|_| {
                let frame = TransportFrame {
                    playing: transport.is_playing(),
                    position: transport.position(),
                    generation: transport.generation(),
                    samples_per_tick: transport.samples_per_tick(),
                    loop_start: transport.active_loop_start(),
                };
                transport.step();
                let mut io = FrameIo {
                    midi_out: &mut midi_out,
                    time: 0,
                };
                graph.process_frame(&frame, None, &mut io).0
            })
            .collect()
    }

    fn last(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> f32 {
        run(graph, transport, frames).pop().unwrap()
    }

    #[test]
    fn tracks_sum_into_master() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.25, 0.0);
        add_constant_track(&mut project, 0.125, 0.0);
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.375).abs() < 1e-6);
    }

    #[test]
    fn master_volume_applies_to_sum() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.5, 0.0);
        project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.5;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn pre_fader_send_ignores_volume_and_mute() {
        // A muted track at volume 0.5: only the pre-fader send reaches the return.
        for (pre_fader, expected) in [(false, 0.0), (true, 0.25)] {
            let mut project = Project::new();
            let track = add_constant_track(&mut project, 0.5, 0.0);
            let ret = project.add_return("A");
            project.set_send(track, ret, 0.5, pre_fader);
            project
                .channel_mut(ChannelTarget::Track(track))
                .unwrap()
                .volume = 0.5;
            let mut graph = compile(&project, RATE);
            graph.set_channel(ChannelTarget::Track(track), ChannelParam::Mute(true));
            let out = last(&mut graph, &mut playing_transport(), 2_000);
            assert!(
                (out - expected).abs() < 1e-6,
                "pre_fader {pre_fader}: {out}"
            );
        }
    }

    #[test]
    fn send_adds_return_to_master() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.25, 0.0);
        let ret = project.add_return("A");
        project.set_send(track, ret, 1.0, false);
        let mut graph = compile(&project, RATE);
        // Dry 0.25 plus the return 0.25.
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn solo_silences_other_tracks_but_not_returns() {
        let mut project = Project::new();
        let a = add_constant_track(&mut project, 0.25, 0.0);
        let b = add_constant_track(&mut project, 0.125, 0.0);
        let ret = project.add_return("A");
        project.set_send(a, ret, 1.0, false);
        let mut graph = compile(&project, RATE);
        graph.set_channel(ChannelTarget::Track(b), ChannelParam::Solo(true));
        // Track a is silent (no solo), so its post-fader send is silent too.
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.125).abs() < 1e-6);
    }

    #[test]
    fn latency_compensation_aligns_tracks_with_transport() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.25, 960.0); // sample 24000
        let slow = add_constant_track(&mut project, 0.125, 960.0);
        project.track_mut(slow).unwrap().test_latency = 100;
        let mut graph = compile(&project, RATE);
        assert_eq!(graph.latency(), 100);
        let out = run(&mut graph, &mut playing_transport(), 25_000);
        assert_eq!(out[23_999], 0.0);
        assert!(
            (out[24_000] - 0.375).abs() < 1e-6,
            "both tracks start in time"
        );
    }

    #[test]
    fn clip_with_other_sample_rate_is_silent() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.5, 0.0);
        let mut graph = compile(&project, 44_100);
        assert_eq!(last(&mut graph, &mut playing_transport(), 1_000), 0.0);
    }

    #[test]
    fn swap_keeps_playing_without_restart() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        let mut transport = playing_transport();
        let mut old = compile(&project, RATE);
        run(&mut old, &mut transport, 1_000);

        // A structural change: a new return track. The clip continues at full level.
        project.add_return("A");
        let mut new = compile(&project, RATE);
        new.take_state_from(&mut old);
        let out = run(&mut new, &mut transport, 100);
        assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert_eq!(new.return_count(), 1);
        assert!(new.set_send(track, project.returns()[0].id, 0.5, false));
    }

    #[test]
    fn meters_report_each_channel() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.add_return("A");
        let mut graph = compile(&project, RATE);
        run(&mut graph, &mut playing_transport(), 1_000);
        let mut reports = Vec::new();
        graph.take_meters(|target, levels| reports.push((target, levels)));
        assert_eq!(reports.len(), 3);
        assert_eq!(reports[0].0, ChannelTarget::Track(track));
        assert!((reports[0].1.peak[0] - 0.5).abs() < 1e-6);
        assert_eq!(reports[2].0, ChannelTarget::Master);
    }

    #[test]
    fn missing_targets_are_rejected() {
        let mut graph = RenderGraph::empty(RATE);
        assert!(!graph.set_channel(ChannelTarget::Track(TrackId(1)), ChannelParam::Mute(true)));
        assert!(!graph.set_send(TrackId(1), ReturnId(1), 1.0, false));
        assert!(graph.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.5)));
    }
}

//! The engine: makes the output samples for each block.

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_core::time::{DEFAULT_TEMPO, TempoMap, TimeSignature};
use sounder_dsp::{DEFAULT_CEILING, Limiter, SineOscillator, SmoothedValue};
use sounder_model::{ChannelTarget, ClipParams, LaunchMode, Quantization, ReturnId, TrackId};

use crate::clip::TransportFrame;
use crate::graph::RenderGraph;
use crate::metronome::Metronome;
use crate::mixer::{ChannelParam, MeterLevels};
use crate::session::LaneStatus;
use crate::transport::{LoopRange, Transport};

/// The lowest tone frequency in Hz.
pub const MIN_FREQUENCY: f32 = 20.0;

/// The highest tone frequency in Hz. The engine also keeps the frequency below
/// the Nyquist frequency of the device.
pub const MAX_FREQUENCY: f32 = 20_000.0;

/// The number of old graphs that the return queue holds.
const RETURN_QUEUE_CAPACITY: usize = 64;

/// The number of commands that the command queue holds.
const COMMAND_QUEUE_CAPACITY: usize = 1024;

/// The number of status messages that the status queue holds. The meters
/// send one message for each channel in each meter interval.
const STATUS_QUEUE_CAPACITY: usize = 8192;

/// The time between two meter reports in seconds.
const METER_INTERVAL_SECONDS: f32 = 0.03;

/// The length of a parameter ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The highest frequency as a part of the sample rate. 0.5 is the Nyquist frequency.
const MAX_FREQUENCY_RATIO: f32 = 0.45;

/// The default loop length in bars.
const DEFAULT_LOOP_BARS: u32 = 4;

/// A command from the UI thread to the engine.
#[derive(Debug)]
pub enum Command {
    /// Change the tone frequency in Hz. The engine clamps the value.
    SetFrequency(f32),
    /// Change the tone volume as a linear gain in `0.0..=1.0`. The engine clamps the value.
    SetVolume(f32),
    /// Start to play from the current position.
    Play,
    /// Stop. If the transport is already stopped, go to the start of the timeline.
    Stop,
    /// Go to a position in ticks.
    Locate(f64),
    /// Change the tempo in quarter notes per minute. The engine clamps the value.
    SetTempo(f64),
    /// Change the time signature.
    SetTimeSignature(TimeSignature),
    /// Change the loop range.
    SetLoopRange(LoopRange),
    /// Turn the loop on or off.
    SetLoopEnabled(bool),
    /// Turn the metronome on or off.
    SetMetronome(bool),
    /// Use a new render graph. The old graph comes back through
    /// [`EngineHandle::pop_returned`]. Use it for structural changes: tracks,
    /// return tracks and latency.
    SwapGraph(Box<RenderGraph>),
    /// Change a value of a mixer channel.
    SetChannel(ChannelTarget, ChannelParam),
    /// Change a send from a track to a return track.
    SetSend {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The send level as a linear gain.
        level: f32,
        /// Tells if the send takes the signal before the channel.
        pre_fader: bool,
    },
    /// Change the clip settings of a track.
    SetClipParams(TrackId, ClipParams),
    /// Press a clip slot (track, scene index). The launch mode of the slot
    /// gives the effect. A press with the transport stopped starts the
    /// transport and acts at once.
    PressSlot(TrackId, usize),
    /// Release a clip slot (track, scene index). Gate and repeat slots stop.
    ReleaseSlot(TrackId, usize),
    /// Change the launch mode of a clip slot (track, scene index).
    SetSlotMode(TrackId, usize, LaunchMode),
    /// Launch all slots of a scene. Tracks with an empty slot stop.
    LaunchScene(usize),
    /// Stop the session clip of a track, or of all tracks for `None`, at the next grid step.
    StopClips(Option<TrackId>),
    /// Stop all session clips now and play the arrangement clips again.
    BackToArrangement,
    /// Change the launch grid.
    SetLaunchQuantization(Quantization),
}

/// A status message from the engine to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// The status after one block.
    Block(BlockStatus),
    /// The meter levels of one channel over the last meter interval.
    Meter(ChannelTarget, MeterLevels),
    /// The new session state of a track. The engine sends it after each change
    /// and after each graph swap.
    Session(TrackId, LaneStatus),
}

/// The status of the engine after one block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockStatus {
    /// The highest absolute output sample value in the block, as a linear gain.
    pub peak: f32,
    /// Tells if the transport plays.
    pub playing: bool,
    /// The play position in ticks at the end of the block.
    pub position: f64,
    /// The gain of the output limiter at the end of the block. 1.0 means no reduction.
    pub limiter_gain: f32,
}

/// The parameters of the test tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneParams {
    /// The frequency in Hz.
    pub frequency: f32,
    /// The volume as a linear gain in `0.0..=1.0`. 0 turns the tone off.
    pub volume: f32,
}

impl Default for ToneParams {
    fn default() -> Self {
        Self {
            frequency: 440.0,
            volume: 0.0,
        }
    }
}

/// The start state of a new engine.
///
/// The UI thread keeps a copy of these values. When the audio device changes,
/// a new engine starts with the copy and continues at the same position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSettings {
    /// The test tone.
    pub tone: ToneParams,
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// The time signature.
    pub time_signature: TimeSignature,
    /// The loop range.
    pub loop_range: LoopRange,
    /// Tells if the loop is on.
    pub loop_enabled: bool,
    /// Tells if the metronome is on.
    pub metronome: bool,
    /// The start position in ticks.
    pub position: f64,
    /// Tells if the transport plays at the start.
    pub playing: bool,
    /// The grid for clip launches and clip stops.
    pub launch_quantization: Quantization,
}

impl Default for EngineSettings {
    fn default() -> Self {
        let time_signature = TimeSignature::default();
        let loop_end = f64::from(time_signature.ticks_per_bar() * DEFAULT_LOOP_BARS);
        Self {
            tone: ToneParams::default(),
            tempo: DEFAULT_TEMPO,
            time_signature,
            loop_range: LoopRange::new(0.0, loop_end).expect("the default loop range is valid"),
            loop_enabled: false,
            metronome: true,
            position: 0.0,
            playing: false,
            launch_quantization: Quantization::default(),
        }
    }
}

/// The UI thread side of the engine queues.
pub struct EngineHandle {
    commands: Producer<Command>,
    status: Consumer<Status>,
    returned: Consumer<Box<RenderGraph>>,
}

impl EngineHandle {
    /// Send a command to the engine.
    ///
    /// # Errors
    ///
    /// Gives the command back if the command queue is full.
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| c)
    }

    /// Give the next status message, or `None` if the status queue is empty.
    pub fn pop_status(&mut self) -> Option<Status> {
        self.status.pop().ok()
    }

    /// Give the next old render graph that the engine replaced.
    ///
    /// Drop the returned graphs in the UI thread: thus the audio thread never frees memory.
    pub fn pop_returned(&mut self) -> Option<Box<RenderGraph>> {
        self.returned.pop().ok()
    }
}

/// The real-time engine. The audio thread owns it.
pub struct Engine {
    max_frequency: f32,
    oscillator: SineOscillator,
    frequency: SmoothedValue,
    volume: SmoothedValue,
    transport: Transport,
    metronome: Metronome,
    graph: Box<RenderGraph>,
    limiter: Limiter,
    launch_quantization: Quantization,
    meter_interval: usize,
    frames_since_meters: usize,
    commands: Consumer<Command>,
    status: Producer<Status>,
    returned: Producer<Box<RenderGraph>>,
}

impl Engine {
    /// Make an engine with an empty render graph, and its handle.
    ///
    /// The tone volume starts at 0 and moves to `settings.tone.volume` in a
    /// short ramp. Thus the start of the output has no click.
    pub fn new(sample_rate: f32, settings: &EngineSettings) -> (Self, EngineHandle) {
        let (command_tx, command_rx) = RingBuffer::new(COMMAND_QUEUE_CAPACITY);
        let (status_tx, status_rx) = RingBuffer::new(STATUS_QUEUE_CAPACITY);
        let (returned_tx, returned_rx) = RingBuffer::new(RETURN_QUEUE_CAPACITY);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let max_frequency = MAX_FREQUENCY.min(sample_rate * MAX_FREQUENCY_RATIO);
        let tone = settings.tone;

        let mut transport = Transport::new(
            TempoMap::new(f64::from(sample_rate), settings.tempo),
            settings.time_signature,
            settings.loop_range,
            settings.loop_enabled,
        );
        transport.locate(settings.position);
        if settings.playing {
            transport.play();
        }

        let mut engine = Self {
            max_frequency,
            oscillator: SineOscillator::new(sample_rate),
            frequency: SmoothedValue::new(tone.frequency.clamp(MIN_FREQUENCY, max_frequency), ramp),
            volume: SmoothedValue::new(0.0, ramp),
            transport,
            metronome: Metronome::new(sample_rate, settings.metronome),
            graph: RenderGraph::empty(sample_rate as u32),
            limiter: Limiter::new(sample_rate, DEFAULT_CEILING),
            launch_quantization: settings.launch_quantization,
            meter_interval: (METER_INTERVAL_SECONDS * sample_rate) as usize,
            frames_since_meters: 0,
            commands: command_rx,
            status: status_tx,
            returned: returned_tx,
        };
        engine.volume.set_target(tone.volume.clamp(0.0, 1.0));

        let handle = EngineHandle {
            commands: command_tx,
            status: status_rx,
            returned: returned_rx,
        };
        (engine, handle)
    }

    /// Set the render graph before the engine goes to the audio thread.
    ///
    /// This drops the old graph: do not call it in the audio thread. Use
    /// [`Command::SwapGraph`] there.
    pub fn set_graph(&mut self, graph: Box<RenderGraph>) {
        self.graph = graph;
    }

    /// The current render graph.
    pub fn graph(&self) -> &RenderGraph {
        &self.graph
    }

    /// Fill one block of interleaved output samples.
    ///
    /// The engine first applies all commands in the queue. Then it processes
    /// the render graph, adds the metronome and the test tone, and sends the
    /// result through the output limiter. Channel 1 gets the left side,
    /// channel 2 gets the right side and other channels are silent. A mono
    /// device gets the mean of both sides. The length of `output` must be a
    /// multiple of `channels`.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        self.apply_commands();

        let grid = self.launch_quantization.ticks(self.transport.signature());
        let mut peak = 0.0_f32;
        let mut frames = 0;
        for frame in output.chunks_exact_mut(channels.max(1)) {
            let transport = TransportFrame {
                playing: self.transport.is_playing(),
                position: self.transport.position(),
                generation: self.transport.generation(),
                samples_per_tick: self.transport.samples_per_tick(),
                loop_start: self.transport.active_loop_start(),
            };
            if let Some(beat) = self.transport.step() {
                self.metronome.on_beat(beat);
            }
            let tone =
                self.oscillator.next_sample(self.frequency.next_value()) * self.volume.next_value();
            let mono = tone + self.metronome.next_sample();
            let (mix_left, mix_right) = self.graph.process_frame(&transport, grid);
            let (left, right) = self.limiter.process(mix_left + mono, mix_right + mono);
            write_frame(frame, left, right);
            peak = peak.max(left.abs()).max(right.abs());
            frames += 1;
        }

        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Block(BlockStatus {
            peak,
            playing: self.transport.is_playing(),
            position: self.transport.position(),
            limiter_gain: self.limiter.gain(),
        }));

        let status = &mut self.status;
        self.graph
            .report_session(|track, lane| status.push(Status::Session(track, lane)).is_ok());

        self.frames_since_meters += frames;
        if self.frames_since_meters >= self.meter_interval {
            self.frames_since_meters = 0;
            let status = &mut self.status;
            self.graph.take_meters(|target, levels| {
                let _ = status.push(Status::Meter(target, levels));
            });
        }
    }

    /// Apply all commands that are in the queue now.
    fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::SetFrequency(hz) => {
                    self.frequency
                        .set_target(hz.clamp(MIN_FREQUENCY, self.max_frequency));
                }
                Command::SetVolume(gain) => self.volume.set_target(gain.clamp(0.0, 1.0)),
                Command::Play => self.transport.play(),
                Command::Stop => self.transport.stop(),
                Command::Locate(ticks) => self.transport.locate(ticks),
                Command::SetTempo(tempo) => self.transport.set_tempo(tempo),
                Command::SetTimeSignature(signature) => self.transport.set_signature(signature),
                Command::SetLoopRange(range) => self.transport.set_loop_range(range),
                Command::SetLoopEnabled(enabled) => self.transport.set_loop_enabled(enabled),
                Command::SetMetronome(enabled) => self.metronome.set_enabled(enabled),
                Command::SwapGraph(mut graph) => {
                    graph.take_state_from(&self.graph);
                    let old = std::mem::replace(&mut self.graph, graph);
                    self.return_graph(old);
                }
                Command::SetChannel(target, param) => {
                    self.graph.set_channel(target, param);
                }
                Command::SetSend {
                    track,
                    target,
                    level,
                    pre_fader,
                } => {
                    self.graph.set_send(track, target, level, pre_fader);
                }
                Command::SetClipParams(id, params) => {
                    self.graph.set_clip_params(id, params);
                }
                Command::PressSlot(track, slot) => {
                    let now = self.start_transport();
                    self.graph.press_slot(track, slot, now);
                }
                Command::ReleaseSlot(track, slot) => {
                    let now = !self.transport.is_playing();
                    self.graph.release_slot(track, slot, now);
                }
                Command::SetSlotMode(track, slot, mode) => {
                    self.graph.set_slot_mode(track, slot, mode);
                }
                Command::LaunchScene(scene) => {
                    let now = self.start_transport();
                    self.graph.launch_scene(scene, now);
                }
                Command::StopClips(track) => {
                    let now = !self.transport.is_playing();
                    self.graph.stop_clips(track, now);
                }
                Command::BackToArrangement => self.graph.back_to_arrangement(),
                Command::SetLaunchQuantization(quantization) => {
                    self.launch_quantization = quantization;
                }
            }
        }
    }

    /// Start the transport if it is stopped. Give `true` if it was stopped:
    /// then a launch acts at once, not at the next grid step.
    fn start_transport(&mut self) -> bool {
        let stopped = !self.transport.is_playing();
        if stopped {
            self.transport.play();
        }
        stopped
    }

    /// Send an old graph back to the UI thread, which frees it.
    fn return_graph(&mut self, graph: Box<RenderGraph>) {
        if let Err(rtrb::PushError::Full(graph)) = self.returned.push(graph) {
            // Never free memory in the audio thread. A leak is the smaller problem.
            std::mem::forget(graph);
        }
    }
}

/// Write the stereo signal into one frame of the device.
fn write_frame(frame: &mut [f32], left: f32, right: f32) {
    match frame {
        [mono] => *mono = 0.5 * (left + right),
        [first, second, rest @ ..] => {
            *first = left;
            *second = right;
            rest.fill(0.0);
        }
        [] => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;
    const BLOCK_FRAMES: usize = 256;

    /// Give settings with the tone on and the metronome off.
    fn tone(frequency: f32, volume: f32) -> EngineSettings {
        EngineSettings {
            tone: ToneParams { frequency, volume },
            metronome: false,
            ..EngineSettings::default()
        }
    }

    /// Give settings with the tone off and the metronome on.
    fn metronome_only() -> EngineSettings {
        EngineSettings::default()
    }

    /// Run the engine for `blocks` blocks and give the samples of the first channel.
    fn render(engine: &mut Engine, channels: usize, blocks: usize) -> Vec<f32> {
        let mut block = vec![0.0; BLOCK_FRAMES * channels];
        let mut out = Vec::with_capacity(BLOCK_FRAMES * blocks);
        for _ in 0..blocks {
            engine.process(&mut block, channels);
            out.extend(block.iter().step_by(channels));
        }
        out
    }

    fn statuses(handle: &mut EngineHandle) -> Vec<BlockStatus> {
        std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Block(block) => Some(block),
                Status::Meter(..) | Status::Session(..) => None,
            })
            .collect()
    }

    fn rising_zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    fn max_step(samples: &[f32]) -> f32 {
        samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    /// Give the start samples of the sound bursts: the first non-zero sample after silence.
    fn burst_starts(samples: &[f32]) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut silent_for = usize::MAX;
        for (n, &s) in samples.iter().enumerate() {
            if s == 0.0 {
                silent_for = silent_for.saturating_add(1);
            } else {
                // A sine crosses 0 in a click, so require a long silence before a new burst.
                if silent_for > 100 {
                    starts.push(n);
                }
                silent_for = 0;
            }
        }
        starts
    }

    #[test]
    fn writes_same_signal_to_all_channels() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        engine.process(&mut block, 2);
        for [left, right] in block.as_chunks::<2>().0 {
            assert_eq!(left, right);
        }
    }

    #[test]
    fn tone_is_off_by_default() {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &settings);
        assert!(render(&mut engine, 1, 4).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn starts_with_fade_in() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        let samples = render(&mut engine, 1, 1);
        assert_eq!(samples[0], 0.0);
        assert!(max_step(&samples) < 0.02);
    }

    #[test]
    fn sends_status_for_each_block() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.5));
        render(&mut engine, 1, 10);

        let statuses = statuses(&mut handle);
        assert_eq!(statuses.len(), 10);
        let last = statuses[statuses.len() - 1];
        assert!((last.peak - 0.5).abs() < 0.01, "last peak: {}", last.peak);
        assert!(!last.playing);
        assert_eq!(last.position, 0.0);
    }

    #[test]
    fn frequency_command_changes_pitch() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(1_000.0)).unwrap();
        render(&mut engine, 1, 10); // let the ramp end
        let one_second = render(&mut engine, 1, SAMPLE_RATE as usize / BLOCK_FRAMES);
        let cycles = rising_zero_crossings(&one_second);
        // The rendered length is a bit shorter than one second.
        assert!((990..=1_001).contains(&cycles), "cycles: {cycles}");
    }

    #[test]
    fn volume_change_has_no_click() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 1.0));
        render(&mut engine, 1, 10);
        handle.send(Command::SetVolume(0.0)).unwrap();
        let samples = render(&mut engine, 1, 10);
        // A full-scale 440 Hz sine moves at most 2 * pi * 440 / 48000 = 0.058 for each sample.
        assert!(max_step(&samples) < 0.06);
        assert_eq!(samples[samples.len() - 1], 0.0);
    }

    #[test]
    fn clamps_command_values() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(1.0e9)).unwrap();
        handle.send(Command::SetVolume(7.0)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert_eq!(engine.frequency.target(), MAX_FREQUENCY);
        assert_eq!(engine.volume.target(), 1.0);
    }

    #[test]
    fn frequency_stays_below_nyquist() {
        let (mut engine, mut handle) = Engine::new(22_050.0, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(MAX_FREQUENCY)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert!(engine.frequency.target() < 22_050.0 / 2.0);
    }

    #[test]
    fn full_command_queue_gives_command_back() {
        let (_engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
        for _ in 0..COMMAND_QUEUE_CAPACITY {
            handle.send(Command::SetVolume(0.1)).unwrap();
        }
        assert!(matches!(
            handle.send(Command::SetVolume(0.2)),
            Err(Command::SetVolume(v)) if v == 0.2
        ));
    }

    #[test]
    fn stopped_transport_is_silent() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn metronome_clicks_on_each_beat() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::Play).unwrap();
        // 120 BPM: one beat each 24000 samples. 400 blocks are 102400 samples: 5 beats.
        // A click starts with sin(0) = 0, so the first non-zero sample is one after the beat.
        let samples = render(&mut engine, 1, 400);
        assert_eq!(burst_starts(&samples), [1, 24_001, 48_001, 72_001, 96_001]);
    }

    #[test]
    fn first_beat_of_bar_is_louder() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::Play).unwrap();
        let samples = render(&mut engine, 1, 200);
        let peak = |range: &[f32]| range.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak(&samples[..2_000]) > peak(&samples[24_000..26_000]) * 1.3);
    }

    #[test]
    fn metronome_off_is_silent() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::SetMetronome(false)).unwrap();
        handle.send(Command::Play).unwrap();
        assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn status_reports_play_position() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::SetTempo(60.0)).unwrap();
        handle.send(Command::Play).unwrap();
        render(&mut engine, 1, 375); // 96000 samples: two seconds, two quarter notes at 60 BPM
        let last = statuses(&mut handle).pop().unwrap();
        assert!(last.playing);
        assert!(
            (last.position - 1_920.0).abs() < 1e-6,
            "position: {}",
            last.position
        );
    }

    #[test]
    fn new_engine_continues_from_settings() {
        let settings = EngineSettings {
            position: 960.0 * 3.0,
            playing: true,
            ..metronome_only()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        render(&mut engine, 1, 1);
        let last = statuses(&mut handle).pop().unwrap();
        assert!(last.playing);
        assert!(last.position > 960.0 * 3.0);
    }

    fn constant_project(values: &[f32]) -> sounder_model::Project {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;
        use sounder_model::{ClipModel, ClipSource};

        let mut project = sounder_model::Project::new();
        for &value in values {
            let buffer = AudioBuffer::new(48_000, vec![vec![value; 48_000], vec![-value; 48_000]]);
            let params = ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(48_000, 0.0, SAMPLE_RATE)
            };
            let clip = ClipModel {
                source: ClipSource::Memory(Arc::new(buffer)),
                sample_rate: 48_000,
                params,
            };
            project.add_track("t", None, Some(clip));
        }
        project
    }

    fn silent_settings() -> EngineSettings {
        EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        }
    }

    /// Run the engine on a stereo output. Give the left and right samples of the last frame.
    fn last_stereo_frame(engine: &mut Engine, blocks: usize) -> (f32, f32) {
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        for _ in 0..blocks {
            engine.process(&mut block, 2);
        }
        (block[block.len() - 2], block[block.len() - 1])
    }

    #[test]
    fn graph_tracks_mix_in_stereo() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let graph = crate::graph::compile(&constant_project(&[0.25, 0.125]), 48_000);
        handle.send(Command::SwapGraph(graph)).unwrap();
        handle.send(Command::Play).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 10), (0.375, -0.375));
    }

    #[test]
    fn mono_device_gets_mean_of_both_sides() {
        let mut frame = [0.0];
        write_frame(&mut frame, 0.5, 0.25);
        assert_eq!(frame, [0.375]);
        let mut frame = [9.0; 4];
        write_frame(&mut frame, 0.5, 0.25);
        assert_eq!(frame, [0.5, 0.25, 0.0, 0.0]);
    }

    #[test]
    fn channel_command_changes_level() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        handle.send(Command::Play).unwrap();
        let target = ChannelTarget::Track(TrackId(1));
        handle
            .send(Command::SetChannel(target, ChannelParam::Volume(0.5)))
            .unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 20), (0.25, -0.25));
    }

    #[test]
    fn old_graph_comes_back_to_ui_thread() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let graph = crate::graph::compile(&constant_project(&[0.5, 0.5]), 48_000);
        handle.send(Command::SwapGraph(graph)).unwrap();
        engine.process(&mut [0.0; 4], 2);
        assert_eq!(engine.graph().track_count(), 2);
        assert_eq!(handle.pop_returned().map(|g| g.track_count()), Some(0));
    }

    #[test]
    fn limiter_protects_output() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(
            &constant_project(&[0.9, 0.9, 0.9]),
            48_000,
        ));
        handle.send(Command::Play).unwrap();
        let (left, right) = last_stereo_frame(&mut engine, 20);
        assert!(left <= DEFAULT_CEILING && right >= -DEFAULT_CEILING);
        let limited = statuses(&mut handle).pop().unwrap();
        assert!(limited.limiter_gain < 0.5);
    }

    #[test]
    fn meters_arrive_in_status_queue() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        handle.send(Command::Play).unwrap();
        last_stereo_frame(&mut engine, 20); // more than 30 ms
        let meters: Vec<(ChannelTarget, MeterLevels)> = std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Meter(target, levels) => Some((target, levels)),
                Status::Block(_) | Status::Session(..) => None,
            })
            .collect();
        assert!(
            meters
                .iter()
                .any(|(t, l)| *t == ChannelTarget::Track(TrackId(1)) && l.peak[0] > 0.49)
        );
        assert!(meters.iter().any(|(t, _)| *t == ChannelTarget::Master));
    }

    #[test]
    fn clip_params_command_moves_clip() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        let moved = ClipParams {
            start: 3_840.0, // bar 2
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(48_000, 0.0, SAMPLE_RATE)
        };
        handle
            .send(Command::SetClipParams(TrackId(1), moved))
            .unwrap();
        handle.send(Command::Play).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 10), (0.0, 0.0));
    }

    #[test]
    fn slot_press_with_transport_stopped_starts_transport_and_clip_at_once() {
        use sounder_model::{LaunchMode, SlotModel};

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        project.add_scene("one");
        let clip = project.tracks()[0].clip.clone().unwrap();
        project
            .set_slot(
                TrackId(1),
                0,
                Some(SlotModel {
                    name: "loop".into(),
                    file: None,
                    clip: sounder_model::ClipModel {
                        params: ClipParams {
                            looped: true,
                            ..clip.params
                        },
                        ..clip
                    },
                    mode: LaunchMode::Trigger,
                }),
            )
            .unwrap();
        // Move the arrangement clip far away: only the session clip can sound.
        project
            .track_mut(TrackId(1))
            .unwrap()
            .clip
            .as_mut()
            .unwrap()
            .params
            .start = 1.0e6;
        engine.set_graph(crate::graph::compile(&project, 48_000));

        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 2), (0.5, -0.5));
        let sessions: Vec<_> = std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Session(track, lane) => Some((track, lane)),
                _ => None,
            })
            .collect();
        let (track, lane) = sessions.last().copied().unwrap();
        assert_eq!(track, TrackId(1));
        assert_eq!(lane.playing, Some(0));
        assert!(!lane.arrangement);
    }
}

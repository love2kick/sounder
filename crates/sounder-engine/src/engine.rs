//! The engine: makes the output samples for each block.

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_core::time::{DEFAULT_TEMPO, TempoMap, TimeSignature};
use sounder_dsp::{SineOscillator, SmoothedValue};

use crate::metronome::Metronome;
use crate::transport::{LoopRange, Transport};

/// The lowest tone frequency in Hz.
pub const MIN_FREQUENCY: f32 = 20.0;

/// The highest tone frequency in Hz. The engine also keeps the frequency below
/// the Nyquist frequency of the device.
pub const MAX_FREQUENCY: f32 = 20_000.0;

/// The number of commands that the command queue holds.
const COMMAND_QUEUE_CAPACITY: usize = 256;

/// The number of status messages that the status queue holds.
const STATUS_QUEUE_CAPACITY: usize = 1024;

/// The length of a parameter ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The highest frequency as a part of the sample rate. 0.5 is the Nyquist frequency.
const MAX_FREQUENCY_RATIO: f32 = 0.45;

/// The default loop length in bars.
const DEFAULT_LOOP_BARS: u32 = 4;

/// A command from the UI thread to the engine.
#[derive(Debug, Clone, Copy, PartialEq)]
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
}

/// A status message from the engine to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// The status after one block.
    Block(BlockStatus),
}

/// The status of the engine after one block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockStatus {
    /// The highest absolute sample value in the block, as a linear gain.
    pub peak: f32,
    /// Tells if the transport plays.
    pub playing: bool,
    /// The play position in ticks at the end of the block.
    pub position: f64,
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
        }
    }
}

/// The UI thread side of the engine queues.
pub struct EngineHandle {
    commands: Producer<Command>,
    status: Consumer<Status>,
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
}

/// The real-time engine. The audio thread owns it.
pub struct Engine {
    max_frequency: f32,
    oscillator: SineOscillator,
    frequency: SmoothedValue,
    volume: SmoothedValue,
    transport: Transport,
    metronome: Metronome,
    commands: Consumer<Command>,
    status: Producer<Status>,
}

impl Engine {
    /// Make an engine and its handle.
    ///
    /// The tone volume starts at 0 and moves to `settings.tone.volume` in a
    /// short ramp. Thus the start of the output has no click.
    pub fn new(sample_rate: f32, settings: &EngineSettings) -> (Self, EngineHandle) {
        let (command_tx, command_rx) = RingBuffer::new(COMMAND_QUEUE_CAPACITY);
        let (status_tx, status_rx) = RingBuffer::new(STATUS_QUEUE_CAPACITY);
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
            commands: command_rx,
            status: status_tx,
        };
        engine.volume.set_target(tone.volume.clamp(0.0, 1.0));

        let handle = EngineHandle {
            commands: command_tx,
            status: status_rx,
        };
        (engine, handle)
    }

    /// Fill one block of interleaved output samples.
    ///
    /// The engine first applies all commands in the queue. Then it writes the
    /// same signal to all `channels` and sends the status of the block.
    /// The length of `output` must be a multiple of `channels`.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        self.apply_commands();

        let mut peak = 0.0_f32;
        for frame in output.chunks_exact_mut(channels.max(1)) {
            if let Some(beat) = self.transport.step() {
                self.metronome.on_beat(beat);
            }
            let tone =
                self.oscillator.next_sample(self.frequency.next_value()) * self.volume.next_value();
            let value = tone + self.metronome.next_sample();
            frame.fill(value);
            peak = peak.max(value.abs());
        }

        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Block(BlockStatus {
            peak,
            playing: self.transport.is_playing(),
            position: self.transport.position(),
        }));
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
            }
        }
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
            .map(|Status::Block(status)| status)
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
        for frame in block.chunks_exact(2) {
            assert_eq!(frame[0], frame[1]);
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
        assert_eq!(
            handle.send(Command::SetVolume(0.2)),
            Err(Command::SetVolume(0.2))
        );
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
}

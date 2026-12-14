//! The engine: makes the output samples for each block.

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_dsp::{SineOscillator, SmoothedValue};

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

/// A command from the UI thread to the engine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// Change the tone frequency in Hz. The engine clamps the value.
    SetFrequency(f32),
    /// Change the output volume as a linear gain in `0.0..=1.0`. The engine clamps the value.
    SetVolume(f32),
}

/// A status message from the engine to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// The highest absolute sample value in one block, as a linear gain.
    Peak(f32),
}

/// The parameters of the test tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneParams {
    /// The frequency in Hz.
    pub frequency: f32,
    /// The volume as a linear gain in `0.0..=1.0`.
    pub volume: f32,
}

impl Default for ToneParams {
    fn default() -> Self {
        Self {
            frequency: 440.0,
            volume: 0.25,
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
    commands: Consumer<Command>,
    status: Producer<Status>,
}

impl Engine {
    /// Make an engine and its handle.
    ///
    /// The volume starts at 0 and moves to `params.volume` in a short ramp.
    /// Thus the start of the output has no click.
    pub fn new(sample_rate: f32, params: ToneParams) -> (Self, EngineHandle) {
        let (command_tx, command_rx) = RingBuffer::new(COMMAND_QUEUE_CAPACITY);
        let (status_tx, status_rx) = RingBuffer::new(STATUS_QUEUE_CAPACITY);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let max_frequency = MAX_FREQUENCY.min(sample_rate * MAX_FREQUENCY_RATIO);

        let mut engine = Self {
            max_frequency,
            oscillator: SineOscillator::new(sample_rate),
            frequency: SmoothedValue::new(
                params.frequency.clamp(MIN_FREQUENCY, max_frequency),
                ramp,
            ),
            volume: SmoothedValue::new(0.0, ramp),
            commands: command_rx,
            status: status_tx,
        };
        engine.volume.set_target(params.volume.clamp(0.0, 1.0));

        let handle = EngineHandle {
            commands: command_tx,
            status: status_rx,
        };
        (engine, handle)
    }

    /// Fill one block of interleaved output samples.
    ///
    /// The engine first applies all commands in the queue. Then it writes the
    /// same signal to all `channels` and sends the peak level of the block.
    /// The length of `output` must be a multiple of `channels`.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        self.apply_commands();

        let mut peak = 0.0_f32;
        for frame in output.chunks_exact_mut(channels.max(1)) {
            let value =
                self.oscillator.next_sample(self.frequency.next_value()) * self.volume.next_value();
            frame.fill(value);
            peak = peak.max(value.abs());
        }

        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Peak(peak));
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
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;
    const BLOCK_FRAMES: usize = 256;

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

    #[test]
    fn writes_same_signal_to_all_channels() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, ToneParams::default());
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        engine.process(&mut block, 2);
        for frame in block.chunks_exact(2) {
            assert_eq!(frame[0], frame[1]);
        }
    }

    #[test]
    fn starts_with_fade_in() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, ToneParams::default());
        let samples = render(&mut engine, 1, 1);
        assert_eq!(samples[0], 0.0);
        assert!(max_step(&samples) < 0.02);
    }

    #[test]
    fn sends_peak_for_each_block() {
        let params = ToneParams {
            frequency: 440.0,
            volume: 0.5,
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, params);
        render(&mut engine, 1, 10);

        let peaks: Vec<f32> = std::iter::from_fn(|| handle.pop_status())
            .map(|Status::Peak(p)| p)
            .collect();
        assert_eq!(peaks.len(), 10);
        let last = peaks[peaks.len() - 1];
        assert!((last - 0.5).abs() < 0.01, "last peak: {last}");
    }

    #[test]
    fn frequency_command_changes_pitch() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, ToneParams::default());
        handle.send(Command::SetFrequency(1_000.0)).unwrap();
        render(&mut engine, 1, 10); // let the ramp end
        let one_second = render(&mut engine, 1, SAMPLE_RATE as usize / BLOCK_FRAMES);
        let cycles = rising_zero_crossings(&one_second);
        // The rendered length is a bit shorter than one second.
        assert!((990..=1_001).contains(&cycles), "cycles: {cycles}");
    }

    #[test]
    fn volume_change_has_no_click() {
        let params = ToneParams {
            frequency: 440.0,
            volume: 1.0,
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, params);
        render(&mut engine, 1, 10);
        handle.send(Command::SetVolume(0.0)).unwrap();
        let samples = render(&mut engine, 1, 10);
        // A full-scale 440 Hz sine moves at most 2 * pi * 440 / 48000 = 0.058 for each sample.
        assert!(max_step(&samples) < 0.06);
        assert_eq!(samples[samples.len() - 1], 0.0);
    }

    #[test]
    fn clamps_command_values() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, ToneParams::default());
        handle.send(Command::SetFrequency(1.0e9)).unwrap();
        handle.send(Command::SetVolume(7.0)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert_eq!(engine.frequency.target(), MAX_FREQUENCY);
        assert_eq!(engine.volume.target(), 1.0);
    }

    #[test]
    fn frequency_stays_below_nyquist() {
        let (mut engine, mut handle) = Engine::new(22_050.0, ToneParams::default());
        handle.send(Command::SetFrequency(MAX_FREQUENCY)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert!(engine.frequency.target() < 22_050.0 / 2.0);
    }

    #[test]
    fn full_command_queue_gives_command_back() {
        let (_engine, mut handle) = Engine::new(SAMPLE_RATE, ToneParams::default());
        for _ in 0..COMMAND_QUEUE_CAPACITY {
            handle.send(Command::SetVolume(0.1)).unwrap();
        }
        assert_eq!(
            handle.send(Command::SetVolume(0.2)),
            Err(Command::SetVolume(0.2))
        );
    }
}

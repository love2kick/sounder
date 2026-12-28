//! One voice of Workstation: its state, the classic low pass and the pitch envelope.

use sounder_dsp::filter::FilterUnit;
use sounder_dsp::{Adsr, Lfo};

use crate::samples::SamplePlayer;

/// A two-pole low-pass filter (topology-preserving state variable form).
///
/// The coefficients change once for each chunk of `CHUNK` frames, not at each frame.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct LowPass {
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl LowPass {
    pub(super) fn set(&mut self, cutoff: f32, resonance: f32, rate: f32) {
        let g = (std::f32::consts::PI * cutoff.clamp(20.0, 0.45 * rate) / rate).tan();
        // k from 1.41 (no peak) to 0.11 (a strong peak).
        self.k = std::f32::consts::SQRT_2 - 1.3 * resonance.clamp(0.0, 1.0);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub(super) fn process(&mut self, input: f32) -> f32 {
        let v3 = input - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        v2
    }
}

/// Give 0 for a value so small that it can become subnormal.
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// The pitch envelope: from the start level to 0, and after the note end to the release level.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PitchEnvelope {
    from: f32,
    to: f32,
    /// The progress from 0 to 1.
    progress: f32,
    /// The progress for each frame.
    rate: f32,
}

impl PitchEnvelope {
    pub(super) fn start(&mut self, from: f32, to: f32, seconds: f32, sample_rate: f32) {
        self.from = from;
        self.to = to;
        self.progress = 0.0;
        self.rate = if seconds > 0.0 {
            1.0 / (seconds * sample_rate)
        } else {
            1.0
        };
    }

    pub(super) fn value(&self) -> f32 {
        self.from + (self.to - self.from) * self.progress.min(1.0)
    }

    pub(super) fn advance(&mut self, frames: usize) {
        self.progress = (self.progress + self.rate * frames as f32).min(1.0);
    }
}

/// One voice: one note of one timbre, with one or two oscillators.
#[derive(Debug, Clone)]
pub(super) struct Voice {
    pub(super) active: bool,
    pub(super) released: bool,
    /// The gain of the steal fade-out: 1 normally, then down to 0.
    pub(super) fade: f32,
    pub(super) fade_step: f32,
    /// The program: `None` for the Edit program, else a factory program.
    pub(super) program: Option<usize>,
    /// The key and the channel of the note event (before the transpose of the timbre).
    pub(super) key: u8,
    pub(super) channel: u8,
    /// The key after the transpose of the timbre.
    pub(super) note: f32,
    pub(super) velocity: f32,
    pub(super) age: u64,
    pub(super) pan: f32,
    pub(super) gain: f32,
    pub(super) players: [SamplePlayer; 2],
    pub(super) samples: [usize; 2],
    /// The read step of each oscillator at the pitch of the key.
    pub(super) steps: [f64; 2],
    /// The gain of each oscillator (level, velocity, key scaling).
    pub(super) osc_gain: [f32; 2],
    pub(super) filters: [LowPass; 2],
    /// The filters of the filter types of the synths (phase 110).
    pub(super) units: [FilterUnit; 2],
    /// Tells if each oscillator plays a zone of the user multisample.
    pub(super) user: [bool; 2],
    /// A random value from -1 to 1 for the note (a source of the Mod kit).
    pub(super) random: f32,
    pub(super) amp: Adsr,
    pub(super) filter_env: Adsr,
    pub(super) pitch_env: PitchEnvelope,
    pub(super) lfo: Lfo,
    /// The time since the note start in seconds, for the LFO fade-in.
    pub(super) time: f32,
}

impl Voice {
    pub(super) fn new(rate: f32, seed: u32) -> Self {
        Self {
            active: false,
            released: false,
            fade: 1.0,
            fade_step: 0.0,
            program: None,
            key: 0,
            channel: 0,
            note: 0.0,
            velocity: 0.0,
            age: 0,
            pan: 0.0,
            gain: 0.0,
            players: [SamplePlayer::default(); 2],
            samples: [0; 2],
            steps: [0.0; 2],
            osc_gain: [0.0; 2],
            filters: [LowPass::default(); 2],
            units: [FilterUnit::new(rate), FilterUnit::new(rate)],
            user: [false; 2],
            random: 0.0,
            amp: Adsr::new(rate, 0.0, 1.0, 1.0, 0.3),
            filter_env: Adsr::new(rate, 0.0, 1.0, 1.0, 0.3),
            pitch_env: PitchEnvelope::default(),
            lfo: Lfo::new(0.0, seed),
            time: 0.0,
        }
    }
}

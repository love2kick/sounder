//! A voice: the settings of its pad, its state and the synthesized drums.

use sounder_core::level::db_to_gain;
use sounder_core::midi::NoteOffsets;

use super::DrumMachine;
use super::params::{
    ATTACK, CHOKE, CUTOFF, DECAY, DRIVE, FILTER, LEVEL, MODE, OUTPUT, PAN, RELEASE, RESONANCE,
    REVERSE, SEND, SEND_TO, SUSTAIN, TONE, TUNE, VELOCITY_FILTER, VELOCITY_LEVEL, VOICE, Voice,
};
use crate::envelope::Adsr;
use crate::filter::Svf;
use crate::pan::constant_power_pan;

/// The base frequencies of the six square waves of the metal voices (hats and cymbal), in Hz.
const METAL_FREQUENCIES: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

/// The values of a pad that the voices read, calculated from the parameters.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pad {
    pub(super) voice: Voice,
    /// The speed factor from the tune.
    pub(super) speed: f32,
    pub(super) tone: f32,
    pub(super) filter: u8,
    pub(super) cutoff: f32,
    pub(super) resonance: f32,
    /// The drive gain, or 1 for no drive.
    pub(super) drive: f32,
    /// The gain from the level.
    level: f32,
    /// The pan, from -1 to 1.
    pan: f32,
    pub(super) send: f32,
    pub(super) send_to: usize,
    /// Tells if the pad plays to its effect chain.
    pub(super) chain: bool,
    pub(super) reverse: bool,
    pub(super) velocity_level: f32,
    pub(super) velocity_filter: f32,
    pub(super) choke: u8,
    pub(super) gate: bool,
}

impl Pad {
    pub(super) fn new(values: &[f32]) -> Self {
        let step = |index: usize| values[index].round().max(0.0) as usize;
        Self {
            voice: Voice::from_value(values[VOICE]),
            speed: 2.0_f32.powf(values[TUNE] / 12.0),
            tone: values[TONE],
            filter: step(FILTER) as u8,
            cutoff: values[CUTOFF],
            resonance: values[RESONANCE],
            drive: db_to_gain(values[DRIVE]),
            level: db_to_gain(values[LEVEL]),
            pan: values[PAN],
            send: values[SEND],
            send_to: step(SEND_TO),
            chain: step(OUTPUT) == 1,
            reverse: values[REVERSE] >= 0.5,
            velocity_level: values[VELOCITY_LEVEL],
            velocity_filter: values[VELOCITY_FILTER],
            choke: step(CHOKE) as u8,
            gate: step(MODE) == 1,
        }
    }

    /// Give the left and right gain of a note with a pan change of `pan` percent.
    pub(super) fn gains(&self, pan: i8) -> (f32, f32) {
        let pan = (self.pan + f32::from(pan) / 100.0).clamp(-1.0, 1.0);
        let (left, right) = constant_power_pan(pan);
        (left * self.level, right * self.level)
    }
}

/// Set the envelope of a voice from the parameter values of its pad and the
/// decay change of its note.
pub(super) fn set_envelope(voice: &mut DrumVoice, values: &[f32]) {
    voice.amp.set(
        values[ATTACK],
        values[DECAY] * voice.offsets.decay_factor(),
        values[SUSTAIN],
        values[RELEASE],
    );
}

/// The state of a synthesized voice.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SynthState {
    /// The phases of the oscillators, from 0 to 1.
    phases: [f32; 6],
    /// An envelope that goes from 1 to 0: the pitch drop or the tone part.
    pub(super) env: f32,
    /// The factor of `env` for each sample.
    pub(super) env_coefficient: f32,
    /// The samples since the voice start.
    time: u32,
    /// The filter of the voice (the band pass of the clap, the high pass of the metal voices).
    filter: Svf,
}

/// One voice of the drum machine.
#[derive(Debug, Clone, Copy)]
pub(super) struct DrumVoice {
    pub(super) pad: usize,
    pub(super) amp: Adsr,
    /// The gain from the velocity.
    pub(super) velocity: f32,
    /// The cutoff factor from the velocity.
    pub(super) cutoff_factor: f32,
    /// Tells if the note is held (only gate pads use it).
    pub(super) held: bool,
    /// The start order: a higher value is a newer note.
    pub(super) age: u64,
    /// The read position in the sample, in frames.
    pub(super) position: f64,
    /// The first and the last position that the hit plays, in frames.
    pub(super) part: (f64, f64),
    /// The change of the pitch envelope now, in octaves. 0 after its end.
    pub(super) bend: f32,
    /// The factor of `bend` for each sample.
    pub(super) bend_coefficient: f32,
    pub(super) synth: SynthState,
    /// The pad filter for the left and the right channel.
    pub(super) filters: [Svf; 2],
    /// The changes of the note against the pad.
    pub(super) offsets: NoteOffsets,
    /// The speed factor from the pitch change of the note.
    pub(super) speed: f32,
    /// The left and right gain from the level and the pan of the pad and the pan change of the note.
    pub(super) gains: (f32, f32),
    /// The voice type of a hit that fades out after a sample change: it plays the
    /// sample in [`DrumMachine::leaving`]. `None` for a hit of the current sample.
    pub(super) leaving: Option<Voice>,
}

/// A small white noise generator (xorshift32).
#[derive(Debug, Clone, Copy)]
pub(super) struct Noise(pub(super) u32);

impl Noise {
    /// Give the next value from -1 to 1.
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

impl DrumMachine {
    /// Give the mono signal of a synthesized voice for one sample. `speed` is
    /// the pitch factor of the pad and the note.
    pub(super) fn synth_sample(
        voice: &mut SynthState,
        kind: Voice,
        pad: &Pad,
        speed: f32,
        noise: &mut Noise,
        rate: f32,
    ) -> f32 {
        let env = voice.env;
        voice.env *= voice.env_coefficient;
        let time = voice.time;
        voice.time = voice.time.saturating_add(1);
        let mut sine = |index: usize, frequency: f32| {
            let phase = voice.phases[index];
            voice.phases[index] = (phase + frequency / rate).fract();
            (phase * std::f32::consts::TAU).sin()
        };
        match kind {
            Voice::Sample => 0.0,
            Voice::Kick => {
                let depth = 1.0 + 6.0 * pad.tone;
                let body = sine(0, 50.0 * speed * (1.0 + depth * env));
                let click = if time < (0.002 * rate) as u32 {
                    noise.next() * 0.3 * pad.tone
                } else {
                    0.0
                };
                body + click
            }
            Voice::Tom => {
                let body = sine(0, 110.0 * speed * (1.0 + 0.6 * env));
                body + noise.next() * 0.15 * pad.tone * env
            }
            Voice::Snare => {
                let drum = 0.6 * sine(0, 185.0 * speed) + 0.4 * sine(1, 330.0 * speed);
                let hiss = voice
                    .filter
                    .process_all(noise.next(), 2_000.0 * speed, 0.0, rate)
                    .high;
                drum * env * (1.0 - pad.tone) + hiss * (0.3 + pad.tone)
            }
            Voice::Rim => (0.6 * sine(0, 1_700.0 * speed) + 0.4 * sine(1, 480.0 * speed)) * env,
            Voice::Clap => {
                // Three short bursts 10 ms apart, then the tail (the amp envelope shapes it).
                let burst = (0.01 * rate) as u32;
                let shape = if time < 3 * burst {
                    let inside = (time % burst) as f32 / (0.003 * rate);
                    (-inside).exp()
                } else {
                    0.7
                };
                let center = (800.0 + 1_200.0 * pad.tone) * speed;
                let band = voice
                    .filter
                    .process_all(noise.next(), center, 0.3, rate)
                    .band;
                band * shape * 3.0
            }
            Voice::ClosedHat | Voice::OpenHat | Voice::Cymbal => {
                let mut metal = 0.0;
                for (index, base) in METAL_FREQUENCIES.iter().enumerate() {
                    let phase = voice.phases[index];
                    voice.phases[index] = (phase + base * speed / rate).fract();
                    metal += if phase < 0.5 { 1.0 } else { -1.0 };
                }
                metal /= METAL_FREQUENCIES.len() as f32;
                if kind == Voice::Cymbal {
                    metal = 0.7 * metal + 0.3 * noise.next();
                }
                let cutoff = if kind == Voice::Cymbal {
                    3_500.0
                } else {
                    6_000.0
                };
                let cutoff = cutoff * (0.6 + 0.8 * pad.tone);
                voice.filter.process_all(metal, cutoff, 0.2, rate).high * 1.5
            }
            Voice::Noise => noise.next() * 0.5,
        }
    }
}

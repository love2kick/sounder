//! A voice: the settings of its pad, its state and the synthesized drums.

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_core::midi::NoteOffsets;

use super::params::{
    ATTACK, CHOKE, CUTOFF, DECAY, DRIVE, END, FILTER, LEVEL, MODE, OUTPUT, PAD_PARAMS, PAN,
    PITCH_AMOUNT, PITCH_TIME, RELEASE, RESONANCE, REVERSE, SEND, SEND_TO, START, SUSTAIN, TONE,
    TUNE, VELOCITY_FILTER, VELOCITY_LEVEL, VOICE, Voice,
};
use crate::envelope::{Adsr, Stage, curve_coefficient};
use crate::filter::{Svf, SvfOutput};
use crate::pan::constant_power_pan;

/// The pitch envelope ends under this change in octaves (0.1 cent).
const BEND_END: f32 = 1e-4;

/// The number of octaves that the cutoff goes down at velocity 1 with a velocity effect of 1.
const VELOCITY_FILTER_OCTAVES: f32 = 4.0;

/// The base frequencies of the six square waves of the metal voices (hats and cymbal), in Hz.
const METAL_FREQUENCIES: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

/// The values of a pad that the voices read, calculated from the parameters.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pad {
    pub(super) voice: Voice,
    /// The speed factor from the tune.
    speed: f32,
    tone: f32,
    filter: u8,
    cutoff: f32,
    resonance: f32,
    /// The drive gain, or 1 for no drive.
    drive: f32,
    /// The gain from the level.
    level: f32,
    /// The pan, from -1 to 1.
    pan: f32,
    pub(super) send: f32,
    pub(super) send_to: usize,
    /// Tells if the pad plays to its effect chain.
    pub(super) chain: bool,
    reverse: bool,
    velocity_level: f32,
    velocity_filter: f32,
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

    /// Give the start position and the first and the last position of a hit
    /// in a sample of `frames` frames, with the parameter `values` of the pad.
    ///
    /// The limit is only at the end of the hit: a hit whose direction
    /// changes can go back to the sample start.
    fn part(&self, values: &[f32; PAD_PARAMS], frames: f64) -> (f64, (f64, f64)) {
        let start = f64::from(values[START].min(values[END])) * frames;
        let end = f64::from(values[START].max(values[END])) * frames;
        if self.reverse {
            let position = (frames - 1.0 - start).max(0.0);
            (position, (frames - end, frames - 1.0))
        } else {
            (start, (0.0, end - 1.0))
        }
    }

    /// Give the time of the pitch drop or of the tone part of a synthesized
    /// voice in seconds, for the decay time `decay` of the hit.
    fn drop_seconds(&self, decay: f32) -> f32 {
        match self.voice {
            Voice::Kick => 0.03 + 0.05 * (1.0 - self.tone),
            Voice::Tom => 0.06,
            Voice::Snare | Voice::Rim => 0.08 * decay.min(1.0) / 0.25,
            _ => 0.01,
        }
    }
}

/// The state of a synthesized voice.
#[derive(Debug, Clone, Copy, Default)]
struct SynthState {
    /// The phases of the oscillators, from 0 to 1.
    phases: [f32; 6],
    /// An envelope that goes from 1 to 0: the pitch drop or the tone part.
    env: f32,
    /// The factor of `env` for each sample.
    env_coefficient: f32,
    /// The samples since the voice start.
    time: u32,
    /// The filter of the voice (the band pass of the clap, the high pass of the metal voices).
    filter: Svf,
}

impl SynthState {
    /// Start a hit with a drop of `seconds`.
    fn start(seconds: f32, rate: f32) -> Self {
        Self {
            env: 1.0,
            env_coefficient: (-1.0 / (seconds * rate)).exp(),
            ..Self::default()
        }
    }

    /// Give the next sample of the sine `index` and move its phase.
    #[inline]
    fn sine(&mut self, index: usize, frequency: f32, rate: f32) -> f32 {
        let phase = self.phases[index];
        self.phases[index] = (phase + frequency / rate).fract();
        (phase * std::f32::consts::TAU).sin()
    }

    /// Give the next mono sample of the drum `kind`. `speed` is the pitch
    /// factor of the pad and the note.
    #[inline]
    fn next_sample(
        &mut self,
        kind: Voice,
        tone: f32,
        speed: f32,
        noise: &mut Noise,
        rate: f32,
    ) -> f32 {
        let env = self.env;
        self.env *= self.env_coefficient;
        let time = self.time;
        self.time = self.time.saturating_add(1);
        match kind {
            Voice::Sample => 0.0,
            Voice::Kick => {
                let depth = 1.0 + 6.0 * tone;
                let body = self.sine(0, 50.0 * speed * (1.0 + depth * env), rate);
                let click = if time < (0.002 * rate) as u32 {
                    noise.next() * 0.3 * tone
                } else {
                    0.0
                };
                body + click
            }
            Voice::Tom => {
                let body = self.sine(0, 110.0 * speed * (1.0 + 0.6 * env), rate);
                body + noise.next() * 0.15 * tone * env
            }
            Voice::Snare => {
                let drum = 0.6 * self.sine(0, 185.0 * speed, rate)
                    + 0.4 * self.sine(1, 330.0 * speed, rate);
                let hiss = self
                    .filter
                    .process_all(noise.next(), 2_000.0 * speed, 0.0, rate)
                    .high;
                drum * env * (1.0 - tone) + hiss * (0.3 + tone)
            }
            Voice::Rim => {
                (0.6 * self.sine(0, 1_700.0 * speed, rate)
                    + 0.4 * self.sine(1, 480.0 * speed, rate))
                    * env
            }
            Voice::Clap => {
                // Three short bursts 10 ms apart, then the tail (the amp envelope shapes it).
                let burst = (0.01 * rate) as u32;
                let shape = if time < 3 * burst {
                    let inside = (time % burst) as f32 / (0.003 * rate);
                    (-inside).exp()
                } else {
                    0.7
                };
                let center = (800.0 + 1_200.0 * tone) * speed;
                let band = self
                    .filter
                    .process_all(noise.next(), center, 0.3, rate)
                    .band;
                band * shape * 3.0
            }
            Voice::ClosedHat | Voice::OpenHat => {
                let metal = self.next_metal(speed, rate);
                self.metal_filter(metal, 6_000.0, tone, rate)
            }
            Voice::Cymbal => {
                let metal = 0.7 * self.next_metal(speed, rate) + 0.3 * noise.next();
                self.metal_filter(metal, 3_500.0, tone, rate)
            }
            Voice::Noise => noise.next() * 0.5,
        }
    }

    /// Give the next sample of the six square waves of the metal voices.
    #[inline]
    fn next_metal(&mut self, speed: f32, rate: f32) -> f32 {
        let mut metal = 0.0;
        for (index, base) in METAL_FREQUENCIES.iter().enumerate() {
            let phase = self.phases[index];
            self.phases[index] = (phase + base * speed / rate).fract();
            metal += if phase < 0.5 { 1.0 } else { -1.0 };
        }
        metal / METAL_FREQUENCIES.len() as f32
    }

    /// Filter a sample of a metal voice. The tone moves the `cutoff` in Hz.
    #[inline]
    fn metal_filter(&mut self, metal: f32, cutoff: f32, tone: f32, rate: f32) -> f32 {
        let cutoff = cutoff * (0.6 + 0.8 * tone);
        self.filter.process_all(metal, cutoff, 0.2, rate).high * 1.5
    }
}

/// The start of a voice: the note and the settings of its pad.
pub(super) struct Hit<'a> {
    pub(super) pad: usize,
    pub(super) settings: &'a Pad,
    /// The parameter values of the pad.
    pub(super) values: &'a [f32; PAD_PARAMS],
    /// The gain of the velocity.
    pub(super) gain: f32,
    pub(super) offsets: NoteOffsets,
    /// The length of the sample of the pad, 0 without one.
    pub(super) frames: f64,
    /// The start order of the note.
    pub(super) age: u64,
}

/// One voice of the drum machine.
#[derive(Debug, Clone, Copy)]
pub(super) struct DrumVoice {
    pub(super) pad: usize,
    pub(super) amp: Adsr,
    /// The gain from the velocity.
    velocity: f32,
    /// The cutoff factor from the velocity.
    cutoff_factor: f32,
    /// Tells if the note is held (only gate pads use it).
    pub(super) held: bool,
    /// The start order: a higher value is a newer note.
    pub(super) age: u64,
    /// The read position in the sample, in frames.
    position: f64,
    /// The first and the last position that the hit plays, in frames.
    part: (f64, f64),
    /// The change of the pitch envelope now, in octaves. 0 after its end.
    pub(super) bend: f32,
    /// The factor of `bend` for each sample.
    bend_coefficient: f32,
    synth: SynthState,
    /// The pad filter for the left and the right channel.
    filters: [Svf; 2],
    /// The changes of the note against the pad.
    pub(super) offsets: NoteOffsets,
    /// The speed factor from the pitch change of the note.
    speed: f32,
    /// The left and right gain from the level and the pan of the pad and the pan change of the note.
    pub(super) gains: (f32, f32),
    /// The voice type of a hit that fades out after a sample change: it plays the
    /// sample in [`DrumMachine::leaving`](super::DrumMachine::leaving). `None` for a hit of the
    /// current sample.
    pub(super) leaving: Option<Voice>,
}

impl DrumVoice {
    /// Make a voice that is silent.
    pub(super) fn new(rate: f32) -> Self {
        Self {
            pad: 0,
            amp: Adsr::new(rate, 0.001, 0.1, 0.0, 0.05),
            velocity: 0.0,
            cutoff_factor: 1.0,
            held: false,
            age: 0,
            position: 0.0,
            part: (0.0, 0.0),
            bend: 0.0,
            bend_coefficient: 0.0,
            synth: SynthState::default(),
            filters: [Svf::new(); 2],
            offsets: NoteOffsets::default(),
            speed: 1.0,
            gains: (0.0, 0.0),
            leaving: None,
        }
    }

    /// Start a hit.
    pub(super) fn start(&mut self, hit: &Hit<'_>, rate: f32) {
        let (settings, values, offsets) = (hit.settings, hit.values, hit.offsets);
        self.pad = hit.pad;
        self.leaving = None;
        self.offsets = offsets;
        self.speed = (f32::from(offsets.pitch) / 12.0).exp2();
        self.gains = settings.gains(offsets.pan);
        self.set_envelope(values);
        self.amp.reset();
        self.amp.gate_on();
        self.velocity = 1.0 - settings.velocity_level + settings.velocity_level * hit.gain;
        self.cutoff_factor =
            2.0_f32.powf(settings.velocity_filter * VELOCITY_FILTER_OCTAVES * (hit.gain - 1.0));
        self.held = true;
        self.age = hit.age;
        (self.position, self.part) = settings.part(values, hit.frames);
        self.bend = values[PITCH_AMOUNT] / 12.0;
        self.bend_coefficient = curve_coefficient(values[PITCH_TIME], rate);
        self.filters = [Svf::new(); 2];
        let seconds = settings.drop_seconds(values[DECAY] * offsets.decay_factor());
        self.synth = SynthState::start(seconds, rate);
    }

    /// Set the envelope from the parameter values of the pad and the decay
    /// change of the note.
    pub(super) fn set_envelope(&mut self, values: &[f32]) {
        self.amp.set(
            values[ATTACK],
            values[DECAY] * self.offsets.decay_factor(),
            values[SUSTAIN],
            values[RELEASE],
        );
    }

    /// Give the pitch factor of this sample and move the pitch envelope.
    #[inline]
    fn next_speed(&mut self, pad: &Pad) -> f32 {
        let mut speed = pad.speed * self.speed;
        if self.bend != 0.0 {
            speed *= self.bend.exp2();
            self.bend *= self.bend_coefficient;
            if self.bend.abs() < BEND_END {
                self.bend = 0.0;
            }
        }
        speed
    }

    /// Give the next frame of `sample`, or `None` at the end of the part.
    /// `end_fade` is the length of the fade at the end in frames.
    #[inline]
    fn next_sample(
        &mut self,
        sample: &AudioBuffer,
        reverse: bool,
        speed: f32,
        end_fade: f64,
    ) -> Option<(f32, f32)> {
        let remaining = if reverse {
            self.position - self.part.0
        } else {
            self.part.1 - self.position
        };
        if remaining <= 0.0 {
            // The part ended. The end fade already brought the level to 0.
            return None;
        }
        let index = self.position.floor();
        let fraction = (self.position - index) as f32;
        let (l0, r0) = sample.stereo_frame(index as usize);
        let (l1, r1) = sample.stereo_frame(index as usize + 1);
        let end_gain = (remaining / end_fade).min(1.0) as f32;
        let speed = f64::from(speed);
        self.position += if reverse { -speed } else { speed };
        Some((
            (l0 + (l1 - l0) * fraction) * end_gain,
            (r0 + (r1 - r0) * fraction) * end_gain,
        ))
    }

    /// Give the next frame of the voice with the gain `volume`, or `None` if
    /// it has no sample to play. `sample` is the sample of the hit.
    #[inline]
    pub(super) fn next_frame(
        &mut self,
        pad: &Pad,
        sample: Option<&AudioBuffer>,
        volume: f32,
        noise: &mut Noise,
        (rate, end_fade): (f32, f64),
    ) -> Option<(f32, f32)> {
        let kind = self.leaving.unwrap_or(pad.voice);
        if !pad.gate && kind != Voice::Sample && self.amp.stage() == Stage::Sustain {
            // A one-shot pad ignores the note end. A synthesized voice has no
            // end, so its release starts after the decay. A sample plays to its end.
            self.amp.gate_off();
        }
        let speed = self.next_speed(pad);
        let (left, right) = if kind == Voice::Sample {
            self.next_sample(sample?, pad.reverse, speed, end_fade)?
        } else {
            let mono = (self.synth).next_sample(kind, pad.tone, speed, noise, rate);
            (mono, mono)
        };
        let (left, right) = self.shape(pad, left, right, rate);
        let gain = self.amp.next_level() * self.velocity;
        Some((
            left * gain * self.gains.0 * volume,
            right * gain * self.gains.1 * volume,
        ))
    }

    /// Run the drive and the filter of the pad on a frame.
    #[inline]
    fn shape(&mut self, pad: &Pad, mut left: f32, mut right: f32, rate: f32) -> (f32, f32) {
        if pad.drive > 1.0 {
            left = (left * pad.drive).tanh();
            right = (right * pad.drive).tanh();
        }
        if pad.filter != 0 {
            let cutoff = pad.cutoff * self.cutoff_factor;
            let [filter_left, filter_right] = &mut self.filters;
            let pick = |out: SvfOutput| match pad.filter {
                1 => out.low,
                2 => out.high,
                _ => out.band,
            };
            left = pick(filter_left.process_all(left, cutoff, pad.resonance, rate));
            right = pick(filter_right.process_all(right, cutoff, pad.resonance, rate));
        }
        (left, right)
    }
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

//! Sketch: a small subtractive synth plugin.
//!
//! Sketch is the example of the shared synth code in `sounder-synths`: one
//! oscillator, a resonant low-pass filter, one envelope for the level and the
//! filter, an LFO with tempo sync, poly, mono and legato play with unison and
//! glide, and a chorus. The mod wheel adds vibrato, pressure opens the filter.

pub mod response;

use sounder_dsp::effects::chorus;
use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_dsp::silence::{self, process_or_skip};
use sounder_dsp::{
    Adsr, Chorus, Device, SmoothedValue, Svf, TransportInfo, WaveOscillator, Waveform,
};
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{
    Expression, Glide, SynthDef, SynthEngine, VoiceAction, VoiceAllocator, VoiceMode, db_to_gain,
    note_frequency, set_smoothed,
};

/// The number of voices.
pub const VOICES: usize = 16;

/// The plugin ID.
pub const ID: &str = "org.sounder.sketch";

/// The parameter indices of Sketch, in the order of [`PARAMS`].
pub mod index {
    /// The oscillator wave.
    pub const WAVE: usize = 0;
    /// The filter cutoff in Hz.
    pub const CUTOFF: usize = 1;
    /// The filter resonance.
    pub const RESONANCE: usize = 2;
    /// The envelope amount on the cutoff in octaves.
    pub const ENV_AMOUNT: usize = 3;
    /// The key tracking of the cutoff (1 = the cutoff follows the pitch).
    pub const KEY_TRACK: usize = 4;
    /// The envelope attack in seconds.
    pub const ATTACK: usize = 5;
    /// The envelope decay in seconds.
    pub const DECAY: usize = 6;
    /// The envelope sustain level.
    pub const SUSTAIN: usize = 7;
    /// The envelope release in seconds.
    pub const RELEASE: usize = 8;
    /// The LFO shape.
    pub const LFO_SHAPE: usize = 9;
    /// The free LFO rate in Hz.
    pub const LFO_RATE: usize = 10;
    /// The LFO sync step (0 = free rate).
    pub const LFO_SYNC: usize = 11;
    /// The LFO amount on the cutoff in octaves.
    pub const LFO_CUTOFF: usize = 12;
    /// The vibrato depth at full mod wheel, in semitones.
    pub const VIBRATO: usize = 13;
    /// The voice mode.
    pub const MODE: usize = 14;
    /// The number of voices for each note.
    pub const UNISON: usize = 15;
    /// The unison detune in cents.
    pub const DETUNE: usize = 16;
    /// The glide time in seconds.
    pub const GLIDE: usize = 17;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 18;
    /// The chorus mix.
    pub const CHORUS: usize = 19;
    /// The output level in dB.
    pub const VOLUME: usize = 20;
}

/// The parameters of Sketch. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; 21] = [
    ParamSpec::stepped(1, "Wave", &["Saw", "Square", "Triangle", "Sine"], 0),
    ParamSpec::new(2, "Cutoff", 20.0, 20_000.0, 2_500.0, "Hz").gentle(),
    ParamSpec::new(3, "Resonance", 0.0, 1.0, 0.2, "%").gentle(),
    ParamSpec::new(4, "Env amount", 0.0, 6.0, 2.0, "oct").gentle(),
    ParamSpec::new(5, "Key track", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(6, "Attack", 0.001, 5.0, 0.005, "s").gentle(),
    ParamSpec::new(7, "Decay", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(8, "Sustain", 0.0, 1.0, 0.7, "%").gentle(),
    ParamSpec::new(9, "Release", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::stepped(10, "LFO shape", &LfoShape::NAMES, 0),
    ParamSpec::new(11, "LFO rate", 0.05, 20.0, 5.0, "Hz"),
    ParamSpec::stepped(12, "LFO sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(13, "LFO to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(14, "Vibrato", 0.0, 1.0, 0.3, "st").kept(),
    ParamSpec::stepped(15, "Mode", &VoiceMode::NAMES, 0),
    ParamSpec::stepped(16, "Unison", &["1", "2", "3", "4"], 0),
    ParamSpec::new(17, "Detune", 0.0, 50.0, 10.0, "ct").kept(),
    ParamSpec::new(18, "Glide", 0.0, 2.0, 0.0, "s").gentle(),
    ParamSpec::new(19, "Bend range", 0.0, 12.0, 2.0, "st").kept(),
    ParamSpec::new(20, "Chorus", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(21, "Volume", -48.0, 6.0, -12.0, "dB").kept(),
];

/// The factory presets: a name and the values that differ from the defaults (ID, value).
pub const PRESETS: [(&str, &[(u32, f64)]); 4] = [
    ("Init", &[]),
    (
        "Soft pad",
        &[
            (2, 1_200.0),
            (4, 1.0),
            (6, 0.8),
            (7, 1.5),
            (8, 0.8),
            (9, 1.5),
            (13, 0.5),
            (12, 7.0),
            (16, 2.0),
            (17, 14.0),
            (20, 0.5),
        ],
    ),
    (
        "Round bass",
        &[
            (1, 1.0),
            (2, 300.0),
            (3, 0.35),
            (4, 2.5),
            (7, 0.25),
            (8, 0.2),
            (9, 0.08),
            (15, 1.0),
        ],
    ),
    (
        "Glide lead",
        &[
            (2, 1_800.0),
            (3, 0.45),
            (4, 1.5),
            (15, 2.0),
            (16, 1.0),
            (17, 8.0),
            (18, 0.12),
        ],
    ),
];

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of Sketch.
pub struct Sketch;

impl SynthDef for Sketch {
    const ID: &'static str = ID;
    const NAME: &'static str = "Sketch";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A small subtractive synth.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillator"),
        (1, "Filter"),
        (5, "Envelope"),
        (9, "LFO"),
        (14, "Voices"),
        (19, "Output"),
    ];
    type Engine = SketchEngine;

    fn engine(sample_rate: f32) -> SketchEngine {
        SketchEngine::new(sample_rate)
    }
}

/// The rate of the mod wheel vibrato in Hz.
const VIBRATO_RATE: f32 = 5.5;

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// One voice.
#[derive(Debug, Clone, Copy)]
struct Voice {
    oscillator: WaveOscillator,
    filter: Svf,
    envelope: Adsr,
    glide: Glide,
    velocity: f32,
    /// The detune of the voice in semitones (unison spread).
    detune: f32,
    /// The left and right gains (unison spread).
    pan: (f32, f32),
    active: bool,
}

/// The sound engine of Sketch.
pub struct SketchEngine {
    sample_rate: f32,
    values: [f32; PARAMS.len()],
    allocator: VoiceAllocator<VOICES>,
    voices: [Voice; VOICES],
    lfo: Lfo,
    vibrato: Lfo,
    chorus: Chorus,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
}

impl SketchEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let voice = Voice {
            oscillator: WaveOscillator::new(0.0),
            filter: Svf::new(),
            envelope: Adsr::new(sample_rate, 0.005, 0.3, 0.7, 0.3),
            glide: Glide::new(60.0),
            velocity: 0.0,
            detune: 0.0,
            pan: (1.0, 1.0),
            active: false,
        };
        let mut chorus_params = sounder_dsp::param::defaults(&chorus::PARAMS);
        chorus_params[chorus::MIX] = 0.0;
        let mut engine = Self {
            sample_rate,
            values,
            allocator: VoiceAllocator::new(VoiceMode::Poly, 1),
            voices: [voice; VOICES],
            lfo: Lfo::new(0.0, 0x5eed),
            vibrato: Lfo::new(0.0, 1),
            chorus: Chorus::new(sample_rate, &chorus_params),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
        };
        engine.update_envelopes();
        engine
    }

    fn update_envelopes(&mut self) {
        let v = &self.values;
        let (a, d, s, r) = (
            v[index::ATTACK],
            v[index::DECAY],
            v[index::SUSTAIN],
            v[index::RELEASE],
        );
        for voice in &mut self.voices {
            voice.envelope.set(a, d, s, r);
        }
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
}

/// Do one voice action. `values` are the parameter values of the engine.
fn apply(
    voices: &mut [Voice; VOICES],
    action: VoiceAction,
    values: &[f32],
    unison: usize,
    sample_rate: f32,
) {
    match action {
        VoiceAction::Start {
            voice,
            key,
            velocity,
            retrigger,
            unison: position,
        } => {
            let v = &mut voices[voice];
            // The unison voices spread from -1 to 1 in pitch and in the stereo field.
            let spread = if unison > 1 {
                2.0 * position as f32 / (unison - 1) as f32 - 1.0
            } else {
                0.0
            };
            v.detune = spread * values[index::DETUNE] / 100.0;
            let angle = (spread * 0.5 + 1.0) * std::f32::consts::FRAC_PI_4;
            v.pan = (
                angle.cos() * std::f32::consts::SQRT_2,
                angle.sin() * std::f32::consts::SQRT_2,
            );
            let glide = values[index::GLIDE];
            if v.active {
                v.glide.set_target(f32::from(key), glide, sample_rate);
            } else {
                v.glide.jump(f32::from(key));
                v.oscillator = WaveOscillator::new(position as f32 * 0.37);
                v.filter.reset();
            }
            v.velocity = velocity;
            if retrigger {
                v.envelope.gate_on();
            }
            v.active = true;
        }
        VoiceAction::Release { voice } => voices[voice].envelope.gate_off(),
    }
}

impl SynthEngine for SketchEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        *slot = value;
        match index {
            index::CUTOFF => {
                let silent = self.active_voices() == 0;
                set_smoothed(&mut self.cutoff, value, silent);
            }
            index::VOLUME => {
                let silent = self.active_voices() == 0;
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::ATTACK | index::DECAY | index::SUSTAIN | index::RELEASE => {
                self.update_envelopes();
            }
            index::MODE | index::UNISON => {
                let mode = VoiceMode::from_step(self.values[index::MODE]);
                let unison = self.values[index::UNISON].round() as usize + 1;
                let Self {
                    allocator,
                    voices,
                    values,
                    sample_rate,
                    ..
                } = self;
                let count = allocator.unison();
                allocator.configure(mode, unison, &mut |a| {
                    apply(voices, a, values, count, *sample_rate)
                });
            }
            index::CHORUS => self.chorus.set_param(chorus::MIX, value),
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let Self {
            allocator,
            voices,
            values,
            sample_rate,
            ..
        } = self;
        let unison = allocator.unison();
        allocator.note_on(key, velocity, &mut |a| {
            apply(voices, a, values, unison, *sample_rate)
        });
    }

    fn note_off(&mut self, key: u8) {
        let Self {
            allocator,
            voices,
            values,
            sample_rate,
            ..
        } = self;
        let unison = allocator.unison();
        allocator.note_off(key, &mut |a| apply(voices, a, values, unison, *sample_rate));
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let v = self.values;
        let rate = self.sample_rate;
        let waveform = Waveform::from_step(v[index::WAVE]);
        let shape = LfoShape::from_step(v[index::LFO_SHAPE]);
        let sync = lfo::sync_beats(v[index::LFO_SYNC]);
        let bend = self.expression.bend * v[index::BEND_RANGE];
        let vibrato_depth = self.expression.modulation * v[index::VIBRATO];
        let resonance = v[index::RESONANCE];
        let chorus_on = v[index::CHORUS] > 0.0;
        if silence::skips() && self.voices.iter().all(|voice| !voice.active) {
            // Only the LFOs, the ramps and the chorus run on.
            let frames = 0..left.len() as u32;
            self.lfo
                .skip(frames.clone(), v[index::LFO_RATE], sync, transport, rate);
            self.vibrato
                .skip(frames, VIBRATO_RATE, None, transport, rate);
            self.cutoff.skip(left.len());
            self.volume.skip(left.len());
            left.fill(0.0);
            right.fill(0.0);
            if chorus_on {
                process_or_skip(&mut self.chorus, left, right);
            }
            return;
        }
        for (frame, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = transport.advanced(frame as u32);
            let lfo = self
                .lfo
                .next_value(shape, v[index::LFO_RATE], sync, &now, rate);
            let vibrato = self
                .vibrato
                .next_value(LfoShape::Sine, VIBRATO_RATE, None, &now, rate)
                * vibrato_depth;
            let base_cutoff = self.cutoff.next_value();
            let octaves = lfo * v[index::LFO_CUTOFF] + self.expression.pressure;
            let (mut sum_l, mut sum_r) = (0.0, 0.0);
            for (number, voice) in self.voices.iter_mut().enumerate() {
                if !voice.active {
                    continue;
                }
                let note = voice.glide.next_note() + voice.detune + bend + vibrato;
                let increment = (note_frequency(note) / rate).min(0.45);
                let sample = voice.oscillator.next_sample(waveform, increment);
                let level = voice.envelope.next_level();
                let track = v[index::KEY_TRACK] * (note - 60.0) / 12.0;
                let cutoff = base_cutoff * (level * v[index::ENV_AMOUNT] + octaves + track).exp2();
                let filtered = voice.filter.process(sample, cutoff, resonance, rate);
                let out = filtered * level * voice.velocity;
                sum_l += out * voice.pan.0;
                sum_r += out * voice.pan.1;
                if voice.envelope.is_idle() {
                    voice.active = false;
                    self.allocator.voice_ended(number);
                }
            }
            let gain = self.volume.next_value();
            let (mut out_l, mut out_r) = (sum_l * gain, sum_r * gain);
            if chorus_on {
                (out_l, out_r) = self.chorus.process(out_l, out_r);
            }
            *l = out_l;
            *r = out_r;
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.envelope.kill();
            voice.filter.reset();
            voice.active = false;
        }
        self.allocator.clear();
        self.chorus.reset();
    }
}

#[cfg(test)]
mod tests;

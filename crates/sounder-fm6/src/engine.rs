//! The sound engine of FM6: the voices, the LFO and the output.

mod envelopes;
mod lfo;
mod notes;
mod render;
mod routing;
mod voice;

use sounder_dsp::silence;
use sounder_dsp::wavetable;
use sounder_dsp::{SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::kit::KitVoices;
use sounder_synths::{
    Expression, SynthEngine, VoiceAllocator, VoiceMode, db_to_gain, set_smoothed,
};

use self::lfo::GlobalLfo;
use self::voice::FmVoice;
use crate::sysex::NAME_LENGTH;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, algorithms, index};

/// The number of voices.
pub const VOICES: usize = 16;

/// The number of frames between two updates of the envelopes, pitches and gains.
const CONTROL_FRAMES: usize = 16;

/// The output gain of a voice before the volume.
const OUTPUT_GAIN: f32 = 0.5;

/// The time of the volume ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The quantization step of the 12-bit output.
const TWELVE_BIT_STEP: f32 = 1.0 / 2048.0;

/// The sound engine of FM6.
pub struct Fm6Engine {
    sample_rate: f32,
    values: [f32; PARAM_COUNT],
    /// Goes up at each parameter change: the voices then calculate their settings again.
    generation: u32,
    voices: [FmVoice; VOICES],
    allocator: VoiceAllocator<VOICES>,
    expression: Expression,
    lfo: GlobalLfo,
    volume: SmoothedValue,
    name: [f32; NAME_LENGTH],
    /// The Mod kit of the voices.
    kit: KitVoices<VOICES, PARAM_COUNT>,
    /// The parameter values of each voice with the modulation of the Mod kit.
    voice_values: Box<[[f32; PARAM_COUNT]; VOICES]>,
    /// The LFO value of the last control block with its delay (a source of the Mod kit).
    lfo_value: f32,
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// The state of the random numbers of the notes.
    seed: u32,
}

impl Fm6Engine {
    /// Make the engine with the default parameters.
    pub fn new(sample_rate: f32) -> Self {
        algorithms::sine_table();
        // The audio thread reads the built-in tables: make them here.
        wavetable::tables();
        let values: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].default as f32);
        Self {
            sample_rate,
            values,
            generation: 0,
            voices: [FmVoice::default(); VOICES],
            allocator: VoiceAllocator::new(VoiceMode::Poly, 1),
            expression: Expression::default(),
            lfo: GlobalLfo {
                seed: 1,
                ..GlobalLfo::default()
            },
            volume: SmoothedValue::new(
                db_to_gain(values[index::VOLUME]),
                SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate),
            ),
            name: [0.0; NAME_LENGTH],
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            voice_values: Box::new([values; VOICES]),
            lfo_value: 0.0,
            release_velocity: [0.5; 128],
            seed: 0xf8_5eed,
        }
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active)
    }
}

impl SynthEngine for Fm6Engine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        if *slot == value {
            return;
        }
        *slot = value;
        self.generation = self.generation.wrapping_add(1);
        match index {
            index::VOLUME => {
                let silent = self.silent();
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::VOICE_MODE => {
                let mode = VoiceMode::from_step(value);
                self.allocate(|allocator, out| allocator.configure(mode, 1, &mut &mut *out));
            }
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        self.lfo.note_start(self.values[index::LFO_SYNC] >= 0.5);
        self.allocate(|allocator, out| allocator.note_on(key, velocity, &mut &mut *out));
    }

    fn note_off(&mut self, key: u8) {
        self.allocate(|allocator, out| allocator.note_off(key, &mut &mut *out));
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        let values = self.values;
        self.voice_values.fill(values);
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        left.fill(0.0);
        for (n, block) in left.chunks_mut(CONTROL_FRAMES).enumerate() {
            let now = transport.advanced((n * CONTROL_FRAMES) as u32);
            self.render_block(block, &now);
        }
        if silence::skips() && self.silent() && left.iter().all(|&l| l == 0.0) {
            self.volume.skip(left.len());
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let crush = self.values[index::OUTPUT] >= 0.5;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut sample = *l * OUTPUT_GAIN * self.volume.next_value();
            if crush {
                sample = (sample / TWELVE_BIT_STEP).round() * TWELVE_BIT_STEP;
            }
            *l = sample;
            *r = sample;
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            *voice = FmVoice::default();
        }
        self.allocator.clear();
    }

    fn extra_state(&self) -> &[f32] {
        &self.name
    }

    fn load_extra_state(&mut self, values: &[f32]) {
        for (slot, value) in self.name.iter_mut().zip(values) {
            *slot = *value;
        }
    }
}

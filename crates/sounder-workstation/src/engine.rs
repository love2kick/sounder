//! The sound engine of Workstation: the voices, the timbres of a combi and the effects.

mod notes;
mod program;
mod render;
mod voice;

use std::any::Any;
use std::sync::Arc;

use sounder_dsp::TransportInfo;
use sounder_dsp::silence;
use sounder_modkit::Kit;
use sounder_synths::kit::KitVoices;
use sounder_synths::params::preset_values;
use sounder_synths::{Expression, SynthEngine};

pub use self::program::Program;

use self::notes::NoteStart;
use self::program::Timbre;
use self::render::RenderContext;
use self::voice::Voice;
use crate::effects::{EffectSlot, process_pair, process_pair_silence};
use crate::params::FIRST_PARAMS;
use crate::programs::PROGRAMS;
use crate::samples::{self, SampleBank, UserBank};
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, TIMBRES, VOICE_COUNTS, index};

/// The number of voices in the pool: the largest voice count and room for the voices that fade out.
const POOL: usize = 72;

/// The sound engine of Workstation.
pub struct Engine {
    rate: f32,
    bank: Arc<SampleBank>,
    values: [f32; PARAM_COUNT],
    edit: Program,
    factory: Vec<Program>,
    combi: bool,
    voice_limit: usize,
    timbres: [Timbre; TIMBRES],
    voices: Vec<Voice>,
    clock: u64,
    effects: [EffectSlot; 2],
    parallel: bool,
    bend: f32,
    modulation: f32,
    pressure: f32,
    /// The user multisample ([`UserBank`] from the zones line of the state).
    user: Box<dyn Any + Send>,
    /// The number of notes of each oscillator, for the round robin groups.
    round_robin: [u32; 2],
    /// The Mod kit of the voices of the Edit program.
    kit: Box<KitVoices<POOL, PARAM_COUNT>>,
    /// The state of the random numbers of the notes.
    seed: u32,
}

impl Engine {
    /// Make the engine for a sample rate in Hz with the default parameter values and a sample bank.
    pub fn new(rate: f32, bank: Arc<SampleBank>) -> Self {
        samples::prepare_interpolation();
        let values: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].default as f32);
        let factory = PROGRAMS
            .iter()
            .map(|(_, changes)| {
                let values: Vec<f32> = preset_values(&PARAMS, changes)
                    .iter()
                    .map(|v| *v as f32)
                    .collect();
                Program::from_values(&values)
            })
            .collect();
        let mut engine = Self {
            rate,
            bank,
            values,
            edit: Program::from_values(&values),
            factory,
            combi: false,
            voice_limit: 32,
            timbres: std::array::from_fn(|t| Timbre::from_values(&values, t)),
            voices: (0..POOL).map(|i| Voice::new(rate, i as u32 + 1)).collect(),
            clock: 0,
            effects: [EffectSlot::new(rate), EffectSlot::new(rate)],
            parallel: false,
            bend: 0.0,
            modulation: 0.0,
            pressure: 0.0,
            user: Box::new(UserBank::default()),
            round_robin: [0; 2],
            kit: Box::new(KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE)),
            seed: 0x0057_a710,
        };
        engine.update_effects();
        engine
    }

    /// Give the sample bank of the engine.
    pub fn bank(&self) -> &SampleBank {
        &self.bank
    }

    /// Give the user multisample.
    pub fn user_bank(&self) -> Option<&UserBank> {
        self.user.downcast_ref()
    }

    /// Give the number of voices that play now (also the voices that fade out).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn update_effects(&mut self) {
        use index::*;
        for (slot, start) in self.effects.iter_mut().zip([FX1_TYPE, FX2_TYPE]) {
            let v = &self.values[start..start + 4];
            slot.set(v[0], v[1], v[2], v[3]);
        }
        self.parallel = self.values[FX_ROUTING] >= 0.5;
    }
}

impl SynthEngine for Engine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        *slot = value;
        match index {
            i if i < index::PROGRAM_SIZE => self.edit = Program::from_values(&self.values),
            i if i < index::MODE => self.update_effects(),
            index::MODE => self.combi = value >= 0.5,
            index::VOICES => {
                let step = (value.round().max(0.0) as usize).min(VOICE_COUNTS.len() - 1);
                self.voice_limit = VOICE_COUNTS[step];
            }
            i if i >= FIRST_PARAMS => self.edit = Program::from_values(&self.values),
            i => {
                let t = (i - index::TIMBRE_START) / index::TIMBRE_SIZE;
                self.timbres[t] = Timbre::from_values(&self.values, t);
            }
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        self.note_on_channel(0, key, velocity);
    }

    fn note_off(&mut self, key: u8) {
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active && voice.key == key {
                Self::release(voice, &self.edit, &self.factory, self.rate);
                self.kit.release(slot);
            }
        }
    }

    fn note_on_channel(&mut self, channel: u8, key: u8, velocity: f32) {
        if !self.combi {
            self.start_voice(NoteStart {
                program: None,
                key,
                channel,
                note: f32::from(key),
                velocity,
                gain: 1.0,
                pan: 0.0,
            });
            return;
        }
        let velocity_step = (velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        for t in 0..TIMBRES {
            let timbre = self.timbres[t];
            if timbre.accepts(channel, key, velocity_step) {
                let program = (timbre.program >= 2).then(|| timbre.program - 2);
                self.start_voice(NoteStart {
                    program,
                    key,
                    channel,
                    note: f32::from(key) + timbre.transpose,
                    velocity,
                    gain: timbre.gain,
                    pan: timbre.pan,
                });
            }
        }
    }

    fn note_off_channel(&mut self, channel: u8, key: u8) {
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active && voice.key == key && voice.channel == channel {
                Self::release(voice, &self.edit, &self.factory, self.rate);
                self.kit.release(slot);
            }
        }
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.bend = expression.bend;
        self.modulation = expression.modulation;
        self.pressure = expression.pressure;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        left.fill(0.0);
        right.fill(0.0);
        let context = RenderContext {
            edit: &self.edit,
            factory: &self.factory,
            bank: &self.bank,
            user: self.user.downcast_ref(),
            expression: (self.bend, self.modulation, self.pressure),
            rate: self.rate,
            transport,
            values: &self.values,
        };
        let sounds = self.voices.iter().any(|voice| voice.active);
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active {
                Self::render_voice(slot, voice, &mut self.kit, &context, left, right);
            }
        }
        if silence::skips() && !sounds {
            process_pair_silence(&mut self.effects, self.parallel, left, right);
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            (*l, *r) = process_pair(&mut self.effects, self.parallel, *l, *r);
        }
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
    }

    fn swap_data(&mut self, data: &mut Box<dyn Any + Send>) {
        if data.is::<UserBank>() {
            std::mem::swap(&mut self.user, data);
            // The voices of the old user samples stop: their samples go with the old bank.
            for voice in &mut self.voices {
                if voice.user.iter().any(|u| *u) {
                    voice.active = false;
                }
            }
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.active = false;
        }
        for slot in &mut self.effects {
            slot.reset();
        }
    }
}

//! The sound engine of Supernova: the voices of the two layers, the LFOs, the motion control, the
//! arpeggiator and the effects.

mod control;
mod effects;
mod insert_lines;
mod motion_sets;
mod notes;
mod render;
mod voice;

use sounder_dsp::lfo::Lfo;
use sounder_dsp::silence;
use sounder_dsp::{Adsr, SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::arp::{ArpMode, Arpeggiator, HeldKeys};
use sounder_synths::kit::KitVoices;
use sounder_synths::waves::WaveBanks;
use sounder_synths::{
    Expression, SynthEngine, VoiceAllocator, VoiceMode, db_to_gain, set_smoothed,
};

use self::effects::Effects;
use self::insert_lines::InsertLines;
use self::motion_sets::MotionSets;
use self::voice::Voice;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, index};

/// The number of voices.
pub const VOICES: usize = 16;

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The number of frames between two updates of the motion control.
const CONTROL_FRAMES: usize = 32;

/// The sound engine of Supernova.
pub struct SupernovaEngine {
    sample_rate: f32,
    /// The parameter values from the host.
    values: [f32; PARAMS.len()],
    /// The parameter values with the motion control on top.
    effective: [f32; PARAMS.len()],
    allocators: [VoiceAllocator<VOICES>; 2],
    voices: [Voice; VOICES],
    keys: HeldKeys,
    arp: Arpeggiator,
    /// The key that the arpeggiator plays now.
    arp_key: Option<u8>,
    lfo1: Lfo,
    lfo2: Lfo,
    effects: Effects,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
    /// The recordings of the motion control.
    motion: MotionSets,
    /// The Mod kit of the voices.
    kit: KitVoices<VOICES, PARAM_COUNT>,
    /// The parameter values of each voice with the modulation of the Mod kit.
    voice_values: Box<[[f32; PARAM_COUNT]; VOICES]>,
    /// The last values of LFO 1 and 2.
    lfo_values: [f32; 2],
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// The state of the random numbers of the notes.
    seed: u32,
    /// The band-limited user tables of the state (see [`crate::table`]).
    banks: WaveBanks,
    insert_lines: InsertLines,
    /// The longest slice of the voice loop in frames: [`CONTROL_FRAMES`]. A
    /// test sets 1 to get the order of a frame loop.
    slice_frames: usize,
}

impl SupernovaEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let envelope = Adsr::new(sample_rate, 0.01, 0.3, 1.0, 0.3);
        // The audio thread reads the built-in tables: make them here.
        sounder_dsp::wavetable::tables();
        let mut engine = Self {
            sample_rate,
            values,
            effective: values,
            allocators: [
                VoiceAllocator::new(VoiceMode::Poly, 1),
                VoiceAllocator::new(VoiceMode::Poly, 1),
            ],
            voices: std::array::from_fn(|n| Voice::new(n as u32, envelope)),
            keys: HeldKeys::default(),
            arp: Arpeggiator::default(),
            arp_key: None,
            lfo1: Lfo::new(0.0, 0x5a_0001),
            lfo2: Lfo::new(0.0, 0x5a_0002),
            effects: Effects::new(sample_rate, &values),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
            motion: MotionSets::default(),
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            voice_values: Box::new([values; VOICES]),
            lfo_values: [0.0; 2],
            release_velocity: [0.5; 128],
            seed: 0x5eed_1234,
            banks: WaveBanks::default(),
            insert_lines: InsertLines::new(sample_rate),
            slice_frames: CONTROL_FRAMES,
        };
        engine.update_envelopes();
        engine.configure_voices();
        engine
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Give the number of active voices of layer A and of layer B.
    pub fn active_layers(&self) -> [usize; 2] {
        let mut count = [0; 2];
        for voice in self.voices.iter().filter(|v| v.active) {
            count[voice.layer] += 1;
        }
        count
    }

    /// The key that the arpeggiator plays now.
    pub fn arp_key(&self) -> Option<u8> {
        self.arp_key
    }

    /// The value of the parameter at `index` with the motion control on top, from the last control update.
    pub fn effective(&self, index: usize) -> f32 {
        self.effective.get(index).copied().unwrap_or(0.0)
    }

    /// Tell if no voice makes sound: a value change needs no ramp then.
    fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active)
    }

    /// Tell if no voice sounds and the arpeggiator cannot start one.
    fn is_idle(&self) -> bool {
        silence::skips() && self.silent() && (!self.arp_on() || self.arp.is_idle(&self.keys))
    }

    fn arp_on(&self) -> bool {
        ArpMode::from_step(self.values[index::ARP_MODE]) != ArpMode::Off
    }

    fn update_envelopes(&mut self) {
        let v = &self.values;
        let pitch = (v[index::PITCH_ENV_ATTACK], v[index::PITCH_ENV_DECAY]);
        let filter = [
            v[index::FILTER_ATTACK],
            v[index::FILTER_DECAY],
            v[index::FILTER_SUSTAIN],
            v[index::FILTER_RELEASE],
        ];
        let amp = [
            v[index::AMP_ATTACK],
            v[index::AMP_DECAY],
            v[index::AMP_SUSTAIN],
            v[index::AMP_RELEASE],
        ];
        for voice in &mut self.voices {
            // The pitch envelope goes up and back to 0: no sustain, the release is the decay.
            voice.pitch_env.set(pitch.0, pitch.1, 0.0, pitch.1);
            voice
                .filter_env
                .set(filter[0], filter[1], filter[2], filter[3]);
            voice.amp_env.set(amp[0], amp[1], amp[2], amp[3]);
        }
    }
}

impl SynthEngine for SupernovaEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        let changed = *slot != value;
        *slot = value;
        match index {
            index::VOLUME => {
                let silent = self.silent();
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::PITCH_ENV_ATTACK | index::PITCH_ENV_DECAY => self.update_envelopes(),
            index::FILTER_ATTACK..=index::AMP_RELEASE => self.update_envelopes(),
            index::VOICE_MODE | index::VOICES | index::UNISON | index::TONE_MODE if changed => {
                self.configure_voices();
            }
            index::ARP_MODE if changed => self.switch_arp(),
            index::CHORUS_TYPE..=index::DELAY_MIX => self.effects.set(index, value),
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let first = self.keys.is_empty();
        self.keys.press(key, velocity);
        if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.start_note(key, velocity);
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() {
            self.stop_note(key);
        }
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        let values = self.effective;
        self.voice_values.fill(values);
    }

    fn swap_waves(&mut self, banks: &mut WaveBanks) {
        std::mem::swap(&mut self.banks, banks);
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let blocks = left
            .chunks_mut(CONTROL_FRAMES)
            .zip(right.chunks_mut(CONTROL_FRAMES));
        for (n, (left, right)) in blocks.enumerate() {
            let first = n * CONTROL_FRAMES;
            let block = transport.advanced(first as u32);
            self.update_motion(&block, left.len());
            self.update_kit(&block, left.len());
            self.effects.set_tempo(block.tempo);
            if self.is_idle() {
                self.render_idle(left, right, first, transport);
            } else {
                self.render_block(left, right, first, transport);
            }
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.pitch_env.kill();
            voice.filter_env.kill();
            voice.amp_env.kill();
            voice.filter.reset();
            voice.active = false;
        }
        for allocator in &mut self.allocators {
            allocator.clear();
        }
        self.keys.clear();
        self.arp.restart();
        self.arp_key = None;
        self.effects.reset();
    }

    fn extra_state(&self) -> &[f32] {
        self.motion.data()
    }

    fn load_extra_state(&mut self, values: &[f32]) {
        self.motion.load(values);
    }

    fn take_extra_state_change(&mut self) -> bool {
        self.motion.take_change()
    }
}

#[cfg(test)]
mod tests;

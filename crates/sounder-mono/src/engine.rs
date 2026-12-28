//! The sound engine of Mono: one voice, its keys, the arpeggiator and the note sequencer.

mod notes;
mod settings;
mod voice;

use sounder_dsp::filter::FilterUnit;
use sounder_dsp::lfo::Lfo;
use sounder_dsp::silence;
use sounder_dsp::{Adsr, Oversampler2x, SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::kit::KitVoices;
use sounder_synths::{Expression, Glide, SynthEngine, db_to_gain, set_smoothed};

use self::notes::SEQ_KEY;
use self::voice::VoiceBlock;
use crate::arp::{ArpMode, Arpeggiator, HeldKeys};
use crate::filter::MonoFilter;
use crate::osc::Oscillator;
use crate::sequencer::Sequencer;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, index};

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The sound engine of Mono.
pub struct MonoEngine {
    sample_rate: f32,
    values: [f32; PARAMS.len()],
    keys: HeldKeys,
    arp: Arpeggiator,
    oscillator: Oscillator,
    oversampler: Oversampler2x,
    filter: MonoFilter,
    /// The filter output of the last oversampled sample, for the brute factor.
    feedback: f32,
    filter_env: Adsr,
    amp_env: Adsr,
    glide: Glide,
    lfo1: Lfo,
    lfo2: Lfo,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
    /// The key that plays now (also during the release).
    key: Option<u8>,
    velocity: f32,
    /// Tells if the voice makes sound (the amplifier envelope is not idle).
    active: bool,
    /// Tells if the note is held (the envelopes are not in the release).
    gated: bool,
    /// The Mod kit of the voice.
    kit: KitVoices<1, PARAM_COUNT>,
    /// The parameter values with the modulation of the Mod kit.
    kit_values: [f32; PARAM_COUNT],
    /// The frames until the next control block of the Mod kit.
    kit_left: u32,
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    random: f32,
    /// The state of the random numbers of the notes.
    seed: u32,
    /// The note sequencer.
    sequencer: Sequencer,
    /// The key that transposes the sequence while no key is held (hold).
    seq_key: u8,
    /// The accent of the note that plays (0, or the accent amount).
    accent: f32,
    /// Filter 2, at twice the sample rate.
    filter2: FilterUnit,
    /// The frames until the next coefficients of filter 2.
    filter2_left: u32,
}

impl MonoEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let envelope = Adsr::new(sample_rate, 0.01, 0.3, 1.0, 0.2);
        let mut engine = Self {
            sample_rate,
            values,
            keys: HeldKeys::default(),
            arp: Arpeggiator::default(),
            oscillator: Oscillator::new(),
            oversampler: Oversampler2x::new(),
            filter: MonoFilter::new(),
            feedback: 0.0,
            filter_env: envelope,
            amp_env: envelope,
            glide: Glide::new(60.0),
            lfo1: Lfo::new(0.0, 0x00b2_07e1),
            lfo2: Lfo::new(0.0, 0x00b2_07e2),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
            key: None,
            velocity: 0.0,
            active: false,
            gated: false,
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            kit_values: values,
            kit_left: 0,
            release_velocity: [0.5; 128],
            random: 0.0,
            seed: 0x00b2_07e3,
            sequencer: Sequencer::default(),
            seq_key: SEQ_KEY,
            accent: 0.0,
            filter2: FilterUnit::new(2.0 * sample_rate),
            filter2_left: 0,
        };
        engine.update_envelopes();
        engine
    }

    /// The key that plays now, or `None` if the voice is silent.
    pub fn playing_key(&self) -> Option<u8> {
        self.key.filter(|_| self.active)
    }

    /// Tell if a note is held (the envelopes are not in the release).
    pub fn is_gated(&self) -> bool {
        self.gated
    }
}

impl SynthEngine for MonoEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        let changed = *slot != value;
        *slot = value;
        match index {
            index::CUTOFF => set_smoothed(&mut self.cutoff, value, !self.active),
            index::VOLUME => set_smoothed(&mut self.volume, db_to_gain(value), !self.active),
            index::FILTER_ATTACK..=index::AMP_RELEASE => self.update_envelopes(),
            index::SEQUENCER if changed => {
                // The notes of the sequencer and of the keys must not mix.
                self.release();
                self.sequencer.restart();
                self.accent = 0.0;
                if !self.seq_on() && !self.keys.is_empty() {
                    self.follow_keys();
                }
            }
            index::ARP_MODE if changed => {
                // The notes of the arpeggiator and of the keys must not mix.
                self.release();
                self.arp.restart();
                if !self.arp_on() && !self.keys.is_empty() {
                    self.follow_keys();
                }
            }
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let first = self.keys.is_empty();
        self.keys.press(key, velocity);
        if self.seq_on() {
            // The sequencer reads the keys at each frame.
        } else if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.follow_keys();
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() && !self.seq_on() {
            self.follow_keys();
        }
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        self.kit_values = self.values;
        self.kit_left = 0;
    }

    fn live_step(&self) -> Option<usize> {
        self.sequencer.step().filter(|_| self.seq_on())
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let arp = self.arp_settings();
        let seq_on = self.seq_on();
        let mut block = VoiceBlock::new(self);
        if silence::skips() && !self.active && self.is_idle(&arp) {
            if !seq_on && arp.mode != ArpMode::Off {
                self.arp.restart();
            }
            self.render_idle(left, right, &block, transport);
            return;
        }
        for (frame, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = transport.advanced(frame as u32);
            if seq_on {
                self.run_sequencer(&now);
            } else if arp.mode != ArpMode::Off {
                self.run_arpeggiator(&arp, &now);
            }
            let out = self.next_frame(&mut block, &now);
            *l = out;
            *r = out;
        }
    }

    fn reset(&mut self) {
        self.keys.clear();
        self.arp.restart();
        self.sequencer.restart();
        self.accent = 0.0;
        self.filter2.reset();
        self.filter_env.reset();
        self.amp_env.reset();
        self.filter.reset();
        self.oversampler.reset();
        self.feedback = 0.0;
        self.active = false;
        self.gated = false;
        self.key = None;
    }
}

#[cfg(test)]
mod tests;

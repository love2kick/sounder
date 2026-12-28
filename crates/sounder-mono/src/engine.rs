//! The sound engine of Mono: one voice, its keys, the arpeggiator and the note sequencer.

mod notes;
mod settings;
mod voice;

use sounder_dsp::approx;
use sounder_dsp::filter::FilterUnit;
use sounder_dsp::lfo::Lfo;
use sounder_dsp::silence;
use sounder_dsp::{Adsr, Oversampler2x, SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::kit::KitVoices;
use sounder_synths::{Expression, Glide, SynthEngine, db_to_gain, note_frequency, set_smoothed};

use self::notes::SEQ_KEY;
use self::settings::{Filter2, Settings};
use crate::arp::{ArpEvent, ArpMode, Arpeggiator, HeldKeys};
use crate::filter::MonoFilter;
use crate::osc::{OscSettings, Oscillator};
use crate::sequencer::Sequencer;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, index};

/// The frames of one control block of the Mod kit.
const KIT_FRAMES: u32 = 16;

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The level of the noise at the filter input that starts a self-oscillation (-80 dB).
const NOISE_FLOOR: f32 = 1e-4;

/// The extra filter envelope of an accent at the accent amount 1, in octaves.
const ACCENT_OCTAVES: f32 = 2.0;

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
        let mut v = self.values;
        let rate = self.sample_rate;
        let oversampled_rate = 2.0 * rate;
        let arp = self.arp_settings();
        let kit_on = self.kit.is_on();
        let seq_on = self.seq_on();
        let filter2 = Filter2::new(&self.values);
        let mut settings = Settings::new(&v, &self.expression);
        let mut lfos = [0.0; 2];
        // Only the arpeggiator and the sequencer start a note inside the call.
        let arp_idle = arp.mode == ArpMode::Off || self.arp.is_idle(&self.keys);
        // Without a key the sequencer waits, if it does not play on in the song.
        let seq_idle = self.keys.is_empty()
            && self.values[index::SEQ_HOLD] < 0.5
            && self.sequencer.step().is_none();
        let idle = if seq_on { seq_idle } else { arp_idle };
        if silence::skips() && !self.active && idle {
            if !seq_on && arp.mode != ArpMode::Off {
                self.arp.restart();
            }
            // Nothing reads the LFO values: the phases move on without the
            // slow wave functions.
            let frames = 0..left.len() as u32;
            let (rate1, rate2) = (v[index::LFO1_RATE], v[index::LFO2_RATE]);
            self.lfo1
                .skip(frames.clone(), rate1, settings.sync1, transport, rate);
            self.lfo2
                .skip(frames, rate2, settings.sync2, transport, rate);
            self.cutoff.skip(left.len());
            self.volume.skip(left.len());
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        for (frame, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = transport.advanced(frame as u32);
            if seq_on {
                self.run_sequencer(&now);
            } else if arp.mode != ArpMode::Off {
                let beats = now.playing.then_some(now.beats);
                let clock = now.tempo / 60.0 / f64::from(rate);
                match self.arp.next_event(&self.keys, &arp, beats, clock) {
                    Some(ArpEvent::Play(key, velocity)) => self.play(key, velocity, true),
                    Some(ArpEvent::Release) => self.release(),
                    None => {}
                }
            }
            if kit_on && self.active {
                if self.kit_left == 0 {
                    self.kit_left = KIT_FRAMES;
                    self.update_kit(&now, lfos);
                    v = self.kit_values;
                    settings = Settings::new(&v, &self.expression);
                }
                self.kit_left -= 1;
            }
            let Settings {
                shape1,
                sync1,
                shape2,
                sync2,
                mode,
                resonance,
                drive,
                brute,
                bend,
                vibrato_depth,
                pressure,
                base,
            } = settings;
            let lfo1 = self
                .lfo1
                .next_value(shape1, v[index::LFO1_RATE], sync1, &now, rate);
            let lfo2 = self
                .lfo2
                .next_value(shape2, v[index::LFO2_RATE], sync2, &now, rate);
            lfos = [lfo1, lfo2];
            let base_cutoff = self.cutoff.next_value();
            let gain = self.volume.next_value();
            if !self.active {
                *l = 0.0;
                *r = 0.0;
                continue;
            }

            let filter_level = self.filter_env.next_level();
            let amp_level = self.amp_env.next_level();
            let note =
                self.glide.next_note() + bend + lfo1 * v[index::LFO1_PITCH] + lfo2 * vibrato_depth;
            let increment = (note_frequency(note) / rate).min(0.45);
            let settings = OscSettings {
                width: (base.width
                    + lfo1 * v[index::LFO1_WIDTH]
                    + filter_level * v[index::ENV_WIDTH])
                    .clamp(0.05, 0.95),
                metal: (base.metal
                    + lfo1 * v[index::LFO1_METAL]
                    + filter_level * v[index::ENV_METAL])
                    .clamp(0.0, 1.0),
                ..base
            };
            let mixed = self.oscillator.next_sample(&settings, increment, rate)
                + NOISE_FLOOR * self.oscillator.noise();

            let mut octaves = filter_level * v[index::ENV_AMOUNT]
                + v[index::KEY_TRACK] * (note - 60.0) / 12.0
                + v[index::VELOCITY_CUTOFF] * (self.velocity - 1.0)
                + lfo1 * v[index::LFO1_CUTOFF]
                + pressure;
            if kit_on {
                // The base cutoff has a ramp: the kit moves it in octaves.
                octaves += (v[index::CUTOFF] / self.values[index::CUTOFF]).log2();
            }
            if self.accent > 0.0 {
                octaves += self.accent * ACCENT_OCTAVES * filter_level;
            }
            let cutoff = base_cutoff * octaves.exp2();
            let filtered = match filter2 {
                None => {
                    let Self {
                        oversampler,
                        filter,
                        feedback,
                        ..
                    } = self;
                    oversampler.process(mixed, |x| {
                        let input = approx::tanh_fine(drive * (x + brute * *feedback));
                        let out = filter.process(input, mode, cutoff, resonance, oversampled_rate);
                        *feedback = approx::tanh_fine(out);
                        out
                    })
                }
                Some(second) => {
                    if self.filter2_left == 0 {
                        self.filter2_left = KIT_FRAMES;
                        let octaves = filter_level * v[index::FILTER2_ENV]
                            + v[index::FILTER2_KEY_TRACK] * (note - 60.0) / 12.0;
                        self.filter2.set(
                            second.kind,
                            v[index::FILTER2_CUTOFF] * octaves.exp2(),
                            v[index::FILTER2_RESONANCE],
                            v[index::FILTER2_MORPH],
                            oversampled_rate,
                        );
                    }
                    self.filter2_left -= 1;
                    let balance = v[index::FILTER_BALANCE];
                    let Self {
                        oversampler,
                        filter,
                        filter2,
                        feedback,
                        ..
                    } = self;
                    oversampler.process(mixed, |x| {
                        let input = approx::tanh_fine(drive * (x + brute * *feedback));
                        let first =
                            filter.process(input, mode, cutoff, resonance, oversampled_rate);
                        let out = if second.parallel {
                            first * (1.0 - balance) + filter2.process(input) * balance
                        } else {
                            filter2.process(first)
                        };
                        *feedback = approx::tanh_fine(out);
                        out
                    })
                }
            };

            let velocity_gain = 1.0 - v[index::VELOCITY_AMP] * (1.0 - self.velocity);
            let tremolo = 1.0 - v[index::LFO1_AMP] * 0.5 * (1.0 - lfo1);
            let mut out = filtered * amp_level * velocity_gain * tremolo * gain;
            if self.accent > 0.0 {
                out *= 1.0 + self.accent;
            }
            *l = out;
            *r = out;
            if self.amp_env.is_idle() {
                self.active = false;
            }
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

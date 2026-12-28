//! The control blocks of FM6: the Mod kit and the render of the voices.

use sounder_dsp::TransportInfo;
use sounder_dsp::silence;
use sounder_modkit::{Source, SourceValues};
use sounder_synths::note_frequency;

use super::Fm6Engine;
use super::routing::{matrix_routing, op_waves};
use crate::algorithms::{ALGORITHMS, OPERATORS, feedback_amount};
use crate::tables::FULL_LEVEL;
use crate::{PARAMS, algorithms, index, tables};

/// The largest pitch change of the LFO in octaves (depth 99, sensitivity 7).
const MAX_LFO_PITCH: f32 = 1.0;

/// The largest amplitude modulation in level steps (depth 99, sensitivity 3): 42 dB.
const MAX_LFO_AMP: f32 = 1792.0;

impl Fm6Engine {
    /// Run the Mod kit for the active voices for the next control block of `seconds`.
    fn update_kit(&mut self, transport: &TransportInfo, seconds: f32) {
        let Self {
            kit,
            voices,
            voice_values,
            values,
            expression,
            lfo_value,
            release_velocity,
            ..
        } = self;
        for (n, voice) in voices.iter_mut().enumerate() {
            if std::mem::take(&mut voice.kit_start) {
                kit.start(n);
            }
            if std::mem::take(&mut voice.kit_release) {
                kit.release(n);
            }
            if !voice.active || !kit.is_on() {
                continue;
            }
            kit.run(n, transport, seconds, |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), *lfo_value);
                set(Source::Velocity, voice.velocity);
                set(
                    Source::ReleaseVelocity,
                    release_velocity[usize::from(voice.key)],
                );
                set(Source::Key, (f32::from(voice.key) - 64.0) / 64.0);
                set(Source::ModWheel, expression.modulation);
                set(Source::PitchBend, expression.bend);
                set(Source::Aftertouch, expression.pressure);
                set(Source::Random, voice.random);
            });
            kit.values(n, &PARAMS, values, &mut voice_values[n]);
        }
    }

    /// Add the voices for `out.len()` frames (at most [`super::CONTROL_FRAMES`]) to `out`.
    /// `transport` is the transport at the first frame.
    pub(super) fn render_block(&mut self, out: &mut [f32], transport: &TransportInfo) {
        let frames = out.len();
        let seconds = frames as f32 / self.sample_rate;
        let (lfo, lfo_gain) = self.lfo.advance(&self.values, seconds);
        self.lfo_value = lfo * lfo_gain;
        self.update_kit(transport, seconds);
        if silence::skips() && self.silent() {
            return;
        }
        let block = self.block_routing();
        let kit_on = self.kit.is_on();
        let v = &self.values;
        let algorithm = &ALGORITHMS[(v[index::ALGORITHM].round() as usize).min(31)];
        let feedback = feedback_amount(v[index::FEEDBACK]);
        let wheel = self.expression.modulation;
        let pitch_depth = (v[index::LFO_PITCH] + wheel * v[index::WHEEL_PITCH]).min(99.0) / 99.0;
        let amp_depth = (v[index::LFO_AMP] + wheel * v[index::WHEEL_AMP]).min(99.0) / 99.0;
        let lfo_octaves = lfo
            * lfo_gain
            * pitch_depth
            * tables::pitch_mod_sensitivity(v[index::PITCH_MOD_SENS])
            * MAX_LFO_PITCH;
        // The amplitude modulation goes from 0 (LFO at -1) to full (LFO at 1).
        let attenuation = 0.5 * (lfo + 1.0) * lfo_gain * amp_depth * MAX_LFO_AMP;
        let semitones = v[index::TRANSPOSE] + self.expression.bend * v[index::BEND_RANGE];
        let pitch_targets: [f32; 4] =
            std::array::from_fn(|i| tables::pitch_level(v[index::PITCH_LEVEL1 + i]));
        let pitch_speeds: [f32; 4] =
            std::array::from_fn(|i| tables::pitch_speed(v[index::PITCH_RATE1 + i]));
        // The algorithms of the reference have six operators.
        let operators = if block.free { OPERATORS } else { 6 };
        let rate = self.sample_rate;
        let table = algorithms::sine_table();
        for (number, voice) in self.voices.iter_mut().enumerate() {
            if !voice.active {
                continue;
            }
            let values = if kit_on {
                &self.voice_values[number]
            } else {
                v
            };
            if voice.generation != self.generation || block.voice_settings {
                voice.generation = self.generation;
                Self::update_settings(values, voice);
            }
            let mut note = voice.glide.current();
            for _ in 0..frames {
                note = voice.glide.next_note();
            }
            voice.pitch.advance(&pitch_targets, &pitch_speeds, seconds);
            let key_note = note + semitones + 12.0 * (voice.pitch.octaves + lfo_octaves);
            let key_frequency = note_frequency(key_note);
            let mut increments = [0.0; OPERATORS];
            let mut gains = [0.0; OPERATORS];
            for op in 0..operators {
                let settings = &voice.settings[op];
                let frequency = if settings.fixed {
                    settings.frequency
                } else {
                    key_frequency * settings.frequency
                };
                increments[op] = (frequency / rate).min(0.5);
                let envelope = &mut voice.envelopes[op];
                envelope.advance(&settings.targets, &settings.speeds, seconds);
                let level = envelope.level - settings.amp_mod * attenuation;
                gains[op] = ((level - FULL_LEVEL) / 256.0).exp2();
            }
            // The gains move in a line from the last block to this block.
            let start = voice.gains;
            let step = 1.0 / frames as f32;
            let mut carriers = if block.free {
                let routing = if block.voice_routing {
                    &matrix_routing(values)
                } else {
                    &block.routing
                };
                let waves = if block.voice_waves {
                    &op_waves(values)
                } else {
                    &block.waves
                };
                for (frame, sample) in out.iter_mut().enumerate() {
                    let t = (frame + 1) as f32 * step;
                    let current: [f32; OPERATORS] =
                        std::array::from_fn(|op| start[op] + (gains[op] - start[op]) * t);
                    *sample += voice
                        .free
                        .next(table, routing, waves, &increments, &current);
                }
                routing.carriers()
            } else {
                let increments: [f32; 6] = std::array::from_fn(|op| increments[op]);
                for (frame, sample) in out.iter_mut().enumerate() {
                    let t = (frame + 1) as f32 * step;
                    let current: [f32; 6] =
                        std::array::from_fn(|op| start[op] + (gains[op] - start[op]) * t);
                    *sample +=
                        voice
                            .operators
                            .next(table, algorithm, &increments, &current, feedback);
                }
                algorithm.carriers
            };
            voice.gains = gains;
            let mut silent = true;
            while carriers != 0 {
                let op = carriers.trailing_zeros() as usize;
                silent &= voice.envelopes[op].is_silent();
                carriers &= carriers - 1;
            }
            if silent {
                voice.active = false;
                voice.gains = [0.0; OPERATORS];
                self.allocator.voice_ended(number);
            }
        }
    }
}

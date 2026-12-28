//! The control blocks of FM6: the Mod kit and the render of the voices.

use sounder_dsp::TransportInfo;
use sounder_dsp::silence;
use sounder_modkit::{Source, SourceValues};
use sounder_synths::note_frequency;

use super::Fm6Engine;
use super::routing::{BlockRouting, matrix_routing, op_waves};
use super::voice::FmVoice;
use crate::algorithms::{ALGORITHMS, Algorithm, OPERATORS, feedback_amount};
use crate::tables::FULL_LEVEL;
use crate::{PARAM_COUNT, PARAMS, algorithms, index, tables};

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
        let seconds = out.len() as f32 / self.sample_rate;
        let (lfo, lfo_gain) = self.lfo.advance(&self.values, seconds);
        self.lfo_value = lfo * lfo_gain;
        self.update_kit(transport, seconds);
        if silence::skips() && self.silent() {
            return;
        }
        let routing = self.block_routing();
        let block = self.block_values(lfo, lfo_gain, seconds);
        let kit_on = self.kit.is_on();
        for (number, voice) in self.voices.iter_mut().enumerate() {
            if !voice.active {
                continue;
            }
            let values = if kit_on {
                &self.voice_values[number]
            } else {
                &self.values
            };
            if voice.generation != self.generation || routing.voice_settings {
                voice.generation = self.generation;
                Self::update_settings(values, voice);
            }
            // The algorithms of the reference have six operators.
            let operators = if routing.free { OPERATORS } else { 6 };
            let targets = voice.next_targets(&block, operators, out.len());
            let carriers = if routing.free {
                voice.add_free(&routing, values, &targets, out)
            } else {
                voice.add_algorithm(&block, &targets, out)
            };
            voice.gains = targets.gains;
            if voice.is_silent(carriers) {
                voice.active = false;
                voice.gains = [0.0; OPERATORS];
                self.allocator.voice_ended(number);
            }
        }
    }

    /// Give the values that all voices share in a control block of `seconds`. `lfo` is the value
    /// of the LFO, `lfo_gain` its delay gain.
    fn block_values(&self, lfo: f32, lfo_gain: f32, seconds: f32) -> BlockValues {
        let v = &self.values;
        let wheel = self.expression.modulation;
        let pitch_depth = (v[index::LFO_PITCH] + wheel * v[index::WHEEL_PITCH]).min(99.0) / 99.0;
        let amp_depth = (v[index::LFO_AMP] + wheel * v[index::WHEEL_AMP]).min(99.0) / 99.0;
        BlockValues {
            seconds,
            rate: self.sample_rate,
            algorithm: &ALGORITHMS[(v[index::ALGORITHM].round() as usize).min(31)],
            feedback: feedback_amount(v[index::FEEDBACK]),
            lfo_octaves: lfo
                * lfo_gain
                * pitch_depth
                * tables::pitch_mod_sensitivity(v[index::PITCH_MOD_SENS])
                * MAX_LFO_PITCH,
            // The amplitude modulation goes from 0 (LFO at -1) to full (LFO at 1).
            attenuation: 0.5 * (lfo + 1.0) * lfo_gain * amp_depth * MAX_LFO_AMP,
            semitones: v[index::TRANSPOSE] + self.expression.bend * v[index::BEND_RANGE],
            pitch_targets: std::array::from_fn(|i| tables::pitch_level(v[index::PITCH_LEVEL1 + i])),
            pitch_speeds: std::array::from_fn(|i| tables::pitch_speed(v[index::PITCH_RATE1 + i])),
        }
    }
}

/// The values that all voices share in one control block.
struct BlockValues {
    /// The length of the block in seconds.
    seconds: f32,
    /// The sample rate in Hz.
    rate: f32,
    algorithm: &'static Algorithm,
    feedback: f32,
    /// The pitch change of the LFO in octaves.
    lfo_octaves: f32,
    /// The amplitude modulation of the LFO in level steps.
    attenuation: f32,
    /// The transpose and the pitch bend in semitones.
    semitones: f32,
    /// The levels of the pitch envelope in octaves.
    pitch_targets: [f32; 4],
    /// The speeds of the pitch envelope in octaves for each second.
    pitch_speeds: [f32; 4],
}

/// The values of the operators of a voice at the end of a control block.
struct OpTargets {
    /// The phase step of each operator in cycles.
    increments: [f32; OPERATORS],
    gains: [f32; OPERATORS],
}

/// Give the gains of `N` operators at the part `t` (0 to 1) of the way from `start` to `end`.
#[inline]
fn gains_at<const N: usize>(start: &[f32], end: &[f32], t: f32) -> [f32; N] {
    std::array::from_fn(|op| start[op] + (end[op] - start[op]) * t)
}

impl FmVoice {
    /// Move the glide and the envelopes by the `frames` of the block and give the values of the
    /// first `operators` operators.
    fn next_targets(&mut self, block: &BlockValues, operators: usize, frames: usize) -> OpTargets {
        let mut note = self.glide.current();
        for _ in 0..frames {
            note = self.glide.next_note();
        }
        self.pitch
            .advance(&block.pitch_targets, &block.pitch_speeds, block.seconds);
        let key_note = note + block.semitones + 12.0 * (self.pitch.octaves + block.lfo_octaves);
        let key_frequency = note_frequency(key_note);
        let mut targets = OpTargets {
            increments: [0.0; OPERATORS],
            gains: [0.0; OPERATORS],
        };
        for op in 0..operators {
            let settings = &self.settings[op];
            let frequency = if settings.fixed {
                settings.frequency
            } else {
                key_frequency * settings.frequency
            };
            targets.increments[op] = (frequency / block.rate).min(0.5);
            let envelope = &mut self.envelopes[op];
            envelope.advance(&settings.targets, &settings.speeds, block.seconds);
            let level = envelope.level - settings.amp_mod * block.attenuation;
            targets.gains[op] = ((level - FULL_LEVEL) / 256.0).exp2();
        }
        targets
    }

    /// Add the eight operators of the free routing to `out`. `values` are the parameter values of
    /// the voice. Give the bit mask of the carriers.
    fn add_free(
        &mut self,
        block: &BlockRouting,
        values: &[f32; PARAM_COUNT],
        targets: &OpTargets,
        out: &mut [f32],
    ) -> u8 {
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
        let table = algorithms::sine_table();
        // The gains move in a line from the last block to this block.
        let step = 1.0 / out.len() as f32;
        for (frame, sample) in out.iter_mut().enumerate() {
            let gains = gains_at(&self.gains, &targets.gains, (frame + 1) as f32 * step);
            *sample += self
                .free
                .next(table, routing, waves, &targets.increments, &gains);
        }
        routing.carriers()
    }

    /// Add the six operators of the algorithm to `out`. Give the bit mask of the carriers.
    fn add_algorithm(&mut self, block: &BlockValues, targets: &OpTargets, out: &mut [f32]) -> u8 {
        let algorithm = block.algorithm;
        let table = algorithms::sine_table();
        let increments: [f32; 6] = std::array::from_fn(|op| targets.increments[op]);
        // The gains move in a line from the last block to this block.
        let step = 1.0 / out.len() as f32;
        for (frame, sample) in out.iter_mut().enumerate() {
            let gains = gains_at(&self.gains, &targets.gains, (frame + 1) as f32 * step);
            *sample += self
                .operators
                .next(table, algorithm, &increments, &gains, block.feedback);
        }
        algorithm.carriers
    }

    /// Tell if the envelopes of all `carriers` (a bit mask) are released and silent.
    fn is_silent(&self, mut carriers: u8) -> bool {
        let mut silent = true;
        while carriers != 0 {
            let op = carriers.trailing_zeros() as usize;
            silent &= self.envelopes[op].is_silent();
            carriers &= carriers - 1;
        }
        silent
    }
}

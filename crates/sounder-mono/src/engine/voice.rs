//! The voice of Mono: its envelopes, its Mod kit and the next frame.

use sounder_dsp::TransportInfo;
use sounder_dsp::approx;
use sounder_modkit::{Source, SourceValues};
use sounder_synths::note_frequency;

use super::MonoEngine;
use super::settings::{Filter2, Settings};
use crate::osc::OscSettings;
use crate::{PARAM_COUNT, PARAMS, index};

/// The frames of one control block of the Mod kit.
const KIT_FRAMES: u32 = 16;

/// The level of the noise at the filter input that starts a self-oscillation (-80 dB).
const NOISE_FLOOR: f32 = 1e-4;

/// The extra filter envelope of an accent at the accent amount 1, in octaves.
const ACCENT_OCTAVES: f32 = 2.0;

/// The values that the voice reads in the frames of a render call.
pub(super) struct VoiceBlock {
    /// The parameter values, with the modulation of the Mod kit while its routes play.
    values: [f32; PARAM_COUNT],
    settings: Settings,
    filter2: Option<Filter2>,
    /// Tells if a route of the Mod kit plays.
    kit_on: bool,
    /// The last values of LFO 1 and 2, for the Mod kit.
    lfos: [f32; 2],
}

impl VoiceBlock {
    /// Make the values of `engine` for the next render call.
    pub(super) fn new(engine: &MonoEngine) -> Self {
        Self {
            values: engine.values,
            settings: Settings::new(&engine.values, &engine.expression),
            filter2: Filter2::new(&engine.values),
            kit_on: engine.kit.is_on(),
            lfos: [0.0; 2],
        }
    }
}

/// The input of the filters for one frame.
struct FilterFrame {
    /// The cutoff of filter 1 in Hz.
    cutoff: f32,
    /// The note with the bend and the vibrato.
    note: f32,
    /// The level of the filter envelope.
    level: f32,
}

impl MonoEngine {
    pub(super) fn update_envelopes(&mut self) {
        let v = &self.values;
        self.filter_env.set(
            v[index::FILTER_ATTACK],
            v[index::FILTER_DECAY],
            v[index::FILTER_SUSTAIN],
            v[index::FILTER_RELEASE],
        );
        self.amp_env.set(
            v[index::AMP_ATTACK],
            v[index::AMP_DECAY],
            v[index::AMP_SUSTAIN],
            v[index::AMP_RELEASE],
        );
    }

    /// Run the Mod kit for one control block: the modulated values.
    pub(super) fn update_kit(&mut self, transport: &TransportInfo, lfos: [f32; 2]) {
        let Self {
            kit,
            amp_env,
            filter_env,
            expression,
            ..
        } = self;
        let key = self.key.unwrap_or(60);
        let (velocity, release, random) = (
            self.velocity,
            self.release_velocity[usize::from(key)],
            self.random,
        );
        let seconds = KIT_FRAMES as f32 / self.sample_rate;
        kit.run(0, transport, seconds, |sources: &mut SourceValues| {
            let mut set = |source: Source, value: f32| sources[source.index()] = value;
            set(Source::Lfo(0), lfos[0]);
            set(Source::Lfo(1), lfos[1]);
            set(Source::Env(0), amp_env.level());
            set(Source::Env(1), filter_env.level());
            set(Source::Velocity, velocity);
            set(Source::ReleaseVelocity, release);
            set(Source::Key, (f32::from(key) - 64.0) / 64.0);
            set(Source::ModWheel, expression.modulation);
            set(Source::PitchBend, expression.bend);
            set(Source::Aftertouch, expression.pressure);
            set(Source::NotePressure, expression.pressure);
            set(Source::Random, random);
        });
        kit.values(0, &PARAMS, &self.values, &mut self.kit_values);
    }

    /// Render a call without a note: the LFOs and the ramps run on.
    pub(super) fn render_idle(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        block: &VoiceBlock,
        transport: &TransportInfo,
    ) {
        let v = &block.values;
        let rate = self.sample_rate;
        // Nothing reads the LFO values: the phases move on without the
        // slow wave functions.
        let frames = 0..left.len() as u32;
        let (rate1, rate2) = (v[index::LFO1_RATE], v[index::LFO2_RATE]);
        let (sync1, sync2) = (block.settings.sync1, block.settings.sync2);
        self.lfo1
            .skip(frames.clone(), rate1, sync1, transport, rate);
        self.lfo2.skip(frames, rate2, sync2, transport, rate);
        self.cutoff.skip(left.len());
        self.volume.skip(left.len());
        left.fill(0.0);
        right.fill(0.0);
    }

    /// Give the next frame of the voice. `now` is the transport at the frame.
    #[inline]
    pub(super) fn next_frame(&mut self, block: &mut VoiceBlock, now: &TransportInfo) -> f32 {
        if block.kit_on && self.active {
            self.run_kit(block, now);
        }
        let rate = self.sample_rate;
        let v = &block.values;
        let settings = &block.settings;
        let lfo1 = self.lfo1.next_value(
            settings.shape1,
            v[index::LFO1_RATE],
            settings.sync1,
            now,
            rate,
        );
        let lfo2 = self.lfo2.next_value(
            settings.shape2,
            v[index::LFO2_RATE],
            settings.sync2,
            now,
            rate,
        );
        block.lfos = [lfo1, lfo2];
        let base_cutoff = self.cutoff.next_value();
        let gain = self.volume.next_value();
        if !self.active {
            return 0.0;
        }

        let filter_level = self.filter_env.next_level();
        let amp_level = self.amp_env.next_level();
        let note = self.glide.next_note()
            + settings.bend
            + lfo1 * v[index::LFO1_PITCH]
            + lfo2 * settings.vibrato_depth;
        let mixed = self.mix_sources(block, note, lfo1, filter_level);
        let frame = FilterFrame {
            cutoff: base_cutoff * self.cutoff_octaves(block, note, lfo1, filter_level).exp2(),
            note,
            level: filter_level,
        };
        let filtered = match block.filter2 {
            None => self.filter_one(block, &frame, mixed),
            Some(second) => self.filter_both(block, second, &frame, mixed),
        };

        let velocity_gain = 1.0 - v[index::VELOCITY_AMP] * (1.0 - self.velocity);
        let tremolo = 1.0 - v[index::LFO1_AMP] * 0.5 * (1.0 - lfo1);
        let mut out = filtered * amp_level * velocity_gain * tremolo * gain;
        if self.accent > 0.0 {
            out *= 1.0 + self.accent;
        }
        if self.amp_env.is_idle() {
            self.active = false;
        }
        out
    }

    /// Count the frames of the Mod kit: at the start of a control block, set the values and the
    /// settings of `block` again.
    #[inline]
    fn run_kit(&mut self, block: &mut VoiceBlock, now: &TransportInfo) {
        if self.kit_left == 0 {
            self.kit_left = KIT_FRAMES;
            self.update_kit(now, block.lfos);
            block.values = self.kit_values;
            block.settings = Settings::new(&block.values, &self.expression);
        }
        self.kit_left -= 1;
    }

    /// Give the next sample of the oscillator mixer for `note`.
    #[inline]
    fn mix_sources(&mut self, block: &VoiceBlock, note: f32, lfo1: f32, filter_level: f32) -> f32 {
        let v = &block.values;
        let base = block.settings.base;
        let rate = self.sample_rate;
        let increment = (note_frequency(note) / rate).min(0.45);
        let settings = OscSettings {
            width: (base.width + lfo1 * v[index::LFO1_WIDTH] + filter_level * v[index::ENV_WIDTH])
                .clamp(0.05, 0.95),
            metal: (base.metal + lfo1 * v[index::LFO1_METAL] + filter_level * v[index::ENV_METAL])
                .clamp(0.0, 1.0),
            ..base
        };
        self.oscillator.next_sample(&settings, increment, rate)
            + NOISE_FLOOR * self.oscillator.noise()
    }

    /// Give the modulation of the cutoff of filter 1 in octaves.
    #[inline]
    fn cutoff_octaves(&self, block: &VoiceBlock, note: f32, lfo1: f32, filter_level: f32) -> f32 {
        let v = &block.values;
        let mut octaves = filter_level * v[index::ENV_AMOUNT]
            + v[index::KEY_TRACK] * (note - 60.0) / 12.0
            + v[index::VELOCITY_CUTOFF] * (self.velocity - 1.0)
            + lfo1 * v[index::LFO1_CUTOFF]
            + block.settings.pressure;
        if block.kit_on {
            // The base cutoff has a ramp: the kit moves it in octaves.
            octaves += (v[index::CUTOFF] / self.values[index::CUTOFF]).log2();
        }
        if self.accent > 0.0 {
            octaves += self.accent * ACCENT_OCTAVES * filter_level;
        }
        octaves
    }

    /// Filter `mixed` with filter 1 at twice the sample rate.
    #[inline]
    fn filter_one(&mut self, block: &VoiceBlock, frame: &FilterFrame, mixed: f32) -> f32 {
        let Settings {
            mode,
            resonance,
            drive,
            brute,
            ..
        } = block.settings;
        let rate = 2.0 * self.sample_rate;
        let Self {
            oversampler,
            filter,
            feedback,
            ..
        } = self;
        oversampler.process(mixed, |x| {
            let input = approx::tanh_fine(drive * (x + brute * *feedback));
            let out = filter.process(input, mode, frame.cutoff, resonance, rate);
            *feedback = approx::tanh_fine(out);
            out
        })
    }

    /// Filter `mixed` with filter 1 and filter 2 (`second`) at twice the sample rate.
    #[inline]
    fn filter_both(
        &mut self,
        block: &VoiceBlock,
        second: Filter2,
        frame: &FilterFrame,
        mixed: f32,
    ) -> f32 {
        let v = &block.values;
        let Settings {
            mode,
            resonance,
            drive,
            brute,
            ..
        } = block.settings;
        let rate = 2.0 * self.sample_rate;
        if self.filter2_left == 0 {
            self.filter2_left = KIT_FRAMES;
            let octaves = frame.level * v[index::FILTER2_ENV]
                + v[index::FILTER2_KEY_TRACK] * (frame.note - 60.0) / 12.0;
            self.filter2.set(
                second.kind,
                v[index::FILTER2_CUTOFF] * octaves.exp2(),
                v[index::FILTER2_RESONANCE],
                v[index::FILTER2_MORPH],
                rate,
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
            let first = filter.process(input, mode, frame.cutoff, resonance, rate);
            let out = if second.parallel {
                first * (1.0 - balance) + filter2.process(input) * balance
            } else {
                filter2.process(first)
            };
            *feedback = approx::tanh_fine(out);
            out
        })
    }
}

//! The voice of Mono: its envelopes and its Mod kit.

use sounder_dsp::TransportInfo;
use sounder_modkit::{Source, SourceValues};

use super::{KIT_FRAMES, MonoEngine};
use crate::{PARAMS, index};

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
}

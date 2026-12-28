//! One voice of FM6 and the settings of its operators.

use sounder_synths::Glide;

use super::Fm6Engine;
use super::envelopes::{OpEnvelope, PitchEnvelope};
use crate::algorithms::{FreeOperators, OPERATORS, Operators};
use crate::{PARAM_COUNT, index, tables};

/// The settings of one operator of a voice that come from the parameters, the key and the velocity.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OpSettings {
    pub(super) targets: [f32; 4],
    pub(super) speeds: [f32; 4],
    /// The frequency factor (ratio mode) or the frequency in Hz (fixed mode), with the detune.
    pub(super) frequency: f32,
    pub(super) fixed: bool,
    pub(super) amp_mod: f32,
}

/// One voice.
#[derive(Debug, Clone, Copy)]
pub(super) struct FmVoice {
    pub(super) active: bool,
    pub(super) key: u8,
    pub(super) velocity: f32,
    pub(super) glide: Glide,
    /// The six operators of the algorithms of the reference.
    pub(super) operators: Operators,
    /// The eight operators of the free routing.
    pub(super) free: FreeOperators,
    pub(super) envelopes: [OpEnvelope; OPERATORS],
    pub(super) pitch: PitchEnvelope,
    pub(super) settings: [OpSettings; OPERATORS],
    /// The parameter generation of the settings.
    pub(super) generation: u32,
    /// The gains of the operators at the end of the last control block.
    pub(super) gains: [f32; OPERATORS],
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    pub(super) random: f32,
    /// Tells if the Mod kit must start the modulators of the voice.
    pub(super) kit_start: bool,
    /// Tells if the Mod kit must release the modulators of the voice.
    pub(super) kit_release: bool,
}

impl Default for FmVoice {
    fn default() -> Self {
        Self {
            active: false,
            key: 60,
            velocity: 1.0,
            glide: Glide::new(60.0),
            operators: Operators::default(),
            free: FreeOperators::default(),
            envelopes: [OpEnvelope::default(); OPERATORS],
            pitch: PitchEnvelope::default(),
            settings: [OpSettings::default(); OPERATORS],
            generation: u32::MAX,
            gains: [0.0; OPERATORS],
            random: 0.0,
            kit_start: false,
            kit_release: false,
        }
    }
}

impl Fm6Engine {
    /// Calculate the operator settings of a voice from the parameters, its key and its velocity.
    pub(super) fn update_settings(values: &[f32; PARAM_COUNT], voice: &mut FmVoice) {
        let key = voice.key;
        for (op, settings) in voice.settings.iter_mut().enumerate() {
            let p = |field: usize| values[index::op(op + 1, field)];
            let curves = [
                p(index::LEFT_CURVE).round() as u8,
                p(index::RIGHT_CURVE).round() as u8,
            ];
            let key_scaling = tables::key_level_scaling(
                key,
                p(index::BREAK_POINT),
                [p(index::LEFT_DEPTH), p(index::RIGHT_DEPTH)],
                curves,
            );
            let level = tables::operator_level(
                p(index::LEVEL),
                key_scaling,
                tables::velocity_level(voice.velocity, p(index::VELOCITY_SENS).round()),
            );
            let rate_scaling = tables::key_rate_scaling(key, p(index::RATE_SCALING).round());
            for stage in 0..4 {
                settings.targets[stage] = tables::envelope_target(p(index::LEVEL1 + stage), level);
                settings.speeds[stage] =
                    tables::envelope_speed(p(index::RATE1 + stage), rate_scaling);
            }
            let detune = (p(index::DETUNE).round() * tables::DETUNE_STEP).exp2();
            settings.fixed = p(index::MODE) >= 0.5;
            settings.frequency = detune
                * if settings.fixed {
                    tables::fixed_frequency(p(index::COARSE), p(index::FINE))
                } else {
                    tables::ratio(p(index::COARSE), p(index::FINE))
                };
            settings.amp_mod = tables::amp_mod_sensitivity(p(index::AMP_MOD_SENS));
        }
    }
}

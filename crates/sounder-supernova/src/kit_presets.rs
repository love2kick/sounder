//! The factory presets of Supernova with Mod kit routes (phase 108).

use sounder_modkit::{EnvDef, LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};
use sounder_synths::kit::KitPreset;

use crate::index as i;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, p};

/// Give Mod kit LFO 3 as a source: the first LFO of the kit.
const LFO3: Source = Source::Lfo(FIRST_KIT_LFO as u8);

/// Give Mod kit envelope 4 as a source: the first envelope of the kit.
const ENV4: Source = Source::Env(FIRST_KIT_ENVELOPE as u8);

/// Give a kit with one LFO (`points`, free `rate` in Hz or `sync` in
/// quarter notes) and `routes` from it: (target index, amount).
fn lfo_kit(
    points: Vec<sounder_modkit::Point>,
    rate: f32,
    sync: f32,
    routes: &[(usize, f32)],
) -> ModPatch {
    ModPatch {
        lfos: vec![LfoDef {
            settings: LfoSettings {
                rate,
                sync,
                mode: LfoMode::Retrigger,
                ..LfoSettings::default()
            },
            points,
        }],
        routes: routes
            .iter()
            .map(|(target, amount)| Route::new(LFO3, *target as u16, *amount))
            .collect(),
        ..ModPatch::default()
    }
}

/// Give a kit with one envelope and `routes` from it: (target index, amount).
fn env_kit(env: EnvDef, routes: &[(usize, f32)]) -> ModPatch {
    ModPatch {
        envelopes: vec![env],
        routes: routes
            .iter()
            .map(|(target, amount)| Route::new(ENV4, *target as u16, *amount))
            .collect(),
        ..ModPatch::default()
    }
}

/// The factory presets with Mod kit routes.
pub fn kit_presets() -> Vec<KitPreset> {
    vec![
        KitPreset {
            name: "Kit Wobble Bass",
            tags: &["bass", "wobble", "kit"],
            changes: vec![
                p(i::OSC1_WAVE, 5.0),
                p(i::OSC2_COARSE, -12.0),
                p(i::BALANCE, 0.4),
                p(i::CUTOFF, 300.0),
                p(i::RESONANCE, 0.5),
                p(i::FILTER_ENV_AMOUNT, 0.0),
                p(i::VOICE_MODE, 1.0),
                p(i::VOLUME, -10.0),
            ],
            kit: lfo_kit(LfoDef::sine(), 2.0, 0.5, &[(i::CUTOFF, 0.35)]),
        },
        KitPreset {
            name: "Kit Trance Pluck",
            tags: &["pluck", "supersaw", "kit"],
            changes: vec![
                p(i::OSC1_CTRL1, 0.6),
                p(i::CUTOFF, 800.0),
                p(i::FILTER_ENV_AMOUNT, 0.0),
                p(i::AMP_DECAY, 0.35),
                p(i::AMP_SUSTAIN, 0.0),
                p(i::AMP_RELEASE, 0.3),
                p(i::DELAY_MIX, 0.25),
                p(i::VOLUME, -14.0),
            ],
            kit: env_kit(
                EnvDef {
                    attack: 0.002,
                    decay: 0.25,
                    sustain: 0.0,
                    release: 0.2,
                    ..EnvDef::default()
                },
                &[(i::CUTOFF, 0.5)],
            ),
        },
        KitPreset {
            name: "Kit Sweep Pad",
            tags: &["pad", "supersaw", "kit", "wide"],
            changes: vec![
                p(i::OSC1_CTRL1, 0.7),
                p(i::AMP_ATTACK, 0.8),
                p(i::AMP_RELEASE, 1.8),
                p(i::FILTER_ENV_AMOUNT, 0.0),
                p(i::CUTOFF, 1_200.0),
                p(i::CHORUS_MIX, 0.4),
                p(i::VOLUME, -8.0),
            ],
            kit: lfo_kit(
                LfoDef::triangle(),
                0.1,
                0.0,
                &[(i::CUTOFF, 0.25), (i::BALANCE, 0.3)],
            ),
        },
        KitPreset {
            name: "Kit Velocity Keys",
            tags: &["keys", "kit", "soft"],
            changes: vec![
                p(i::OSC1_WAVE, 5.0),
                p(i::OSC2_WAVE, 2.0),
                p(i::OSC2_COARSE, 12.0),
                p(i::BALANCE, 0.3),
                p(i::CUTOFF, 1_500.0),
                p(i::FILTER_ENV_AMOUNT, 1.5),
                p(i::FILTER_DECAY, 0.6),
                p(i::FILTER_SUSTAIN, 0.1),
                p(i::AMP_DECAY, 1.2),
                p(i::AMP_SUSTAIN, 0.4),
                p(i::AMP_RELEASE, 0.4),
                p(i::CHORUS_MIX, 0.3),
                p(i::VOLUME, -4.0),
            ],
            kit: ModPatch {
                routes: vec![Route::new(Source::Velocity, i::CUTOFF as u16, 0.2)],
                ..ModPatch::default()
            },
        },
        KitPreset {
            name: "Kit Gate Lead",
            tags: &["lead", "kit", "rhythmic"],
            changes: vec![
                p(i::OSC1_WAVE, 4.0),
                p(i::OSC2_WAVE, 1.0),
                p(i::OSC2_FINE, 8.0),
                p(i::BALANCE, 0.5),
                p(i::CUTOFF, 2_500.0),
                p(i::RESONANCE, 0.4),
                p(i::FILTER_ENV_AMOUNT, 0.0),
                p(i::VOICE_MODE, 2.0),
                p(i::DELAY_MIX, 0.2),
                p(i::VOLUME, -14.0),
            ],
            kit: lfo_kit(LfoDef::saw(), 2.0, 0.25, &[(i::CUTOFF, -0.3)]),
        },
        KitPreset {
            name: "Kit Ring Arp",
            tags: &["arp", "bell", "kit"],
            changes: vec![
                p(i::OSC1_WAVE, 5.0),
                p(i::OSC2_WAVE, 2.0),
                p(i::OSC2_COARSE, 7.0),
                p(i::RING, 0.4),
                p(i::CUTOFF, 4_000.0),
                p(i::FILTER_ENV_AMOUNT, 0.0),
                p(i::AMP_DECAY, 0.2),
                p(i::AMP_SUSTAIN, 0.0),
                p(i::AMP_RELEASE, 0.2),
                p(i::ARP_MODE, 1.0),
                p(i::ARP_OCTAVES, 1.0),
                p(i::DELAY_MIX, 0.3),
                p(i::VOLUME, -14.0),
            ],
            kit: ModPatch {
                routes: vec![Route::new(Source::Random, i::RING as u16, 0.4)],
                ..ModPatch::default()
            },
        },
    ]
}

//! The factory presets of Mono with Mod kit routes (phase 108).

use sounder_modkit::{EnvDef, LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};
use sounder_synths::kit::KitPreset;

use crate::index as i;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, p};

/// Mod kit LFO 3 as a source: the first LFO of the kit.
const LFO3: Source = Source::Lfo(FIRST_KIT_LFO as u8);

/// Mod kit envelope 3 as a source: the first envelope of the kit.
const ENV3: Source = Source::Env(FIRST_KIT_ENVELOPE as u8);

/// Give a kit LFO with `points`, the free `rate` in Hz or the `sync` in quarter notes.
fn lfo(points: Vec<sounder_modkit::Point>, rate: f32, sync: f32) -> LfoDef {
    LfoDef {
        settings: LfoSettings {
            rate,
            sync,
            mode: LfoMode::Retrigger,
            ..LfoSettings::default()
        },
        points,
    }
}

/// Give routes from `source`: (target index, amount).
fn routes(source: Source, list: &[(usize, f32)]) -> Vec<Route> {
    list.iter()
        .map(|(target, amount)| Route::new(source, *target as u16, *amount))
        .collect()
}

/// The factory presets with Mod kit routes.
pub fn kit_presets() -> Vec<KitPreset> {
    vec![
        KitPreset {
            waves: Default::default(),
            name: "Kit Acid Bass",
            tags: &["bass", "acid", "kit"],
            changes: vec![
                p(i::CUTOFF, 300.0),
                p(i::RESONANCE, 0.75),
                p(i::ENV_AMOUNT, 0.0),
                p(i::DRIVE, 0.3),
                p(i::AMP_RELEASE, 0.05),
                p(i::GLIDE, 0.06),
                p(i::VOLUME, -14.0),
            ],
            kit: ModPatch {
                envelopes: vec![EnvDef {
                    attack: 0.002,
                    decay: 0.2,
                    sustain: 0.0,
                    release: 0.1,
                    ..EnvDef::default()
                }],
                routes: [
                    routes(ENV3, &[(i::CUTOFF, 0.4)]),
                    routes(Source::Velocity, &[(i::RESONANCE, 0.15)]),
                ]
                .concat(),
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Kit Metal Lead",
            tags: &["lead", "metal", "kit"],
            changes: vec![
                p(i::SAW, 0.6),
                p(i::TRIANGLE, 0.6),
                p(i::CUTOFF, 4_000.0),
                p(i::ENV_AMOUNT, 1.0),
                p(i::VIBRATO, 0.1),
                p(i::GLIDE, 0.05),
                p(i::VOLUME, -14.0),
            ],
            kit: ModPatch {
                lfos: vec![lfo(LfoDef::triangle(), 0.6, 0.0)],
                routes: routes(LFO3, &[(i::METAL, 0.5)]),
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Kit Drift Drone",
            tags: &["drone", "dark", "kit"],
            changes: vec![
                p(i::SAW, 0.5),
                p(i::ULTRA, 0.8),
                p(i::SUB, 0.5),
                p(i::CUTOFF, 400.0),
                p(i::RESONANCE, 0.3),
                p(i::ENV_AMOUNT, 0.0),
                p(i::AMP_ATTACK, 1.0),
                p(i::AMP_RELEASE, 2.0),
                p(i::VOLUME, -12.0),
            ],
            kit: ModPatch {
                lfos: vec![lfo(LfoDef::sine(), 0.08, 0.0)],
                routes: routes(LFO3, &[(i::CUTOFF, 0.2), (i::ULTRA, -0.3)]),
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Kit Pulse Arp",
            tags: &["arp", "pwm", "kit"],
            changes: vec![
                p(i::SAW, 0.0),
                p(i::PULSE, 1.0),
                p(i::CUTOFF, 2_500.0),
                p(i::ENV_AMOUNT, 1.5),
                p(i::FILTER_DECAY, 0.15),
                p(i::FILTER_SUSTAIN, 0.0),
                p(i::ARP_MODE, 1.0),
                p(i::ARP_RATE, 3.0),
                p(i::VOLUME, -14.0),
            ],
            kit: ModPatch {
                lfos: vec![lfo(LfoDef::triangle(), 2.0, 2.0)],
                routes: routes(LFO3, &[(i::WIDTH, 0.3)]),
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Kit Noise Snare",
            tags: &["drums", "snare", "kit"],
            changes: vec![
                p(i::SAW, 0.0),
                p(i::TRIANGLE, 0.6),
                p(i::NOISE, 0.8),
                p(i::FILTER_MODE, 2.0),
                p(i::CUTOFF, 1_200.0),
                p(i::ENV_AMOUNT, 0.0),
                p(i::AMP_DECAY, 0.18),
                p(i::AMP_SUSTAIN, 0.0),
                p(i::AMP_RELEASE, 0.1),
                p(i::VOLUME, -10.0),
            ],
            kit: ModPatch {
                envelopes: vec![EnvDef {
                    attack: 0.001,
                    decay: 0.05,
                    sustain: 0.0,
                    release: 0.05,
                    ..EnvDef::default()
                }],
                routes: routes(ENV3, &[(i::TRIANGLE, 0.4)]),
                ..ModPatch::default()
            },
        },
    ]
}

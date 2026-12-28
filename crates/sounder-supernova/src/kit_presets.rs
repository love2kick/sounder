//! The factory presets of Supernova with Mod kit routes (phase 108) and
//! with the wavetable oscillator and the inserts (phase 110).

use sounder_dsp::synth2::{INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_MIX, INSERT_TYPE};
use sounder_modkit::{EnvDef, LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};
use sounder_synths::kit::KitPreset;
use sounder_synths::waves::WavePatch;

use crate::index as i;
use crate::presets::{PAD, p};
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO};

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

/// Give the wavetables with the factory table `name` (see
/// [`sounder_dsp::wavefactory`]) as the user table.
fn factory_table(name: &str) -> WavePatch {
    let mut waves = WavePatch::default();
    waves.tables[0] = sounder_dsp::wavefactory::table(name).map(std::sync::Arc::new);
    waves
}

/// Give a preset change of parameter `offset` of insert `n`.
const fn insert(n: usize, offset: usize, value: f64) -> (u32, f64) {
    p(i::insert(n, offset), value)
}

/// The insert types of the presets (steps of [`sounder_dsp::synth2::INSERT_TYPES`]).
const SOFT: f64 = 1.0;
const FOLD: f64 = 4.0;
const FORMANT: f64 = 10.0;

/// The step of the user table.
const USER: f64 = crate::table::USER_TABLE as f64;

/// The factory presets with Mod kit routes, wavetables and inserts.
pub fn kit_presets() -> Vec<KitPreset> {
    let mut presets = kit_route_presets();
    presets.extend(table_presets());
    presets
}

/// The presets of phase 110: the wavetable oscillator and the inserts.
fn table_presets() -> Vec<KitPreset> {
    vec![
        KitPreset {
            name: "Table Vocal Lead",
            tags: &["lead", "wavetable", "vocal", "kit"],
            changes: vec![
                p(i::TABLE_MIX, 1.0),
                p(i::TABLE, 2.0),
                p(i::TABLE_POSITION, 0.5),
                p(i::TABLE_UNISON, 4.0),
                p(i::TABLE_DETUNE, 14.0),
                p(i::CUTOFF, 6_000.0),
                p(i::RESONANCE, 0.1),
                p(i::FILTER_ENV_AMOUNT, 1.0),
                p(i::AMP_RELEASE, 0.35),
                p(i::VOICE_MODE, 2.0),
                p(i::GLIDE, 0.05),
                p(i::DELAY_MIX, 0.2),
                p(i::VOLUME, -11.0),
            ],
            kit: lfo_kit(LfoDef::sine(), 0.4, 0.0, &[(i::TABLE_POSITION, 0.4)]),
            waves: WavePatch::default(),
        },
        KitPreset {
            name: "Table Glass Pad",
            tags: &["pad", "wavetable", "bell", "kit"],
            changes: vec![
                p(i::TABLE_MIX, 1.0),
                p(i::TABLE, USER),
                p(i::TABLE_UNISON, 6.0),
                p(i::TABLE_DETUNE, 22.0),
                p(i::TABLE_BLEND, 0.6),
                PAD[0],
                PAD[1],
                p(i::CUTOFF, 4_000.0),
                p(i::FILTER_ENV_AMOUNT, 0.5),
                p(i::CHORUS_MIX, 0.4),
                p(i::VOLUME, -12.0),
            ],
            kit: env_kit(
                EnvDef {
                    attack: 3.0,
                    decay: 2.0,
                    sustain: 0.6,
                    release: 1.5,
                    ..EnvDef::default()
                },
                &[(i::TABLE_POSITION, 0.7)],
            ),
            waves: factory_table("Bell Bright"),
        },
        KitPreset {
            name: "Hyper Table Saw",
            tags: &["lead", "wavetable", "supersaw", "wide"],
            changes: vec![
                p(i::TABLE_MIX, 0.5),
                p(i::TABLE_POSITION, 0.6),
                p(i::TABLE_UNISON, 15.0),
                p(i::TABLE_DETUNE, 30.0),
                p(i::TABLE_BLEND, 0.7),
                p(i::OSC1_CTRL1, 0.7),
                p(i::CUTOFF, 7_000.0),
                p(i::FILTER_ENV_AMOUNT, 0.5),
                p(i::AMP_RELEASE, 0.4),
                p(i::CHORUS_MIX, 0.3),
                p(i::DELAY_MIX, 0.2),
                p(i::VOLUME, -8.0),
            ],
            kit: ModPatch::default(),
            waves: WavePatch::default(),
        },
        KitPreset {
            name: "Fold Table Bass",
            tags: &["bass", "wavetable", "fold", "kit"],
            changes: vec![
                p(i::TABLE_MIX, 1.0),
                p(i::TABLE, USER),
                p(i::TABLE_POSITION, 0.3),
                p(i::VOICE_MODE, 1.0),
                p(i::CUTOFF, 1_200.0),
                p(i::RESONANCE, 0.3),
                p(i::FILTER_ENV_AMOUNT, 2.0),
                p(i::FILTER_DECAY, 0.3),
                p(i::FILTER_SUSTAIN, 0.2),
                insert(0, INSERT_TYPE, FOLD),
                insert(0, INSERT_AMOUNT, 0.3),
                p(i::VOLUME, -12.0),
            ],
            kit: env_kit(
                EnvDef {
                    attack: 0.002,
                    decay: 0.4,
                    sustain: 0.1,
                    release: 0.2,
                    ..EnvDef::default()
                },
                &[(i::insert(0, INSERT_AMOUNT), 0.4)],
            ),
            waves: factory_table("FM Sweep"),
        },
        KitPreset {
            name: "Formant Drive Keys",
            tags: &["keys", "formant", "drive", "kit"],
            changes: vec![
                p(i::OSC1_WAVE, 5.0),
                p(i::CUTOFF, 5_000.0),
                p(i::FILTER_ENV_AMOUNT, 1.0),
                p(i::AMP_DECAY, 0.8),
                p(i::AMP_SUSTAIN, 0.4),
                p(i::AMP_RELEASE, 0.4),
                insert(0, INSERT_TYPE, FORMANT),
                insert(0, INSERT_AMOUNT, 0.3),
                insert(0, INSERT_FEEDBACK, 0.6),
                insert(1, INSERT_TYPE, SOFT),
                insert(1, INSERT_AMOUNT, 0.3),
                insert(1, INSERT_MIX, 0.6),
                p(i::CHORUS_MIX, 0.3),
                p(i::VOLUME, -4.0),
            ],
            kit: lfo_kit(
                LfoDef::triangle(),
                0.5,
                0.0,
                &[(i::insert(0, INSERT_AMOUNT), 0.4)],
            ),
            waves: WavePatch::default(),
        },
    ]
}

/// The presets of phase 108: Mod kit routes on the oscillators 1 and 2.
fn kit_route_presets() -> Vec<KitPreset> {
    vec![
        KitPreset {
            waves: Default::default(),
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
            waves: Default::default(),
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
            waves: Default::default(),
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
            waves: Default::default(),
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
            waves: Default::default(),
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
            waves: Default::default(),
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

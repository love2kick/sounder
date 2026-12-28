//! The factory presets of Mono with Mod kit routes (phase 108), the note
//! sequencer and filter 2 (phase 110).

use sounder_modkit::{
    EnvDef, LaneDef, LaneMode, LaneSettings, LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source,
    Step,
};
use sounder_synths::kit::KitPreset;

use crate::index as i;
use crate::presets::p;
use crate::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO};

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

/// Give a note lane of 16th notes on the bars of the song with `steps`:
/// (note, gate, slide, accent). A gate of 0 is a rest.
fn note_lane(steps: &[(i8, f32, bool, bool)]) -> LaneDef {
    LaneDef {
        settings: LaneSettings {
            length: steps.len() as u8,
            sync: 0.25,
            retrigger: false,
            mode: LaneMode::Notes,
            ..LaneSettings::default()
        },
        steps: steps
            .iter()
            .map(|&(note, gate, slide, accent)| Step::note(note, gate, slide, accent))
            .collect(),
    }
}

/// The step of a note lane: `note` with a gate of 0.5.
const fn n(note: i8) -> (i8, f32, bool, bool) {
    (note, 0.5, false, false)
}

/// The step of a note lane: `note` with an accent.
const fn a(note: i8) -> (i8, f32, bool, bool) {
    (note, 0.5, false, true)
}

/// The step of a note lane: `note` that slides into the next step.
const fn s(note: i8) -> (i8, f32, bool, bool) {
    (note, 1.0, true, false)
}

/// A rest of a note lane.
const REST: (i8, f32, bool, bool) = (0, 0.0, false, false);

/// The factory presets with Mod kit routes, the note sequencer and filter 2.
pub fn kit_presets() -> Vec<KitPreset> {
    let mut presets = route_presets();
    presets.extend(sequencer_and_filter_presets());
    presets
}

/// The presets with Mod kit routes.
fn route_presets() -> Vec<KitPreset> {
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

/// The presets with the note sequencer and filter 2.
fn sequencer_and_filter_presets() -> Vec<KitPreset> {
    vec![
        KitPreset {
            waves: Default::default(),
            name: "Seq Acid Line",
            tags: &["bass", "acid", "sequencer"],
            changes: vec![
                p(i::SAW, 1.0),
                p(i::CUTOFF, 280.0),
                p(i::RESONANCE, 0.8),
                p(i::DRIVE, 0.35),
                p(i::ENV_AMOUNT, 3.0),
                p(i::FILTER_DECAY, 0.18),
                p(i::FILTER_SUSTAIN, 0.0),
                p(i::AMP_SUSTAIN, 0.8),
                p(i::AMP_RELEASE, 0.04),
                p(i::KEY_TRACK, 0.3),
                p(i::SEQUENCER, 1.0),
                p(i::SEQ_ACCENT, 0.7),
                p(i::SEQ_SLIDE, 0.07),
                p(i::VOLUME, -16.0),
            ],
            kit: ModPatch {
                lanes: vec![note_lane(&[
                    a(0),
                    n(0),
                    s(12),
                    n(0),
                    REST,
                    a(0),
                    n(3),
                    s(0),
                    n(7),
                    REST,
                    a(0),
                    n(12),
                    s(10),
                    n(7),
                    n(0),
                    a(3),
                ])],
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Dual Filter Lead",
            tags: &["lead", "filter", "dual"],
            changes: vec![
                p(i::SAW, 0.8),
                p(i::PULSE, 0.5),
                p(i::WIDTH, 0.35),
                p(i::CUTOFF, 1_800.0),
                p(i::RESONANCE, 0.35),
                p(i::ENV_AMOUNT, 1.5),
                p(i::FILTER_DECAY, 0.5),
                p(i::FILTER_SUSTAIN, 0.4),
                p(i::FILTER2_TYPE, 5.0),
                p(i::FILTER_ROUTING, 1.0),
                p(i::FILTER2_CUTOFF, 1_200.0),
                p(i::FILTER2_RESONANCE, 0.6),
                p(i::FILTER2_ENV, 1.0),
                p(i::FILTER_BALANCE, 0.45),
                p(i::GLIDE, 0.05),
                p(i::VIBRATO, 0.08),
                p(i::AMP_RELEASE, 0.3),
                p(i::VOLUME, -10.0),
            ],
            kit: ModPatch {
                lfos: vec![lfo(LfoDef::sine(), 0.0, 1.0)],
                routes: routes(LFO3, &[(i::FILTER2_CUTOFF, 0.15)]),
                ..ModPatch::default()
            },
        },
        KitPreset {
            waves: Default::default(),
            name: "Seq Vowel Pulse",
            tags: &["sequencer", "vowel", "dual"],
            changes: vec![
                p(i::SAW, 0.0),
                p(i::PULSE, 1.0),
                p(i::WIDTH, 0.45),
                p(i::CUTOFF, 2_400.0),
                p(i::RESONANCE, 0.2),
                p(i::ENV_AMOUNT, 1.0),
                p(i::FILTER_DECAY, 0.2),
                p(i::FILTER_SUSTAIN, 0.2),
                p(i::FILTER2_TYPE, 16.0),
                p(i::FILTER2_RESONANCE, 0.5),
                p(i::FILTER2_MORPH, 0.2),
                p(i::AMP_DECAY, 0.25),
                p(i::AMP_SUSTAIN, 0.5),
                p(i::AMP_RELEASE, 0.08),
                p(i::SEQUENCER, 1.0),
                p(i::VOLUME, -12.0),
            ],
            kit: ModPatch {
                lfos: vec![lfo(LfoDef::triangle(), 0.0, 4.0)],
                routes: routes(LFO3, &[(i::FILTER2_MORPH, 0.6)]),
                lanes: vec![note_lane(&[
                    a(0),
                    n(7),
                    n(12),
                    n(7),
                    n(0),
                    n(7),
                    a(15),
                    n(12),
                ])],
                ..ModPatch::default()
            },
        },
    ]
}

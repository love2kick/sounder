//! The factory presets of Workstation with sample zones (phase 110): the
//! drum samples and the vocal samples of the demo project.
//!
//! The zone files are paths relative to the folder of the preset files
//! (`presets/org.sounder.workstation`): the source tree and the package
//! have the demo folder two folders above it.

use sounder_core::zones::{ZoneDef, ZoneMap, replace_zones};
use sounder_modkit::{LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};
use sounder_synths::kit::replace_kit;

use crate::samples::USER_SAMPLE;
use crate::{FIRST_KIT_LFO, index, preset_state};

/// The folder of the demo samples, relative to the folder of the preset files.
pub const DEMO_AUDIO: &str = "../../demo/audio";

/// A factory preset with sample zones.
#[derive(Debug, Clone, PartialEq)]
pub struct ZonePreset {
    /// The preset name.
    pub name: &'static str,
    /// The tags: the category first.
    pub tags: &'static [&'static str],
    /// The values that differ from the defaults: (parameter ID, value).
    pub changes: Vec<(u32, f64)>,
    /// The zones of the user multisample.
    pub zones: ZoneMap,
    /// The routes and the modulators of the Mod kit.
    pub kit: ModPatch,
}

impl ZonePreset {
    /// Give the state text of the preset.
    pub fn state(&self) -> String {
        replace_kit(
            &replace_zones(&preset_state(&self.changes), &self.zones),
            &self.kit,
        )
    }
}

/// Give a preset change for the parameter at `index`: (ID, value).
const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

/// Give a zone of the demo file `file` (under [`DEMO_AUDIO`]) on `keys` with the root at the low key.
fn zone(file: &str, keys: (u8, u8)) -> ZoneDef {
    let name = file.rsplit('/').next().unwrap_or(file);
    ZoneDef {
        name: name.trim_end_matches(".wav").to_owned(),
        file: Some(format!("{DEMO_AUDIO}/{file}")),
        root: keys.0,
        keys,
        ..ZoneDef::default()
    }
}

/// Give a drum zone of `file` on one `key`.
fn drum(file: &str, key: u8) -> ZoneDef {
    zone(&format!("drums/{file}"), (key, key))
}

/// The factory presets with sample zones.
pub fn zone_presets() -> Vec<ZonePreset> {
    vec![
        ZonePreset {
            name: "Demo Drum Kit",
            tags: &["drums", "kit", "zones"],
            changes: vec![
                p(index::OSC1_SAMPLE, USER_SAMPLE as f64),
                p(index::AMP_RELEASE, 2.0),
                p(index::VELOCITY_LEVEL, 0.5),
                p(index::LEVEL, -10.0),
            ],
            zones: ZoneMap {
                zones: vec![
                    drum("kick.wav", 36),
                    drum("rim.wav", 37),
                    // Two snares in two round robin groups: each hit sounds a little different.
                    drum("snare.wav", 38),
                    ZoneDef {
                        tune: 30.0,
                        gain: -1.5,
                        group: 1,
                        ..drum("snare.wav", 38)
                    },
                    drum("clap.wav", 39),
                    // Two velocity layers of the closed hat.
                    ZoneDef {
                        velocities: (1, 80),
                        tune: -40.0,
                        gain: -5.0,
                        ..drum("hat_closed.wav", 42)
                    },
                    ZoneDef {
                        velocities: (81, 127),
                        ..drum("hat_closed.wav", 42)
                    },
                    drum("hat_open.wav", 46),
                    ZoneDef {
                        gain: -4.0,
                        ..drum("crash.wav", 49)
                    },
                    ZoneDef {
                        gain: -3.0,
                        ..drum("ride.wav", 51)
                    },
                ],
            },
            kit: ModPatch::default(),
        },
        ZonePreset {
            name: "Vocal Chop Keys",
            tags: &["vocal", "chops", "zones"],
            changes: vec![
                p(index::OSC1_SAMPLE, USER_SAMPLE as f64),
                p(index::FILTER_TYPE, 16.0),
                p(index::FILTER_MORPH, 0.3),
                p(index::CUTOFF, 1_000.0),
                p(index::RESONANCE, 0.4),
                p(index::KEY_TRACK, 0.0),
                p(index::AMP_RELEASE, 0.2),
                p(index::LEVEL, 0.0),
            ],
            zones: ZoneMap {
                zones: vec![
                    zone("vocal_check_this_out.wav", (48, 59)),
                    zone("vocal_word_up.wav", (60, 71)),
                    zone("vocal_count_in.wav", (72, 84)),
                ],
            },
            kit: ModPatch {
                lfos: vec![LfoDef {
                    settings: LfoSettings {
                        sync: 1.0,
                        mode: LfoMode::Retrigger,
                        ..LfoSettings::default()
                    },
                    points: LfoDef::triangle(),
                }],
                routes: vec![Route::new(
                    Source::Lfo(FIRST_KIT_LFO as u8),
                    index::FILTER_MORPH as u16,
                    0.3,
                )],
                ..ModPatch::default()
            },
        },
    ]
}

//! The factory presets of FM6 that the voice format of the reference cannot
//! keep (phase 110): eight operators in the matrix, operator waves from the
//! wavetables and Mod kit routes. They are not in the factory `.syx` bank.

use sounder_modkit::{LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};
use sounder_synths::kit::KitPreset;
use sounder_synths::params::{encode_extra, encode_state, preset_values};

use crate::index::{self as i, op};
use crate::{FIRST_KIT_LFO, PARAMS, name_state};

/// Give a preset change for the parameter at `index`: (ID, value).
const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

/// Give the changes of operator `n`: the frequency ratio (coarse, fine),
/// the output level, the envelope rates and levels.
fn operator(n: usize, coarse: f64, fine: f64, level: f64, envelope: [f64; 8]) -> Vec<(u32, f64)> {
    let mut changes = vec![
        p(op(n, i::COARSE), coarse),
        p(op(n, i::FINE), fine),
        p(op(n, i::LEVEL), level),
    ];
    for (stage, value) in envelope.into_iter().enumerate() {
        changes.push(p(op(n, i::RATE1) + stage, value));
    }
    changes
}

/// A bell envelope: a fast attack and a long fall to silence.
const BELL: [f64; 8] = [99.0, 28.0, 22.0, 35.0, 99.0, 62.0, 0.0, 0.0];

/// A strike: a fast attack and a fast fall.
const STRIKE: [f64; 8] = [99.0, 60.0, 40.0, 50.0, 99.0, 0.0, 0.0, 0.0];

/// An organ envelope: full while the key is down.
const HOLD: [f64; 8] = [99.0, 99.0, 99.0, 60.0, 99.0, 99.0, 99.0, 0.0];

/// The step of the matrix routing.
const MATRIX: f64 = 1.0;

/// The factory presets of phase 110.
pub fn design_presets() -> Vec<KitPreset> {
    vec![matrix_bell(), table_organ(), kit_growl()]
}

/// Eight operators: three carriers, a strike on top, a body with feedback.
fn matrix_bell() -> KitPreset {
    let mut changes = vec![
        p(i::ROUTING, MATRIX),
        p(i::fm(2, 1), 0.45),
        p(i::fm(4, 3), 0.35),
        p(i::fm(8, 2), 0.25),
        p(i::fm(7, 7), 0.15),
        p(i::OUT1, 1.0),
        p(i::OUT1 + 2, 0.6),
        p(i::OUT1 + 6, 0.35),
        p(i::VOLUME, -6.0),
    ];
    changes.extend(operator(1, 1.0, 0.0, 99.0, BELL));
    changes.extend(operator(2, 3.0, 0.0, 78.0, BELL));
    changes.extend(operator(3, 2.0, 0.0, 92.0, BELL));
    changes.extend(operator(4, 7.0, 0.0, 72.0, BELL));
    changes.extend(operator(7, 1.0, 0.0, 88.0, BELL));
    changes.extend(operator(8, 14.0, 0.0, 70.0, STRIKE));
    KitPreset {
        name: "Matrix Bell 8",
        tags: &["bell", "matrix", "eight operators"],
        changes,
        kit: ModPatch::default(),
        waves: Default::default(),
    }
}

/// Algorithm 5 with wavetable waves on the carriers.
fn table_organ() -> KitPreset {
    let mut changes = vec![
        p(i::ALGORITHM, 4.0),
        p(i::WAVE1, 5.0),
        p(i::SHAPE1, 0.3),
        p(i::WAVE1 + 2, 1.0),
        p(i::SHAPE1 + 2, 0.5),
        p(i::WAVE1 + 4, 3.0),
        p(i::SHAPE1 + 4, 0.4),
        p(i::VOLUME, -10.0),
    ];
    changes.extend(operator(1, 1.0, 0.0, 95.0, HOLD));
    changes.extend(operator(2, 1.0, 0.0, 55.0, HOLD));
    changes.extend(operator(3, 2.0, 0.0, 85.0, HOLD));
    changes.extend(operator(4, 4.0, 0.0, 50.0, HOLD));
    changes.extend(operator(5, 1.0, 0.0, 80.0, HOLD));
    changes.extend(operator(6, 3.0, 0.0, 45.0, HOLD));
    KitPreset {
        name: "Table Organ FM",
        tags: &["keys", "organ", "wavetable"],
        changes,
        kit: ModPatch::default(),
        waves: Default::default(),
    }
}

/// A mono bass: a modulator with feedback, an LFO of the kit on its level.
fn kit_growl() -> KitPreset {
    let mut changes = vec![
        p(i::ROUTING, MATRIX),
        p(i::fm(2, 1), 0.5),
        p(i::fm(2, 2), 0.3),
        p(i::OUT1, 1.0),
        p(i::VOICE_MODE, 1.0),
        p(i::VOLUME, -6.0),
    ];
    changes.extend(operator(1, 1.0, 0.0, 99.0, HOLD));
    changes.extend(operator(2, 1.0, 0.0, 80.0, HOLD));
    let lfo = LfoDef {
        settings: LfoSettings {
            sync: 0.5,
            mode: LfoMode::Retrigger,
            ..LfoSettings::default()
        },
        points: LfoDef::sine(),
    };
    KitPreset {
        name: "Kit FM Growl",
        tags: &["bass", "growl", "kit", "matrix"],
        changes,
        kit: ModPatch {
            lfos: vec![lfo],
            routes: vec![Route::new(
                Source::Lfo(FIRST_KIT_LFO as u8),
                i::fm(2, 1) as u16,
                0.35,
            )],
            ..ModPatch::default()
        },
        waves: Default::default(),
    }
}

/// Give the state text of a design preset: the values, the name and the Mod kit.
pub fn design_state(preset: &KitPreset) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, &preset.changes))
        + &encode_extra(&name_state(preset.name))
        + &sounder_synths::kit::encode_kit(&preset.kit)
}

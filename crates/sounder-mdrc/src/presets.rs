//! The factory presets of MDRC: the first ones here, the others by category in the modules.

mod arp;
mod bass;
mod drums;
mod effects;
mod keys;
mod lead;
mod pad;

use sounder_modkit::{
    EnvDef, LfoDef, LfoMode, LfoSettings, ModPatch, Point, Route, Source, Target,
};

use crate::frame_tables::{FRAME_TABLES_WORD, FrameTables, decode_frame_tables};
use crate::params::index as i;

/// Give the index of a place of oscillator `number`, 1 to 3.
const fn at(number: usize, place: usize) -> usize {
    i::OSC[number - 1] + place
}

/// Give a preset change for the parameter at `index`: (ID, value).
const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

/// Give a preset change for a place of oscillator `number`, 1 to 3.
const fn o(number: usize, place: usize, value: f64) -> (u32, f64) {
    p(at(number, place), value)
}

/// The steps of the waves.
mod wave {
    pub(super) const OFF: f64 = 0.0;
    pub(super) const TRIANGLE: f64 = 1.0;
    pub(super) const SAW: f64 = 2.0;
    pub(super) const PULSE: f64 = 4.0;
    pub(super) const TRIANGLE_PULSE: f64 = 5.0;
    pub(super) const NOISE: f64 = 8.0;
}

/// The step of the voice mode "Three notes".
const THREE_NOTES: f64 = 1.0;

/// The step of the voice mode "Mono".
const MONO: f64 = 2.0;

/// The step of the voice mode "Unison".
const UNISON: f64 = 3.0;

/// The step of the later chip.
const LATER_CHIP: f64 = 1.0;

/// The step of the frame clock with 100 Hz.
const FRAME_100: f64 = 2.0;

/// The step of the frame clock with 200 Hz.
const FRAME_200: f64 = 3.0;

/// The step of the frame clock with 1/32 notes.
const FRAME_32ND: f64 = 5.0;

/// The first LFOs of the Mod kit as sources.
const LFO_1: Source = Source::Lfo(0);
const LFO_2: Source = Source::Lfo(1);
const LFO_3: Source = Source::Lfo(2);

/// The envelope of oscillator 1 as a source.
const ENV_1: Source = Source::Env(0);

/// The first envelope of the Mod kit as a source.
const ENV_4: Source = Source::Env(3);

/// A part of the Mod kit of a preset. The LFOs and the envelopes get their numbers in their order.
#[derive(Debug, Clone, Copy)]
enum KitPart {
    /// The next LFO: its shape and its settings.
    Lfo(fn() -> Vec<Point>, LfoSettings),
    /// The next envelope, from Env 4.
    Env(EnvDef),
    /// A route.
    Route(Route),
}

/// Give an LFO that starts with each note, with `rate` in Hz.
const fn lfo(shape: fn() -> Vec<Point>, rate: f32) -> KitPart {
    let settings = LfoSettings {
        rate,
        sync: 0.0,
        mode: LfoMode::Retrigger,
        phase: 0.0,
        delay: 0.0,
        rise: 0.0,
        sustain: 0.5,
    };
    KitPart::Lfo(shape, settings)
}

/// Give an LFO that runs on from note to note, with `rate` in Hz.
const fn free_lfo(shape: fn() -> Vec<Point>, rate: f32) -> KitPart {
    match lfo(shape, rate) {
        KitPart::Lfo(shape, settings) => KitPart::Lfo(
            shape,
            LfoSettings {
                mode: LfoMode::Free,
                ..settings
            },
        ),
        other => other,
    }
}

/// Give an LFO that follows the song, with a cycle of `beats` quarter notes.
const fn song_lfo(shape: fn() -> Vec<Point>, beats: f32) -> KitPart {
    match free_lfo(shape, 1.0) {
        KitPart::Lfo(shape, settings) => KitPart::Lfo(
            shape,
            LfoSettings {
                sync: beats,
                ..settings
            },
        ),
        other => other,
    }
}

/// Give an envelope with the usual curves. The times are in seconds.
const fn env(attack: f32, decay: f32, sustain: f32, release: f32) -> KitPart {
    KitPart::Env(EnvDef {
        delay: 0.0,
        attack,
        hold: 0.0,
        decay,
        sustain,
        release,
        attack_curve: 0.0,
        decay_curve: 0.5,
        release_curve: 0.5,
    })
}

/// Give an envelope whose decay is a straight line.
const fn straight_env(attack: f32, decay: f32, sustain: f32, release: f32) -> KitPart {
    match env(attack, decay, sustain, release) {
        KitPart::Env(env) => KitPart::Env(EnvDef {
            decay_curve: 0.0,
            ..env
        }),
        other => other,
    }
}

/// Give a route from `source` to the parameter at `index`.
const fn route(source: Source, index: usize, amount: f32) -> KitPart {
    scaled(source, Source::Off, index, amount)
}

/// Give a route from `source` to the parameter at `index` that `by` scales.
const fn scaled(source: Source, by: Source, index: usize, amount: f32) -> KitPart {
    KitPart::Route(Route {
        source,
        target: Target::Param(index as u16),
        amount,
        bipolar: false,
        curve: 0.0,
        aux: by,
        on: true,
    })
}

/// A factory preset.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    /// The name.
    pub name: &'static str,
    /// The category.
    pub category: &'static str,
    /// More words for the search.
    pub tags: &'static [&'static str],
    /// The values that differ from the defaults: (parameter ID, value).
    pub changes: &'static [(u32, f64)],
    /// The Mod kit, empty for none.
    kit: &'static [KitPart],
    /// The frame tables as in the state line after its version, or empty for none.
    tables: &'static str,
}

impl Preset {
    /// Give the frame tables.
    pub fn frame_tables(&self) -> FrameTables {
        decode_frame_tables(&format!("{FRAME_TABLES_WORD} 1 {}", self.tables))
    }

    /// Give the routes and the modulators of the Mod kit.
    pub fn mod_patch(&self) -> ModPatch {
        let mut patch = ModPatch::default();
        for part in self.kit {
            match *part {
                KitPart::Lfo(shape, settings) => patch.lfos.push(LfoDef {
                    settings,
                    points: shape(),
                }),
                KitPart::Env(env) => patch.envelopes.push(env),
                KitPart::Route(route) => patch.routes.push(route),
            }
        }
        patch
    }
}

/// The number of presets.
const COUNT: usize = FIRST.len()
    + bass::PRESETS.len()
    + lead::PRESETS.len()
    + arp::PRESETS.len()
    + pad::PRESETS.len()
    + keys::PRESETS.len()
    + drums::PRESETS.len()
    + effects::PRESETS.len();

/// The factory presets.
pub const PRESETS: [Preset; COUNT] = {
    let groups: [&[Preset]; 8] = [
        &FIRST,
        &bass::PRESETS,
        &lead::PRESETS,
        &arp::PRESETS,
        &pad::PRESETS,
        &keys::PRESETS,
        &drums::PRESETS,
        &effects::PRESETS,
    ];
    let mut all = [FIRST[0]; COUNT];
    let (mut group, mut place, mut count) = (0, 0, 0);
    while count < COUNT {
        if place == groups[group].len() {
            group += 1;
            place = 0;
        } else {
            all[count] = groups[group][place];
            place += 1;
            count += 1;
        }
    }
    all
};

/// The first presets.
const FIRST: [Preset; 12] = [
    Preset {
        name: "Init",
        category: "init",
        tags: &[],
        changes: &[],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Clay Bass",
        category: "bass",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.3),
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 7.0),
            o(1, i::RELEASE, 3.0),
            o(2, i::WAVE, wave::SAW),
            o(2, i::FINE, 6.0),
            o(2, i::DECAY, 8.0),
            o(2, i::SUSTAIN, 6.0),
            o(2, i::RELEASE, 3.0),
            p(i::CUTOFF, 0.46),
            p(i::RESONANCE, 0.4),
            p(i::VELOCITY_CUTOFF, 0.08),
            p(i::VOICE_MODE, MONO),
            p(i::GLIDE, 0.04),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Square Comet",
        category: "lead",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.36),
            o(1, i::SUSTAIN, 12.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::FINE, 8.0),
            o(2, i::SUSTAIN, 12.0),
            p(i::CUTOFF, 0.85),
            p(i::VOICE_MODE, MONO),
            p(i::GLIDE, 0.06),
            p(i::VIBRATO_DEPTH, 14.0),
            p(i::VIBRATO_DELAY, 0.35),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Quick Bead",
        category: "pluck",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.25),
            o(1, i::DECAY, 8.0),
            o(1, i::SUSTAIN, 0.0),
            o(1, i::RELEASE, 5.0),
            o(2, i::WAVE, wave::SAW),
            o(2, i::FINE, -7.0),
            o(2, i::DECAY, 7.0),
            o(2, i::SUSTAIN, 0.0),
            o(2, i::RELEASE, 5.0),
            p(i::CUTOFF, 0.66),
            p(i::KEY_TRACK, 0.2),
            p(i::VOICES, 7.0),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Slow Kiln",
        category: "pad",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.4),
            o(1, i::ATTACK, 10.0),
            o(1, i::DECAY, 11.0),
            o(1, i::SUSTAIN, 11.0),
            o(1, i::RELEASE, 10.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::PULSE_WIDTH, 0.56),
            o(2, i::FINE, 9.0),
            o(2, i::ATTACK, 11.0),
            o(2, i::DECAY, 11.0),
            o(2, i::RELEASE, 10.0),
            p(i::CUTOFF, 0.22),
            p(i::RESONANCE, 0.13),
            p(i::CHIP, LATER_CHIP),
            p(i::VIBRATO_DEPTH, 5.0),
            p(i::VIBRATO_RATE, 4.0),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Gravel Drum",
        category: "drums",
        tags: &[],
        changes: &[
            o(1, i::WAVE, wave::NOISE),
            o(1, i::TO_FILTER, 0.0),
            o(1, i::DECAY, 5.0),
            o(1, i::SUSTAIN, 0.0),
            o(1, i::RELEASE, 5.0),
            o(2, i::WAVE, wave::TRIANGLE),
            o(2, i::SEMITONES, 6.0),
            o(2, i::KEY_FOLLOW, 0.0),
            o(2, i::DECAY, 4.0),
            o(2, i::SUSTAIN, 0.0),
            o(2, i::RELEASE, 4.0),
            p(i::VELOCITY_LEVEL, 0.8),
            p(i::LEVEL, 0.0),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Ring Lantern",
        category: "bell",
        tags: &[],
        changes: &[
            o(1, i::WAVE, wave::TRIANGLE),
            o(1, i::RING, 1.0),
            o(1, i::DECAY, 11.0),
            o(1, i::SUSTAIN, 0.0),
            o(1, i::RELEASE, 10.0),
            o(2, i::WAVE, wave::TRIANGLE),
            o(2, i::DECAY, 10.0),
            o(2, i::SUSTAIN, 0.0),
            o(2, i::RELEASE, 10.0),
            // Without a wave, oscillator 3 is only the source of the ring modulation.
            o(3, i::WAVE, wave::OFF),
            o(3, i::SEMITONES, 19.0),
            p(i::CUTOFF, 1.0),
            p(i::RESONANCE, 0.0),
            p(i::CHIP, LATER_CHIP),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Torn Sync",
        category: "lead",
        tags: &[],
        changes: &[
            o(1, i::WAVE, wave::SAW),
            o(1, i::SEMITONES, 17.0),
            o(1, i::SYNC, 1.0),
            o(1, i::SUSTAIN, 12.0),
            // Oscillator 3 has no wave: it gives only the pitch.
            o(3, i::WAVE, wave::OFF),
            p(i::CUTOFF, 0.88),
            p(i::RESONANCE, 0.33),
            p(i::VOICE_MODE, MONO),
            p(i::GLIDE, 0.05),
            p(i::VIBRATO_DEPTH, 10.0),
            p(i::LEVEL, 0.0),
        ],
        kit: &[],
        tables: "",
    },
    Preset {
        name: "Spinning Dime",
        category: "arp",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.4),
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 6.0),
            o(1, i::RELEASE, 5.0),
            p(i::CUTOFF, 0.8),
        ],
        kit: &[],
        // Each note plays a major chord as a fast arpeggio, one frame for each step.
        tables: "pitch:o1,s1,l0,r-:+0,+4,+7,+12",
    },
    Preset {
        name: "Tin Boot",
        category: "drums",
        tags: &[],
        changes: &[
            o(1, i::TO_FILTER, 0.0),
            o(1, i::DECAY, 7.0),
            o(1, i::SUSTAIN, 0.0),
            o(1, i::RELEASE, 7.0),
            p(i::VELOCITY_LEVEL, 0.8),
            p(i::LEVEL, 0.0),
        ],
        kit: &[],
        // A click of noise, a falling body and a noise tail: the drum of the old music programs.
        tables: "wave:o1,s1,l-,r-:N,TP,P,P,N pitch:o1,s1,l-,r-:=90,=50,=42,=36,=80",
    },
    Preset {
        name: "Slow Shutter",
        category: "keys",
        tags: &[],
        changes: &[
            o(1, i::ATTACK, 2.0),
            o(1, i::SUSTAIN, 11.0),
            o(1, i::RELEASE, 8.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::SEMITONES, -12.0),
            o(2, i::ATTACK, 2.0),
            o(2, i::SUSTAIN, 9.0),
            o(2, i::RELEASE, 8.0),
            p(i::CUTOFF, 0.6),
        ],
        kit: &[],
        // The pulse width goes up and down in 1.6 seconds.
        tables: "pulse:o3,s1,l1,r-:=2048,+44*40,-44*40",
    },
    Preset {
        name: "Key Carousel",
        category: "arp",
        tags: &[],
        changes: &[
            o(1, i::PULSE_WIDTH, 0.3),
            o(1, i::SUSTAIN, 12.0),
            o(1, i::RELEASE, 7.0),
            p(i::CUTOFF, 0.7),
            p(i::VOICE_MODE, MONO),
            // A new key joins the arpeggio and does not start it again.
            p(i::TABLE_START, 1.0),
        ],
        kit: &[],
        // The held keys play one after the other, and the cutoff falls at the start.
        tables: "pitch:o1,s2,l0,r-:k1,k2,k3,k4 cutoff:s1,l-,r-:=1900,-20*30",
    },
];

#[cfg(test)]
mod tests;

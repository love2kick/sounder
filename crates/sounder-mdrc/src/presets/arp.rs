//! The arpeggios.

use sounder_modkit::{LfoDef, Source};

use super::{FRAME_32ND, LATER_CHIP, LFO_1, MONO, Preset, at, lfo, o, p, route, song_lfo, wave};
use crate::params::index as i;

/// The arpeggios, after the ones of the first presets.
pub(super) const PRESETS: [Preset; 7] = [
    // A minor chord in the frames, with a resonant filter that breathes.
    Preset {
        name: "Dusk Ladder",
        category: "arp",
        tags: &["minor", "chord", "synthwave"],
        changes: &[
            o(1, i::WAVE, wave::SAW),
            o(1, i::DECAY, 10.0),
            o(1, i::SUSTAIN, 9.0),
            o(1, i::RELEASE, 7.0),
            p(i::CUTOFF, 0.2),
            p(i::RESONANCE, 0.6),
            p(i::CHIP, LATER_CHIP),
            p(i::LEVEL, -1.5),
        ],
        kit: &[
            lfo(LfoDef::triangle, 0.4),
            route(LFO_1, i::CUTOFF, 0.1),
            route(Source::ModWheel, i::CUTOFF, 0.35),
        ],
        tables: "pitch:o1,s1,l0,r-:+0,+3,+7,+12",
    },
    // A major chord up and down on two pulses that get wide and thin.
    Preset {
        name: "Dawn Ladder",
        category: "arp",
        tags: &["major", "chord", "bright", "synthwave"],
        changes: &[
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 12.0),
            o(1, i::RELEASE, 8.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::DECAY, 9.0),
            o(2, i::SUSTAIN, 11.0),
            o(2, i::RELEASE, 8.0),
            o(2, i::FINE, 10.0),
            p(i::CUTOFF, 0.86),
            p(i::RESONANCE, 0.1),
            p(i::LEVEL, -8.5),
        ],
        kit: &[],
        tables: "pitch:o3,s1,l0,r-:+0,+4,+7,+12,+7,+4 pulse:o3,s1,l1,r-:=600,+30*50,-30*50",
    },
    // A minor seventh chord, two frames for each tone.
    Preset {
        name: "Seventh Stair",
        category: "arp",
        tags: &["minor", "seventh", "soft"],
        changes: &[
            o(1, i::WAVE, wave::TRIANGLE_PULSE),
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 0.0),
            o(1, i::RELEASE, 8.0),
            o(1, i::TO_FILTER, 0.0),
            o(2, i::WAVE, wave::TRIANGLE),
            o(2, i::DECAY, 9.0),
            o(2, i::SUSTAIN, 0.0),
            o(2, i::RELEASE, 8.0),
            o(2, i::TO_FILTER, 0.0),
            p(i::CHIP, LATER_CHIP),
            p(i::LEVEL, -4.5),
        ],
        kit: &[],
        tables: "pitch:o3,s2,l0,r-:+0,+3,+7,+10",
    },
    // The fourth goes to the major third after a moment. The note end goes up an octave.
    Preset {
        name: "Suspended Moth",
        category: "arp",
        tags: &["suspended", "major", "chord"],
        changes: &[
            o(1, i::DECAY, 10.0),
            o(1, i::SUSTAIN, 8.0),
            o(1, i::RELEASE, 8.0),
            o(1, i::PULSE_WIDTH, 0.16),
            p(i::RESONANCE, 0.33),
            p(i::LEVEL, -3.0),
        ],
        kit: &[],
        tables: "pitch:o1,s1,l12,r15:+0,+5,+7,+0,+5,+7,+0,+5,+7,+0,+5,+7,+0,+4,+7,+12 \
                 cutoff:s1,l-,r-:=1900,-12*50",
    },
    // A sequence of sixteenths in the project tempo. The filter needs four bars to open and
    // close.
    Preset {
        name: "Grid Walker",
        category: "arp",
        tags: &["sequence", "tempo", "synthwave"],
        changes: &[
            o(1, i::WAVE, wave::SAW),
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 15.0),
            o(1, i::RELEASE, 4.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::DECAY, 9.0),
            o(2, i::SUSTAIN, 15.0),
            o(2, i::RELEASE, 4.0),
            o(2, i::FINE, 8.0),
            o(2, i::PULSE_WIDTH, 0.4),
            p(i::CUTOFF, 0.16),
            p(i::RESONANCE, 0.67),
            p(i::CHIP, LATER_CHIP),
            p(i::VOICE_MODE, MONO),
            p(i::FRAME_CLOCK, FRAME_32ND),
        ],
        kit: &[
            song_lfo(LfoDef::triangle, 16.0),
            route(LFO_1, i::CUTOFF, 0.12),
            route(Source::ModWheel, i::CUTOFF, 0.3),
        ],
        tables: "wave:o3,s1,l0,r-:S,- \
                 pitch:o3,s2,l0,r-:+0,+12,+7,+12,+0,+12,+10,+12,+0,+12,+7,+15,+0,+12,+10,+7",
    },
    // Three octaves in the frames: it fits each chord. The wheel makes the pulse wide.
    Preset {
        name: "Octave Hopper",
        category: "arp",
        tags: &["octaves", "thin"],
        changes: &[
            o(1, i::DECAY, 8.0),
            o(1, i::SUSTAIN, 9.0),
            o(1, i::PULSE_WIDTH, 0.07),
            p(i::CUTOFF, 0.9),
            p(i::LEVEL, -1.0),
        ],
        kit: &[route(Source::ModWheel, at(1, i::PULSE_WIDTH), 0.43)],
        tables: "pitch:o1,s1,l0,r-:+0,+12,+24,+12",
    },
    // Hold a chord: its keys play as sixteenths, with their octave above.
    Preset {
        name: "Key Fountain",
        category: "arp",
        tags: &["held keys", "tempo", "octaves"],
        changes: &[
            o(1, i::WAVE, wave::SAW),
            o(1, i::DECAY, 9.0),
            o(1, i::SUSTAIN, 15.0),
            o(2, i::WAVE, wave::PULSE),
            o(2, i::DECAY, 9.0),
            o(2, i::SUSTAIN, 11.0),
            o(2, i::SEMITONES, 12.0),
            o(2, i::PULSE_WIDTH, 0.3),
            p(i::RESONANCE, 0.47),
            p(i::VOICE_MODE, MONO),
            p(i::FRAME_CLOCK, FRAME_32ND),
            p(i::TABLE_START, 1.0),
            p(i::LEVEL, -9.0),
        ],
        kit: &[],
        tables: "pitch:o3,s2,l0,r-:k1,k2,k3,k4 cutoff:s1,l0,r-:=1500,-420",
    },
];

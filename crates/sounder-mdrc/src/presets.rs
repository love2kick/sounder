//! The factory presets of MDRC.

use crate::params::index as i;

/// Give a preset change for the parameter at `index`: (ID, value).
const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

/// Give a preset change for a place of oscillator `number`, 1 to 3.
const fn o(number: usize, place: usize, value: f64) -> (u32, f64) {
    p(i::OSC[number - 1] + place, value)
}

/// The steps of the waves.
mod wave {
    pub(super) const OFF: f64 = 0.0;
    pub(super) const TRIANGLE: f64 = 1.0;
    pub(super) const SAW: f64 = 2.0;
    pub(super) const PULSE: f64 = 4.0;
    pub(super) const NOISE: f64 = 8.0;
}

/// The step of the voice mode "Mono".
const MONO: f64 = 2.0;

/// The step of the later chip.
const LATER_CHIP: f64 = 1.0;

/// A preset: the name, the category, and the values that differ from the defaults (ID, value).
type Preset = (&'static str, &'static str, &'static [(u32, f64)]);

/// The factory presets.
pub const PRESETS: [Preset; 8] = [
    ("Init", "init", &[]),
    (
        "Clay Bass",
        "bass",
        &[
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
    ),
    (
        "Square Comet",
        "lead",
        &[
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
    ),
    (
        "Quick Bead",
        "pluck",
        &[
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
    ),
    (
        "Slow Kiln",
        "pad",
        &[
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
    ),
    (
        "Gravel Drum",
        "drums",
        &[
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
    ),
    (
        "Ring Lantern",
        "bell",
        &[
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
    ),
    (
        "Torn Sync",
        "lead",
        &[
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
    ),
];

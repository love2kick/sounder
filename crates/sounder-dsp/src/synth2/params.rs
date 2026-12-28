//! The parameter indices of the synth, the steps of its lists and its sizes.

use sounder_core::route::INSERTS;

use super::fx::FX_COUNT;
use crate::filter::FILTER_TYPES;
use crate::wavetable;

/// The number of voices.
pub const VOICES: usize = 32;

// The live voices are the bits of a `u32`.
const _: () = assert!(VOICES <= 32);

/// The number of oscillators of a voice.
pub const OSCILLATORS: usize = 3;

/// The highest number of unison copies of an oscillator.
pub const MAX_UNISON: usize = 16;

/// The number of slots of the modulation matrix.
pub const SLOTS: usize = 16;

/// The number of LFO 3, the first LFO of the [`ModPatch`](sounder_modkit::ModPatch) (from 0): LFOs
/// 1 and 2 are parameters.
pub const FIRST_KIT_LFO: usize = 2;

/// The number of envelope 4, the first envelope of the [`ModPatch`](sounder_modkit::ModPatch) (from
/// 0):
/// the amp, filter and mod envelopes are envelopes 1 to 3.
pub const FIRST_KIT_ENVELOPE: usize = 3;

/// The number of macros.
pub const MACROS: usize = 8;

/// The frames of one control block of a voice (0.33 ms at 48 kHz).
pub const CONTROL_FRAMES: u32 = 16;

/// The number of parameters of one oscillator.
pub const OSC_PARAMS: usize = 8;

/// Oscillator parameter offset: the wave (see [`WAVES`]).
pub const WAVE: usize = 0;

/// Oscillator parameter offset: the wavetable (see [`TABLE_NAMES`]).
pub const TABLE: usize = 1;

/// Oscillator parameter offset: the shape, from 0 to 1. Pulse: the width
/// from 50 % to 5 %. Table: the position in the table.
pub const SHAPE: usize = 2;

/// Oscillator parameter offset: the octave, step 3 is 0.
pub const OCTAVE: usize = 3;

/// Oscillator parameter offset: the semitones from -12 to 12.
pub const SEMI: usize = 4;

/// Oscillator parameter offset: the fine tune in cents.
pub const FINE: usize = 5;

/// Oscillator parameter offset: the level from 0 to 1.
pub const LEVEL: usize = 6;

/// Oscillator parameter offset: the pan from -1 to 1.
pub const PAN: usize = 7;

/// Give the index of parameter `offset` of oscillator `osc` (0 to 2).
pub const fn osc_param(osc: usize, offset: usize) -> usize {
    osc * OSC_PARAMS + offset
}

/// Parameter index: hard sync of oscillator 2 to oscillator 1 (off or on).
pub const HARD_SYNC: usize = 24;

/// Parameter index: the FM amount from oscillator 1 to oscillator 2, from 0 to 1.
pub const FM: usize = 25;

/// Parameter index: the level of the ring modulation of oscillators 1 and 2.
pub const RING: usize = 26;

/// Parameter index: the level of the sub oscillator (one octave below oscillator 1).
pub const SUB_LEVEL: usize = 27;

/// Parameter index: the wave of the sub oscillator (sine or square).
pub const SUB_WAVE: usize = 28;

/// Parameter index: the level of the noise.
pub const NOISE_LEVEL: usize = 29;

/// Parameter index: the noise color (white or pink).
pub const NOISE_TYPE: usize = 30;

/// Parameter index: the number of unison copies (step `n` is `n + 1` copies).
pub const UNISON_VOICES: usize = 31;

/// Parameter index: the detune of the outer unison copies in cents.
pub const UNISON_DETUNE: usize = 32;

/// Parameter index: the stereo spread of the unison copies, from 0 to 1.
pub const UNISON_SPREAD: usize = 33;

/// Parameter index: the level of the outer unison copies against the center ones, from 0 to 1.
pub const UNISON_BLEND: usize = 34;

/// The number of parameters of one filter.
pub const FILTER_PARAMS: usize = 6;

/// Parameter index: the first parameter of filter 1.
pub const FILTER1: usize = 35;

/// Parameter index: the first parameter of filter 2.
pub const FILTER2: usize = 41;

/// Filter parameter offset: the type (see [`FILTER_TYPES`]; filter 2 has "Off" first).
pub const FILTER_TYPE: usize = 0;

/// Filter parameter offset: the cutoff in Hz. The formant filter reads it as
/// the vowel, the comb filters as their pitch, the vowel filter as the shift
/// of the formants (1 kHz: no shift).
pub const CUTOFF: usize = 1;

/// Filter parameter offset: the resonance from 0 to 1.
pub const RESONANCE: usize = 2;

/// Filter parameter offset: the drive from 0 to 1.
pub const DRIVE: usize = 3;

/// Filter parameter offset: the key tracking from 0 to 1 (1: the cutoff follows the key).
pub const KEY_TRACK: usize = 4;

/// Filter parameter offset: the filter envelope amount in octaves.
pub const ENV_AMOUNT: usize = 5;

/// Parameter index: the filter routing (serial or parallel).
pub const FILTER_ROUTING: usize = 47;

/// Parameter index: the balance of the parallel filters, from 0 (filter 1) to 1 (filter 2).
pub const FILTER_BALANCE: usize = 48;

/// Parameter index: the first parameter of the amp envelope.
pub const AMP_ENV: usize = 49;

/// Parameter index: the first parameter of the filter envelope.
pub const FILTER_ENV: usize = 56;

/// Parameter index: the first parameter of the mod envelope.
pub const MOD_ENV: usize = 62;

/// The number of parameters of the filter and mod envelopes (the amp envelope has one more: [`AMP_LEVEL`]).
pub const ENV_PARAMS: usize = 6;

/// Envelope parameter offset: the attack time in seconds.
pub const ATTACK: usize = 0;

/// Envelope parameter offset: the decay time in seconds.
pub const DECAY: usize = 1;

/// Envelope parameter offset: the sustain level from 0 to 1.
pub const SUSTAIN: usize = 2;

/// Envelope parameter offset: the release time in seconds.
pub const RELEASE: usize = 3;

/// Envelope parameter offset: the curve from -1 to 1 (0 is the plain envelope).
pub const CURVE: usize = 4;

/// Envelope parameter offset: the velocity amount from 0 to 1.
pub const VELOCITY: usize = 5;

/// Parameter index: the level of the voice amplifier, from 0 to 1.
pub const AMP_LEVEL: usize = 55;

/// The number of parameters of one LFO.
pub const LFO_PARAMS: usize = 6;

/// Parameter index: the first parameter of LFO 1.
pub const LFO1: usize = 68;

/// Parameter index: the first parameter of LFO 2.
pub const LFO2: usize = 74;

/// LFO parameter offset: the shape (see [`LfoShape::NAMES`](crate::lfo::LfoShape::NAMES)).
pub const LFO_SHAPE: usize = 0;

/// LFO parameter offset: the free rate in Hz.
pub const LFO_RATE: usize = 1;

/// LFO parameter offset: the synced rate (see [`lfo::SYNC_NAMES`](crate::lfo::SYNC_NAMES); step 0
/// is free).
pub const LFO_SYNC: usize = 2;

/// LFO parameter offset: the delay after the note start in seconds.
pub const LFO_DELAY: usize = 3;

/// LFO parameter offset: the fade-in time after the delay in seconds.
pub const LFO_FADE: usize = 4;

/// LFO parameter offset: the mode (see [`LFO_MODES`]).
pub const LFO_MODE: usize = 5;

/// Parameter index: the first parameter of the modulation matrix.
pub const MATRIX: usize = 80;

/// Matrix parameter offset of a slot: the source (see [`SOURCE_NAMES`](super::SOURCE_NAMES)).
pub const SOURCE: usize = 0;

/// Matrix parameter offset of a slot: the target (see [`TARGET_NAMES`](super::TARGET_NAMES)).
pub const TARGET: usize = 1;

/// Matrix parameter offset of a slot: the amount from -1 to 1 of the target range.
pub const AMOUNT: usize = 2;

/// Give the index of parameter `offset` of matrix slot `slot` (0 to 15).
pub const fn slot_param(slot: usize, offset: usize) -> usize {
    MATRIX + slot * 3 + offset
}

/// Parameter index: the voice mode (see [`VOICE_MODES`]).
pub const VOICE_MODE: usize = 128;

/// Parameter index: the glide mode (off, always, legato).
pub const GLIDE: usize = 129;

/// Parameter index: the glide time in seconds.
pub const GLIDE_TIME: usize = 130;

/// Parameter index: the number of voices (see [`POLYPHONY`]).
pub const POLYPHONY: usize = 131;

/// Parameter index: the pitch bend range in semitones.
pub const BEND_RANGE: usize = 132;

/// Parameter index: the transpose of all oscillators in semitones.
pub const TRANSPOSE: usize = 133;

/// Parameter index: the drive effect (off or on).
pub const DRIVE_ON: usize = 134;

/// Parameter index: the drive amount from 0 to 1.
pub const DRIVE_AMOUNT: usize = 135;

/// Parameter index: the chorus effect (off or on).
pub const CHORUS_ON: usize = 136;

/// Parameter index: the chorus rate in Hz.
pub const CHORUS_RATE: usize = 137;

/// Parameter index: the chorus depth from 0 to 1.
pub const CHORUS_DEPTH: usize = 138;

/// Parameter index: the chorus mix from 0 to 1.
pub const CHORUS_MIX: usize = 139;

/// Parameter index: the delay effect (off or on).
pub const DELAY_ON: usize = 140;

/// Parameter index: the delay sync (see [`echo::SYNC_STEPS`](crate::effects::echo::SYNC_STEPS)).
pub const DELAY_SYNC: usize = 141;

/// Parameter index: the free delay time in seconds.
pub const DELAY_TIME: usize = 142;

/// Parameter index: the delay feedback.
pub const DELAY_FEEDBACK: usize = 143;

/// Parameter index: the delay mix from 0 to 1.
pub const DELAY_MIX: usize = 144;

/// Parameter index: the reverb effect (off or on).
pub const REVERB_ON: usize = 145;

/// Parameter index: the reverb size from 0 to 1.
pub const REVERB_SIZE: usize = 146;

/// Parameter index: the reverb damping from 0 to 1.
pub const REVERB_DAMPING: usize = 147;

/// Parameter index: the reverb mix from 0 to 1.
pub const REVERB_MIX: usize = 148;

/// Parameter index: the filter oversampling (off or 2x).
pub const OVERSAMPLE: usize = 149;

/// Parameter index: the output volume in dB.
pub const VOLUME: usize = 150;

/// Parameter index: macro 1. Macros 2 to 8 follow.
pub const MACRO1: usize = 151;

/// Parameter index: the on/off switch of matrix slot 1. The switches of slots 2 to 16 follow.
pub const SLOT_ON1: usize = MACRO1 + MACROS;

/// Parameter index: the first warp parameter of oscillator 1. The warp
/// parameters of oscillators 2 and 3 follow (see [`warp_param`]).
pub const OSC_WARPS: usize = SLOT_ON1 + SLOTS;

/// The number of warp parameters of one oscillator.
pub const WARP_PARAMS: usize = 5;

/// Warp parameter offset: the mode of warp 1 (see [`WARP_NAMES`](super::WARP_NAMES)).
pub const WARP1_MODE: usize = 0;

/// Warp parameter offset: the amount of warp 1, from 0 to 1.
pub const WARP1_AMOUNT: usize = 1;

/// Warp parameter offset: the mode of warp 2.
pub const WARP2_MODE: usize = 2;

/// Warp parameter offset: the amount of warp 2.
pub const WARP2_AMOUNT: usize = 3;

/// Warp parameter offset: the source of the FM, AM and RM warps (see
/// [`WARP_SOURCES`](super::WARP_SOURCES)).
pub const WARP_SOURCE: usize = 4;

/// Give the index of warp parameter `offset` of oscillator `osc` (0 to 2).
pub const fn warp_param(osc: usize, offset: usize) -> usize {
    OSC_WARPS + osc * WARP_PARAMS + offset
}

/// Parameter index: the detune curve of the unison, from -1 (the copies
/// near the outer detune) to 1 (the copies near the center). 0 is a straight line.
pub const UNISON_CURVE: usize = OSC_WARPS + OSCILLATORS * WARP_PARAMS;

/// Parameter index: the spread of the warp amounts over the unison copies, from 0 to 1.
pub const UNISON_WARP_SPREAD: usize = UNISON_CURVE + 1;

/// Parameter index: the random start phase of the unison copies at a note, from 0 to 1.
pub const UNISON_PHASE: usize = UNISON_CURVE + 2;

/// Parameter index: the pitch of a noise loop in semitones.
pub const NOISE_PITCH: usize = UNISON_CURVE + 3;

/// Parameter index: the key tracking of the pitch of a noise loop, from 0 to 1.
pub const NOISE_KEY_TRACK: usize = UNISON_CURVE + 4;

/// Parameter index: the octave of the sub oscillator (one or two octaves below oscillator 1).
pub const SUB_OCTAVE: usize = UNISON_CURVE + 5;

/// Parameter index: the morph of filter 1, from 0 to 1. The "SVF morph"
/// type goes from low pass to band pass, high pass and notch, the "Vowel"
/// type from A to U, the comb filters damp their high harmonics.
pub const FILTER1_MORPH: usize = SUB_OCTAVE + 1;

/// Parameter index: the morph of filter 2.
pub const FILTER2_MORPH: usize = SUB_OCTAVE + 2;

/// Give the index of the morph parameter of the filter with the first parameter `first`.
pub const fn morph_param(first: usize) -> usize {
    if first == FILTER1 {
        FILTER1_MORPH
    } else {
        FILTER2_MORPH
    }
}

/// Parameter index: the first parameter of insert 1. The parameters of
/// inserts 2 to 4 follow (see [`insert_param`]).
pub const INSERT1: usize = SUB_OCTAVE + 3;

/// The number of parameters of one insert.
pub const INSERT_PARAMS: usize = 6;

/// Insert parameter offset: the type (see [`INSERT_TYPES`](super::INSERT_TYPES)).
pub const INSERT_TYPE: usize = 0;

/// Insert parameter offset: the amount from 0 to 1 (see
/// [`insert::InsertValues::amount`](super::insert::InsertValues::amount)).
pub const INSERT_AMOUNT: usize = 1;

/// Insert parameter offset: the frequency in Hz (the comb and delay pitch,
/// the crusher rate, the ring and shift frequency).
pub const INSERT_FREQ: usize = 2;

/// Insert parameter offset: the key tracking of the frequency from 0 to 1.
pub const INSERT_KEY: usize = 3;

/// Insert parameter offset: the feedback from -1 to 1 (the formant: the resonance).
pub const INSERT_FEEDBACK: usize = 4;

/// Insert parameter offset: the mix from 0 to 1.
pub const INSERT_MIX: usize = 5;

/// Give the index of parameter `offset` of insert `n` (0 to 3).
pub const fn insert_param(n: usize, offset: usize) -> usize {
    INSERT1 + n * INSERT_PARAMS + offset
}

/// Parameter index: the effect in place 1 of the chain after the voices (a
/// step of [`FX_NAMES`](super::FX_NAMES)). Places 2 to 10 follow. The steps start in the
/// order of [`FX_NAMES`](super::FX_NAMES): drive, chorus, delay and reverb keep the order of
/// the older synth.
pub const FX_SLOT1: usize = INSERT1 + INSERTS * INSERT_PARAMS;

/// Parameter index: the hyper/dimension effect on or off.
pub const HYPER_ON: usize = FX_SLOT1 + FX_COUNT;

/// Parameter index: the rate of the hyper detune in Hz.
pub const HYPER_RATE: usize = HYPER_ON + 1;

/// Parameter index: the detune of the hyper copies from 0 to 1.
pub const HYPER_DETUNE: usize = HYPER_ON + 2;

/// Parameter index: the width (dimension) of the hyper copies from 0 to 1.
pub const HYPER_WIDTH: usize = HYPER_ON + 3;

/// Parameter index: the mix of the hyper effect from 0 to 1.
pub const HYPER_MIX: usize = HYPER_ON + 4;

/// Parameter index: the mode of the distortion (see [`DIST_MODES`](super::DIST_MODES)). The
/// distortion is the older drive: [`DRIVE_ON`] and [`DRIVE_AMOUNT`].
pub const DIST_MODE: usize = HYPER_ON + 5;

/// Parameter index: the mix of the distortion from 0 to 1.
pub const DIST_MIX: usize = HYPER_ON + 6;

/// Parameter index: the flanger on or off.
pub const FLANGER_ON: usize = HYPER_ON + 7;

/// Parameter index: the LFO rate of the flanger in Hz.
pub const FLANGER_RATE: usize = FLANGER_ON + 1;

/// Parameter index: the depth of the flanger from 0 to 1.
pub const FLANGER_DEPTH: usize = FLANGER_ON + 2;

/// Parameter index: the feedback of the flanger.
pub const FLANGER_FEEDBACK: usize = FLANGER_ON + 3;

/// Parameter index: the mix of the flanger from 0 to 1.
pub const FLANGER_MIX: usize = FLANGER_ON + 4;

/// Parameter index: the phaser on or off.
pub const PHASER_ON: usize = FLANGER_ON + 5;

/// Parameter index: the LFO rate of the phaser in Hz.
pub const PHASER_RATE: usize = PHASER_ON + 1;

/// Parameter index: the depth of the phaser from 0 to 1.
pub const PHASER_DEPTH: usize = PHASER_ON + 2;

/// Parameter index: the center frequency of the phaser in Hz.
pub const PHASER_FREQ: usize = PHASER_ON + 3;

/// Parameter index: the feedback of the phaser.
pub const PHASER_FEEDBACK: usize = PHASER_ON + 4;

/// Parameter index: the mix of the phaser from 0 to 1.
pub const PHASER_MIX: usize = PHASER_ON + 5;

/// Parameter index: the multiband compressor (OTT style) on or off.
pub const COMP_ON: usize = PHASER_ON + 6;

/// Parameter index: the depth of the compressor from 0 to 1 (the mix).
pub const COMP_DEPTH: usize = COMP_ON + 1;

/// Parameter index: the time of the compressor from 0 (fast) to 1 (slow).
pub const COMP_TIME: usize = COMP_ON + 2;

/// Parameter index: the upward compression from 0 to 1.
pub const COMP_UP: usize = COMP_ON + 3;

/// Parameter index: the downward compression from 0 to 1.
pub const COMP_DOWN: usize = COMP_ON + 4;

/// Parameter index: the output gain of the compressor in dB.
pub const COMP_GAIN: usize = COMP_ON + 5;

/// Parameter index: the EQ on or off.
pub const EQ_ON: usize = COMP_ON + 6;

/// Parameter index: the frequency of the low shelf of the EQ in Hz.
pub const EQ_LOW_FREQ: usize = EQ_ON + 1;

/// Parameter index: the gain of the low shelf of the EQ in dB.
pub const EQ_LOW_GAIN: usize = EQ_ON + 2;

/// Parameter index: the frequency of the high shelf of the EQ in Hz.
pub const EQ_HIGH_FREQ: usize = EQ_ON + 3;

/// Parameter index: the gain of the high shelf of the EQ in dB.
pub const EQ_HIGH_GAIN: usize = EQ_ON + 4;

/// Parameter index: the filter effect on or off.
pub const FX_FILTER_ON: usize = EQ_ON + 5;

/// Parameter index: the type of the filter effect (low, high, band pass, notch).
pub const FX_FILTER_TYPE: usize = FX_FILTER_ON + 1;

/// Parameter index: the cutoff of the filter effect in Hz.
pub const FX_FILTER_CUTOFF: usize = FX_FILTER_ON + 2;

/// Parameter index: the resonance of the filter effect from 0 to 1.
pub const FX_FILTER_RESONANCE: usize = FX_FILTER_ON + 3;

/// Parameter index: the mix of the filter effect from 0 to 1.
pub const FX_FILTER_MIX: usize = FX_FILTER_ON + 4;

/// Parameter index: the oversampling of the warps with corners (off or 2x,
/// see [`warp_over`](super::warp_over)). A note takes the value at its start.
pub const WARP_OVERSAMPLE: usize = FX_FILTER_MIX + 1;

/// The number of parameters.
pub const PARAM_COUNT: usize = WARP_OVERSAMPLE + 1;

/// The waves of an oscillator.
pub const WAVES: &[&str] = &["Saw", "Pulse", "Triangle", "Sine", "Table"];

/// The tables of an oscillator: the built-in tables, then the user table of the oscillator.
pub const TABLE_NAMES: [&str; 6] = ["Basic", "Harmonics", "Vocal", "Pulse", "Organ", "User"];

/// The table step of the user table. Without a user table the oscillator reads "Basic".
pub const USER_TABLE: usize = 5;

const _: () = assert!(USER_TABLE == wavetable::NAMES.len());

/// The waves of the sub oscillator.
pub const SUB_WAVES: &[&str] = &["Sine", "Square", "Triangle", "Saw"];

/// The filter types of filter 2: "Off", then [`FILTER_TYPES`].
pub(super) const FILTER2_TYPES: &[&str] = &[
    "Off",
    "Low 12",
    "Low 24",
    "High 12",
    "High 24",
    "Band 12",
    "Band 24",
    "Notch",
    "Ladder",
    "Formant",
    "SVF morph",
    "Diode",
    "Sallen-Key",
    "Comb +",
    "Comb -",
    "Phaser",
    "Vowel",
    "Drawn",
];

const _: () = assert!(FILTER2_TYPES.len() == FILTER_TYPES.len() + 1);

/// The voice modes.
pub const VOICE_MODES: &[&str] = &["Poly", "Mono", "Legato"];

/// The LFO modes: a new start for each note, free per voice, or one LFO for all voices.
pub const LFO_MODES: &[&str] = &["Retrigger", "Free", "Mono"];

/// The voice counts of the [`POLYPHONY`] steps.
pub(super) const POLYPHONY_COUNTS: [usize; 9] = [1, 2, 4, 6, 8, 12, 16, 24, 32];

pub(super) const OFF_ON: &[&str] = &["Off", "On"];

pub(super) const OCTAVES: &[&str] = &["-3", "-2", "-1", "0", "+1", "+2", "+3"];

/// The steps of a unison parameter: 1 to [`MAX_UNISON`] copies.
pub const UNISON_STEPS: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

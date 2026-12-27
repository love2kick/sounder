//! The built-in synth, version 2: a polyphonic synth for basses, leads, pads,
//! keys and plucks.
//!
//! Each voice has:
//!
//! - Three oscillators (saw, pulse with width, triangle, sine or a wavetable:
//!   a built-in table of [`crate::wavetable`] or a user table of
//!   [`crate::wavebank`]) with octave, semitone, fine tune, level and pan.
//!   Each oscillator has two warps ([`warp`]: sync, bend, PWM, asym, flip,
//!   mirror, quantize, remap, FM, AM, RM, phase distortion, spectral filters
//!   and formant). Hard sync of oscillator 2 to oscillator 1, FM from 1 to
//!   2, ring modulation, a sub oscillator (sine, square, triangle or saw, one
//!   or two octaves down) and a noise oscillator (white, pink or a noise
//!   loop of [`noise`] with a pitch).
//! - Unison: up to 16 copies of each oscillator with detune and a detune
//!   curve, stereo spread, blend, a warp spread and a random start phase.
//! - Two filters: low, high and band pass with 12 or 24 dB/octave, notch, a
//!   ladder low pass, a formant filter, a state variable filter with a morph
//!   from low pass to notch, a diode ladder, a Sallen-Key low pass, comb
//!   filters (+ and -), a phaser, a vowel filter with a morph and a filter
//!   with a drawn response. Each has drive, key tracking and an envelope
//!   amount.
//! - Four insert effects ([`insert`]): drives, a wavefolder, a bit crusher,
//!   a comb, a frequency shifter, a ring modulator, a small delay and a
//!   formant filter.
//! - The voice route ([`route`]): the links between the oscillators, the
//!   sub, the noise, the ring modulation, the filters, the inserts and the
//!   output, serial, parallel and with feedback. Without links the filters
//!   run in series or in parallel ("Filter routing").
//! - Three ADSR envelopes (amp, filter, mod) with a curve and a velocity amount.
//! - Two LFOs with a free or a synced rate, a delay and a fade, per voice or
//!   one for all voices.
//! - The modulation of the Mod kit ([`sounder_modkit`]): the 16 slots of the
//!   older matrix (see [`SOURCE_NAMES`] and [`TARGET_NAMES`]) and the routes,
//!   LFOs 3 to 8, envelopes 4 to 6, performer lanes and the audio follower of
//!   a [`ModPatch`] (see [`Synth2::with_mods`]).
//!
//! After the voices: the effect chain of [`fx`] (hyper/dimension,
//! distortion, flanger, phaser, chorus, delay, an OTT-style compressor,
//! reverb, EQ and filter) in an order that the user sets.
//! Voice modes: poly (up to 32 voices), mono and legato, with glide.
//!
//! Each voice runs the matrix, the LFOs, the filter and mod envelopes, the
//! pitch and the filter settings once for each control block of
//! [`CONTROL_FRAMES`] frames. The oscillators, the filters and the amp
//! envelope run for each frame. The routes of the patch to the audio-rate
//! targets ([`AMP_LEVEL`], [`FM`] and [`RING`]) move sample by sample in a
//! line from block to block.
//! The "Oversample" option runs the filters two steps for each sample, with
//! the input interpolated: this keeps a high resonance and the drive clean
//! and adds no latency.
//! The "Warp oversample" option runs the warps with corners at twice the
//! rate (see [`warp_over`]).
//!
//! The user tables and the remap curves are a [`WavePatch`] (see
//! [`Synth2::with_patch`]): the synth gets them when it is made, outside the
//! audio thread. The voice route is a [`RoutePatch`] (see
//! [`Synth2::with_route`]): it compiles when the synth is made, and a graph
//! swap moves it into the running synth.
//!
//! Parameter indices never change: the project files and the automation
//! keep them. The 16 slots stay parameters, so older projects and presets
//! keep their sound: each slot is a route of the kit with its amount
//! parameter, and the slots add up before the routes of the patch.

use std::sync::Arc;

use sounder_core::level::db_to_gain;
use sounder_core::midi::{ControlKind, MPE_BEND_RANGE};
use sounder_core::route::{INSERTS, Node, RoutePatch};
use sounder_core::wave::WavePatch;

use crate::approx;
use crate::device::Device;
use crate::effects::{Ramps, echo};
use crate::envelope::Adsr;
use crate::filter::kind::{Coefficients, FilterKind, MoreFilter, formant_coefficients};
use crate::filter::{
    Formant, FormantCoefficients, Ladder, LadderCoefficients, StackedSvf, comb_line_length,
};
use crate::glide::Glide;
use crate::instrument::{self, Expression, Instrument, NoteState, Voice, velocity_gain};
use crate::lfo::{self, Lfo, LfoShape};
use crate::oscillator::poly_blep;
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;
use crate::wavebank::{self, WaveBank};
use crate::wavetable::{self, Wavetable};
use sounder_modkit::{
    Follower, Kit, Matrix, ModEdit, ModPatch, Ramp, Route, SOURCE_COUNT, Source, SourceValues,
    VoiceContext, VoiceMods,
};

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

/// The number of LFO 3, the first LFO of the [`ModPatch`] (from 0): LFOs 1 and 2 are parameters.
pub const FIRST_KIT_LFO: usize = 2;

/// The number of envelope 4, the first envelope of the [`ModPatch`] (from 0):
/// the amp, filter and mod envelopes are envelopes 1 to 3.
pub const FIRST_KIT_ENVELOPE: usize = 3;

/// The number of macros.
pub const MACROS: usize = 8;

/// The frames of one control block of a voice (0.33 ms at 48 kHz).
pub const CONTROL_FRAMES: u32 = 16;

/// The gain of one voice before the volume. It leaves headroom for chords.
const VOICE_GAIN: f32 = 0.25;

/// The level under which the output with no voice counts as silence (-140 dBFS).
const QUIET_LEVEL: f32 = 1e-7;

/// The quiet time after which the effects with no voice sleep, in seconds.
const QUIET_SECONDS: f32 = 0.2;

/// The quiet time with the echo on: longer than the longest echo time (4 s).
const QUIET_SECONDS_ECHO: f32 = 4.5;

/// The phase change of oscillator 2 for a full FM amount and a full oscillator 1 signal, in cycles.
const FM_DEPTH: f32 = 2.0;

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
/// LFO parameter offset: the shape (see [`LfoShape::NAMES`]).
pub const LFO_SHAPE: usize = 0;
/// LFO parameter offset: the free rate in Hz.
pub const LFO_RATE: usize = 1;
/// LFO parameter offset: the synced rate (see [`lfo::SYNC_NAMES`]; step 0 is free).
pub const LFO_SYNC: usize = 2;
/// LFO parameter offset: the delay after the note start in seconds.
pub const LFO_DELAY: usize = 3;
/// LFO parameter offset: the fade-in time after the delay in seconds.
pub const LFO_FADE: usize = 4;
/// LFO parameter offset: the mode (see [`LFO_MODES`]).
pub const LFO_MODE: usize = 5;

/// Parameter index: the first parameter of the modulation matrix.
pub const MATRIX: usize = 80;
/// Matrix parameter offset of a slot: the source (see [`SOURCE_NAMES`]).
pub const SOURCE: usize = 0;
/// Matrix parameter offset of a slot: the target (see [`TARGET_NAMES`]).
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
/// Parameter index: the delay sync (see [`echo::SYNC_STEPS`]).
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
/// Warp parameter offset: the mode of warp 1 (see [`WARP_NAMES`]).
pub const WARP1_MODE: usize = 0;
/// Warp parameter offset: the amount of warp 1, from 0 to 1.
pub const WARP1_AMOUNT: usize = 1;
/// Warp parameter offset: the mode of warp 2.
pub const WARP2_MODE: usize = 2;
/// Warp parameter offset: the amount of warp 2.
pub const WARP2_AMOUNT: usize = 3;
/// Warp parameter offset: the source of the FM, AM and RM warps (see [`WARP_SOURCES`]).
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
/// Insert parameter offset: the type (see [`INSERT_TYPES`]).
pub const INSERT_TYPE: usize = 0;
/// Insert parameter offset: the amount from 0 to 1 (see [`insert::InsertValues::amount`]).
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
/// step of [`FX_NAMES`]). Places 2 to 10 follow. The steps start in the
/// order of [`FX_NAMES`]: drive, chorus, delay and reverb keep the order of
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
/// Parameter index: the mode of the distortion (see [`DIST_MODES`]). The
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
/// see [`warp_over`]). A note takes the value at its start.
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

pub use noise::NAMES as NOISE_TYPES;
pub use warp::{WARP_NAMES, WARP_SOURCES};

/// The waves of the sub oscillator.
pub const SUB_WAVES: &[&str] = &["Sine", "Square", "Triangle", "Saw"];

/// The filter types, in the order of the steps of filter 1 (see
/// [`crate::filter::kind`]).
pub use crate::filter::FILTER_TYPES;

/// The filter types of filter 2: "Off", then [`FILTER_TYPES`].
const FILTER2_TYPES: &[&str] = &[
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

pub use fx::{
    DIST_MODES, FX_COUNT, FX_FILTER_TYPES, FX_NAMES, FX_TARGETS, Fx, chain_order, fx_controls,
};
pub use insert::INSERT_TYPES;

/// The voice modes.
pub const VOICE_MODES: &[&str] = &["Poly", "Mono", "Legato"];

/// The LFO modes: a new start for each note, free per voice, or one LFO for all voices.
pub const LFO_MODES: &[&str] = &["Retrigger", "Free", "Mono"];

/// The voice counts of the [`POLYPHONY`] steps.
const POLYPHONY_COUNTS: [usize; 9] = [1, 2, 4, 6, 8, 12, 16, 24, 32];

const OFF_ON: &[&str] = &["Off", "On"];
const OCTAVES: &[&str] = &["-3", "-2", "-1", "0", "+1", "+2", "+3"];
/// The steps of a unison parameter: 1 to [`MAX_UNISON`] copies.
pub const UNISON_STEPS: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

/// The modulation sources, in the order of the steps of a slot source.
///
/// Ranges: envelopes, velocity, mod wheel, aftertouch, note pressure, note
/// slide and macros from 0 to 1. LFOs, key (-1 at C-1 to 1 at G9), pitch
/// bend, note bend and random (a new value for each note) from -1 to 1.
pub const SOURCE_NAMES: &[&str] = &[
    "Off",
    "Amp env",
    "Filter env",
    "Mod env",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "Mod wheel",
    "Pitch bend",
    "Aftertouch",
    "Note pressure",
    "Note slide",
    "Random",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Macro 5",
    "Macro 6",
    "Macro 7",
    "Macro 8",
    "Note bend",
];

/// Source step: the amp envelope.
pub const SRC_AMP_ENV: usize = 1;
/// Source step: the filter envelope.
pub const SRC_FILTER_ENV: usize = 2;
/// Source step: the mod envelope.
pub const SRC_MOD_ENV: usize = 3;
/// Source step: LFO 1.
pub const SRC_LFO1: usize = 4;
/// Source step: the velocity.
pub const SRC_VELOCITY: usize = 6;
/// Source step: the key.
pub const SRC_KEY: usize = 7;
/// Source step: the mod wheel.
pub const SRC_MOD_WHEEL: usize = 8;
/// Source step: the pitch bend.
pub const SRC_PITCH_BEND: usize = 9;
/// Source step: the channel aftertouch.
pub const SRC_AFTERTOUCH: usize = 10;
/// Source step: the pressure of the note (polyphonic aftertouch, MPE pressure).
pub const SRC_NOTE_PRESSURE: usize = 11;
/// Source step: the slide of the note (MPE, CC 74 on the note channel).
pub const SRC_NOTE_SLIDE: usize = 12;
/// Source step: a random value for each note.
pub const SRC_RANDOM: usize = 13;
/// Source step: macro 1. Macros 2 to 8 follow.
pub const SRC_MACRO1: usize = 14;
/// Source step: the pitch bend of the note (MPE), from -1 to 1 over the MPE range.
/// It is after the macros, so the steps of saved projects stay the same.
pub const SRC_NOTE_BEND: usize = 22;

/// Give the kit source of a step of [`SOURCE_NAMES`] (`Off` for step 0 or a step out of range).
pub fn kit_source(step: usize) -> Source {
    match step {
        SRC_AMP_ENV => Source::Env(0),
        SRC_FILTER_ENV => Source::Env(1),
        SRC_MOD_ENV => Source::Env(2),
        SRC_LFO1 => Source::Lfo(0),
        5 => Source::Lfo(1),
        SRC_VELOCITY => Source::Velocity,
        SRC_KEY => Source::Key,
        SRC_MOD_WHEEL => Source::ModWheel,
        SRC_PITCH_BEND => Source::PitchBend,
        SRC_AFTERTOUCH => Source::Aftertouch,
        SRC_NOTE_PRESSURE => Source::NotePressure,
        SRC_NOTE_SLIDE => Source::NoteSlide,
        SRC_RANDOM => Source::Random,
        SRC_NOTE_BEND => Source::NoteBend,
        step if (SRC_MACRO1..SRC_MACRO1 + MACROS).contains(&step) => {
            Source::Macro((step - SRC_MACRO1) as u8)
        }
        _ => Source::Off,
    }
}

/// Give the name of a kit source in this synth: envelopes 1 to 3 are the
/// amp, filter and mod envelopes.
pub fn source_name(source: Source) -> &'static str {
    match source {
        Source::Env(0) => "Amp env",
        Source::Env(1) => "Filter env",
        Source::Env(2) => "Mod env",
        other => other.name(),
    }
}

/// Tell if a route can modulate parameter `index`: the targets of the slots
/// ([`TARGETS`]), the key tracking and the morph of the filters, the warp
/// amounts, the warp spread, the noise pitch and the amount, frequency,
/// feedback and mix of the inserts.
pub fn is_mod_target(index: usize) -> bool {
    let insert = (INSERT1..WARP_OVERSAMPLE).contains(&index)
        && matches!(
            (index - INSERT1) % INSERT_PARAMS,
            INSERT_AMOUNT | INSERT_FREQ | INSERT_FEEDBACK | INSERT_MIX
        );
    let warp_amount = (OSC_WARPS..UNISON_CURVE).contains(&index)
        && matches!(
            (index - OSC_WARPS) % WARP_PARAMS,
            WARP1_AMOUNT | WARP2_AMOUNT
        );
    TARGETS.contains(&index)
        || index == FILTER1 + KEY_TRACK
        || index == FILTER2 + KEY_TRACK
        || warp_amount
        || index == UNISON_WARP_SPREAD
        || index == NOISE_PITCH
        || index == FILTER1_MORPH
        || index == FILTER2_MORPH
        || insert
        || FX_TARGETS.contains(&index)
}

/// The parameters that the routes of the patch modulate sample by sample.
pub const AUDIO_TARGETS: [usize; 3] = [AMP_LEVEL, FM, RING];

/// Tell if parameter `index` is an audio-rate target (see [`AUDIO_TARGETS`]).
fn audio_target(index: u16) -> bool {
    AUDIO_TARGETS.contains(&usize::from(index))
}

/// Give the slots of the matrix with a source and a target as routes of the
/// kit, each with the index of its amount parameter.
fn slot_routes(values: &[f32; PARAM_COUNT]) -> impl Iterator<Item = (Route, u16)> + '_ {
    (0..SLOTS).filter_map(move |slot| {
        let source = kit_source(values[slot_param(slot, SOURCE)] as usize);
        let target = values[slot_param(slot, TARGET)] as usize;
        let on = values[SLOT_ON1 + slot] >= 0.5;
        if !on || source == Source::Off || target == 0 || target > TARGETS.len() {
            return None;
        }
        let route = Route::new(source, TARGETS[target - 1] as u16, 0.0);
        Some((route, slot_param(slot, AMOUNT) as u16))
    })
}

/// The parameters that the matrix can modulate, in the order of the target steps after "Off".
pub const TARGETS: [usize; 47] = [
    2,
    4,
    5,
    6,
    7, // Osc 1
    10,
    12,
    13,
    14,
    15, // Osc 2
    18,
    20,
    21,
    22,
    23, // Osc 3
    FM,
    RING,
    SUB_LEVEL,
    NOISE_LEVEL, // Mixer
    UNISON_DETUNE,
    UNISON_SPREAD,
    UNISON_BLEND, // Unison
    36,
    37,
    38,
    40, // Filter 1
    42,
    43,
    44,
    46,
    FILTER_BALANCE, // Filter 2
    49,
    50,
    51,
    52,
    AMP_LEVEL, // Amp
    56,
    57,
    58,
    59, // Filter env
    62,
    63,
    64,
    65, // Mod env
    69,
    75, // LFO rates
    TRANSPOSE,
];

/// The names of the targets: "Off", then the names of the parameters of [`TARGETS`].
pub const TARGET_NAMES: &[&str] = &[
    "Off",
    "Osc 1 shape",
    "Osc 1 semi",
    "Osc 1 fine",
    "Osc 1 level",
    "Osc 1 pan",
    "Osc 2 shape",
    "Osc 2 semi",
    "Osc 2 fine",
    "Osc 2 level",
    "Osc 2 pan",
    "Osc 3 shape",
    "Osc 3 semi",
    "Osc 3 fine",
    "Osc 3 level",
    "Osc 3 pan",
    "FM",
    "Ring mod",
    "Sub level",
    "Noise level",
    "Unison detune",
    "Unison spread",
    "Unison blend",
    "Filter 1 cutoff",
    "Filter 1 resonance",
    "Filter 1 drive",
    "Filter 1 env",
    "Filter 2 cutoff",
    "Filter 2 resonance",
    "Filter 2 drive",
    "Filter 2 env",
    "Filter balance",
    "Amp attack",
    "Amp decay",
    "Amp sustain",
    "Amp release",
    "Amp level",
    "Filter env attack",
    "Filter env decay",
    "Filter env sustain",
    "Filter env release",
    "Mod env attack",
    "Mod env decay",
    "Mod env sustain",
    "Mod env release",
    "LFO 1 rate",
    "LFO 2 rate",
    "Transpose",
];

const fn osc(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, WAVES, 0)
}

const fn env_time(name: &'static str, default: f32, group: &'static str) -> ParamInfo {
    ParamInfo::log(name, 0.001, 10.0, default, Unit::Seconds).in_group(group)
}

const fn part(name: &'static str, default: f32, group: &'static str) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group(group)
}

const fn source(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, SOURCE_NAMES, default).in_group("Matrix")
}

const fn target(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, TARGET_NAMES, default).in_group("Matrix")
}

const fn warp_mode(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &WARP_NAMES, 0).in_group(group)
}

const fn insert_type(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &INSERT_TYPES, 0).in_group(group)
}

const fn insert_freq(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::log(name, 20.0, 20_000.0, 261.63, Unit::Hertz).in_group(group)
}

const fn insert_feedback(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, 0.5, Unit::Percent).in_group(group)
}

const fn fx_slot(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, &FX_NAMES, default).in_group("FX chain")
}

const fn slot_on(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, OFF_ON, 1).in_group("Matrix")
}

const fn amount(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, default, Unit::Percent).in_group("Matrix")
}

/// The target step of the cutoff of filter 1.
const TARGET_FILTER1_CUTOFF: u8 = 23;

/// The parameters of the synth, in index order.
pub static PARAMS: [ParamInfo; PARAM_COUNT] = [
    // Oscillator 1.
    osc("Osc 1 wave").in_group("Osc 1"),
    ParamInfo::stepped("Osc 1 table", &TABLE_NAMES, 0).in_group("Osc 1"),
    part("Osc 1 shape", 0.0, "Osc 1"),
    ParamInfo::stepped("Osc 1 octave", OCTAVES, 3).in_group("Osc 1"),
    ParamInfo::linear("Osc 1 semi", -12.0, 12.0, 0.0, Unit::Semitones).in_group("Osc 1"),
    ParamInfo::linear("Osc 1 fine", -100.0, 100.0, 0.0, Unit::Cents).in_group("Osc 1"),
    part("Osc 1 level", 1.0, "Osc 1"),
    ParamInfo::linear("Osc 1 pan", -1.0, 1.0, 0.0, Unit::Percent).in_group("Osc 1"),
    // Oscillator 2.
    osc("Osc 2 wave").in_group("Osc 2"),
    ParamInfo::stepped("Osc 2 table", &TABLE_NAMES, 0).in_group("Osc 2"),
    part("Osc 2 shape", 0.0, "Osc 2"),
    ParamInfo::stepped("Osc 2 octave", OCTAVES, 3).in_group("Osc 2"),
    ParamInfo::linear("Osc 2 semi", -12.0, 12.0, 0.0, Unit::Semitones).in_group("Osc 2"),
    ParamInfo::linear("Osc 2 fine", -100.0, 100.0, 8.0, Unit::Cents).in_group("Osc 2"),
    part("Osc 2 level", 0.5, "Osc 2"),
    ParamInfo::linear("Osc 2 pan", -1.0, 1.0, 0.0, Unit::Percent).in_group("Osc 2"),
    // Oscillator 3.
    osc("Osc 3 wave").in_group("Osc 3"),
    ParamInfo::stepped("Osc 3 table", &TABLE_NAMES, 0).in_group("Osc 3"),
    part("Osc 3 shape", 0.0, "Osc 3"),
    ParamInfo::stepped("Osc 3 octave", OCTAVES, 2).in_group("Osc 3"),
    ParamInfo::linear("Osc 3 semi", -12.0, 12.0, 0.0, Unit::Semitones).in_group("Osc 3"),
    ParamInfo::linear("Osc 3 fine", -100.0, 100.0, 0.0, Unit::Cents).in_group("Osc 3"),
    part("Osc 3 level", 0.0, "Osc 3"),
    ParamInfo::linear("Osc 3 pan", -1.0, 1.0, 0.0, Unit::Percent).in_group("Osc 3"),
    // Mixer.
    ParamInfo::stepped("Hard sync", OFF_ON, 0).in_group("Mixer"),
    part("FM", 0.0, "Mixer"),
    part("Ring mod", 0.0, "Mixer"),
    part("Sub level", 0.0, "Mixer"),
    ParamInfo::stepped("Sub wave", SUB_WAVES, 0).in_group("Mixer"),
    part("Noise level", 0.0, "Mixer"),
    ParamInfo::stepped("Noise type", &NOISE_TYPES, 0).in_group("Mixer"),
    // Unison.
    ParamInfo::stepped("Unison voices", UNISON_STEPS, 0).in_group("Unison"),
    ParamInfo::linear("Unison detune", 0.0, 100.0, 20.0, Unit::Cents).in_group("Unison"),
    part("Unison spread", 0.5, "Unison"),
    part("Unison blend", 0.5, "Unison"),
    // Filter 1.
    ParamInfo::stepped("Filter 1 type", FILTER_TYPES, 1).in_group("Filter 1"),
    ParamInfo::log("Filter 1 cutoff", 20.0, 20_000.0, 1_500.0, Unit::Hertz).in_group("Filter 1"),
    part("Filter 1 resonance", 0.2, "Filter 1"),
    part("Filter 1 drive", 0.0, "Filter 1"),
    part("Filter 1 key track", 0.5, "Filter 1"),
    ParamInfo::linear("Filter 1 env", -6.0, 6.0, 2.0, Unit::Octaves).in_group("Filter 1"),
    // Filter 2.
    ParamInfo::stepped("Filter 2 type", FILTER2_TYPES, 0).in_group("Filter 2"),
    ParamInfo::log("Filter 2 cutoff", 20.0, 20_000.0, 5_000.0, Unit::Hertz).in_group("Filter 2"),
    part("Filter 2 resonance", 0.2, "Filter 2"),
    part("Filter 2 drive", 0.0, "Filter 2"),
    part("Filter 2 key track", 0.5, "Filter 2"),
    ParamInfo::linear("Filter 2 env", -6.0, 6.0, 0.0, Unit::Octaves).in_group("Filter 2"),
    ParamInfo::stepped("Filter routing", &["Serial", "Parallel"], 0).in_group("Filter 2"),
    part("Filter balance", 0.5, "Filter 2"),
    // Amp envelope.
    env_time("Amp attack", 0.005, "Amp"),
    env_time("Amp decay", 0.4, "Amp"),
    part("Amp sustain", 0.7, "Amp"),
    env_time("Amp release", 0.3, "Amp"),
    ParamInfo::linear("Amp curve", -1.0, 1.0, 0.0, Unit::Percent).in_group("Amp"),
    part("Amp velocity", 0.85, "Amp"),
    part("Amp level", 1.0, "Amp"),
    // Filter envelope.
    env_time("Filter env attack", 0.005, "Filter env"),
    env_time("Filter env decay", 0.3, "Filter env"),
    part("Filter env sustain", 0.2, "Filter env"),
    env_time("Filter env release", 0.3, "Filter env"),
    ParamInfo::linear("Filter env curve", -1.0, 1.0, 0.0, Unit::Percent).in_group("Filter env"),
    part("Filter env velocity", 0.5, "Filter env"),
    // Mod envelope.
    env_time("Mod env attack", 0.01, "Mod env"),
    env_time("Mod env decay", 0.5, "Mod env"),
    part("Mod env sustain", 0.0, "Mod env"),
    env_time("Mod env release", 0.3, "Mod env"),
    ParamInfo::linear("Mod env curve", -1.0, 1.0, 0.0, Unit::Percent).in_group("Mod env"),
    part("Mod env velocity", 0.0, "Mod env"),
    // LFO 1.
    ParamInfo::stepped("LFO 1 shape", &LfoShape::NAMES, 0).in_group("LFO 1"),
    ParamInfo::log("LFO 1 rate", 0.01, 40.0, 5.0, Unit::Hertz).in_group("LFO 1"),
    ParamInfo::stepped("LFO 1 sync", &lfo::SYNC_NAMES, 0).in_group("LFO 1"),
    ParamInfo::linear("LFO 1 delay", 0.0, 5.0, 0.0, Unit::Seconds).in_group("LFO 1"),
    ParamInfo::linear("LFO 1 fade", 0.0, 5.0, 0.0, Unit::Seconds).in_group("LFO 1"),
    ParamInfo::stepped("LFO 1 mode", LFO_MODES, 0).in_group("LFO 1"),
    // LFO 2.
    ParamInfo::stepped("LFO 2 shape", &LfoShape::NAMES, 1).in_group("LFO 2"),
    ParamInfo::log("LFO 2 rate", 0.01, 40.0, 0.5, Unit::Hertz).in_group("LFO 2"),
    ParamInfo::stepped("LFO 2 sync", &lfo::SYNC_NAMES, 0).in_group("LFO 2"),
    ParamInfo::linear("LFO 2 delay", 0.0, 5.0, 0.0, Unit::Seconds).in_group("LFO 2"),
    ParamInfo::linear("LFO 2 fade", 0.0, 5.0, 0.0, Unit::Seconds).in_group("LFO 2"),
    ParamInfo::stepped("LFO 2 mode", LFO_MODES, 1).in_group("LFO 2"),
    // Modulation matrix. The first slots make MPE and aftertouch work at once.
    source("Mod 1 source", SRC_NOTE_SLIDE as u8),
    target("Mod 1 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 1 amount", 0.3),
    source("Mod 2 source", SRC_NOTE_PRESSURE as u8),
    target("Mod 2 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 2 amount", 0.2),
    source("Mod 3 source", SRC_AFTERTOUCH as u8),
    target("Mod 3 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 3 amount", 0.2),
    source("Mod 4 source", 0),
    target("Mod 4 target", 0),
    amount("Mod 4 amount", 0.0),
    source("Mod 5 source", 0),
    target("Mod 5 target", 0),
    amount("Mod 5 amount", 0.0),
    source("Mod 6 source", 0),
    target("Mod 6 target", 0),
    amount("Mod 6 amount", 0.0),
    source("Mod 7 source", 0),
    target("Mod 7 target", 0),
    amount("Mod 7 amount", 0.0),
    source("Mod 8 source", 0),
    target("Mod 8 target", 0),
    amount("Mod 8 amount", 0.0),
    source("Mod 9 source", 0),
    target("Mod 9 target", 0),
    amount("Mod 9 amount", 0.0),
    source("Mod 10 source", 0),
    target("Mod 10 target", 0),
    amount("Mod 10 amount", 0.0),
    source("Mod 11 source", 0),
    target("Mod 11 target", 0),
    amount("Mod 11 amount", 0.0),
    source("Mod 12 source", 0),
    target("Mod 12 target", 0),
    amount("Mod 12 amount", 0.0),
    source("Mod 13 source", 0),
    target("Mod 13 target", 0),
    amount("Mod 13 amount", 0.0),
    source("Mod 14 source", 0),
    target("Mod 14 target", 0),
    amount("Mod 14 amount", 0.0),
    source("Mod 15 source", 0),
    target("Mod 15 target", 0),
    amount("Mod 15 amount", 0.0),
    source("Mod 16 source", 0),
    target("Mod 16 target", 0),
    amount("Mod 16 amount", 0.0),
    // Voice.
    ParamInfo::stepped("Voice mode", VOICE_MODES, 0).in_group("Voice"),
    ParamInfo::stepped("Glide", &["Off", "Always", "Legato"], 0).in_group("Voice"),
    ParamInfo::log("Glide time", 0.001, 5.0, 0.1, Unit::Seconds).in_group("Voice"),
    ParamInfo::stepped(
        "Polyphony",
        &["1", "2", "4", "6", "8", "12", "16", "24", "32"],
        6,
    )
    .in_group("Voice"),
    ParamInfo::linear("Bend range", 0.0, 24.0, 2.0, Unit::Semitones).in_group("Voice"),
    ParamInfo::linear("Transpose", -24.0, 24.0, 0.0, Unit::Semitones).in_group("Voice"),
    // Effects.
    ParamInfo::stepped("Drive", OFF_ON, 0).in_group("Effects"),
    part("Drive amount", 0.3, "Effects"),
    ParamInfo::stepped("Chorus", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Chorus rate", 0.05, 8.0, 0.6, Unit::Hertz).in_group("Effects"),
    part("Chorus depth", 0.5, "Effects"),
    part("Chorus mix", 0.4, "Effects"),
    ParamInfo::stepped("Delay", OFF_ON, 0).in_group("Effects"),
    ParamInfo::stepped("Delay sync", echo::SYNC_STEPS, 3).in_group("Effects"),
    ParamInfo::log("Delay time", 0.001, 2.0, 0.25, Unit::Seconds).in_group("Effects"),
    ParamInfo::linear("Delay feedback", 0.0, 0.95, 0.35, Unit::Percent).in_group("Effects"),
    part("Delay mix", 0.25, "Effects"),
    ParamInfo::stepped("Reverb", OFF_ON, 0).in_group("Effects"),
    part("Reverb size", 0.7, "Effects"),
    part("Reverb damping", 0.5, "Effects"),
    part("Reverb mix", 0.25, "Effects"),
    // Output.
    ParamInfo::stepped("Oversample", &["Off", "2x"], 0).in_group("Output"),
    ParamInfo::linear("Volume", -48.0, 6.0, -6.0, Unit::Decibels).in_group("Output"),
    // Macros.
    part("Macro 1", 0.0, "Macros"),
    part("Macro 2", 0.0, "Macros"),
    part("Macro 3", 0.0, "Macros"),
    part("Macro 4", 0.0, "Macros"),
    part("Macro 5", 0.0, "Macros"),
    part("Macro 6", 0.0, "Macros"),
    part("Macro 7", 0.0, "Macros"),
    part("Macro 8", 0.0, "Macros"),
    // The on/off switches of the matrix slots. They come last, so older
    // projects and presets keep their parameter indices and get "On".
    slot_on("Mod 1 on"),
    slot_on("Mod 2 on"),
    slot_on("Mod 3 on"),
    slot_on("Mod 4 on"),
    slot_on("Mod 5 on"),
    slot_on("Mod 6 on"),
    slot_on("Mod 7 on"),
    slot_on("Mod 8 on"),
    slot_on("Mod 9 on"),
    slot_on("Mod 10 on"),
    slot_on("Mod 11 on"),
    slot_on("Mod 12 on"),
    slot_on("Mod 13 on"),
    slot_on("Mod 14 on"),
    slot_on("Mod 15 on"),
    slot_on("Mod 16 on"),
    // The warps of the oscillators, the unison and noise settings and the
    // sub octave. They come after the slot switches (phase 105).
    warp_mode("Osc 1 warp 1", "Osc 1"),
    part("Osc 1 depth 1", 0.0, "Osc 1"),
    warp_mode("Osc 1 warp 2", "Osc 1"),
    part("Osc 1 depth 2", 0.0, "Osc 1"),
    ParamInfo::stepped("Osc 1 source", &WARP_SOURCES, 1).in_group("Osc 1"),
    warp_mode("Osc 2 warp 1", "Osc 2"),
    part("Osc 2 depth 1", 0.0, "Osc 2"),
    warp_mode("Osc 2 warp 2", "Osc 2"),
    part("Osc 2 depth 2", 0.0, "Osc 2"),
    ParamInfo::stepped("Osc 2 source", &WARP_SOURCES, 0).in_group("Osc 2"),
    warp_mode("Osc 3 warp 1", "Osc 3"),
    part("Osc 3 depth 1", 0.0, "Osc 3"),
    warp_mode("Osc 3 warp 2", "Osc 3"),
    part("Osc 3 depth 2", 0.0, "Osc 3"),
    ParamInfo::stepped("Osc 3 source", &WARP_SOURCES, 0).in_group("Osc 3"),
    ParamInfo::linear("Unison curve", -1.0, 1.0, 0.0, Unit::Percent).in_group("Unison"),
    part("Unison warp spread", 0.0, "Unison"),
    part("Unison phase random", 0.0, "Unison"),
    ParamInfo::linear("Noise pitch", -48.0, 48.0, 0.0, Unit::Semitones).in_group("Mixer"),
    part("Noise key track", 0.0, "Mixer"),
    ParamInfo::stepped("Sub octave", &["-1", "-2"], 0).in_group("Mixer"),
    // The filter morphs and the inserts (phase 106).
    part("Filter 1 morph", 0.0, "Filter 1"),
    part("Filter 2 morph", 0.0, "Filter 2"),
    insert_type("FX 1 type", "FX 1"),
    part("FX 1 amount", 0.5, "FX 1"),
    insert_freq("FX 1 freq", "FX 1"),
    part("FX 1 key track", 1.0, "FX 1"),
    insert_feedback("FX 1 feedback", "FX 1"),
    part("FX 1 mix", 1.0, "FX 1"),
    insert_type("FX 2 type", "FX 2"),
    part("FX 2 amount", 0.5, "FX 2"),
    insert_freq("FX 2 freq", "FX 2"),
    part("FX 2 key track", 1.0, "FX 2"),
    insert_feedback("FX 2 feedback", "FX 2"),
    part("FX 2 mix", 1.0, "FX 2"),
    insert_type("FX 3 type", "FX 3"),
    part("FX 3 amount", 0.5, "FX 3"),
    insert_freq("FX 3 freq", "FX 3"),
    part("FX 3 key track", 1.0, "FX 3"),
    insert_feedback("FX 3 feedback", "FX 3"),
    part("FX 3 mix", 1.0, "FX 3"),
    insert_type("FX 4 type", "FX 4"),
    part("FX 4 amount", 0.5, "FX 4"),
    insert_freq("FX 4 freq", "FX 4"),
    part("FX 4 key track", 1.0, "FX 4"),
    insert_feedback("FX 4 feedback", "FX 4"),
    part("FX 4 mix", 1.0, "FX 4"),
    // The effect chain after the voices (phase 106).
    fx_slot("FX chain 1", 0),
    fx_slot("FX chain 2", 1),
    fx_slot("FX chain 3", 2),
    fx_slot("FX chain 4", 3),
    fx_slot("FX chain 5", 4),
    fx_slot("FX chain 6", 5),
    fx_slot("FX chain 7", 6),
    fx_slot("FX chain 8", 7),
    fx_slot("FX chain 9", 8),
    fx_slot("FX chain 10", 9),
    ParamInfo::stepped("Hyper", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Hyper rate", 0.05, 8.0, 0.6, Unit::Hertz).in_group("Effects"),
    part("Hyper detune", 0.4, "Effects"),
    part("Hyper dimension", 0.7, "Effects"),
    part("Hyper mix", 0.5, "Effects"),
    ParamInfo::stepped("Drive mode", &DIST_MODES, 0).in_group("Effects"),
    part("Drive mix", 1.0, "Effects"),
    ParamInfo::stepped("Flanger", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Flanger rate", 0.01, 10.0, 0.2, Unit::Hertz).in_group("Effects"),
    part("Flanger depth", 0.6, "Effects"),
    ParamInfo::linear("Flanger feedback", -0.95, 0.95, 0.5, Unit::Percent).in_group("Effects"),
    part("Flanger mix", 0.5, "Effects"),
    ParamInfo::stepped("Phaser", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Phaser rate", 0.01, 10.0, 0.3, Unit::Hertz).in_group("Effects"),
    part("Phaser depth", 0.6, "Effects"),
    ParamInfo::log("Phaser freq", 100.0, 8_000.0, 800.0, Unit::Hertz).in_group("Effects"),
    ParamInfo::linear("Phaser feedback", -0.95, 0.95, 0.5, Unit::Percent).in_group("Effects"),
    part("Phaser mix", 0.5, "Effects"),
    ParamInfo::stepped("Compressor", OFF_ON, 0).in_group("Effects"),
    part("Compressor depth", 1.0, "Effects"),
    part("Compressor time", 0.3, "Effects"),
    part("Compressor up", 0.5, "Effects"),
    part("Compressor down", 0.5, "Effects"),
    ParamInfo::linear("Compressor gain", -12.0, 12.0, 0.0, Unit::Decibels).in_group("Effects"),
    ParamInfo::stepped("EQ", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("EQ low freq", 20.0, 1_000.0, 100.0, Unit::Hertz).in_group("Effects"),
    ParamInfo::linear("EQ low gain", -18.0, 18.0, 0.0, Unit::Decibels).in_group("Effects"),
    ParamInfo::log("EQ high freq", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz).in_group("Effects"),
    ParamInfo::linear("EQ high gain", -18.0, 18.0, 0.0, Unit::Decibels).in_group("Effects"),
    ParamInfo::stepped("FX filter", OFF_ON, 0).in_group("Effects"),
    ParamInfo::stepped("FX filter type", &FX_FILTER_TYPES, 0).in_group("Effects"),
    ParamInfo::log("FX filter cutoff", 20.0, 20_000.0, 2_000.0, Unit::Hertz).in_group("Effects"),
    part("FX filter resonance", 0.2, "Effects"),
    part("FX filter mix", 1.0, "Effects"),
    // The quality of the warps (phase 188).
    ParamInfo::stepped("Warp oversample", &["Off", "2x"], 0).in_group("Output"),
];

/// The wave of an oscillator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Wave {
    #[default]
    Saw,
    Pulse,
    Triangle,
    Sine,
    Table,
}

impl Wave {
    fn from_step(step: f32) -> Self {
        match step as usize {
            1 => Self::Pulse,
            2 => Self::Triangle,
            3 => Self::Sine,
            4 => Self::Table,
            _ => Self::Saw,
        }
    }

    /// Give the sample at phase `t` (cycles) for a phase `increment` and a `shape` from 0 to 1.
    fn sample(self, t: f32, increment: f32, shape: f32, table: TableRef<'_>) -> f32 {
        match self {
            Self::Saw => 2.0 * t - 1.0 - poly_blep(t, increment),
            Self::Pulse => {
                let width = 0.5 - 0.45 * shape;
                let naive = if t < width { 1.0 } else { -1.0 };
                // The mean of a narrow pulse is not 0: take it away, so the pulse has no DC.
                naive + poly_blep(t, increment)
                    - poly_blep((t + 1.0 - width).fract(), increment)
                    - (2.0 * width - 1.0)
            }
            // The triangle of the basic table has no aliasing.
            Self::Triangle => table_basic().sample(t, 1.0 / 3.0, increment),
            Self::Sine => approx::sin_cycles(t),
            Self::Table => table.sample(t, shape, increment),
        }
    }

    /// Give the table and the position that the warps read for this wave:
    /// the wave of the basic table that sounds most like it.
    fn warp_table<'a>(self, table: TableRef<'a>, shape: f32) -> (TableRef<'a>, f32) {
        let basic = TableRef::Builtin(table_basic());
        match self {
            Self::Table => (table, shape),
            Self::Sine => (basic, 0.0),
            Self::Triangle => (basic, 1.0 / 3.0),
            Self::Saw => (basic, 2.0 / 3.0),
            Self::Pulse => (basic, 1.0),
        }
    }
}

/// The basic wavetable: sine, triangle, saw and square.
fn table_basic() -> &'static Wavetable {
    &wavetable::tables()[0]
}

/// The state of one filter for one side of a voice.
#[derive(Debug, Clone, Copy, Default)]
struct FilterChannel {
    svf: StackedSvf,
    ladder: Ladder,
    formant: Formant,
    /// The last input, for the interpolation of the oversampling.
    last: f32,
}

/// The parts of a voice that only the filter types and the inserts of phase
/// 106 use. They stay out of [`SynthVoice`]: the voice loop keeps its size.
#[derive(Debug, Clone, Copy, Default)]
struct VoiceMore {
    filters: [[MoreFilter; 2]; 2],
    /// The coefficients of each filter for this control block.
    coefficients: [Coefficients; 2],
    /// The settings of the inserts that the route runs.
    inserts: [InsertFrame; INSERTS],
    /// The modulation of the [`FX_TARGETS`] in the last control block.
    fx_mods: [f32; FX_TARGETS.len()],
    /// The oversampling of the warps with corners.
    warp_over: WarpOver,
}

/// The phase 106 parts of a voice for one filter step: the state of the
/// voice and its four comb lines.
struct More<'a> {
    voice: &'a mut VoiceMore,
    lines: &'a mut [f32],
}

/// The settings of one filter for one sample.
#[derive(Debug, Clone, Copy)]
struct FilterFrame {
    kind: FilterKind,
    cutoff: f32,
    resonance: f32,
    drive: f32,
    /// The rate of one filter step: the sample rate, or twice it with oversampling.
    rate: f32,
    oversample: bool,
    /// The coefficients of the ladder, made once for each control block (the
    /// default for the other kinds).
    ladder: LadderCoefficients,
    /// The coefficients of the formant filter, made like the ones of the ladder.
    formant: FormantCoefficients,
}

impl FilterChannel {
    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Filter one sample. The state variable filter must have its coefficients
    /// (see [`filter_pair`]). The types of phase 106 use the state of `more`
    /// for `slot` (the filter times 2 plus the side).
    fn process(&mut self, input: f32, f: &FilterFrame, more: &mut More<'_>, slot: usize) -> f32 {
        let input = if f.drive > 0.0 {
            approx::tanh(input * (1.0 + 9.0 * f.drive))
        } else {
            input
        };
        if f.oversample {
            let middle = 0.5 * (self.last + input);
            self.last = input;
            0.5 * (self.step(middle, f, more, slot) + self.step(input, f, more, slot))
        } else {
            self.step(input, f, more, slot)
        }
    }

    fn step(&mut self, input: f32, f: &FilterFrame, more: &mut More<'_>, slot: usize) -> f32 {
        match f.kind {
            FilterKind::Svf(tap, steep) => self.svf.process(input, tap, steep),
            FilterKind::Ladder => self.ladder.process_with(input, &f.ladder),
            FilterKind::Formant => self.formant.process_with(input, &f.formant),
            _ => self.step_more(input, more, slot),
        }
    }

    /// Filter one sample with a type of phase 106. Not inlined: the older
    /// types keep a small loop.
    #[inline(never)]
    fn step_more(&mut self, input: f32, more: &mut More<'_>, slot: usize) -> f32 {
        let state = &mut more.voice.filters[slot / 2][slot % 2];
        let len = more.lines.len() / 4;
        let line = &mut more.lines[slot * len..(slot + 1) * len];
        state.process(
            input,
            &more.voice.coefficients[slot / 2],
            &mut self.svf,
            &mut self.formant,
            line,
        )
    }
}

impl FilterFrame {
    /// Give the coefficients of a type of phase 106 for the settings of this
    /// frame, the `morph` and the drawn band gains `drawn`.
    fn coefficients(&self, morph: f32, drawn: &[f32; crate::filter::DRAWN_BANDS]) -> Coefficients {
        Coefficients::new(
            self.kind,
            self.cutoff,
            self.resonance,
            morph,
            drawn,
            self.rate,
        )
    }
}

/// Set the coefficients of the state variable filters of both sides of a filter.
fn filter_pair(pair: &mut [FilterChannel; 2], f: &FilterFrame) {
    if let FilterKind::Svf(..) | FilterKind::Morph = f.kind {
        let [first, second] = pair;
        first.svf.set_fast(f.cutoff, f.resonance, f.rate);
        second.svf.copy_coefficients(&first.svf);
    }
}

/// The noise source of a voice.
#[derive(Debug, Clone, Copy)]
struct Noise {
    seed: u32,
    pink: [f32; 3],
}

impl Noise {
    fn new(seed: u32) -> Self {
        Self {
            seed: seed.max(1),
            pink: [0.0; 3],
        }
    }

    /// Give a white noise sample from -1 to 1.
    fn white(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Give a pink noise sample (the "economy" filter of P. Kellet).
    fn pink(&mut self) -> f32 {
        let w = self.white();
        let b = &mut self.pink;
        b[0] = 0.997_65 * b[0] + w * 0.099_046;
        b[1] = 0.963 * b[1] + w * 0.296_516_4;
        b[2] = 0.57 * b[2] + w * 1.052_691_3;
        (b[0] + b[1] + b[2] + w * 0.184_8) * 0.25
    }
}

/// One voice of the synth.
#[derive(Debug, Clone, Copy)]
struct SynthVoice {
    state: NoteState,
    filter_env: Adsr,
    mod_env: Adsr,
    /// The phases of the unison copies of each oscillator, in cycles.
    phases: [[f32; MAX_UNISON]; OSCILLATORS],
    sub_phase: f32,
    noise: Noise,
    /// The filters: two filters, two sides.
    filters: [[FilterChannel; 2]; 2],
    lfos: [Lfo; 2],
    /// The frames since the note start.
    age: u32,
    /// The pitch in semitones (MIDI note numbers) with the glide.
    glide: Glide,
    /// The pitch bend of the note (MPE) in semitones.
    note_bend: crate::SmoothedValue,
    /// The random value of the note, from -1 to 1.
    random: f32,
    /// The LFO values of the last frame: the sources of this frame.
    lfo_values: [f32; 2],
    /// The frames until the next control block.
    countdown: u32,
    /// The settings of the current control block.
    block: VoiceControl,
    /// The last pitch and its phase increment: a pitch that stays needs no new `exp2`.
    pitch_cache: (f32, f32),
    /// The phase increments of the unison copies of each oscillator.
    increments: [[f32; MAX_UNISON]; OSCILLATORS],
    /// The increment of each oscillator and the frame generation of `increments`.
    increments_key: [(f32, u32); OSCILLATORS],
    /// The last cutoff, resonance and step rate of each filter: the same
    /// values need no new coefficients.
    filter_cache: [(f32, f32, f32); 2],
    /// The last base cutoff and octave change of each filter, and the cutoff.
    cutoff_cache: [((f32, f32), f32); 2],
    /// The index of the voice, for the voice source.
    index: u8,
    /// The LFOs, envelopes and lanes of the kit.
    kit: VoiceMods,
    /// The modulation of each of the [`AUDIO_TARGETS`], sample by sample.
    ramps: [Ramp; AUDIO_TARGETS.len()],
    /// Tells if the next control block is the first one of the note: the ramps jump.
    fresh: bool,
    /// The mono signal of each oscillator in the last frame, a source of the warps.
    last_mono: [f32; OSCILLATORS],
    /// The noise source of the warps.
    warp_noise: Noise,
    /// The read place in the noise loop, in samples.
    noise_place: f32,
    /// Tells if the next frame clears the comb lines and the route state: a new note.
    fresh_route: bool,
    /// Tells if the note runs its oscillators through [`warp_over`]. It is
    /// here and not in [`VoiceMore`]: the voice loop reads it for each frame.
    over: bool,
    /// The value of `over` for the note that starts.
    over_next: bool,
}

impl SynthVoice {
    /// End the note for the filter, mod and kit envelopes and the kit LFOs.
    fn release_mods(&mut self) {
        self.filter_env.gate_off();
        self.mod_env.gate_off();
        self.kit.release();
    }
}

impl Voice for SynthVoice {
    fn state(&self) -> &NoteState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut NoteState {
        &mut self.state
    }

    fn reset(&mut self) {
        for (osc, phases) in self.phases.iter_mut().enumerate() {
            for (copy, phase) in phases.iter_mut().enumerate() {
                // Different start phases avoid a loud first cycle.
                *phase = (0.25 * osc as f32 + 0.37 * copy as f32).fract();
            }
        }
        self.sub_phase = 0.0;
        for filter in self.filters.iter_mut().flatten() {
            filter.reset();
        }
        self.filter_cache = [(f32::NAN, 0.0, 0.0); 2];
        self.fresh_route = true;
        self.filter_env.gate_on();
        self.mod_env.gate_on();
    }

    const RETRIGGER_IN_PLACE: bool = true;
}

/// A matrix without routes.
static QUIET: Matrix = Matrix::new();

/// Tell if `matrix` modulates a time or the sustain of the amp, filter or mod envelope.
fn modulates_envelopes(matrix: &Matrix) -> bool {
    [AMP_ENV, FILTER_ENV, MOD_ENV]
        .iter()
        .any(|first| matrix.modulates_any(*first..*first + RELEASE + 1))
}

/// The parameter values of one frame with the modulation of one voice.
struct Values<'a> {
    base: &'a [f32; PARAM_COUNT],
    spans: &'a [f32; PARAM_COUNT],
    matrix: &'a Matrix,
    mods: &'a [f32; PARAM_COUNT],
}

impl Values<'_> {
    /// Give the value of parameter `index` with its modulation.
    fn get(&self, index: usize) -> f32 {
        let base = self.base[index];
        if self.mods[index] == 0.0 || !self.matrix.modulates(index) {
            return base;
        }
        modulated_value(index, base, self.spans[index], self.mods[index])
    }
}

/// Give the value of parameter `index` at `base` with the modulation `m`
/// (the part of `span`: the octaves of a log parameter, the range of a linear one).
#[inline]
fn modulated_value(index: usize, base: f32, span: f32, m: f32) -> f32 {
    if m == 0.0 {
        return base;
    }
    let info = &PARAMS[index];
    let value = if info.log {
        base * approx::exp2(m * span)
    } else {
        base + m * span
    };
    value.clamp(info.min, info.max)
}

/// The unison copies of one oscillator: the detune ratio and the left and
/// right gains (with the blend, the spread, the pan and the level) of each copy.
#[derive(Debug, Clone, Copy, Default)]
struct Copies {
    count: usize,
    /// The place of each copy from -1 to 1, for the warp spread.
    offset: [f32; MAX_UNISON],
    ratio: [f32; MAX_UNISON],
    weight: [f32; MAX_UNISON],
    left: [f32; MAX_UNISON],
    right: [f32; MAX_UNISON],
}

impl Copies {
    /// Make the copies of oscillator `osc` with the values of `v`.
    fn new(osc: usize, v: &Values<'_>) -> Self {
        let count = v.base[UNISON_VOICES] as usize + 1;
        let weight = unison_weights(count, v.get(UNISON_BLEND));
        let detune = v.get(UNISON_DETUNE);
        let curve = v.base[UNISON_CURVE];
        let spread = v.get(UNISON_SPREAD);
        let pan = v.get(osc_param(osc, PAN));
        let level = v.get(osc_param(osc, LEVEL));
        let mut copies = Self {
            count,
            weight,
            ..Self::default()
        };
        for (copy, weight) in weight.iter().enumerate().take(count) {
            let offset = if count == 1 {
                0.0
            } else {
                copy as f32 / (count - 1) as f32 * 2.0 - 1.0
            };
            let shaped = if curve == 0.0 {
                offset
            } else {
                offset.signum() * offset.abs().powf(approx::exp2(2.0 * curve))
            };
            copies.offset[copy] = offset;
            copies.ratio[copy] = approx::exp2(detune * shaped / 1_200.0);
            let (l, r) = pan_gains(pan + spread * offset);
            copies.left[copy] = l * level * weight;
            copies.right[copy] = r * level * weight;
        }
        copies
    }

    /// Tell if the copies of oscillator `osc` have a modulation: then each voice makes its own.
    fn modulated(osc: usize, matrix: &Matrix) -> bool {
        [
            UNISON_BLEND,
            UNISON_DETUNE,
            UNISON_SPREAD,
            osc_param(osc, PAN),
            osc_param(osc, LEVEL),
        ]
        .iter()
        .any(|index| matrix.modulates(*index))
    }
}

/// The settings of one oscillator without modulation, for all voices.
#[derive(Debug, Clone, Copy, Default)]
struct OscPlan {
    wave: Wave,
    table: usize,
    shape: f32,
    /// The pitch offset (octave, semitones, fine) as a frequency ratio.
    ratio: f32,
    /// Tells if the matrix modulates a setting of the oscillator: then each voice reads them.
    modulated: bool,
    /// Tells if the matrix modulates a setting of the unison copies: then each voice makes its own.
    own_copies: bool,
    /// The modes of the two warps.
    warps: [Warp; 2],
    /// The source of the FM, AM and RM warps (see [`WARP_SOURCES`]).
    source: usize,
}

impl OscPlan {
    fn new(osc: usize, base: &[f32; PARAM_COUNT], matrix: &Matrix) -> Self {
        let offset = (base[osc_param(osc, OCTAVE)] - 3.0) * 12.0
            + base[osc_param(osc, SEMI)]
            + base[osc_param(osc, FINE)] / 100.0;
        Self {
            wave: Wave::from_step(base[osc_param(osc, WAVE)]),
            table: (base[osc_param(osc, TABLE)] as usize).min(TABLE_NAMES.len() - 1),
            shape: base[osc_param(osc, SHAPE)],
            ratio: approx::exp2(offset / 12.0),
            modulated: [SHAPE, SEMI, FINE]
                .iter()
                .any(|offset| matrix.modulates(osc_param(osc, *offset))),
            own_copies: Copies::modulated(osc, matrix),
            warps: [WARP1_MODE, WARP2_MODE].map(|m| Warp::from_step(base[warp_param(osc, m)])),
            source: (base[warp_param(osc, WARP_SOURCE)] as usize).min(WARP_SOURCES.len() - 1),
        }
    }
}

/// The settings of one filter without modulation, for all voices.
#[derive(Debug, Clone, Copy, Default)]
struct FilterPlan {
    /// The index of the first parameter of the filter.
    first: usize,
    /// The type, or `None` for filter 2 when it is off.
    kind: Option<FilterKind>,
    cutoff: f32,
    resonance: f32,
    drive: f32,
    key_track: f32,
    env: f32,
    /// Tells if the matrix modulates a setting of the filter: then each voice reads them.
    modulated: bool,
}

impl FilterPlan {
    fn new(filter: usize, base: &[f32; PARAM_COUNT], matrix: &Matrix) -> Self {
        let first = if filter == 0 { FILTER1 } else { FILTER2 };
        let step = base[first + FILTER_TYPE] as usize;
        // Filter 2 has "Off" as its first step.
        let step = if filter == 0 {
            Some(step)
        } else {
            step.checked_sub(1)
        };
        Self {
            first,
            kind: step.map(FilterKind::from_step),
            cutoff: base[first + CUTOFF],
            resonance: base[first + RESONANCE],
            drive: base[first + DRIVE],
            key_track: base[first + KEY_TRACK],
            env: base[first + ENV_AMOUNT],
            modulated: [CUTOFF, RESONANCE, DRIVE, KEY_TRACK, ENV_AMOUNT]
                .iter()
                .any(|offset| matrix.modulates(first + offset)),
        }
    }
}

/// The values that are the same for all voices in one frame.
struct Frame<'a> {
    base: &'a [f32; PARAM_COUNT],
    spans: &'a [f32; PARAM_COUNT],
    matrix: &'a Matrix,
    rate: f32,
    transport: &'a TransportInfo,
    tables: &'static [Wavetable; wavetable::NAMES.len()],
    /// The pitch bend and the mod wheel vibrato in semitones.
    bend: f32,
    /// The global sources: mod wheel, pitch bend, aftertouch.
    mod_wheel: f32,
    bend_source: f32,
    aftertouch: f32,
    /// The values of the mono LFOs.
    mono_lfos: [f32; 2],
    note_pressure: &'a [f32; 128],
    note_slide: &'a [f32; 128],
    /// The pitch bend of each note in semitones (MPE).
    note_bend: &'a [f32; 128],
    /// The unison copies of each oscillator without modulation.
    copies: &'a [Copies; OSCILLATORS],
    oscs: &'a [OscPlan; OSCILLATORS],
    filters: &'a [FilterPlan; 2],
    /// Tells if the filters run two steps for each sample.
    oversample: bool,
    /// The rate of one filter step.
    filter_rate: f32,
    /// Tells if the filters are parallel.
    parallel: bool,
    /// The number of changes of the copies: a change tells the voices to make their caches again.
    generation: u32,
    /// Tells if a voice can have a different left and right signal.
    stereo: bool,
    /// The frames of one control block.
    control_frames: u32,
    /// Tells if a route modulates an audio-rate target.
    audio_rate: bool,
    /// The modulators and the routes of the patch.
    kit: &'a Kit,
    /// Tells if the matrix modulates an envelope time or sustain.
    envelopes: bool,
    /// The release velocity of each note, from 0 to 1.
    release_velocity: &'a [f32; 128],
    /// The level of the audio follower.
    follower: f32,
    /// The number of voices of the polyphony, for the voice source.
    voice_count: usize,
    /// The user table of each oscillator.
    banks: &'a [Option<Arc<WaveBank>>; OSCILLATORS],
    /// The remap curve of each oscillator.
    remaps: &'a [Remap; OSCILLATORS],
    /// The loops of the noise oscillator.
    noise_tables: &'static NoiseTables,
    /// The half-band filter of the oversampled warps.
    warp_taps: &'a Taps,
    /// The schedule, the link gains and the drawn responses of the voice route.
    route: RouteView<'a>,
    /// Tells if a filter is a comb filter: a new note clears its lines.
    comb_filters: bool,
    /// Tells if a route modulates a knob of the effect chain: the voices keep its modulation.
    fx_mods: bool,
}

impl Frame<'_> {
    /// Give the table with step `index` of [`TABLE_NAMES`] for oscillator `osc`.
    fn table(&self, osc: usize, index: usize) -> TableRef<'_> {
        match (index, &self.banks[osc]) {
            (USER_TABLE, Some(bank)) => TableRef::User(bank),
            (USER_TABLE, None) => TableRef::Builtin(&self.tables[0]),
            (index, _) => TableRef::Builtin(&self.tables[index]),
        }
    }
}

/// The synth. See the module documentation.
pub struct Synth2 {
    sample_rate: f32,
    ramps: Ramps<PARAM_COUNT>,
    /// The current values of all parameters (with the ramps).
    base: [f32; PARAM_COUNT],
    /// For each parameter: the log2 of max / min (log scale) or max - min.
    spans: [f32; PARAM_COUNT],
    /// Tells if `base` needs an update from the ramps.
    dirty: bool,
    /// Tells that no voice sounds and no voice waits: `next_frame` skips the voices.
    voices_idle: bool,
    /// One bit for each voice that sounds or waits for its start: the voice
    /// loops of `next_frame` visit only these voices, in index order.
    live: u32,
    /// The frames in a row with no voice and an output under [`QUIET_LEVEL`].
    quiet_frames: u32,
    /// The modulators and the routes of the patch.
    kit: Box<Kit>,
    /// The compiled slots and routes.
    matrix: Box<Matrix>,
    /// Tells if the matrix modulates an envelope time or sustain.
    envelope_mods: bool,
    /// Tells if a route modulates an audio-rate target.
    audio_rate: bool,
    /// The number of voices that the polyphony allows, for the voice source.
    voice_count: usize,
    /// The work arrays of the voices.
    scratch: Scratch,
    /// The release velocity of each note, from 0 to 1.
    release_velocity: [f32; 128],
    /// The audio follower of the voice sum.
    follower: Follower,
    /// The unison copies of each oscillator without modulation.
    copies: [Copies; OSCILLATORS],
    oscs: [OscPlan; OSCILLATORS],
    filters: [FilterPlan; 2],
    /// The number of changes of `copies`.
    generation: u32,
    /// Tells if a voice can have a different left and right signal.
    stereo: bool,
    /// The frames of one control block of a voice: [`CONTROL_FRAMES`], 1 in tests.
    control_frames: u32,
    voices: [SynthVoice; VOICES],
    clock: u64,
    expression: Expression,
    aftertouch: f32,
    note_pressure: [f32; 128],
    note_slide: [f32; 128],
    /// The MPE pitch bend of each note in semitones.
    note_bend: [f32; 128],
    /// The held keys of the mono modes, the newest last.
    held: [u8; 16],
    held_count: usize,
    /// The note of the newest note start, for the glide.
    last_note: Option<f32>,
    random_seed: u32,
    mono_lfos: [Lfo; 2],
    transport: TransportInfo,
    tables: &'static [Wavetable; wavetable::NAMES.len()],
    volume: f32,
    /// The last input and output of the DC blocker on each side.
    dc: [(f32, f32); 2],
    /// The feedback of the DC blocker: a high pass at about 10 Hz.
    dc_pole: f32,
    /// The effect chain after the voices.
    chain: fx::Chain,
    /// Tells if a route modulates a knob of the effect chain.
    fx_modulated: bool,
    /// The frames until the next modulation of the effect chain.
    fx_countdown: u32,
    /// The user table of each oscillator.
    banks: [Option<Arc<WaveBank>>; OSCILLATORS],
    /// The remap curve of each oscillator.
    remaps: [Remap; OSCILLATORS],
    /// The key of the [`WavePatch`]: 0 without one.
    waves_key: u64,
    noise_tables: &'static NoiseTables,
    /// The half-band filter of the oversampled warps.
    warp_taps: Taps,
    /// The voice route.
    route: VoiceRoute,
    /// The delay lines of the comb filters: for each voice, each filter and each side.
    filter_lines: Box<[f32]>,
    /// The phase 106 filter and insert state of each voice.
    more: Box<[VoiceMore]>,
    /// Tells if a filter is a comb filter.
    comb_filters: bool,
}

impl Synth2 {
    /// Make a synth for a sample rate in Hz with parameter values in index order.
    ///
    /// Missing values get the default value. The first synth makes the
    /// wavetables: make it outside the audio thread.
    pub fn new(sample_rate: f32, values: &[f32]) -> Self {
        Self::with_mods(sample_rate, values, &ModPatch::default())
    }

    /// Make a synth like [`Synth2::new`] with the routes and the modulators of `mods`.
    pub fn with_mods(sample_rate: f32, values: &[f32], mods: &ModPatch) -> Self {
        Self::with_patch(sample_rate, values, mods, &WavePatch::default())
    }

    /// Make a synth like [`Synth2::with_mods`] with the user tables and the
    /// remap curves of `waves`. The band-limited copies of a new table take
    /// some time (see [`wavebank::bank`]): call it outside the audio thread.
    pub fn with_patch(
        sample_rate: f32,
        values: &[f32],
        mods: &ModPatch,
        waves: &WavePatch,
    ) -> Self {
        Self::with_route(sample_rate, values, mods, waves, &RoutePatch::default())
    }

    /// Make a synth like [`Synth2::with_patch`] with the voice route `route`.
    /// The route compiles here (see [`route::Schedule::compile`]): call it
    /// outside the audio thread.
    pub fn with_route(
        sample_rate: f32,
        values: &[f32],
        mods: &ModPatch,
        waves: &WavePatch,
        route: &RoutePatch,
    ) -> Self {
        let ramps = Ramps::new(&PARAMS, values, sample_rate);
        let base: [f32; PARAM_COUNT] = std::array::from_fn(|i| ramps.target(i));
        let spans = std::array::from_fn(|i| {
            let info = &PARAMS[i];
            if info.log {
                (info.max / info.min).log2()
            } else {
                info.max - info.min
            }
        });
        let env = |first: usize| {
            Adsr::new(
                sample_rate,
                base[first + ATTACK],
                base[first + DECAY],
                base[first + SUSTAIN],
                base[first + RELEASE],
            )
        };
        let voice = SynthVoice {
            state: NoteState::new(env(AMP_ENV)),
            filter_env: env(FILTER_ENV),
            mod_env: env(MOD_ENV),
            phases: [[0.0; MAX_UNISON]; OSCILLATORS],
            sub_phase: 0.0,
            noise: Noise::new(1),
            filters: [[FilterChannel::default(); 2]; 2],
            lfos: [Lfo::new(0.0, 1); 2],
            age: 0,
            glide: Glide::new(60.0),
            note_bend: crate::SmoothedValue::new(
                0.0,
                crate::SmoothedValue::ramp_samples_for(0.005, sample_rate),
            ),
            random: 0.0,
            lfo_values: [0.0; 2],
            countdown: 0,
            block: VoiceControl::default(),
            pitch_cache: (f32::NAN, 0.0),
            increments: [[0.0; MAX_UNISON]; OSCILLATORS],
            increments_key: [(f32::NAN, 0); OSCILLATORS],
            filter_cache: [(f32::NAN, 0.0, 0.0); 2],
            cutoff_cache: [((f32::NAN, 0.0), 0.0); 2],
            index: 0,
            kit: VoiceMods::default(),
            ramps: [Ramp::default(); AUDIO_TARGETS.len()],
            fresh: true,
            last_mono: [0.0; OSCILLATORS],
            warp_noise: Noise::new(1),
            noise_place: 0.0,
            fresh_route: false,
            over: false,
            over_next: false,
        };
        let mut voices = [voice; VOICES];
        for (index, voice) in voices.iter_mut().enumerate() {
            voice.index = index as u8;
            let seed = 0x9e37_79b9_u32.wrapping_mul(index as u32 + 1);
            voice.noise = Noise::new(seed);
            voice.warp_noise = Noise::new(seed.rotate_left(16) ^ 0x5bd1_e995);
            voice.lfos = [Lfo::new(0.0, seed ^ 0x55), Lfo::new(0.0, seed ^ 0xaa)];
        }
        let mut expression = Expression::new(sample_rate);
        expression.set_bend_range(base[BEND_RANGE]);
        let kit = Box::new(Kit::new(mods));
        let mut synth = Self {
            sample_rate,
            follower: Follower::new(kit.follower(), sample_rate),
            kit,
            matrix: Box::new(Matrix::new()),
            envelope_mods: false,
            audio_rate: false,
            voice_count: VOICES,
            scratch: Scratch {
                mods: [0.0; PARAM_COUNT],
                audio: [0.0; PARAM_COUNT],
                sources: [0.0; SOURCE_COUNT],
                wrapped: [None; MAX_UNISON],
            },
            release_velocity: [0.5; 128],
            copies: [Copies::default(); OSCILLATORS],
            oscs: [OscPlan::default(); OSCILLATORS],
            filters: [FilterPlan::default(); 2],
            generation: 0,
            stereo: true,
            control_frames: CONTROL_FRAMES,
            voices,
            clock: 0,
            expression,
            aftertouch: 0.0,
            note_pressure: [0.0; 128],
            note_slide: [0.0; 128],
            note_bend: [0.0; 128],
            held: [0; 16],
            held_count: 0,
            last_note: None,
            random_seed: 0x2545_f491,
            mono_lfos: [Lfo::new(0.0, 7), Lfo::new(0.0, 11)],
            transport: TransportInfo::default(),
            tables: wavetable::tables(),
            volume: db_to_gain(base[VOLUME]),
            dc: [(0.0, 0.0); 2],
            dc_pole: 1.0 - std::f32::consts::TAU * 10.0 / sample_rate,
            chain: fx::Chain::new(sample_rate, &base),
            fx_modulated: false,
            fx_countdown: 0,
            ramps,
            base,
            spans,
            dirty: false,
            voices_idle: false,
            live: 0,
            quiet_frames: 0,
            banks: waves
                .tables
                .each_ref()
                .map(|table| table.as_deref().map(wavebank::bank)),
            remaps: waves.remaps.each_ref().map(|points| Remap::new(points)),
            waves_key: waves.key(),
            noise_tables: noise::tables(),
            warp_taps: warp_over::taps(),
            route: VoiceRoute::new(route, VOICES, sample_rate),
            // The oversampling can come on at any time: the lines fit twice the rate.
            filter_lines: vec![0.0; VOICES * 4 * comb_line_length(2.0 * sample_rate)]
                .into_boxed_slice(),
            more: vec![VoiceMore::default(); VOICES].into_boxed_slice(),
            comb_filters: false,
        };
        synth.build_matrix();
        synth.refresh();
        synth
    }

    /// Compile the slots of the matrix and the routes of the kit.
    fn build_matrix(&mut self) {
        let params = self.params();
        self.matrix.build(
            slot_routes(&params),
            self.kit.routes(),
            PARAM_COUNT,
            audio_target,
        );
        self.envelope_mods = modulates_envelopes(&self.matrix);
        self.fx_modulated = FX_TARGETS.iter().any(|index| self.matrix.modulates(*index));
        if !self.fx_modulated {
            self.chain.clear_mods(&params);
        }
        self.audio_rate = AUDIO_TARGETS
            .iter()
            .any(|index| self.matrix.modulates_audio(*index));
        self.dirty = true;
    }

    /// The current parameter values in index order (the targets of the ramps).
    pub fn params(&self) -> [f32; PARAM_COUNT] {
        std::array::from_fn(|i| self.ramps.target(i))
    }

    /// The number of voices that the polyphony allows.
    fn voice_limit(&self) -> usize {
        if self.mono() {
            1
        } else {
            POLYPHONY_COUNTS
                [(self.ramps.target(POLYPHONY) as usize).min(POLYPHONY_COUNTS.len() - 1)]
        }
    }

    /// Tells if the voice mode is mono or legato.
    fn mono(&self) -> bool {
        self.ramps.target(VOICE_MODE) >= 1.0
    }

    /// Set the envelopes of all voices from the parameter targets.
    fn update_envelopes(&mut self) {
        let p = self.params();
        for voice in &mut self.voices {
            set_env(&mut voice.state.amp, &p, AMP_ENV);
            set_env(&mut voice.filter_env, &p, FILTER_ENV);
            set_env(&mut voice.mod_env, &p, MOD_ENV);
        }
    }

    /// Give the next random value from -1 to 1.
    fn next_random(&mut self) -> f32 {
        let mut x = self.random_seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random_seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Start the note of voice `index`: the glide from `glide_from` (a pitch),
    /// the filter and mod envelopes, the LFOs and the random value.
    fn begin(&mut self, index: usize, glide_from: Option<f32>) {
        let random = self.next_random();
        let p = |i: usize| self.ramps.target(i);
        let glide_time = p(GLIDE_TIME);
        let retrigger = [p(LFO1 + LFO_MODE) == 0.0, p(LFO2 + LFO_MODE) == 0.0];
        let phase_random = p(UNISON_PHASE);
        let over = p(WARP_OVERSAMPLE) > 0.0
            && (0..OSCILLATORS).any(|osc| {
                [WARP1_MODE, WARP2_MODE]
                    .iter()
                    .any(|m| Warp::from_step(p(warp_param(osc, *m))).has_corners())
            });
        let rate = self.sample_rate;
        let voice = &mut self.voices[index];
        let note = f32::from(voice.state.note);
        match glide_from {
            Some(from) => {
                voice.glide.jump(from);
                voice.glide.set_target(note, glide_time, rate);
            }
            None => voice.glide.jump(note),
        }
        voice.filter_env.gate_on();
        voice.mod_env.gate_on();
        voice.kit.start(&self.kit);
        voice.fresh = true;
        voice.over_next = over;
        for (lfo, retrigger) in voice.lfos.iter_mut().zip(retrigger) {
            if retrigger {
                lfo.reset(0.0);
            }
        }
        voice
            .note_bend
            .set_target_in(self.note_bend[usize::from(voice.state.note)], 0);
        voice.age = 0;
        voice.random = random;
        voice.noise_place = (0.5 + 0.5 * random) * (noise::LENGTH - 1) as f32;
        voice.countdown = 0;
        self.last_note = Some(note);
        if phase_random > 0.0 {
            self.random_phases(index, phase_random);
        }
    }

    /// Move the phase of each unison copy of voice `index` by a random part
    /// of a cycle, up to `amount` (0 to 1) of a cycle.
    fn random_phases(&mut self, index: usize, amount: f32) {
        for osc in 0..OSCILLATORS {
            for copy in 0..MAX_UNISON {
                let shift = amount * (0.5 + 0.5 * self.next_random());
                let phase = &mut self.voices[index].phases[osc][copy];
                *phase = (*phase + shift).fract();
            }
        }
    }

    /// Give the pitch to glide from for a new note, or `None` for no glide.
    fn glide_from(&self, another_held: bool) -> Option<f32> {
        match self.ramps.target(GLIDE) as usize {
            1 => self.last_note,
            2 if another_held => self.last_note,
            _ => None,
        }
    }

    fn poly_note_on(&mut self, pitch: u8, velocity: u8) {
        let another_held = self.voices.iter().any(|v| v.state.held);
        let from = self.glide_from(another_held);
        let limit = self.voice_limit();
        instrument::note_on(&mut self.voices[..limit], &mut self.clock, pitch, velocity);
        let found = self.voices[..limit].iter().position(|v| {
            v.state.held
                && v.state.note == pitch
                && v.state.age == self.clock
                && v.state.pending.is_none()
        });
        match found {
            Some(index) => self.begin(index, from),
            // A stolen voice starts the note after its fast release.
            None => self.last_note = Some(f32::from(pitch)),
        }
    }

    fn mono_note_on(&mut self, pitch: u8, velocity: u8) {
        let another_held = self.held_count > 0;
        self.remove_held(pitch);
        if self.held_count < self.held.len() {
            self.held[self.held_count] = pitch;
            self.held_count += 1;
        }
        let legato = self.ramps.target(VOICE_MODE) >= 2.0 && another_held;
        let from = self.glide_from(another_held);
        let legato_time = if self.ramps.target(GLIDE) >= 1.0 {
            self.ramps.target(GLIDE_TIME)
        } else {
            0.0
        };
        self.clock += 1;
        let voice = &mut self.voices[0];
        if voice.state.amp.is_idle() {
            voice.reset();
        }
        let state = &mut voice.state;
        state.note = pitch;
        state.held = true;
        state.sustained = false;
        state.pending = None;
        state.age = self.clock;
        if legato {
            // The envelopes go on: only the pitch changes.
            voice
                .glide
                .set_target(f32::from(pitch), legato_time, self.sample_rate);
            self.last_note = Some(f32::from(pitch));
        } else {
            state.velocity = velocity_gain(velocity);
            state.amp.gate_on();
            self.begin(0, from);
        }
    }

    fn remove_held(&mut self, pitch: u8) {
        if let Some(position) = self.held[..self.held_count]
            .iter()
            .position(|&k| k == pitch)
        {
            self.held
                .copy_within(position + 1..self.held_count, position);
            self.held_count -= 1;
        }
    }

    fn mono_note_off(&mut self, pitch: u8) {
        self.remove_held(pitch);
        let sustain = self.expression.sustain;
        let voice = &mut self.voices[0];
        if !voice.state.held || voice.state.note != pitch {
            return;
        }
        if self.held_count > 0 {
            // Go back to the newest key that is still down, without a new attack.
            let previous = self.held[self.held_count - 1];
            voice.state.note = previous;
            let time = if self.ramps.target(GLIDE) as usize > 0 {
                self.ramps.target(GLIDE_TIME)
            } else {
                0.0
            };
            voice
                .glide
                .set_target(f32::from(previous), time, self.sample_rate);
            self.last_note = Some(f32::from(previous));
            return;
        }
        voice.state.held = false;
        if sustain {
            voice.state.sustained = true;
        } else {
            voice.state.amp.gate_off();
            voice.release_mods();
        }
    }

    /// Read the current values of the ramps and make the values that follow from them.
    fn refresh(&mut self) {
        for (index, value) in self.base.iter_mut().enumerate() {
            *value = self.ramps.get(index);
        }
        self.voice_count = self.voice_limit();
        self.refresh_moved(REFRESH_ALL);
        self.dirty = false;
    }

    /// Make the values that follow from the parameters of `parts` (see
    /// [`refresh_parts`]). A ramp calls it for each frame.
    fn refresh_moved(&mut self, parts: u8) {
        if parts & REFRESH_VOLUME != 0 {
            self.volume = db_to_gain(self.base[VOLUME]);
        }
        let v = Values {
            base: &self.base,
            spans: &self.spans,
            matrix: &self.matrix,
            mods: &self.scratch.mods,
        };
        let mut new_copies = false;
        for osc in 0..OSCILLATORS {
            if parts & REFRESH_OSC << osc != 0 {
                self.oscs[osc] = OscPlan::new(osc, &self.base, &self.matrix);
            }
            // Modulated copies take the modulation of the last voice: new in each frame of a ramp.
            if parts & REFRESH_COPIES << osc != 0 || self.oscs[osc].own_copies {
                self.copies[osc] = Copies::new(osc, &v);
                new_copies = true;
            }
        }
        if parts & REFRESH_FILTERS != 0 {
            self.filters = std::array::from_fn(|f| FilterPlan::new(f, &self.base, &self.matrix));
            self.comb_filters = self
                .filters
                .iter()
                .any(|plan| matches!(plan.kind, Some(FilterKind::Comb(_))));
        }
        if new_copies {
            self.generation = self.generation.wrapping_add(1);
            let base = &self.base;
            let matrix = &self.matrix;
            let wide = |index: usize| base[index] != 0.0 || matrix.modulates(index);
            self.stereo = (base[UNISON_VOICES] > 0.0 && wide(UNISON_SPREAD))
                || (0..OSCILLATORS).any(|osc| wide(osc_param(osc, PAN)));
        }
    }

    /// Give the modulation of the newest voice to the effect chain once for each control block.
    fn modulate_chain(&mut self) {
        if self.fx_countdown > 0 {
            self.fx_countdown -= 1;
            return;
        }
        self.fx_countdown = self.control_frames - 1;
        let mut newest: Option<usize> = None;
        let mut visit = self.live;
        while visit != 0 {
            let index = visit.trailing_zeros() as usize;
            visit &= visit - 1;
            if newest.is_none_or(|n| self.voices[index].age < self.voices[n].age) {
                newest = Some(index);
            }
        }
        if let Some(index) = newest {
            self.chain
                .set_mods(&self.more[index].fx_mods, &self.base, &self.spans);
        }
    }
}

/// The part of [`Synth2::refresh_moved`] with the copies of oscillator 1.
/// The next two bits are the copies of the oscillators 2 and 3.
const REFRESH_COPIES: u8 = 1;
/// The part with the plan of oscillator 1. The next two bits are the oscillators 2 and 3.
const REFRESH_OSC: u8 = 1 << 3;
/// The part with the plans of the filters.
const REFRESH_FILTERS: u8 = 1 << 6;
/// The part with the output gain.
const REFRESH_VOLUME: u8 = 1 << 7;
/// All parts.
const REFRESH_ALL: u8 = u8::MAX;

/// Give the parts of [`Synth2::refresh_moved`] that read parameter `index`.
/// The other parameters have no value that follows from them.
fn refresh_parts(index: usize) -> u8 {
    const ALL_COPIES: u8 = 0b111 * REFRESH_COPIES;
    match index {
        0..HARD_SYNC => {
            let osc = index / OSC_PARAMS;
            match index % OSC_PARAMS {
                LEVEL | PAN => REFRESH_COPIES << osc,
                _ => REFRESH_OSC << osc,
            }
        }
        UNISON_VOICES..=UNISON_BLEND | UNISON_CURVE => ALL_COPIES,
        FILTER1..FILTER_ROUTING => REFRESH_FILTERS,
        VOLUME => REFRESH_VOLUME,
        _ => 0,
    }
}

/// Set an envelope from the parameters at `base`.
fn set_env(env: &mut Adsr, p: &[f32; PARAM_COUNT], base: usize) {
    env.set(
        p[base + ATTACK],
        p[base + DECAY],
        p[base + SUSTAIN],
        p[base + RELEASE],
    );
}

/// Give an envelope level with a curve from -1 to 1. A positive curve rises fast, a
/// negative one slow. 0 gives the level as it is.
fn curve(level: f32, amount: f32) -> f32 {
    if amount == 0.0 {
        return level;
    }
    let a = if amount > 0.0 {
        amount * 8.0
    } else {
        amount * 0.9
    };
    level * (1.0 + a) / (1.0 + a * level)
}

/// Give the gain of a velocity amount: 1 - `amount` at velocity 0, 1 at velocity 1.
fn velocity_scale(amount: f32, velocity: f32) -> f32 {
    1.0 - amount + amount * velocity
}

/// Give the left and right gain of a pan position from -1 to 1: 1 on both sides in the center.
fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    ((1.0 - pan).sqrt(), (1.0 + pan).sqrt())
}

/// Give the gain of the LFO after its delay and fade, at `age` frames after the note start.
fn lfo_fade(age: u32, delay: f32, fade: f32, rate: f32) -> f32 {
    let seconds = age as f32 / rate - delay;
    if seconds < 0.0 {
        0.0
    } else if fade > 0.0 {
        (seconds / fade).min(1.0)
    } else {
        1.0
    }
}

/// The work arrays that the voices share, one voice after the other.
struct Scratch {
    /// The modulation of the current voice, for each parameter.
    mods: [f32; PARAM_COUNT],
    /// The modulation of the audio-rate targets of the current voice.
    audio: [f32; PARAM_COUNT],
    /// The source values of the current voice.
    sources: SourceValues,
    /// The places of the phase wraps of oscillator 1 in the current frame,
    /// for the hard sync. Only a frame with the sync on clears and reads them.
    wrapped: [Option<f32>; MAX_UNISON],
}

/// The settings of one oscillator of a voice for one control block.
#[derive(Debug, Clone, Copy, Default)]
struct OscControl {
    /// Tells if the oscillator plays or another part reads it.
    needed: bool,
    wave: Wave,
    table: usize,
    shape: f32,
    copies: Copies,
    warp: OscWarp,
}

/// The warps of one oscillator of a voice for one control block.
#[derive(Debug, Clone, Copy, Default)]
struct OscWarp {
    modes: [Warp; 2],
    amounts: [f32; 2],
    /// The source of the FM, AM and RM warps (see [`WARP_SOURCES`]).
    source: usize,
    /// Tells if a warp has an amount above 0: then the oscillator runs through the warps.
    on: bool,
    /// Tells if a warp with corners changes a copy of the oscillator.
    corners: bool,
}

impl OscWarp {
    /// Tell if a warp with an amount above 0 reads the source.
    fn reads_source(&self) -> bool {
        self.on
            && self
                .modes
                .iter()
                .zip(self.amounts)
                .any(|(mode, amount)| mode.uses_source() && amount > 0.0)
    }
}

/// The phase increment that the FM warp takes for a noise source.
const NOISE_INCREMENT: f32 = 0.25;

/// The settings of a voice for one control block of [`CONTROL_FRAMES`] frames:
/// the matrix, the LFOs, the filter envelope and the pitch run once for each block.
#[derive(Debug, Clone, Copy, Default)]
struct VoiceControl {
    oscs: [OscControl; OSCILLATORS],
    /// The filter settings, `None` for a filter that is off.
    filters: [Option<FilterFrame>; 2],
    fm: f32,
    ring: f32,
    sync: bool,
    sub: f32,
    noise: f32,
    balance: f32,
    /// The phase increment of oscillator 1, for the sub oscillator.
    osc1_increment: f32,
    /// The gain of the velocity and the amp level.
    amp_scale: f32,
    /// The gain of the velocity, for the audio-rate amp level.
    amp_velocity: f32,
    /// The amp level with the control-rate modulation.
    amp_level: f32,
    /// Tells if the [`SynthVoice::ramps`] move the audio-rate targets in this block.
    audio_rate: bool,
    /// The change of the phase increments for each frame: a glide or a bend
    /// moves the pitch smoothly inside the block. 1 for a pitch that stays.
    pitch_ramp: f32,
    /// The spread of the warp amounts over the unison copies.
    warp_spread: f32,
    /// The frequency of the sub oscillator against oscillator 1.
    sub_ratio: f32,
    /// The step of the read place of a noise loop for each frame, in samples.
    noise_step: f32,
}

impl SynthVoice {
    /// Give the next stereo frame of the voice. `lines` has the comb lines of
    /// the filters of this voice, `more` its phase 106 filter and insert
    /// state, `route` its route state (`None` for the fixed flow).
    fn render(
        &mut self,
        frame: &Frame<'_>,
        scratch: &mut Scratch,
        lines: &mut [f32],
        more: &mut VoiceMore,
        route: Option<VoiceState<'_>>,
    ) -> (f32, f32) {
        match route {
            Some(state) => self.render_with::<true>(frame, scratch, lines, more, Some(state)),
            None => self.render_with::<false>(frame, scratch, lines, more, None),
        }
    }

    /// Give the next stereo frame like [`SynthVoice::render`]. `ROUTE` tells
    /// if `route` is a drawn route: the fixed flow keeps a loop without its steps.
    #[inline(always)]
    fn render_with<const ROUTE: bool>(
        &mut self,
        frame: &Frame<'_>,
        scratch: &mut Scratch,
        lines: &mut [f32],
        more: &mut VoiceMore,
        mut route: Option<VoiceState<'_>>,
    ) -> (f32, f32) {
        let reset = self.fresh_route;
        if reset {
            self.fresh_route = false;
            more.filters = Default::default();
            if frame.comb_filters {
                lines.fill(0.0);
            }
            if let Some(route) = &mut route {
                route.clear();
            }
        }
        // The phase modulation of the links into the oscillators: the outputs of the frame before.
        let phase_in: [f32; OSCILLATORS] = match &route {
            Some(state) if ROUTE => std::array::from_fn(|osc| state.phase_input(&frame.route, osc)),
            _ => [0.0; OSCILLATORS],
        };
        if self.countdown == 0 {
            self.control(frame, scratch, more);
            self.countdown = frame.control_frames;
        }
        self.countdown -= 1;
        self.age = self.age.saturating_add(1);
        let base = frame.base;
        let amp = curve(self.state.amp.next_level(), base[AMP_ENV + CURVE]);
        if self.block.pitch_ramp != 1.0 {
            self.ramp_pitch();
        }
        let ctl = &self.block;
        // The audio-rate targets: amp level, FM and ring.
        let (level_mod, fm, ring) = if ctl.audio_rate {
            let [level, fm, ring] = &mut self.ramps;
            (
                level.next_value(),
                (ctl.fm + fm.next_value()).clamp(0.0, 1.0),
                (ctl.ring + ring.next_value()).clamp(0.0, 1.0),
            )
        } else {
            (0.0, ctl.fm, ctl.ring)
        };

        // The oscillators.
        let (mut left, mut right) = (0.0, 0.0);
        let mut osc1_mono = 0.0;
        let mut osc2_mono = 0.0;
        let mut monos = [0.0; OSCILLATORS];
        let mut sides_out = [[0.0; 2]; OSCILLATORS];
        let mut noise_source = None;
        let wrapped = &mut scratch.wrapped;
        if ctl.sync {
            *wrapped = [None; MAX_UNISON];
        }
        let over = self.over || self.over_next;
        let mut over_sub = 0.0;
        let over = over && {
            let links = route.as_ref().filter(|_| ROUTE);
            let input = OverInput { frame, links, fm };
            let out = self.next_over(&input, &mut more.warp_over, wrapped, reset);
            if let Some(out) = &out {
                (left, right) = (out.left, out.right);
                (osc1_mono, osc2_mono) = (out.monos[0], out.monos[1]);
                sides_out = out.sides;
                over_sub = out.sub;
            }
            out.is_some()
        };
        let ctl = &self.block;
        for (osc, o) in ctl.oscs.iter().enumerate().filter(|_| !over) {
            if !o.needed {
                continue;
            }
            let phase_shift = if osc == 1 {
                fm * FM_DEPTH * osc1_mono
            } else {
                0.0
            };
            let phase_shift = if ROUTE {
                phase_shift + phase_in[osc] * FM_DEPTH
            } else {
                phase_shift
            };
            let modulation = CopyMod {
                osc,
                shift: phase_shift,
                sync: ctl.sync,
            };
            let (mono, l, r) = if o.warp.on {
                // The source of this frame for an oscillator before this one, else of the last frame.
                let (source, source_increment) = match o.warp.source {
                    warp::NOISE_SOURCE => (
                        *noise_source.get_or_insert_with(|| self.warp_noise.white()),
                        NOISE_INCREMENT,
                    ),
                    j if j < osc => (monos[j], self.increments[j][0]),
                    j => (self.last_mono[j], self.increments[j][0]),
                };
                let (table, position) = o.wave.warp_table(frame.table(osc, o.table), o.shape);
                let settings = WarpFrame {
                    position,
                    modes: o.warp.modes,
                    remap: &frame.remaps[osc],
                    source,
                    source_increment,
                    amounts: o.warp.amounts,
                    spread: ctl.warp_spread,
                };
                let (phases, increments) = (&mut self.phases[osc], &self.increments[osc]);
                let copies = &o.copies;
                // One loop for each kind of table: the reads need no switch.
                match table {
                    TableRef::User(bank) => run_warped(
                        bank, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                    TableRef::Builtin(table) => run_warped(
                        table, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                    TableRef::Raw(table) => run_warped(
                        table, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                }
            } else {
                run_plain(
                    frame,
                    osc,
                    o,
                    modulation,
                    &mut self.phases[osc],
                    &self.increments[osc],
                    wrapped,
                )
            };
            left += l;
            right += r;
            if ROUTE {
                sides_out[osc] = [l, r];
            }
            monos[osc] = mono;
            if osc == 0 {
                osc1_mono = mono;
            } else if osc == 1 {
                osc2_mono = mono;
            }
        }
        if !over {
            self.last_mono = monos;
        }
        let ctl = &self.block;
        let ring_out = ring * osc1_mono * osc2_mono;
        let mut center = ring_out;
        let (mut sub_out, mut noise_out) = (0.0, 0.0);
        if ctl.sub > 0.0 {
            sub_out = if over {
                over_sub
            } else {
                next_sub(&mut self.sub_phase, ctl, frame)
            };
            center += sub_out;
        }
        if ctl.noise > 0.0 {
            let value = match base[NOISE_TYPE] as usize {
                0 => self.noise.white(),
                1 => self.noise.pink(),
                kind => noise_loop(
                    &mut self.noise_place,
                    &frame.noise_tables[kind - noise::GENERATED],
                    ctl.noise_step,
                ),
            };
            noise_out = value * ctl.noise;
            center += noise_out;
        }
        let sides = if frame.stereo { 2 } else { 1 };
        let out = if let (true, Some(state)) = (ROUTE, &mut route) {
            let outs = &mut state.voice.outs;
            outs[..OSCILLATORS].copy_from_slice(&sides_out);
            outs[Node::Sub.index()] = [sub_out; 2];
            outs[Node::Noise.index()] = [noise_out; 2];
            outs[Node::Ring.index()] = [ring_out; 2];
            state.run(
                &frame.route,
                &self.block,
                &mut self.filters,
                lines,
                more,
                sides,
            )
        } else {
            left += center;
            right += center;
            let filters = &mut self.filters;
            fixed_filters(
                filters,
                ctl,
                frame.parallel,
                [left, right],
                sides,
                lines,
                more,
            )
        };

        // The amplifier.
        let gain = if ctl.audio_rate {
            amp * ctl.amp_velocity * (ctl.amp_level + level_mod).clamp(0.0, 1.0)
        } else {
            amp * ctl.amp_scale
        };
        (out[0] * gain, out[1] * gain)
    }

    /// Move the phase increments of the oscillators one frame along the pitch ramp.
    fn ramp_pitch(&mut self) {
        let ramp = self.block.pitch_ramp;
        for (osc, control) in self.block.oscs.iter().enumerate() {
            if control.needed {
                let count = control.copies.count.min(MAX_UNISON);
                for increment in &mut self.increments[osc][..count] {
                    *increment = (*increment * ramp).min(0.45);
                }
            }
        }
        self.block.osc1_increment *= ramp;
    }

    /// Make the settings of the next control block: the sources, the matrix,
    /// the LFOs, the pitch, the oscillators and the filters. Move the filter and
    /// mod envelopes, the glide and the note bend over the block.
    fn control(&mut self, frame: &Frame<'_>, scratch: &mut Scratch, more: &mut VoiceMore) {
        let base = frame.base;
        let matrix = frame.matrix;
        let frames = frame.control_frames;

        // The sources.
        // The gain of `velocity_gain` back to a velocity from 0 to 1.
        let velocity = (self.state.velocity - 0.15) * (1.0 / 0.85);
        let amp = curve(self.state.amp.level(), base[AMP_ENV + CURVE]);
        let filter_env = curve(
            advance(&mut self.filter_env, frames),
            base[FILTER_ENV + CURVE],
        ) * velocity_scale(base[FILTER_ENV + VELOCITY], velocity);
        // Only a route reads the mod envelope: it waits while no route uses it.
        let mod_env = if matrix.uses(Source::Env(2)) {
            curve(advance(&mut self.mod_env, frames), base[MOD_ENV + CURVE])
                * velocity_scale(base[MOD_ENV + VELOCITY], velocity)
        } else {
            0.0
        };
        let note = usize::from(self.state.note);
        // Only the sources that a route uses are read: the others can keep old values.
        let Scratch {
            mods,
            audio,
            sources,
            ..
        } = scratch;
        let mut set = |source: Source, value: f32| sources[source.index()] = value;
        set(Source::Env(0), amp);
        set(Source::Env(1), filter_env);
        set(Source::Env(2), mod_env);
        // The LFOs give the values of the last block: their rates can have a modulation.
        set(Source::Lfo(0), self.lfo_values[0]);
        set(Source::Lfo(1), self.lfo_values[1]);
        set(Source::Velocity, velocity);
        set(Source::ReleaseVelocity, frame.release_velocity[note]);
        set(Source::Key, (note as f32 - 64.0) / 64.0);
        set(Source::ModWheel, frame.mod_wheel);
        set(Source::PitchBend, frame.bend_source);
        set(Source::Aftertouch, frame.aftertouch);
        set(Source::NotePressure, frame.note_pressure[note]);
        set(Source::NoteSlide, frame.note_slide[note]);
        set(Source::NoteBend, frame.note_bend[note] / MPE_BEND_RANGE);
        set(Source::Random, self.random);
        set(
            Source::Voice,
            f32::from(self.index) / frame.voice_count.saturating_sub(1).max(1) as f32,
        );
        set(Source::Follower, frame.follower);
        for n in 0..MACROS {
            set(Source::Macro(n as u8), base[MACRO1 + n]);
        }
        let context = VoiceContext {
            transport: frame.transport,
            seconds: frames as f32 / frame.rate,
            first_lfo: FIRST_KIT_LFO,
            first_envelope: FIRST_KIT_ENVELOPE,
        };
        self.kit.next_values(frame.kit, matrix, &context, sources);

        // The matrix.
        matrix.clear(mods, audio);
        let modulation = matrix.run(sources, base, mods, audio);
        if frame.fx_mods {
            for (m, index) in more.fx_mods.iter_mut().zip(FX_TARGETS) {
                *m = mods[index];
            }
        }
        self.next_ramps(frame, audio);
        // Without a modulation now, the voice takes the values of the plans.
        let v = Values {
            base,
            spans: frame.spans,
            matrix: if modulation { matrix } else { &QUIET },
            mods,
        };
        if frame.envelopes {
            for (env, base) in [
                (&mut self.state.amp, AMP_ENV),
                (&mut self.filter_env, FILTER_ENV),
                (&mut self.mod_env, MOD_ENV),
            ] {
                env.set(
                    v.get(base + ATTACK),
                    v.get(base + DECAY),
                    v.get(base + SUSTAIN),
                    v.get(base + RELEASE),
                );
            }
        }
        self.next_lfos(frame, &v);

        // The oscillators.
        let glide = self.glide.next_note();
        let note_bend = self.note_bend.next_value();
        for _ in 1..frames {
            self.glide.next_note();
            self.note_bend.next_value();
        }
        let pitch = glide + v.get(TRANSPOSE) + frame.bend + note_bend;
        let end = self.glide.current() + v.get(TRANSPOSE) + frame.bend + self.note_bend.current();
        let pitch_ramp = if end == pitch {
            1.0
        } else {
            approx::exp2((end - pitch) / (12.0 * frames as f32))
        };
        if pitch != self.pitch_cache.0 {
            self.pitch_cache = (
                pitch,
                440.0 / frame.rate * approx::exp2((pitch - 69.0) / 12.0),
            );
        }
        let voice_increment = self.pitch_cache.1;
        let sync = base[HARD_SYNC] > 0.0;
        let fm = v.get(FM);
        let ring = v.get(RING);
        let sub = v.get(SUB_LEVEL);
        // An audio-rate route can turn the FM or the ring on inside the block.
        let fm_on = fm > 0.0 || matrix.modulates_audio(FM);
        let ring_on = ring > 0.0 || matrix.modulates_audio(RING);
        let mut osc1_increment = 0.0;
        let warps: [OscWarp; OSCILLATORS] = std::array::from_fn(|osc| osc_warp(osc, frame, &v));
        let mut sources = [false; OSCILLATORS];
        for warp in warps.iter().filter(|w| w.reads_source()) {
            if let Some(source) = sources.get_mut(warp.source) {
                *source = true;
            }
        }
        for osc in 0..OSCILLATORS {
            let level = v.get(osc_param(osc, LEVEL));
            let needed = level > 0.0
                || (osc == 0 && (sync || fm_on || ring_on || sub > 0.0))
                || (osc == 1 && ring_on)
                || sources[osc];
            let control = &mut self.block.oscs[osc];
            control.needed = needed;
            control.warp = warps[osc];
            if !needed {
                continue;
            }
            let plan = &frame.oscs[osc];
            let own_copies = plan.own_copies && modulation;
            control.copies = if own_copies {
                Copies::new(osc, &v)
            } else {
                frame.copies[osc]
            };
            control.wave = plan.wave;
            control.table = plan.table;
            let ratio;
            (control.shape, ratio) = if plan.modulated && modulation {
                let offset = (base[osc_param(osc, OCTAVE)] - 3.0) * 12.0
                    + v.get(osc_param(osc, SEMI))
                    + v.get(osc_param(osc, FINE)) / 100.0;
                (v.get(osc_param(osc, SHAPE)), approx::exp2(offset / 12.0))
            } else {
                (plan.shape, plan.ratio)
            };
            let increment = (voice_increment * ratio).min(0.45);
            if osc == 0 {
                osc1_increment = increment;
            }
            let key = (increment, frame.generation);
            if own_copies || pitch_ramp != 1.0 || self.increments_key[osc] != key {
                self.increments_key[osc] = key;
                for (out, ratio) in self.increments[osc].iter_mut().zip(&control.copies.ratio) {
                    *out = (increment * ratio).min(0.45);
                }
            }
            if pitch_ramp != 1.0 {
                // The ramp changes the increments: the next block makes them again.
                self.increments_key[osc].0 = f32::NAN;
            }
        }

        // The filters.
        let key = pitch - 60.0;
        for (filter, plan) in frame.filters.iter().enumerate() {
            let Some(kind) = plan.kind else {
                self.block.filters[filter] = None;
                continue;
            };
            let at = |offset: usize| v.get(plan.first + offset);
            let (cutoff, resonance, drive, key_track, env) = if plan.modulated && modulation {
                (
                    at(CUTOFF),
                    at(RESONANCE),
                    at(DRIVE),
                    at(KEY_TRACK),
                    at(ENV_AMOUNT),
                )
            } else {
                (
                    plan.cutoff,
                    plan.resonance,
                    plan.drive,
                    plan.key_track,
                    plan.env,
                )
            };
            let octaves = key_track * key / 12.0 + env * filter_env;
            let cache = &mut self.cutoff_cache[filter];
            if cache.0 != (cutoff, octaves) {
                *cache = (
                    (cutoff, octaves),
                    (cutoff * approx::exp2(octaves)).clamp(20.0, 20_000.0),
                );
            }
            let ladder = if kind == FilterKind::Ladder {
                LadderCoefficients::new(cache.1, resonance, frame.filter_rate)
            } else {
                LadderCoefficients::default()
            };
            let formant = if kind == FilterKind::Formant {
                formant_coefficients(cache.1, resonance, frame.filter_rate)
            } else {
                FormantCoefficients::default()
            };
            let f = FilterFrame {
                kind,
                cutoff: cache.1,
                resonance,
                drive,
                rate: frame.filter_rate,
                oversample: frame.oversample,
                ladder,
                formant,
            };
            if !matches!(
                kind,
                FilterKind::Svf(..) | FilterKind::Ladder | FilterKind::Formant
            ) {
                let morph = v.get(morph_param(plan.first));
                more.coefficients[filter] = f.coefficients(morph, &frame.route.drawn[filter]);
            }
            let key = (f.cutoff, f.resonance, f.rate);
            if self.filter_cache[filter] != key {
                self.filter_cache[filter] = key;
                filter_pair(&mut self.filters[filter], &f);
            }
            self.block.filters[filter] = Some(f);
        }
        if frame.route.schedule.is_graph() {
            next_inserts(&mut more.inserts, frame, &v, key);
        }

        let control = &mut self.block;
        control.fm = fm;
        control.ring = ring;
        control.sync = sync;
        control.sub = sub;
        control.noise = v.get(NOISE_LEVEL);
        control.balance = v.get(FILTER_BALANCE);
        control.osc1_increment = osc1_increment;
        control.pitch_ramp = pitch_ramp;
        control.amp_velocity = velocity_scale(base[AMP_ENV + VELOCITY], velocity);
        control.amp_level = v.get(AMP_LEVEL);
        control.amp_scale = control.amp_velocity * control.amp_level;
        control.warp_spread = if warps.iter().any(|w| w.on) {
            v.get(UNISON_WARP_SPREAD)
        } else {
            0.0
        };
        control.sub_ratio = if base[SUB_OCTAVE] >= 1.0 { 0.25 } else { 0.5 };
        control.noise_step = if base[NOISE_TYPE] as usize >= noise::GENERATED {
            let semitones = v.get(NOISE_PITCH) + base[NOISE_KEY_TRACK] * (pitch - 60.0);
            noise::TABLE_RATE / frame.rate * approx::exp2(semitones / 12.0)
        } else {
            0.0
        };
    }
}

/// Make the settings `inserts` of the inserts that the route runs with the
/// values of `v` and the key `key` in semitones from middle C.
fn next_inserts(inserts: &mut [InsertFrame; INSERTS], frame: &Frame<'_>, v: &Values<'_>, key: f32) {
    for (n, out) in inserts.iter_mut().enumerate() {
        if !frame.route.schedule.runs_insert(n) {
            continue;
        }
        let at = |offset: usize| v.get(insert_param(n, offset));
        let plain_hz = at(INSERT_FREQ);
        let key_track = frame.base[insert_param(n, INSERT_KEY)];
        let values = InsertValues {
            kind: InsertKind::from_step(frame.base[insert_param(n, INSERT_TYPE)]),
            amount: at(INSERT_AMOUNT),
            hz: plain_hz * approx::exp2(key_track * key / 12.0),
            plain_hz,
            feedback: at(INSERT_FEEDBACK),
            mix: at(INSERT_MIX),
        };
        *out = InsertFrame::new(&values, frame.rate);
    }
}

impl SynthVoice {
    /// Set the ramps of the audio-rate targets to the modulation of this block.
    fn next_ramps(&mut self, frame: &Frame<'_>, audio: &[f32; PARAM_COUNT]) {
        let fresh = std::mem::replace(&mut self.fresh, false);
        self.block.audio_rate = frame.audio_rate;
        if !frame.audio_rate {
            return;
        }
        for (ramp, index) in self.ramps.iter_mut().zip(AUDIO_TARGETS) {
            let target = if frame.matrix.modulates_audio(index) {
                audio[index] * frame.spans[index]
            } else {
                0.0
            };
            if fresh {
                ramp.jump(target);
            } else {
                ramp.set(target, frame.control_frames);
            }
        }
    }

    /// Move the LFOs that a slot uses one control block and keep their values for the next block.
    fn next_lfos(&mut self, frame: &Frame<'_>, v: &Values<'_>) {
        // A sample rate of the block length moves an LFO over the whole block in one step.
        let block_rate = frame.rate / frame.control_frames as f32;
        for (i, first) in [LFO1, LFO2].into_iter().enumerate() {
            if !frame.matrix.uses(Source::Lfo(i as u8)) {
                continue;
            }
            let value = if frame.base[first + LFO_MODE] >= 2.0 {
                frame.mono_lfos[i]
            } else {
                self.lfos[i].next_value(
                    LfoShape::from_step(frame.base[first + LFO_SHAPE]),
                    v.get(first + LFO_RATE),
                    lfo::sync_beats(frame.base[first + LFO_SYNC]),
                    frame.transport,
                    block_rate,
                )
            };
            self.lfo_values[i] = value
                * lfo_fade(
                    self.age,
                    frame.base[first + LFO_DELAY],
                    frame.base[first + LFO_FADE],
                    frame.rate,
                );
        }
    }
}

/// Run the filters of the fixed flow on the frame `out`: filter 2 after
/// filter 1 or next to it (`parallel`). `lines` has the comb lines of the
/// voice, `more` its phase 106 filter state.
#[inline(always)]
fn fixed_filters(
    filters: &mut [[FilterChannel; 2]; 2],
    ctl: &VoiceControl,
    parallel: bool,
    mut out: [f32; 2],
    sides: usize,
    lines: &mut [f32],
    more: &mut VoiceMore,
) -> [f32; 2] {
    let [first, second] = &ctl.filters;
    let more = &mut More { voice: more, lines };
    for (side, sample) in out.iter_mut().enumerate().take(sides) {
        let input = *sample;
        let a = first
            .as_ref()
            .map_or(input, |f| filters[0][side].process(input, f, more, side));
        *sample = match (second, parallel) {
            (None, _) => a,
            (Some(f), false) => filters[1][side].process(a, f, more, 2 + side),
            (Some(f), true) => {
                let b = filters[1][side].process(input, f, more, 2 + side);
                a * (1.0 - ctl.balance) + b * ctl.balance
            }
        };
    }
    if sides == 1 {
        out[1] = out[0];
    }
    out
}

/// Run the unison copies of oscillator `osc` without warps for one frame.
/// Give the sum with the blend weights, the left and the right sum.
#[inline(always)]
fn run_plain(
    frame: &Frame<'_>,
    osc: usize,
    o: &OscControl,
    modulation: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    wrapped: &mut [Option<f32>; MAX_UNISON],
) -> (f32, f32, f32) {
    let copies = &o.copies;
    if modulation.shift == 0.0 && !modulation.sync {
        // The common case: a loop for each wave without the checks of FM and sync.
        match o.wave {
            Wave::Saw => run_copies(phases, increments, copies, |t, i| {
                2.0 * t - 1.0 - poly_blep(t, i)
            }),
            Wave::Sine => run_copies(phases, increments, copies, |t, _| approx::sin_cycles(t)),
            // One loop for each kind of table: the reads need no switch.
            Wave::Table => match frame.table(osc, o.table) {
                TableRef::User(bank) => run_copies(phases, increments, copies, |t, i| {
                    bank.sample(t, o.shape, i)
                }),
                TableRef::Builtin(table) => run_copies(phases, increments, copies, |t, i| {
                    table.sample(t, o.shape, i)
                }),
                table @ TableRef::Raw(_) => run_copies(phases, increments, copies, |t, i| {
                    o.wave.sample(t, i, o.shape, table)
                }),
            },
            // Pulse and triangle read no user table.
            wave => {
                let table = TableRef::Builtin(&frame.tables[0]);
                run_copies(phases, increments, copies, |t, i| {
                    wave.sample(t, i, o.shape, table)
                })
            }
        }
    } else {
        let table = frame.table(osc, o.table);
        run_copies_with_mod(
            modulation,
            phases,
            increments,
            copies,
            wrapped,
            |_, t, i| o.wave.sample(t, i, o.shape, table),
        )
    }
}

/// The warps of one oscillator of a voice for one frame, without the table.
struct WarpFrame<'a> {
    position: f32,
    modes: [Warp; 2],
    remap: &'a Remap,
    source: f32,
    source_increment: f32,
    amounts: [f32; 2],
    /// The spread of the amounts over the unison copies.
    spread: f32,
}

/// Run the unison copies of one oscillator through its warps on `table`
/// for one frame, with the FM and the hard sync of `modulation`.
fn run_warped<T: WaveRead>(
    table: &T,
    settings: &WarpFrame<'_>,
    modulation: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    wrapped: &mut [Option<f32>; MAX_UNISON],
) -> (f32, f32, f32) {
    let warper = Warper {
        table,
        position: settings.position,
        modes: settings.modes,
        remap: settings.remap,
        source: settings.source,
        source_increment: settings.source_increment,
        reads: 1.0,
    };
    let (amounts, spread) = (settings.amounts, settings.spread);
    run_copies_with_mod(
        modulation,
        phases,
        increments,
        copies,
        wrapped,
        |copy, t, increment| {
            let amounts = if spread == 0.0 {
                amounts
            } else {
                let offset = 0.5 * spread * copies.offset[copy];
                amounts.map(|a| (a + offset).clamp(0.0, 1.0))
            };
            warper.sample(t, increment, amounts)
        },
    )
}

/// Give the next sample of the sub oscillator with its level and move its phase.
#[inline(always)]
fn next_sub(phase: &mut f32, ctl: &VoiceControl, frame: &Frame<'_>) -> f32 {
    let increment = ctl.osc1_increment * ctl.sub_ratio;
    let t = *phase;
    let basic = TableRef::Builtin(&frame.tables[0]);
    let value = match frame.base[SUB_WAVE] as usize {
        0 => approx::sin_cycles(t),
        1 => Wave::Pulse.sample(t, increment, 0.0, basic),
        2 => Wave::Triangle.sample(t, increment, 0.0, basic),
        _ => Wave::Saw.sample(t, increment, 0.0, basic),
    };
    *phase = (t + increment).fract();
    value * ctl.sub
}

/// Give the next sample of a noise loop at `place` and move the place by `step` samples.
fn noise_loop(place: &mut f32, table: &[f32], step: f32) -> f32 {
    let index = (*place as usize).min(noise::LENGTH - 1);
    let t = *place - index as f32;
    let a = table[index];
    let b = table[(index + 1) % noise::LENGTH];
    let next = *place + step;
    *place = if next >= noise::LENGTH as f32 {
        next - noise::LENGTH as f32
    } else {
        next
    };
    a + (b - a) * t
}

/// Give the warps of oscillator `osc` for one control block with the values of `v`.
fn osc_warp(osc: usize, frame: &Frame<'_>, v: &Values<'_>) -> OscWarp {
    let plan = &frame.oscs[osc];
    if plan.warps == [Warp::Off; 2] {
        return OscWarp::default();
    }
    let amounts = [WARP1_AMOUNT, WARP2_AMOUNT].map(|offset| v.get(warp_param(osc, offset)));
    let on = plan
        .warps
        .iter()
        .zip(amounts)
        .any(|(mode, amount)| *mode != Warp::Off && amount > 0.0);
    // The spread can give a copy an amount when the knob is at 0.
    let corners = plan.warps.iter().zip(amounts).any(|(mode, amount)| {
        mode.has_corners() && (amount > 0.0 || v.get(UNISON_WARP_SPREAD) > 0.0)
    });
    OscWarp {
        modes: plan.warps,
        amounts,
        source: plan.source,
        on,
        corners: on && corners,
    }
}

/// Give the level of `env` now and move it `frames` frames.
fn advance(env: &mut Adsr, frames: u32) -> f32 {
    let level = env.next_level();
    for _ in 1..frames {
        env.next_level();
    }
    level
}

/// Run the unison copies of one oscillator for one frame with the wave function
/// `sample(phase, increment)`. Give the sum with the blend weights, the left sum and the right sum.
#[inline(always)]
fn run_copies(
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    sample: impl Fn(f32, f32) -> f32,
) -> (f32, f32, f32) {
    let (mut mono, mut left, mut right) = (0.0, 0.0, 0.0);
    for copy in 0..copies.count.min(MAX_UNISON) {
        let (t, increment) = (phases[copy], increments[copy]);
        let value = sample(t, increment);
        let next = t + increment;
        phases[copy] = if next >= 1.0 { next - 1.0 } else { next };
        mono += value * copies.weight[copy];
        left += value * copies.left[copy];
        right += value * copies.right[copy];
    }
    (mono, left, right)
}

/// The settings of [`run_copies_with_mod`].
#[derive(Debug, Clone, Copy)]
struct CopyMod {
    osc: usize,
    /// The phase shift of the FM in cycles.
    shift: f32,
    sync: bool,
}

/// Run the unison copies of one oscillator for one frame like [`run_copies`],
/// with FM and hard sync and the wave function `sample(copy, phase, increment)`.
/// Oscillator 1 writes the place of each phase wrap into `wrapped` (as a
/// part of the frame), oscillator 2 restarts there.
#[inline(never)]
fn run_copies_with_mod(
    m: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    wrapped: &mut [Option<f32>; MAX_UNISON],
    sample: impl Fn(usize, f32, f32) -> f32,
) -> (f32, f32, f32) {
    let mut sums = (0.0, 0.0, 0.0);
    for copy in 0..copies.count.min(MAX_UNISON) {
        let increment = increments[copy];
        let phase = &mut phases[copy];
        let t = if m.shift == 0.0 {
            *phase
        } else {
            (*phase + m.shift).rem_euclid(1.0)
        };
        let sample = sample(copy, t, increment);
        *phase += increment;
        if *phase >= 1.0 {
            *phase -= 1.0;
            if m.osc == 0 {
                wrapped[copy] = Some(*phase / increment);
            }
        }
        if m.osc == 1
            && m.sync
            && let Some(fraction) = wrapped[copy]
        {
            // Restart at the same point of the frame as oscillator 1.
            *phase = (fraction * increment).fract();
        }
        sums.0 += sample * copies.weight[copy];
        sums.1 += sample * copies.left[copy];
        sums.2 += sample * copies.right[copy];
    }
    sums
}

/// Give the level of each unison copy: the center copies get `1 - blend`, the outer
/// ones `blend`. The sum of the squared levels is 1, so the loudness stays the same.
pub fn unison_weights(copies: usize, blend: f32) -> [f32; MAX_UNISON] {
    let mut weights = [0.0; MAX_UNISON];
    if copies <= 1 {
        weights[0] = 1.0;
        return weights;
    }
    let center = |copy: usize| {
        if copies % 2 == 1 {
            copy == copies / 2
        } else {
            copy == copies / 2 || copy + 1 == copies / 2
        }
    };
    let mut sum = 0.0;
    for (copy, weight) in weights.iter_mut().enumerate().take(copies) {
        *weight = if center(copy) { 1.0 - blend } else { blend };
        sum += *weight * *weight;
    }
    let norm = if sum > 0.0 { 1.0 / sum.sqrt() } else { 0.0 };
    for weight in &mut weights {
        *weight *= norm;
    }
    weights
}

impl Instrument for Synth2 {
    fn can_sleep(&self) -> bool {
        let effects_on = self.chain.has_tail();
        // The effects must sleep too (see `voices_off`): a reverb or an echo
        // can hold sound in its delay lines while the output is quiet.
        let quiet =
            self.voices_idle && (!effects_on || self.quiet_frames as f32 >= self.sleep_after());
        // A mono LFO runs on in silence: a skipped block would move its phase.
        quiet
            && ![LFO1, LFO2].iter().enumerate().any(|(i, lfo)| {
                self.matrix.uses(Source::Lfo(i as u8)) && self.base[lfo + LFO_MODE] >= 2.0
            })
    }

    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.state.is_free()).count()
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.voices_idle = false;
        if self.mono() {
            self.mono_note_on(pitch, velocity);
        } else {
            self.poly_note_on(pitch, velocity);
        }
        // A note start can wake any voice: find the live voices again.
        self.live = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.state.amp.is_idle() || v.state.pending.is_some())
            .fold(0, |mask, (index, _)| mask | 1 << index);
    }

    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        self.release_velocity[usize::from(pitch & 127)] = f32::from(velocity.min(127)) / 127.0;
        self.note_off(pitch);
    }

    fn voice_route(&mut self) -> Option<&mut VoiceRoute> {
        Some(&mut self.route)
    }

    fn edit_mods(&mut self, edit: &ModEdit) {
        if self.kit.apply(edit) {
            self.build_matrix();
        }
        if let ModEdit::Follower(settings) = edit {
            self.follower.set(settings, self.sample_rate);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        if self.mono() {
            self.mono_note_off(pitch);
            return;
        }
        instrument::note_off(&mut self.voices, pitch, self.expression.sustain);
        for voice in &mut self.voices {
            if !voice.state.held && !voice.state.sustained && voice.state.note == pitch {
                voice.release_mods();
            }
        }
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        match kind {
            ControlKind::ChannelPressure => self.aftertouch = kind.normalized(value),
            ControlKind::PolyPressure(pitch) => {
                self.note_pressure[usize::from(pitch & 127)] = kind.normalized(value);
            }
            ControlKind::NoteSlide(pitch) => {
                self.note_slide[usize::from(pitch & 127)] = kind.normalized(value);
            }
            ControlKind::NoteBend(pitch) => {
                let semitones = (kind.normalized(value) * 2.0 - 1.0) * MPE_BEND_RANGE;
                self.note_bend[usize::from(pitch & 127)] = semitones;
                for voice in &mut self.voices {
                    if voice.state.note == pitch && !voice.state.amp.is_idle() {
                        voice.note_bend.set_target(semitones);
                    }
                }
            }
            _ => {
                if self.expression.control(kind, value) {
                    let ended = if self.mono() {
                        let voice = &mut self.voices[0];
                        let ended = voice.state.sustained && self.held_count == 0;
                        voice.state.sustained = false;
                        if ended {
                            voice.state.amp.gate_off();
                        }
                        u64::from(ended)
                    } else {
                        instrument::release_sustained(&mut self.voices)
                    };
                    for (index, voice) in self.voices.iter_mut().enumerate() {
                        if ended & (1 << index) != 0 {
                            voice.release_mods();
                        }
                    }
                }
            }
        }
    }

    fn release_all(&mut self) {
        self.expression.sustain = false;
        self.held_count = 0;
        instrument::release_all(&mut self.voices);
        for voice in &mut self.voices {
            voice.release_mods();
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        let mut parts = 0;
        let base = &mut self.base;
        let moved = self.ramps.advance_each(|index, value| {
            base[index] = value;
            parts |= refresh_parts(index);
        });
        if self.dirty {
            self.refresh();
        } else if moved {
            self.refresh_moved(parts);
        }
        let bend = self.expression.next_semitones();
        let mut mono_lfos = [0.0; 2];
        for (i, lfo_base) in [LFO1, LFO2].into_iter().enumerate() {
            if self.matrix.uses(Source::Lfo(i as u8)) && self.base[lfo_base + LFO_MODE] >= 2.0 {
                mono_lfos[i] = self.mono_lfos[i].next_value(
                    LfoShape::from_step(self.base[lfo_base + LFO_SHAPE]),
                    self.base[lfo_base + LFO_RATE],
                    lfo::sync_beats(self.base[lfo_base + LFO_SYNC]),
                    &self.transport,
                    self.sample_rate,
                );
            }
        }
        let route_gain = self.route.next_gain(self.voices_idle);
        if self.voices_idle {
            return self.voices_off();
        }
        self.quiet_frames = 0;
        // Start the notes of stolen voices after their fast release.
        let mut waiting = self.live;
        while waiting != 0 {
            let index = waiting.trailing_zeros() as usize;
            waiting &= waiting - 1;
            let voice = &mut self.voices[index];
            let waits = voice.state.pending.is_some();
            instrument::start_pending(voice);
            if waits && voice.state.pending.is_none() {
                let held = self.voices.iter().any(|v| v.state.held);
                let from = self.glide_from(held);
                self.begin(index, from);
            }
        }
        let comb_filters = self.comb_filters;
        let (route, mut route_voices) = self.route.current_mut().split();
        let frame = Frame {
            base: &self.base,
            spans: &self.spans,
            matrix: &self.matrix,
            rate: self.sample_rate,
            transport: &self.transport,
            tables: self.tables,
            bend,
            mod_wheel: self.expression.modulation(),
            bend_source: self.expression.bend(),
            aftertouch: self.aftertouch,
            mono_lfos,
            note_pressure: &self.note_pressure,
            note_slide: &self.note_slide,
            note_bend: &self.note_bend,
            copies: &self.copies,
            oscs: &self.oscs,
            filters: &self.filters,
            oversample: self.base[OVERSAMPLE] > 0.0,
            filter_rate: if self.base[OVERSAMPLE] > 0.0 {
                self.sample_rate * 2.0
            } else {
                self.sample_rate
            },
            parallel: self.base[FILTER_ROUTING] > 0.0,
            generation: self.generation,
            stereo: self.stereo,
            control_frames: self.control_frames,
            audio_rate: self.audio_rate,
            kit: &self.kit,
            envelopes: self.envelope_mods,
            release_velocity: &self.release_velocity,
            follower: self.follower.level(),
            voice_count: self.voice_count,
            banks: &self.banks,
            remaps: &self.remaps,
            noise_tables: self.noise_tables,
            warp_taps: &self.warp_taps,
            route,
            comb_filters,
            fx_mods: self.fx_modulated,
        };
        let line = self.filter_lines.len() / VOICES;
        let (mut left, mut right) = (0.0, 0.0);
        let mut live = 0;
        let mut visit = self.live;
        while visit != 0 {
            let index = visit.trailing_zeros() as usize;
            visit &= visit - 1;
            let voice = &mut self.voices[index];
            if voice.state.amp.is_idle() {
                if voice.state.pending.is_some() {
                    live |= 1 << index;
                }
                continue;
            }
            live |= 1 << index;
            let lines = &mut self.filter_lines[index * line..(index + 1) * line];
            let state = route_voices.voice(index);
            let more = &mut self.more[index];
            let (l, r) = voice.render(&frame, &mut self.scratch, lines, more, state);
            left += l;
            right += r;
        }
        if route_gain < 1.0 {
            left *= route_gain;
            right *= route_gain;
        }
        if self.matrix.uses(Source::Follower) {
            self.follower.process(0.5 * (left + right));
        }
        self.live = live;
        self.voices_idle = live == 0;
        if self.fx_modulated {
            self.modulate_chain();
        }
        self.output(left, right)
    }
}

impl Synth2 {
    /// The number of quiet frames with no voice after which the effects sleep.
    fn sleep_after(&self) -> f32 {
        if self.base[DELAY_ON] > 0.0 {
            // An echo can be quiet between two repeats: wait longer than the longest delay.
            QUIET_SECONDS_ECHO * self.sample_rate
        } else {
            QUIET_SECONDS * self.sample_rate
        }
    }

    /// Finish a frame with no voice: the same steps as `next_frame` after the voices.
    ///
    /// When the tails of the effects are under [`QUIET_LEVEL`] for long enough, the
    /// effects sleep: the frame is silence and costs only the transport step.
    fn voices_off(&mut self) -> (f32, f32) {
        if self.quiet_frames as f32 >= self.sleep_after() {
            self.transport = self.transport.advanced(1);
            return (0.0, 0.0);
        }
        let (left, right) = self.output(0.0, 0.0);
        if left.abs() < QUIET_LEVEL && right.abs() < QUIET_LEVEL {
            self.quiet_frames += 1;
        } else {
            self.quiet_frames = 0;
        }
        (left, right)
    }

    /// Finish a frame from the sum of the voices: the transport step, the
    /// volume, the DC filter and the effects.
    fn output(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.transport = self.transport.advanced(1);
        let gain = VOICE_GAIN * self.volume;
        // Hard sync and narrow pulses give a DC part: the high pass takes it away.
        let mut out = [left * gain, right * gain];
        for (sample, (input, output)) in out.iter_mut().zip(&mut self.dc) {
            *output = *sample - *input + self.dc_pole * *output;
            *input = *sample;
            *sample = *output;
        }
        self.chain.process(out[0], out[1], &self.base)
    }
}

impl Device for Synth2 {
    fn set_param(&mut self, index: usize, value: f32) {
        if !self.ramps.set(index, value) {
            return;
        }
        self.dirty = true;
        match index {
            i if (AMP_ENV..MOD_ENV + ENV_PARAMS).contains(&i) => self.update_envelopes(),
            i if (MATRIX..VOICE_MODE).contains(&i) || (SLOT_ON1..FX_SLOT1).contains(&i) => {
                self.build_matrix();
            }
            VOICE_MODE => self.release_all(),
            BEND_RANGE => self
                .expression
                .set_bend_range(self.ramps.target(BEND_RANGE)),
            i if fx::is_chain_param(i) => {
                let params = self.params();
                self.chain.set(i, params[i], &params);
            }
            _ => {}
        }
    }

    /// Add the instrument signal to the input.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = self.next_frame();
        (left + l, right + r)
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.chain.set_tempo(bpm);
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
        self.chain.set_transport(transport);
    }

    fn reset(&mut self) {
        self.release_all();
        self.chain.reset();
    }

    /// The key of the user tables and the remap curves: a graph swap keeps
    /// the running synth only for the same tables.
    fn instance_key(&self) -> u64 {
        self.waves_key
    }
}

impl Synth2 {
    /// Give the voice route that plays (for tests and the window).
    pub fn route(&self) -> &RouteData {
        self.route.current()
    }
}

/// Give the parameter values of synth version 2 with the sound of a classic synth
/// ([`crate::synth`]) with the values `classic`, as close as the two synths allow.
///
/// Missing classic values get their defaults.
pub fn from_classic(classic: &[f32]) -> Vec<f32> {
    use crate::synth as old;
    let c =
        |i: usize| old::PARAMS[i].clamp(classic.get(i).copied().unwrap_or(old::PARAMS[i].default));
    let mut values = crate::param::defaults(&PARAMS);
    let mut set = |index: usize, value: f32| values[index] = PARAMS[index].clamp(value);
    let mix = c(old::OSC2_MIX);
    // The classic waves are saw, square, triangle and sine: the same steps.
    set(osc_param(0, WAVE), c(old::WAVEFORM));
    set(osc_param(1, WAVE), c(old::WAVEFORM));
    set(osc_param(0, LEVEL), 1.0 - mix);
    set(osc_param(1, LEVEL), mix);
    set(osc_param(1, FINE), c(old::DETUNE));
    set(osc_param(2, LEVEL), 0.0);
    set(FILTER1 + FILTER_TYPE, 0.0);
    set(FILTER1 + CUTOFF, c(old::CUTOFF));
    set(FILTER1 + RESONANCE, c(old::RESONANCE));
    set(FILTER1 + KEY_TRACK, 0.0);
    set(FILTER1 + ENV_AMOUNT, c(old::FILTER_ENV));
    set(AMP_ENV + ATTACK, c(old::ATTACK));
    set(AMP_ENV + DECAY, c(old::DECAY));
    set(AMP_ENV + SUSTAIN, c(old::SUSTAIN));
    set(AMP_ENV + RELEASE, c(old::RELEASE));
    set(AMP_ENV + VELOCITY, 0.85);
    set(FILTER_ENV + ATTACK, c(old::ATTACK));
    set(FILTER_ENV + DECAY, c(old::FILTER_DECAY));
    set(FILTER_ENV + SUSTAIN, c(old::FILTER_SUSTAIN));
    set(FILTER_ENV + RELEASE, c(old::RELEASE));
    set(FILTER_ENV + VELOCITY, 0.0);
    set(VOLUME, c(old::VOLUME));
    set(POLYPHONY, 6.0);
    for slot in 0..SLOTS {
        set(slot_param(slot, SOURCE), 0.0);
        set(slot_param(slot, TARGET), 0.0);
    }
    values
}

/// Give the parameter of synth version 2 that takes the role of each classic parameter
/// (for automation and MIDI learn after [`from_classic`]).
pub fn classic_param_map(classic: usize) -> Option<usize> {
    use crate::synth as old;
    Some(match classic {
        old::WAVEFORM => osc_param(0, WAVE),
        old::DETUNE => osc_param(1, FINE),
        old::OSC2_MIX => osc_param(1, LEVEL),
        old::CUTOFF => FILTER1 + CUTOFF,
        old::RESONANCE => FILTER1 + RESONANCE,
        old::FILTER_ENV => FILTER1 + ENV_AMOUNT,
        old::FILTER_DECAY => FILTER_ENV + DECAY,
        old::FILTER_SUSTAIN => FILTER_ENV + SUSTAIN,
        old::ATTACK => AMP_ENV + ATTACK,
        old::DECAY => AMP_ENV + DECAY,
        old::SUSTAIN => AMP_ENV + SUSTAIN,
        old::RELEASE => AMP_ENV + RELEASE,
        old::VOLUME => VOLUME,
        _ => return None,
    })
}

mod display;
pub mod fx;
pub mod insert;
pub mod noise;
pub mod route;
pub mod warp;
pub mod warp_over;
pub use display::{
    Modulation, filter_response_db, filter_response_db_with, free_slot, lfo_cycle_hz, lfo_value,
    modulations, target_step, wave_cycle, wave_cycle_with,
};
use insert::{InsertFrame, InsertKind, InsertValues};
use noise::NoiseTables;
use route::{RouteData, RouteView, VoiceRoute, VoiceState};
use warp::{Remap, TableRef, Warp, Warper, WaveRead};
use warp_over::{OverInput, Taps, WarpOver};

#[cfg(test)]
mod tests;

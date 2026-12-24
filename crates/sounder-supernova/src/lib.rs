//! Supernova: a polyphonic virtual analog synth plugin with a supersaw.
//!
//! The reference for the sound and the controls is a virtual analog synth of
//! the late 1990s with a supersaw oscillator (see `dev_plan.md`, phase 20).
//! Supernova has:
//!
//! - Oscillator 1 with supersaw, feedback, triangle mod, noise, square and
//!   saw, and oscillator 2 with ring modulation, cross modulation and hard
//!   sync ([`osc`]).
//! - A low pass, band pass or high pass filter, 12 or 24 dB/octave ([`filter`]).
//! - Pitch, filter and amplifier envelopes, and two LFOs with tempo sync.
//! - 16 voices: poly, mono or legato play, unison, glide, and the tone modes
//!   single, dual (two layers) and split. Layer B is the same patch with its
//!   own transpose, detune, oscillator 1 wave, cutoff offset and level.
//! - Motion control: two sets that record the movement of one parameter in a
//!   loop and play it again ([`motion`]). The recordings are part of the state.
//! - An arpeggiator with tempo sync (shared with Mono), a chorus or flanger,
//!   and a delay with tempo sync.
//! - The Mod kit ([`sounder_synths::kit`]): routes from LFO 1 and 2, the
//!   envelopes (amp, filter, pitch), LFOs 3 to 8, envelopes 4 to 6, the lanes
//!   and the controllers to the parameters of [`MOD_TARGETS`], per voice. The
//!   routes are in the plugin state.
//! - A wavetable oscillator next to the oscillators 1 and 2 with up to 16
//!   unison copies ([`table`]): the built-in tables of Synth v2 or a user
//!   table (a factory table or an import) in the plugin state.
//! - Two insert effects in each voice after the filter, the inserts of
//!   Synth v2 ([`sounder_dsp::synth2::insert`]).

pub mod filter;
mod kit_presets;
pub mod motion;
pub mod osc;
pub mod table;

use std::f32::consts::FRAC_PI_4;

use sounder_dsp::effects::{chorus, echo};
use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_dsp::silence::{self, process_or_skip};
use sounder_dsp::synth2::insert::{
    self, INSERT_TYPES, InsertFrame, InsertKind, InsertSide, InsertValues,
};
use sounder_dsp::synth2::{
    INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_KEY, INSERT_MIX, INSERT_TYPE, UNISON_STEPS,
};
use sounder_dsp::{Adsr, Chorus, Device, Echo, SmoothedValue, TransportInfo};
use sounder_modkit::{Kit, Source, SourceValues};
use sounder_synths::arp::{self, ArpEvent, ArpMode, ArpSettings, Arpeggiator, HeldKeys};
use sounder_synths::kit::KitVoices;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::waves::WaveBanks;
use sounder_synths::{
    Expression, Glide, NoteFrequency, SynthDef, SynthEngine, VoiceAction, VoiceAllocator,
    VoiceMode, db_to_gain, set_smoothed,
};

use crate::filter::{FilterType, VoiceFilter};
use crate::motion::MotionMode;
use crate::osc::{Osc1, Osc1Settings, Osc1Wave, Osc2, Osc2Wave, SupersawShape};
use crate::table::{TABLE_NAMES, Table, TableOsc, Unison};

/// The plugin ID.
pub const ID: &str = "org.sounder.supernova";

/// The number of voices.
pub const VOICES: usize = 16;

/// The parameter indices of Supernova, in the order of [`PARAMS`]. The parameter ID is the index + 1.
pub mod index {
    /// The wave of oscillator 1.
    pub const OSC1_WAVE: usize = 0;
    /// Control 1 of oscillator 1 (see [`crate::osc`]).
    pub const OSC1_CTRL1: usize = 1;
    /// Control 2 of oscillator 1 (see [`crate::osc`]).
    pub const OSC1_CTRL2: usize = 2;
    /// The wave of oscillator 2.
    pub const OSC2_WAVE: usize = 3;
    /// The pitch of oscillator 2 in semitones.
    pub const OSC2_COARSE: usize = 4;
    /// The fine tune of oscillator 2 in cents.
    pub const OSC2_FINE: usize = 5;
    /// The hard sync of oscillator 2 to oscillator 1.
    pub const OSC2_SYNC: usize = 6;
    /// The level of the ring modulation (oscillator 1 times oscillator 2).
    pub const RING: usize = 7;
    /// The cross modulation: oscillator 2 moves the frequency of oscillator 1.
    pub const CROSS_MOD: usize = 8;
    /// The balance of the oscillators: 0 is only oscillator 1, 1 is only oscillator 2.
    pub const BALANCE: usize = 9;
    /// The pitch envelope depth in semitones.
    pub const PITCH_ENV_DEPTH: usize = 10;
    /// The oscillators that the pitch envelope moves.
    pub const PITCH_ENV_TARGET: usize = 11;
    /// The pitch envelope attack in seconds.
    pub const PITCH_ENV_ATTACK: usize = 12;
    /// The pitch envelope decay in seconds.
    pub const PITCH_ENV_DECAY: usize = 13;
    /// The filter type.
    pub const FILTER_TYPE: usize = 14;
    /// The filter slope.
    pub const FILTER_SLOPE: usize = 15;
    /// The filter cutoff in Hz.
    pub const CUTOFF: usize = 16;
    /// The filter resonance.
    pub const RESONANCE: usize = 17;
    /// The key tracking of the cutoff (1 = the cutoff follows the pitch).
    pub const KEY_TRACK: usize = 18;
    /// The filter envelope amount on the cutoff in octaves.
    pub const FILTER_ENV_AMOUNT: usize = 19;
    /// The filter envelope attack in seconds.
    pub const FILTER_ATTACK: usize = 20;
    /// The filter envelope decay in seconds.
    pub const FILTER_DECAY: usize = 21;
    /// The filter envelope sustain level.
    pub const FILTER_SUSTAIN: usize = 22;
    /// The filter envelope release in seconds.
    pub const FILTER_RELEASE: usize = 23;
    /// The amplifier envelope attack in seconds.
    pub const AMP_ATTACK: usize = 24;
    /// The amplifier envelope decay in seconds.
    pub const AMP_DECAY: usize = 25;
    /// The amplifier envelope sustain level.
    pub const AMP_SUSTAIN: usize = 26;
    /// The amplifier envelope release in seconds.
    pub const AMP_RELEASE: usize = 27;
    /// The velocity amount on the level.
    pub const VELOCITY_AMP: usize = 28;
    /// The velocity amount on the cutoff in octaves.
    pub const VELOCITY_CUTOFF: usize = 29;
    /// The shape of LFO 1.
    pub const LFO1_SHAPE: usize = 30;
    /// The free rate of LFO 1 in Hz.
    pub const LFO1_RATE: usize = 31;
    /// The sync step of LFO 1 (0 = free rate).
    pub const LFO1_SYNC: usize = 32;
    /// The fade-in time of LFO 1 after a note start, in seconds.
    pub const LFO1_FADE: usize = 33;
    /// The LFO 1 amount on the pitch in semitones.
    pub const LFO1_PITCH: usize = 34;
    /// The LFO 1 amount on the cutoff in octaves.
    pub const LFO1_CUTOFF: usize = 35;
    /// The LFO 1 amount on the level.
    pub const LFO1_AMP: usize = 36;
    /// The free rate of LFO 2 (a sine) in Hz.
    pub const LFO2_RATE: usize = 37;
    /// The sync step of LFO 2 (0 = free rate).
    pub const LFO2_SYNC: usize = 38;
    /// The LFO 2 amount on the pitch (vibrato) in semitones.
    pub const LFO2_PITCH: usize = 39;
    /// The added vibrato depth at full mod wheel, in semitones.
    pub const WHEEL_VIBRATO: usize = 40;
    /// The LFO 2 amount on the cutoff in octaves.
    pub const LFO2_CUTOFF: usize = 41;
    /// The LFO 2 amount on the level.
    pub const LFO2_AMP: usize = 42;
    /// The voice mode.
    pub const VOICE_MODE: usize = 43;
    /// The number of voices.
    pub const VOICES: usize = 44;
    /// The number of voices for each note.
    pub const UNISON: usize = 45;
    /// The unison detune in cents.
    pub const UNISON_DETUNE: usize = 46;
    /// The glide time in seconds.
    pub const GLIDE: usize = 47;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 48;
    /// The tone mode: single, dual or split.
    pub const TONE_MODE: usize = 49;
    /// The split key: lower keys play layer B.
    pub const SPLIT_KEY: usize = 50;
    /// The transpose of layer B in semitones.
    pub const B_TRANSPOSE: usize = 51;
    /// The detune of layer B in cents.
    pub const B_DETUNE: usize = 52;
    /// The oscillator 1 wave of layer B.
    pub const B_OSC1_WAVE: usize = 53;
    /// The cutoff offset of layer B in octaves.
    pub const B_CUTOFF: usize = 54;
    /// The level of layer B in dB.
    pub const B_LEVEL: usize = 55;
    /// The stereo spread of the layers: layer A goes left, layer B right.
    pub const LAYER_SPREAD: usize = 56;
    /// The arpeggiator mode.
    pub const ARP_MODE: usize = 57;
    /// The arpeggiator rate.
    pub const ARP_RATE: usize = 58;
    /// The arpeggiator octaves.
    pub const ARP_OCTAVES: usize = 59;
    /// The arpeggiator swing in percent.
    pub const ARP_SWING: usize = 60;
    /// The arpeggiator note length as a part of a step.
    pub const ARP_GATE: usize = 61;
    /// The target parameter of motion set 1 (see [`crate::MOTION_TARGETS`]).
    pub const MOTION1_TARGET: usize = 62;
    /// The mode of motion set 1.
    pub const MOTION1_MODE: usize = 63;
    /// The loop length of motion set 1.
    pub const MOTION1_LENGTH: usize = 64;
    /// The target parameter of motion set 2.
    pub const MOTION2_TARGET: usize = 65;
    /// The mode of motion set 2.
    pub const MOTION2_MODE: usize = 66;
    /// The loop length of motion set 2.
    pub const MOTION2_LENGTH: usize = 67;
    /// The chorus type: chorus or flanger.
    pub const CHORUS_TYPE: usize = 68;
    /// The chorus rate in Hz.
    pub const CHORUS_RATE: usize = 69;
    /// The chorus depth.
    pub const CHORUS_DEPTH: usize = 70;
    /// The chorus mix (0 = off).
    pub const CHORUS_MIX: usize = 71;
    /// The delay sync step (0 = free time).
    pub const DELAY_SYNC: usize = 72;
    /// The free delay time in seconds.
    pub const DELAY_TIME: usize = 73;
    /// The delay feedback.
    pub const DELAY_FEEDBACK: usize = 74;
    /// The delay mix (0 = off).
    pub const DELAY_MIX: usize = 75;
    /// The output level in dB.
    pub const VOLUME: usize = 76;
    /// The mix of the wavetable oscillator with the oscillators 1 and 2
    /// (0: no table, 1: only the table).
    pub const TABLE_MIX: usize = 77;
    /// The table of the wavetable oscillator (see [`crate::table::TABLE_NAMES`]).
    pub const TABLE: usize = 78;
    /// The position in the table, from 0 to 1.
    pub const TABLE_POSITION: usize = 79;
    /// The pitch of the wavetable oscillator in semitones.
    pub const TABLE_COARSE: usize = 80;
    /// The fine tune of the wavetable oscillator in cents.
    pub const TABLE_FINE: usize = 81;
    /// The number of unison copies of the wavetable oscillator (step `n` is `n + 1`).
    pub const TABLE_UNISON: usize = 82;
    /// The detune of the outer unison copies in cents.
    pub const TABLE_DETUNE: usize = 83;
    /// The level of the outer unison copies against the center ones.
    pub const TABLE_BLEND: usize = 84;
    /// The first parameter of insert 1. Each insert has the parameters of
    /// a Synth v2 insert: type, amount, freq, key track, feedback, mix.
    pub const INSERT1: usize = 85;
    /// The number of parameters of one insert.
    pub const INSERT_PARAMS: usize = 6;

    /// Give the index of parameter `offset` (for example
    /// [`sounder_dsp::synth2::INSERT_AMOUNT`]) of insert `n` (0 or 1).
    pub const fn insert(n: usize, offset: usize) -> usize {
        INSERT1 + n * INSERT_PARAMS + offset
    }
}

/// The names of the pitch envelope targets.
const PITCH_TARGETS: [&str; 3] = ["Osc 1 and 2", "Osc 1", "Osc 2"];

/// The names of the tone modes.
pub const TONE_MODES: [&str; 3] = ["Single", "Dual", "Split"];

/// The names of the motion targets, in the order of [`MOTION_TARGETS`].
const MOTION_TARGET_NAMES: [&str; 8] = [
    "Cutoff",
    "Resonance",
    "Osc 1 control 1",
    "Osc 1 control 2",
    "Balance",
    "Filter env",
    "LFO 1 to cutoff",
    "Cross mod",
];

/// The parameters that motion control can record, for each step of the target parameter.
pub const MOTION_TARGETS: [usize; 8] = [
    index::CUTOFF,
    index::RESONANCE,
    index::OSC1_CTRL1,
    index::OSC1_CTRL2,
    index::BALANCE,
    index::FILTER_ENV_AMOUNT,
    index::LFO1_CUTOFF,
    index::CROSS_MOD,
];

/// The number of parameters.
pub const PARAM_COUNT: usize = 97;

/// The number of insert effects of a voice.
pub const INSERTS: usize = 2;

/// The number of the first LFO of the Mod kit (LFO 3): LFO 1 and 2 are the
/// LFOs of the synth.
pub const FIRST_KIT_LFO: usize = 2;

/// The number of the first envelope of the Mod kit (Env 4): Env 1 to 3 are
/// the amp, filter and pitch envelopes of the synth.
pub const FIRST_KIT_ENVELOPE: usize = 3;

/// The names of the envelopes of the synth for the Mod kit, from Env 1.
pub const ENVELOPE_NAMES: [&str; 3] = ["Amp env", "Filter env", "Pitch env"];

/// The parameters that the routes of the Mod kit can modulate: the voice
/// settings that change while a note plays. The table position and the
/// table mix move each sample (see [`table`]).
pub const MOD_TARGETS: [usize; 31] = [
    index::OSC1_CTRL1,
    index::OSC1_CTRL2,
    index::OSC2_COARSE,
    index::OSC2_FINE,
    index::RING,
    index::CROSS_MOD,
    index::BALANCE,
    index::PITCH_ENV_DEPTH,
    index::CUTOFF,
    index::RESONANCE,
    index::KEY_TRACK,
    index::FILTER_ENV_AMOUNT,
    index::LFO1_PITCH,
    index::LFO1_CUTOFF,
    index::LFO1_AMP,
    index::LFO2_PITCH,
    index::LFO2_CUTOFF,
    index::LFO2_AMP,
    index::TABLE_MIX,
    index::TABLE_POSITION,
    index::TABLE_FINE,
    index::TABLE_DETUNE,
    index::TABLE_BLEND,
    index::insert(0, INSERT_AMOUNT),
    index::insert(0, INSERT_FREQ),
    index::insert(0, INSERT_FEEDBACK),
    index::insert(0, INSERT_MIX),
    index::insert(1, INSERT_AMOUNT),
    index::insert(1, INSERT_FREQ),
    index::insert(1, INSERT_FEEDBACK),
    index::insert(1, INSERT_MIX),
];

/// The parameters of Supernova. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; PARAM_COUNT] = [
    ParamSpec::stepped(1, "Osc 1 wave", &Osc1Wave::NAMES, 0),
    ParamSpec::new(2, "Osc 1 control 1", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(3, "Osc 1 control 2", 0.0, 1.0, 0.6, "%"),
    ParamSpec::stepped(4, "Osc 2 wave", &Osc2Wave::NAMES, 1),
    ParamSpec::new(5, "Osc 2 coarse", -24.0, 24.0, 0.0, "st"),
    ParamSpec::new(6, "Osc 2 fine", -50.0, 50.0, 0.0, "ct"),
    ParamSpec::stepped(7, "Osc 2 sync", &["Off", "On"], 0),
    ParamSpec::new(8, "Ring mod", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(9, "Cross mod", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(10, "Balance", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(11, "Pitch env depth", -24.0, 24.0, 0.0, "st"),
    ParamSpec::stepped(12, "Pitch env target", &PITCH_TARGETS, 0),
    ParamSpec::new(13, "Pitch env attack", 0.001, 5.0, 0.001, "s"),
    ParamSpec::new(14, "Pitch env decay", 0.001, 5.0, 0.2, "s"),
    ParamSpec::stepped(15, "Filter type", &FilterType::NAMES, 0),
    ParamSpec::stepped(16, "Filter slope", &["12 dB", "24 dB"], 1),
    ParamSpec::new(17, "Cutoff", 20.0, 20_000.0, 3_000.0, "Hz"),
    ParamSpec::new(18, "Resonance", 0.0, 1.0, 0.2, "%"),
    ParamSpec::new(19, "Key track", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(20, "Filter env", -6.0, 6.0, 2.0, "oct"),
    ParamSpec::new(21, "Filter attack", 0.001, 5.0, 0.005, "s"),
    ParamSpec::new(22, "Filter decay", 0.001, 5.0, 0.4, "s"),
    ParamSpec::new(23, "Filter sustain", 0.0, 1.0, 0.3, "%"),
    ParamSpec::new(24, "Filter release", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(25, "Amp attack", 0.001, 5.0, 0.005, "s"),
    ParamSpec::new(26, "Amp decay", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(27, "Amp sustain", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(28, "Amp release", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(29, "Velocity to amp", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(30, "Velocity to cutoff", 0.0, 4.0, 0.5, "oct"),
    ParamSpec::stepped(31, "LFO 1 shape", &LfoShape::NAMES, 1),
    ParamSpec::new(32, "LFO 1 rate", 0.05, 30.0, 3.0, "Hz"),
    ParamSpec::stepped(33, "LFO 1 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(34, "LFO 1 fade", 0.0, 5.0, 0.0, "s"),
    ParamSpec::new(35, "LFO 1 to pitch", 0.0, 12.0, 0.0, "st"),
    ParamSpec::new(36, "LFO 1 to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(37, "LFO 1 to amp", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(38, "LFO 2 rate", 0.05, 30.0, 5.5, "Hz"),
    ParamSpec::stepped(39, "LFO 2 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(40, "LFO 2 to pitch", 0.0, 2.0, 0.0, "st"),
    ParamSpec::new(41, "Wheel to vibrato", 0.0, 2.0, 0.3, "st"),
    ParamSpec::new(42, "LFO 2 to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(43, "LFO 2 to amp", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(44, "Voice mode", &VoiceMode::NAMES, 0),
    ParamSpec::stepped(45, "Voices", &["4", "8", "12", "16"], 3),
    ParamSpec::stepped(46, "Unison", &["1", "2", "3", "4"], 0),
    ParamSpec::new(47, "Unison detune", 0.0, 50.0, 12.0, "ct"),
    ParamSpec::new(48, "Glide", 0.0, 2.0, 0.0, "s"),
    ParamSpec::new(49, "Bend range", 0.0, 12.0, 2.0, "st"),
    ParamSpec::stepped(50, "Tone mode", &TONE_MODES, 0),
    ParamSpec::new(51, "Split key", 24.0, 96.0, 60.0, ""),
    ParamSpec::new(52, "B transpose", -24.0, 24.0, 0.0, "st"),
    ParamSpec::new(53, "B detune", -50.0, 50.0, 7.0, "ct"),
    ParamSpec::stepped(54, "B osc 1 wave", &Osc1Wave::NAMES, 0),
    ParamSpec::new(55, "B cutoff", -4.0, 4.0, 0.0, "oct"),
    ParamSpec::new(56, "B level", -24.0, 6.0, 0.0, "dB"),
    ParamSpec::new(57, "Layer spread", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(58, "Arp mode", &ArpMode::NAMES, 0),
    ParamSpec::stepped(59, "Arp rate", &arp::RATE_NAMES, 3),
    ParamSpec::stepped(60, "Arp octaves", &["1", "2", "3", "4"], 0),
    ParamSpec::new(61, "Arp swing", 50.0, 75.0, 50.0, "%"),
    ParamSpec::new(62, "Arp gate", 0.1, 1.0, 0.5, "%"),
    ParamSpec::stepped(63, "Motion 1 target", &MOTION_TARGET_NAMES, 0),
    ParamSpec::stepped(64, "Motion 1 mode", &MotionMode::NAMES, 0),
    ParamSpec::stepped(65, "Motion 1 length", &motion::LENGTH_NAMES, 1),
    ParamSpec::stepped(66, "Motion 2 target", &MOTION_TARGET_NAMES, 1),
    ParamSpec::stepped(67, "Motion 2 mode", &MotionMode::NAMES, 0),
    ParamSpec::stepped(68, "Motion 2 length", &motion::LENGTH_NAMES, 1),
    ParamSpec::stepped(69, "Chorus type", &["Chorus", "Flanger"], 0),
    ParamSpec::new(70, "Chorus rate", 0.05, 8.0, 0.6, "Hz"),
    ParamSpec::new(71, "Chorus depth", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(72, "Chorus mix", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(73, "Delay sync", echo::SYNC_STEPS, 3),
    ParamSpec::new(74, "Delay time", 0.001, 2.0, 0.3, "s"),
    ParamSpec::new(75, "Delay feedback", 0.0, 0.95, 0.35, "%"),
    ParamSpec::new(76, "Delay mix", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(77, "Volume", -48.0, 6.0, -12.0, "dB"),
    ParamSpec::new(78, "Table mix", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(79, "Table", &TABLE_NAMES, 0),
    ParamSpec::new(80, "Table position", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(81, "Table coarse", -24.0, 24.0, 0.0, "st"),
    ParamSpec::new(82, "Table fine", -50.0, 50.0, 0.0, "ct"),
    ParamSpec::stepped(83, "Table unison", UNISON_STEPS, 0),
    ParamSpec::new(84, "Table detune", 0.0, 100.0, 20.0, "ct"),
    ParamSpec::new(85, "Table blend", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(86, "Insert 1 type", &INSERT_TYPES, 0),
    ParamSpec::new(87, "Insert 1 amount", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(88, "Insert 1 freq", 20.0, 20_000.0, 261.63, "Hz"),
    ParamSpec::new(89, "Insert 1 key track", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(90, "Insert 1 feedback", -1.0, 1.0, 0.5, "%"),
    ParamSpec::new(91, "Insert 1 mix", 0.0, 1.0, 1.0, "%"),
    ParamSpec::stepped(92, "Insert 2 type", &INSERT_TYPES, 0),
    ParamSpec::new(93, "Insert 2 amount", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(94, "Insert 2 freq", 20.0, 20_000.0, 261.63, "Hz"),
    ParamSpec::new(95, "Insert 2 key track", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(96, "Insert 2 feedback", -1.0, 1.0, 0.5, "%"),
    ParamSpec::new(97, "Insert 2 mix", 0.0, 1.0, 1.0, "%"),
];

/// Give a preset change for the parameter at `index`: (ID, value).
pub(crate) const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

use index as i;

/// The supersaw pad settings that some presets share.
pub(crate) const PAD: [(u32, f64); 5] = [
    p(i::AMP_ATTACK, 0.8),
    p(i::AMP_RELEASE, 1.8),
    p(i::FILTER_ENV_AMOUNT, 0.5),
    p(i::CUTOFF, 2_500.0),
    p(i::CHORUS_MIX, 0.4),
];

/// The factory presets: a name and the values that differ from the defaults (ID, value).
pub const PRESETS: [(&str, &[(u32, f64)]); 33] = [
    ("Init", &[]),
    (
        "Trance Lead",
        &[
            p(i::OSC1_CTRL1, 0.7),
            p(i::OSC1_CTRL2, 0.7),
            p(i::CUTOFF, 6_000.0),
            p(i::FILTER_ENV_AMOUNT, 1.0),
            p(i::AMP_RELEASE, 0.4),
            p(i::CHORUS_MIX, 0.3),
            p(i::DELAY_MIX, 0.25),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Rave Stack",
        &[
            p(i::OSC1_CTRL1, 0.9),
            p(i::OSC1_CTRL2, 0.8),
            p(i::VOICE_MODE, 2.0),
            p(i::GLIDE, 0.08),
            p(i::PITCH_ENV_DEPTH, -5.0),
            p(i::PITCH_ENV_DECAY, 0.15),
            p(i::CUTOFF, 4_000.0),
            p(i::CHORUS_MIX, 0.5),
            p(i::VOLUME, -14.0),
        ],
    ),
    (
        "Super Pad",
        &[
            PAD[0],
            PAD[1],
            PAD[2],
            PAD[3],
            p(i::CHORUS_MIX, 0.5),
            p(i::OSC1_CTRL1, 0.6),
            p(i::OSC1_CTRL2, 0.75),
            p(i::LFO1_SHAPE, 0.0),
            p(i::LFO1_RATE, 0.2),
            p(i::LFO1_CUTOFF, 0.5),
            p(i::VOLUME, -18.0),
        ],
    ),
    (
        "Pluck Stack",
        &[
            p(i::OSC1_CTRL1, 0.65),
            p(i::CUTOFF, 900.0),
            p(i::FILTER_ENV_AMOUNT, 3.0),
            p(i::FILTER_DECAY, 0.25),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::AMP_DECAY, 0.35),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::DELAY_MIX, 0.3),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Dual Octave Lead",
        &[
            p(i::TONE_MODE, 1.0),
            p(i::B_TRANSPOSE, 12.0),
            p(i::B_DETUNE, 6.0),
            p(i::B_LEVEL, -6.0),
            p(i::OSC1_CTRL1, 0.6),
            p(i::CUTOFF, 5_000.0),
            p(i::DELAY_MIX, 0.2),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Split Bass Lead",
        &[
            p(i::TONE_MODE, 2.0),
            p(i::SPLIT_KEY, 60.0),
            p(i::B_OSC1_WAVE, 5.0),
            p(i::B_TRANSPOSE, -12.0),
            p(i::B_CUTOFF, -1.5),
            p(i::B_DETUNE, 0.0),
            p(i::OSC1_CTRL1, 0.7),
            p(i::VOLUME, -15.0),
        ],
    ),
    (
        "Feedback Growl",
        &[
            p(i::OSC1_WAVE, 1.0),
            p(i::OSC1_CTRL1, 0.8),
            p(i::CUTOFF, 900.0),
            p(i::RESONANCE, 0.5),
            p(i::VOICE_MODE, 1.0),
            p(i::FILTER_DECAY, 0.3),
        ],
    ),
    (
        "Tri Mod Bell",
        &[
            p(i::OSC1_WAVE, 2.0),
            p(i::OSC1_CTRL1, 0.6),
            p(i::CUTOFF, 8_000.0),
            p(i::AMP_DECAY, 1.2),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 1.0),
            p(i::DELAY_MIX, 0.2),
        ],
    ),
    (
        "PWM Strings",
        &[
            p(i::OSC1_WAVE, 4.0),
            p(i::OSC1_CTRL1, 0.3),
            p(i::OSC1_CTRL2, 0.6),
            p(i::LFO1_RATE, 0.7),
            p(i::CUTOFF, 3_500.0),
            p(i::FILTER_ENV_AMOUNT, 0.5),
            p(i::AMP_ATTACK, 0.4),
            p(i::AMP_RELEASE, 0.8),
            p(i::CHORUS_MIX, 0.6),
            p(i::VOLUME, -14.0),
        ],
    ),
    (
        "Sync Lead",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL2, 0.0),
            p(i::OSC2_COARSE, 7.0),
            p(i::OSC2_SYNC, 1.0),
            p(i::BALANCE, 1.0),
            p(i::PITCH_ENV_DEPTH, 12.0),
            p(i::PITCH_ENV_TARGET, 2.0),
            p(i::PITCH_ENV_DECAY, 0.3),
            p(i::CUTOFF, 6_000.0),
            p(i::VOICE_MODE, 2.0),
            p(i::GLIDE, 0.04),
        ],
    ),
    (
        "Ring Bell",
        &[
            p(i::OSC1_WAVE, 4.0),
            p(i::OSC1_CTRL1, 0.0),
            p(i::OSC2_WAVE, 2.0),
            p(i::OSC2_COARSE, 19.0),
            p(i::RING, 0.8),
            p(i::BALANCE, 0.2),
            p(i::CUTOFF, 9_000.0),
            p(i::AMP_DECAY, 1.5),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 1.2),
            p(i::VOLUME, -22.0),
        ],
    ),
    (
        "Cross Mod Metal",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL2, 0.0),
            p(i::OSC2_WAVE, 2.0),
            p(i::OSC2_COARSE, 7.0),
            p(i::CROSS_MOD, 0.6),
            p(i::CUTOFF, 3_000.0),
            p(i::RESONANCE, 0.4),
            p(i::AMP_DECAY, 0.6),
            p(i::AMP_SUSTAIN, 0.4),
        ],
    ),
    (
        "Noise Sweep",
        &[
            p(i::OSC1_WAVE, 3.0),
            p(i::OSC1_CTRL1, 0.8),
            p(i::FILTER_TYPE, 1.0),
            p(i::FILTER_SLOPE, 0.0),
            p(i::CUTOFF, 1_200.0),
            p(i::RESONANCE, 0.7),
            p(i::FILTER_ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 0.0),
            p(i::LFO1_SYNC, 3.0),
            p(i::LFO1_CUTOFF, 2.0),
            p(i::AMP_ATTACK, 0.5),
            p(i::AMP_RELEASE, 1.5),
            p(i::VOLUME, -22.0),
        ],
    ),
    (
        "Acid Saw",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL2, 0.0),
            p(i::CUTOFF, 300.0),
            p(i::RESONANCE, 0.85),
            p(i::FILTER_ENV_AMOUNT, 4.0),
            p(i::FILTER_DECAY, 0.2),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::VOICE_MODE, 2.0),
            p(i::GLIDE, 0.05),
            p(i::VOLUME, -20.0),
        ],
    ),
    (
        "Supersaw Bass",
        &[
            p(i::OSC1_CTRL1, 0.4),
            p(i::OSC1_CTRL2, 0.5),
            p(i::OSC2_WAVE, 0.0),
            p(i::OSC2_COARSE, -12.0),
            p(i::BALANCE, 0.4),
            p(i::VOICE_MODE, 1.0),
            p(i::CUTOFF, 400.0),
            p(i::FILTER_ENV_AMOUNT, 2.5),
            p(i::FILTER_DECAY, 0.3),
            p(i::FILTER_SUSTAIN, 0.1),
        ],
    ),
    (
        "Unison Lead",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL2, 0.0),
            p(i::UNISON, 3.0),
            p(i::UNISON_DETUNE, 15.0),
            p(i::VOICE_MODE, 2.0),
            p(i::GLIDE, 0.06),
            p(i::CUTOFF, 4_500.0),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Brass Section",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL1, 0.3),
            p(i::OSC1_CTRL2, 0.5),
            p(i::CUTOFF, 700.0),
            p(i::FILTER_ENV_AMOUNT, 2.5),
            p(i::FILTER_ATTACK, 0.08),
            p(i::FILTER_DECAY, 0.5),
            p(i::FILTER_SUSTAIN, 0.4),
            p(i::AMP_ATTACK, 0.03),
            p(i::AMP_RELEASE, 0.25),
        ],
    ),
    (
        "Soft Keys",
        &[
            p(i::OSC1_WAVE, 2.0),
            p(i::OSC1_CTRL1, 0.2),
            p(i::CUTOFF, 2_500.0),
            p(i::AMP_DECAY, 0.8),
            p(i::AMP_SUSTAIN, 0.3),
            p(i::VELOCITY_AMP, 0.8),
            p(i::CHORUS_MIX, 0.3),
        ],
    ),
    (
        "Arp Supersaw",
        &[
            p(i::OSC1_CTRL1, 0.6),
            p(i::CUTOFF, 1_500.0),
            p(i::FILTER_ENV_AMOUNT, 2.0),
            p(i::FILTER_DECAY, 0.15),
            p(i::FILTER_SUSTAIN, 0.1),
            p(i::ARP_MODE, 1.0),
            p(i::ARP_RATE, 3.0),
            p(i::ARP_OCTAVES, 1.0),
            p(i::DELAY_MIX, 0.25),
        ],
    ),
    (
        "Arp Swing Pluck",
        &[
            p(i::OSC1_WAVE, 4.0),
            p(i::OSC1_CTRL1, 0.4),
            p(i::CUTOFF, 2_200.0),
            p(i::AMP_DECAY, 0.2),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::ARP_MODE, 3.0),
            p(i::ARP_RATE, 3.0),
            p(i::ARP_SWING, 62.0),
            p(i::ARP_GATE, 0.4),
        ],
    ),
    (
        "Gated Pad",
        &[
            PAD[2],
            PAD[3],
            p(i::AMP_ATTACK, 0.05),
            p(i::AMP_RELEASE, 0.5),
            p(i::LFO1_SHAPE, 4.0),
            p(i::LFO1_SYNC, 8.0),
            p(i::LFO1_AMP, 1.0),
            p(i::CHORUS_MIX, 0.3),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Wobble",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL1, 0.2),
            p(i::VOICE_MODE, 1.0),
            p(i::CUTOFF, 200.0),
            p(i::RESONANCE, 0.5),
            p(i::FILTER_ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 0.0),
            p(i::LFO1_SYNC, 6.0),
            p(i::LFO1_CUTOFF, 3.0),
        ],
    ),
    (
        "Laser Drop",
        &[
            p(i::OSC1_WAVE, 4.0),
            p(i::PITCH_ENV_DEPTH, 24.0),
            p(i::PITCH_ENV_DECAY, 0.4),
            p(i::AMP_DECAY, 0.5),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::CUTOFF, 5_000.0),
            p(i::DELAY_MIX, 0.3),
        ],
    ),
    (
        "Flanger Pad",
        &[
            PAD[0],
            PAD[1],
            PAD[2],
            PAD[3],
            p(i::CHORUS_TYPE, 1.0),
            p(i::CHORUS_RATE, 0.2),
            p(i::CHORUS_MIX, 0.5),
            p(i::VOLUME, -17.0),
        ],
    ),
    (
        "Echo Lead",
        &[
            p(i::OSC1_WAVE, 5.0),
            p(i::OSC1_CTRL1, 0.2),
            p(i::OSC1_CTRL2, 0.4),
            p(i::LFO2_PITCH, 0.15),
            p(i::LFO1_FADE, 0.5),
            p(i::CUTOFF, 3_500.0),
            p(i::DELAY_FEEDBACK, 0.5),
            p(i::DELAY_MIX, 0.35),
            p(i::VOICE_MODE, 2.0),
        ],
    ),
    (
        "Hollow Pulse",
        &[
            p(i::OSC1_WAVE, 4.0),
            p(i::OSC1_CTRL1, 0.7),
            p(i::FILTER_TYPE, 1.0),
            p(i::FILTER_SLOPE, 0.0),
            p(i::CUTOFF, 1_200.0),
            p(i::RESONANCE, 0.4),
            p(i::FILTER_ENV_AMOUNT, 1.0),
            p(i::VOLUME, -17.0),
        ],
    ),
    (
        "Dark Drone",
        &[
            p(i::OSC1_CTRL1, 0.3),
            p(i::OSC1_CTRL2, 0.9),
            p(i::CUTOFF, 300.0),
            p(i::RESONANCE, 0.3),
            p(i::FILTER_ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 0.0),
            p(i::LFO1_RATE, 0.05),
            p(i::LFO1_CUTOFF, 1.5),
            p(i::AMP_ATTACK, 2.0),
            p(i::AMP_RELEASE, 3.0),
        ],
    ),
    (
        "Chord Stab",
        &[
            p(i::OSC1_CTRL1, 0.8),
            p(i::OSC1_CTRL2, 0.6),
            p(i::CUTOFF, 8_000.0),
            p(i::AMP_DECAY, 0.25),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 0.2),
            p(i::DELAY_MIX, 0.3),
            p(i::VOLUME, -19.0),
        ],
    ),
    (
        "High Pass Shimmer",
        &[
            p(i::FILTER_TYPE, 2.0),
            p(i::CUTOFF, 1_500.0),
            p(i::FILTER_ENV_AMOUNT, 0.0),
            p(i::OSC1_CTRL1, 0.7),
            p(i::AMP_ATTACK, 0.3),
            p(i::AMP_RELEASE, 1.5),
            p(i::CHORUS_MIX, 0.4),
            p(i::DELAY_MIX, 0.3),
        ],
    ),
    (
        "Dual Detune Pad",
        &[
            PAD[0],
            PAD[1],
            PAD[2],
            PAD[3],
            PAD[4],
            p(i::TONE_MODE, 1.0),
            p(i::B_DETUNE, 12.0),
            p(i::B_OSC1_WAVE, 4.0),
            p(i::B_CUTOFF, -1.0),
            p(i::LAYER_SPREAD, 1.0),
            p(i::VOLUME, -21.0),
        ],
    ),
    (
        "Split Keys",
        &[
            p(i::TONE_MODE, 2.0),
            p(i::SPLIT_KEY, 55.0),
            p(i::B_OSC1_WAVE, 4.0),
            p(i::B_DETUNE, 0.0),
            p(i::B_CUTOFF, -1.0),
            p(i::OSC1_CTRL1, 0.5),
            p(i::AMP_RELEASE, 0.5),
            p(i::VOLUME, -15.0),
        ],
    ),
    (
        "Vibrato Whistle",
        &[
            p(i::OSC1_WAVE, 2.0),
            p(i::OSC1_CTRL1, 0.0),
            p(i::CUTOFF, 4_000.0),
            p(i::LFO2_PITCH, 0.25),
            p(i::AMP_ATTACK, 0.06),
            p(i::VOICE_MODE, 2.0),
            p(i::GLIDE, 0.1),
        ],
    ),
];

pub use kit_presets::kit_presets;

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of Supernova.
pub struct Supernova;

/// The number of extra state values: the data of the two motion sets.
pub const EXTRA_STATE: usize = 2 * motion::SET_LEN;

impl SynthDef for Supernova {
    const ID: &'static str = ID;
    const NAME: &'static str = "Supernova";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A virtual analog synth with a supersaw.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillators"),
        (10, "Pitch envelope"),
        (14, "Filter"),
        (20, "Filter envelope"),
        (24, "Amp envelope"),
        (30, "LFO 1"),
        (37, "LFO 2"),
        (43, "Voices"),
        (49, "Layers"),
        (57, "Arpeggiator"),
        (62, "Motion"),
        (68, "Effects"),
        (76, "Output"),
        (77, "Wavetable"),
        (85, "Inserts"),
    ];
    const EXTRA_STATE: usize = EXTRA_STATE;
    const KIT: bool = true;
    const WAVES: bool = true;
    type Engine = SupernovaEngine;

    fn engine(sample_rate: f32) -> SupernovaEngine {
        SupernovaEngine::new(sample_rate)
    }
}

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The number of frames between two updates of the motion control.
const CONTROL_FRAMES: usize = 32;

/// The number of frames between two updates of the filter coefficients of a voice.
const FILTER_FRAMES: usize = 8;

/// The first voice of layer B in the dual and split modes.
const LAYER_B_VOICE: usize = VOICES / 2;

/// The frequency change of oscillator 1 at full cross modulation, as a part of its frequency.
const CROSS_GAIN: f32 = 2.0;

/// The tone mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToneMode {
    Single,
    Dual,
    Split,
}

impl ToneMode {
    fn from_step(step: f32) -> Self {
        match step.round() as i32 {
            1 => Self::Dual,
            2 => Self::Split,
            _ => Self::Single,
        }
    }
}

/// One voice.
#[derive(Debug, Clone, Copy)]
struct Voice {
    osc1: Osc1,
    osc2: Osc2,
    filter: VoiceFilter,
    pitch_env: Adsr,
    filter_env: Adsr,
    amp_env: Adsr,
    glide: Glide,
    velocity: f32,
    /// The layer: 0 is A, 1 is B.
    layer: usize,
    /// The voice index in the allocator of the layer.
    slot: usize,
    /// The unison detune in semitones.
    detune: f32,
    /// The left and right gains.
    pan: (f32, f32),
    /// The time since the note start in seconds (for the LFO 1 fade).
    age: f32,
    /// The key of the note.
    key: u8,
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    random: f32,
    /// The supersaw shape with the modulation of the Mod kit.
    supersaw: SupersawShape,
    /// Tells if the Mod kit must start the modulators of the voice.
    kit_start: bool,
    /// Tells if the Mod kit must release the modulators of the voice.
    kit_release: bool,
    /// Tells if the voice must set its coefficients in the next frame (after a start).
    control_due: bool,
    /// The wavetable oscillator.
    table: TableOsc,
    /// The state of the inserts.
    inserts: [InsertSide; INSERTS],
    /// The settings of the inserts in the current control block.
    insert_frames: [InsertFrame; INSERTS],
    /// Tells if the inserts must clear their state (after a start).
    inserts_fresh: bool,
    /// The frequencies of the notes of oscillator 1, oscillator 2 and the wavetable.
    frequencies: [NoteFrequency; 3],
    active: bool,
}

/// The sound engine of Supernova.
pub struct SupernovaEngine {
    sample_rate: f32,
    /// The parameter values from the host.
    values: [f32; PARAMS.len()],
    /// The parameter values with the motion control on top.
    effective: [f32; PARAMS.len()],
    allocators: [VoiceAllocator<VOICES>; 2],
    voices: [Voice; VOICES],
    keys: HeldKeys,
    arp: Arpeggiator,
    /// The key that the arpeggiator plays now.
    arp_key: Option<u8>,
    lfo1: Lfo,
    lfo2: Lfo,
    chorus: Chorus,
    delay: Echo,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
    /// The data of the two motion sets (see [`motion`]).
    motion: [f32; EXTRA_STATE],
    /// The mode of each motion set in the last control update.
    motion_modes: [MotionMode; 2],
    /// Tells if a recording changed the motion data.
    motion_changed: bool,
    /// The own clock of the motion control in quarter notes, for a stopped transport.
    motion_clock: f64,
    /// The Mod kit of the voices.
    kit: KitVoices<VOICES, PARAM_COUNT>,
    /// The parameter values of each voice with the modulation of the Mod kit.
    voice_values: Box<[[f32; PARAM_COUNT]; VOICES]>,
    /// The last values of LFO 1 and 2.
    lfo_values: [f32; 2],
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// The state of the random numbers of the notes.
    seed: u32,
    /// The band-limited user tables of the state (see [`table`]).
    banks: WaveBanks,
    /// The delay lines of the inserts: [`INSERTS`] lines for each voice.
    insert_lines: Box<[f32]>,
    /// The length of one insert line.
    line_length: usize,
    /// The longest slice of the voice loop in frames: [`CONTROL_FRAMES`]. A
    /// test sets 1 to get the order of a frame loop.
    slice_frames: usize,
}

impl SupernovaEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let envelope = Adsr::new(sample_rate, 0.01, 0.3, 1.0, 0.3);
        let voice = |n: u32| Voice {
            osc1: Osc1::new(0x5eed_0000 + n),
            osc2: Osc2::new(0x0b0e_0000 + n),
            filter: VoiceFilter::default(),
            pitch_env: envelope,
            filter_env: envelope,
            amp_env: envelope,
            glide: Glide::new(60.0),
            velocity: 0.0,
            layer: 0,
            slot: 0,
            detune: 0.0,
            pan: (1.0, 1.0),
            age: 0.0,
            key: 0,
            random: 0.0,
            supersaw: SupersawShape::new(0.5, 0.6),
            kit_start: false,
            kit_release: false,
            control_due: true,
            table: TableOsc::new(0x7ab1_0000 + n),
            inserts: [InsertSide::default(); INSERTS],
            insert_frames: [InsertFrame::default(); INSERTS],
            inserts_fresh: true,
            frequencies: [NoteFrequency::default(); 3],
            active: false,
        };
        // The audio thread reads the built-in tables: make them here.
        sounder_dsp::wavetable::tables();
        let line_length = insert::line_length(sample_rate);
        let mut chorus_params = sounder_dsp::param::defaults(&chorus::PARAMS);
        chorus_params[chorus::MIX] = 0.0;
        let mut delay_params = sounder_dsp::param::defaults(&echo::PARAMS);
        delay_params[echo::MIX] = 0.0;
        let mut engine = Self {
            sample_rate,
            values,
            effective: values,
            allocators: [
                VoiceAllocator::new(VoiceMode::Poly, 1),
                VoiceAllocator::new(VoiceMode::Poly, 1),
            ],
            voices: std::array::from_fn(|n| voice(n as u32)),
            keys: HeldKeys::default(),
            arp: Arpeggiator::default(),
            arp_key: None,
            lfo1: Lfo::new(0.0, 0x5a_0001),
            lfo2: Lfo::new(0.0, 0x5a_0002),
            chorus: Chorus::new(sample_rate, &chorus_params),
            delay: Echo::new(sample_rate, &delay_params),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
            motion: [0.0; EXTRA_STATE],
            motion_modes: [MotionMode::Off; 2],
            motion_changed: false,
            motion_clock: 0.0,
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            voice_values: Box::new([values; VOICES]),
            lfo_values: [0.0; 2],
            release_velocity: [0.5; 128],
            seed: 0x5eed_1234,
            banks: WaveBanks::default(),
            insert_lines: vec![0.0; VOICES * INSERTS * line_length].into_boxed_slice(),
            line_length,
            slice_frames: CONTROL_FRAMES,
        };
        engine.update_envelopes();
        engine.configure_voices();
        for index in [
            index::CHORUS_TYPE,
            index::CHORUS_RATE,
            index::CHORUS_DEPTH,
            index::DELAY_SYNC,
            index::DELAY_TIME,
            index::DELAY_FEEDBACK,
        ] {
            engine.update_effect(index, values[index]);
        }
        engine
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Give the number of active voices of layer A and of layer B.
    pub fn active_layers(&self) -> [usize; 2] {
        let mut count = [0; 2];
        for voice in self.voices.iter().filter(|v| v.active) {
            count[voice.layer] += 1;
        }
        count
    }

    /// The key that the arpeggiator plays now.
    pub fn arp_key(&self) -> Option<u8> {
        self.arp_key
    }

    /// The value of the parameter at `index` with the motion control on top, from the last control update.
    pub fn effective(&self, index: usize) -> f32 {
        self.effective.get(index).copied().unwrap_or(0.0)
    }

    /// Tell if no voice makes sound: a value change needs no ramp then.
    fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active)
    }

    /// Tell if no voice sounds and the arpeggiator cannot start one.
    fn is_idle(&self) -> bool {
        silence::skips() && self.silent() && (!self.arp_on() || self.arp.is_idle(&self.keys))
    }

    /// Render the frames from `first` of a control block without a voice, with
    /// the same result as the voice path: the LFOs, the ramps and the effects
    /// run on. `transport` is the transport at frame 0 of the render call.
    fn render_idle(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        first: usize,
        transport: &TransportInfo,
    ) {
        let v = &self.effective;
        let rate = self.sample_rate;
        let frames = left.len();
        if self.arp_on() {
            self.arp.restart();
        }
        // Without a voice nothing reads the LFO values before the last frame:
        // the phases move on without the slow wave functions.
        let last = (first + frames - 1) as u32;
        let time = transport.advanced(last);
        let shape1 = LfoShape::from_step(v[index::LFO1_SHAPE]);
        let sync1 = lfo::sync_beats(v[index::LFO1_SYNC]);
        let sync2 = lfo::sync_beats(v[index::LFO2_SYNC]);
        let (rate1, rate2) = (v[index::LFO1_RATE], v[index::LFO2_RATE]);
        let skipped = first as u32..last;
        self.lfo1
            .skip(skipped.clone(), rate1, sync1, transport, rate);
        self.lfo2.skip(skipped, rate2, sync2, transport, rate);
        self.lfo_values = [
            self.lfo1.next_value(shape1, rate1, sync1, &time, rate),
            self.lfo2
                .next_value(LfoShape::Sine, rate2, sync2, &time, rate),
        ];
        self.cutoff.skip(frames);
        self.volume.skip(frames);
        left.fill(0.0);
        right.fill(0.0);
        if v[index::CHORUS_MIX] > 0.0 {
            process_or_skip(&mut self.chorus, left, right);
        }
        if v[index::DELAY_MIX] > 0.0 {
            process_or_skip(&mut self.delay, left, right);
        }
    }

    fn tone_mode(&self) -> ToneMode {
        ToneMode::from_step(self.values[index::TONE_MODE])
    }

    fn arp_on(&self) -> bool {
        ArpMode::from_step(self.values[index::ARP_MODE]) != ArpMode::Off
    }

    fn update_envelopes(&mut self) {
        let v = &self.values;
        let pitch = (v[index::PITCH_ENV_ATTACK], v[index::PITCH_ENV_DECAY]);
        let filter = [
            v[index::FILTER_ATTACK],
            v[index::FILTER_DECAY],
            v[index::FILTER_SUSTAIN],
            v[index::FILTER_RELEASE],
        ];
        let amp = [
            v[index::AMP_ATTACK],
            v[index::AMP_DECAY],
            v[index::AMP_SUSTAIN],
            v[index::AMP_RELEASE],
        ];
        for voice in &mut self.voices {
            // The pitch envelope goes up and back to 0: no sustain, the release is the decay.
            voice.pitch_env.set(pitch.0, pitch.1, 0.0, pitch.1);
            voice
                .filter_env
                .set(filter[0], filter[1], filter[2], filter[3]);
            voice.amp_env.set(amp[0], amp[1], amp[2], amp[3]);
        }
    }

    /// Release all voices and set the voice mode, the unison and the voice
    /// limit of both layers. The held keys start again in the new mode.
    fn configure_voices(&mut self) {
        let v = self.values;
        let mode = VoiceMode::from_step(v[index::VOICE_MODE]);
        let unison = v[index::UNISON].round() as usize + 1;
        let voices = 4 * (v[index::VOICES].round() as usize + 1);
        let limit = if self.tone_mode() == ToneMode::Single {
            voices
        } else {
            (voices / 2).min(LAYER_B_VOICE)
        };
        self.release_arp_note();
        let Self {
            allocators, voices, ..
        } = self;
        for (layer, allocator) in allocators.iter_mut().enumerate() {
            let mut release = |action| {
                if let VoiceAction::Release { voice } = action {
                    release_slot(voices, layer, voice);
                }
            };
            allocator.release_all(&mut release);
            allocator.set_voice_limit(limit, &mut release);
            allocator.configure(mode, unison, &mut release);
        }
        // The host can send the start values of a plugin after the first
        // notes (D98). A held note must not go silent at a mode change.
        if !self.arp_on() {
            let keys = self.keys;
            for &(key, velocity) in keys.in_order() {
                self.start_note(key, velocity);
            }
        }
    }

    /// Give a changed effect parameter to the chorus or the delay.
    fn update_effect(&mut self, index: usize, value: f32) {
        match index {
            index::CHORUS_TYPE => {
                let flanger = value >= 0.5;
                self.chorus
                    .set_param(chorus::DELAY, if flanger { 0.005 } else { 0.012 });
                self.chorus
                    .set_param(chorus::FEEDBACK, if flanger { 0.6 } else { 0.0 });
            }
            index::CHORUS_RATE => self.chorus.set_param(chorus::RATE, value),
            index::CHORUS_DEPTH => self.chorus.set_param(chorus::DEPTH, value),
            index::CHORUS_MIX => self.chorus.set_param(chorus::MIX, value),
            index::DELAY_SYNC => self.delay.set_param(echo::SYNC, value),
            index::DELAY_TIME => self.delay.set_param(echo::TIME, value),
            index::DELAY_FEEDBACK => self.delay.set_param(echo::FEEDBACK, value),
            index::DELAY_MIX => self.delay.set_param(echo::MIX, value),
            _ => {}
        }
    }

    /// Start a note on the layers that the tone mode chooses.
    fn start_note(&mut self, key: u8, velocity: f32) {
        let layers: &[usize] = match self.tone_mode() {
            ToneMode::Single => &[0],
            ToneMode::Dual => &[0, 1],
            ToneMode::Split if f32::from(key) < self.values[index::SPLIT_KEY].round() => &[1],
            ToneMode::Split => &[0],
        };
        let layered = self.tone_mode() != ToneMode::Single;
        let Self {
            allocators,
            voices,
            effective,
            sample_rate,
            seed,
            ..
        } = self;
        for &layer in layers {
            let unison = allocators[layer].unison();
            allocators[layer].note_on(key, velocity, &mut |action| {
                let start = StartContext {
                    layer,
                    layered,
                    unison,
                    values: effective,
                    sample_rate: *sample_rate,
                };
                apply(voices, action, &start, seed);
            });
        }
    }

    /// End a note on both layers.
    fn stop_note(&mut self, key: u8) {
        let Self {
            allocators, voices, ..
        } = self;
        for (layer, allocator) in allocators.iter_mut().enumerate() {
            allocator.note_off(key, &mut |action| {
                if let VoiceAction::Release { voice } = action {
                    release_slot(voices, layer, voice);
                }
            });
        }
    }

    fn release_arp_note(&mut self) {
        if let Some(key) = self.arp_key.take() {
            self.stop_note(key);
        }
    }

    /// Change from the arpeggiator to the keys or back: the notes of both must not mix.
    fn switch_arp(&mut self) {
        self.release_arp_note();
        self.arp.restart();
        let keys = self.keys;
        for &(key, velocity) in keys.in_order() {
            if self.arp_on() {
                self.stop_note(key);
            } else {
                self.start_note(key, velocity);
            }
        }
    }

    fn arp_settings(&self) -> ArpSettings {
        let v = &self.values;
        ArpSettings {
            mode: ArpMode::from_step(v[index::ARP_MODE]),
            step_beats: arp::rate_beats(v[index::ARP_RATE]),
            octaves: v[index::ARP_OCTAVES].round() as usize + 1,
            swing: f64::from(v[index::ARP_SWING]) / 100.0,
            gate: f64::from(v[index::ARP_GATE]),
        }
    }

    /// Update the motion control for the next `frames` frames: record, or put the recording on top of the values.
    fn update_motion(&mut self, transport: &TransportInfo, frames: usize) {
        self.effective = self.values;
        let beats = if transport.playing {
            transport.beats
        } else {
            self.motion_clock
        };
        let sets = [
            (
                index::MOTION1_TARGET,
                index::MOTION1_MODE,
                index::MOTION1_LENGTH,
            ),
            (
                index::MOTION2_TARGET,
                index::MOTION2_MODE,
                index::MOTION2_LENGTH,
            ),
        ];
        for (set, (target, mode, length)) in sets.into_iter().enumerate() {
            let mode = MotionMode::from_step(self.values[mode]);
            let target = MOTION_TARGETS[(self.values[target].round() as usize).min(7)];
            let length = motion::loop_beats(self.values[length], transport.bar_beats());
            let spec = &PARAMS[target];
            let (min, range) = (spec.min as f32, (spec.max - spec.min) as f32);
            let data = &mut self.motion[set * motion::SET_LEN..(set + 1) * motion::SET_LEN];
            match mode {
                MotionMode::Record => {
                    let value = (self.values[target] - min) / range;
                    if self.motion_modes[set] != MotionMode::Record {
                        motion::start_recording(data, value);
                    }
                    motion::record(data, beats, length, value);
                    self.motion_changed = true;
                }
                MotionMode::Play => {
                    if let Some(value) = motion::play(data, beats, length) {
                        self.effective[target] = min + value * range;
                    }
                }
                MotionMode::Off => {}
            }
            self.motion_modes[set] = mode;
        }
        if !transport.playing {
            self.motion_clock +=
                frames as f64 * transport.tempo / 60.0 / f64::from(self.sample_rate);
        }
        let cutoff = self.effective[index::CUTOFF];
        if self.cutoff.target() != cutoff {
            let silent = self.silent();
            set_smoothed(&mut self.cutoff, cutoff, silent);
        }
    }

    /// Run the Mod kit for the active voices for the next `frames` frames:
    /// the modulated parameter values of each voice.
    fn update_kit(&mut self, transport: &TransportInfo, frames: usize) {
        let seconds = frames as f32 / self.sample_rate;
        let Self {
            kit,
            voices,
            voice_values,
            effective,
            expression,
            lfo_values,
            release_velocity,
            ..
        } = self;
        for (n, voice) in voices.iter_mut().enumerate() {
            if std::mem::take(&mut voice.kit_start) {
                kit.start(n);
            }
            if std::mem::take(&mut voice.kit_release) {
                kit.release(n);
            }
            if !voice.active || !kit.is_on() {
                continue;
            }
            kit.run(n, transport, seconds, |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), lfo_values[0]);
                set(Source::Lfo(1), lfo_values[1]);
                set(Source::Env(0), voice.amp_env.level());
                set(Source::Env(1), voice.filter_env.level());
                set(Source::Env(2), voice.pitch_env.level());
                set(Source::Velocity, voice.velocity);
                set(
                    Source::ReleaseVelocity,
                    release_velocity[usize::from(voice.key)],
                );
                set(Source::Key, (f32::from(voice.key) - 64.0) / 64.0);
                set(Source::ModWheel, expression.modulation);
                set(Source::PitchBend, expression.bend);
                set(Source::Aftertouch, expression.pressure);
                set(Source::NotePressure, expression.pressure);
                set(Source::Random, voice.random);
                set(Source::Voice, n as f32 / VOICES as f32);
            });
            kit.values(n, &PARAMS, effective, &mut voice_values[n]);
        }
    }

    /// Give the voice settings of the current control block.
    fn block_settings(&self) -> BlockSettings {
        let v = &self.effective;
        let pitch_target = v[index::PITCH_ENV_TARGET].round() as i32;
        BlockSettings {
            wave_a: Osc1Wave::from_step(v[index::OSC1_WAVE]),
            wave_b: Osc1Wave::from_step(v[index::B_OSC1_WAVE]),
            wave2: Osc2Wave::from_step(v[index::OSC2_WAVE]),
            supersaw: SupersawShape::new(v[index::OSC1_CTRL1], v[index::OSC1_CTRL2]),
            sync: v[index::OSC2_SYNC] >= 0.5,
            kind: FilterType::from_step(v[index::FILTER_TYPE]),
            steep: v[index::FILTER_SLOPE] >= 0.5,
            pitch1: pitch_target != 2,
            pitch2: pitch_target != 1,
            b_offset: v[index::B_TRANSPOSE].round() + v[index::B_DETUNE] / 100.0,
            b_gain: db_to_gain(v[index::B_LEVEL]),
            table_on: v[index::TABLE_MIX] > 0.0 || self.kit.modulates(index::TABLE_MIX),
            inserts_on: (0..INSERTS).any(|n| {
                InsertKind::from_step(v[index::insert(n, INSERT_TYPE)]) != InsertKind::Off
            }),
        }
    }

    /// Set the wavetable oscillator and the inserts of each active voice for
    /// the next `frames` frames.
    fn update_voice_parts(&mut self, block: &BlockSettings, frames: usize) {
        if !block.table_on && !block.inserts_on {
            return;
        }
        let kit_on = self.kit.is_on();
        let rate = self.sample_rate;
        let length = self.line_length;
        let Self {
            voices,
            voice_values,
            effective,
            insert_lines,
            ..
        } = self;
        for ((n, voice), lines) in voices
            .iter_mut()
            .enumerate()
            .zip(insert_lines.chunks_mut(INSERTS * length))
        {
            if !voice.active {
                continue;
            }
            let v = if kit_on {
                &voice_values[n]
            } else {
                &*effective
            };
            if block.table_on {
                let copies = v[index::TABLE_UNISON].round() as usize + 1;
                voice.table.unison =
                    Unison::new(copies, v[index::TABLE_DETUNE], v[index::TABLE_BLEND]);
                voice.table.set_targets(
                    v[index::TABLE_POSITION],
                    v[index::TABLE_MIX],
                    frames as u32,
                );
            }
            if block.inserts_on {
                let fresh = std::mem::take(&mut voice.inserts_fresh);
                let key = f32::from(voice.key) - 60.0;
                let parts = voice.insert_frames.iter_mut().zip(&mut voice.inserts);
                for (k, ((frame, side), line)) in parts.zip(lines.chunks_mut(length)).enumerate() {
                    let at = |offset: usize| v[index::insert(k, offset)];
                    let plain_hz = at(INSERT_FREQ);
                    let kind = InsertKind::from_step(at(INSERT_TYPE));
                    let values = InsertValues {
                        kind,
                        amount: at(INSERT_AMOUNT),
                        hz: plain_hz * (at(INSERT_KEY) * key / 12.0).exp2(),
                        plain_hz,
                        feedback: at(INSERT_FEEDBACK),
                        mix: at(INSERT_MIX),
                    };
                    *frame = InsertFrame::new(&values, rate);
                    if fresh {
                        *side = InsertSide::default();
                        if kind.uses_line() {
                            line.fill(0.0);
                        }
                    }
                }
            }
        }
    }

    /// Add the voices for the frames `frames` of a control block to `sums`,
    /// one entry for each frame of the block. `now` has the shared values of
    /// each frame of the block.
    ///
    /// The voice loop is outside the frame loop: a voice keeps its state in
    /// the registers and the cache for a slice of [`Self::slice_frames`]
    /// frames. The sum of each frame adds the voices in the same order as a
    /// frame loop, so the result is the same to the bit.
    fn render_voices(
        &mut self,
        block: &BlockSettings,
        now: &[FrameValues; CONTROL_FRAMES],
        frames: std::ops::Range<usize>,
        sums: &mut [(f32, f32); CONTROL_FRAMES],
    ) {
        let kit_on = self.kit.is_on();
        let kit_supersaw =
            self.kit.modulates(index::OSC1_CTRL1) || self.kit.modulates(index::OSC1_CTRL2);
        let length = self.line_length;
        let rate = self.sample_rate;
        let slice_frames = self.slice_frames;
        let Self {
            voices,
            effective,
            voice_values,
            expression,
            allocators,
            banks,
            insert_lines,
            ..
        } = self;
        let shared = VoiceShared {
            block,
            rate,
            kit_on,
            kit_supersaw,
            expression,
            table: Table::of(effective[index::TABLE], banks.banks[0].as_deref()),
            base_cutoff: effective[index::CUTOFF],
        };
        for first in frames.clone().step_by(slice_frames) {
            let slice = first..(first + slice_frames).min(frames.end);
            for ((n, voice), lines) in voices
                .iter_mut()
                .enumerate()
                .zip(insert_lines.chunks_mut(INSERTS * length))
            {
                if !voice.active {
                    continue;
                }
                // Without routes all voices use the values of the synth.
                let v = if kit_on {
                    &voice_values[n]
                } else {
                    &*effective
                };
                let mut fixed = VoiceFrame::new(voice, &shared, v);
                for frame in slice.clone() {
                    let (left, right) =
                        voice.next_frame(&shared, &mut fixed, v, &now[frame], frame, lines, length);
                    sums[frame].0 += left;
                    sums[frame].1 += right;
                    if voice.amp_env.is_idle() {
                        voice.active = false;
                        allocators[voice.layer].voice_ended(voice.slot);
                        break;
                    }
                }
            }
        }
    }
}

/// The values that all voices of one slice share.
struct VoiceShared<'a> {
    block: &'a BlockSettings,
    rate: f32,
    kit_on: bool,
    /// Tells if the Mod kit moves the supersaw controls.
    kit_supersaw: bool,
    expression: &'a Expression,
    table: Table<'a>,
    /// The base cutoff of the synth (without the Mod kit) in Hz.
    base_cutoff: f32,
}

/// The values of one voice that stay the same in one slice.
struct VoiceFrame {
    layer_b: bool,
    /// The pitch bend in semitones.
    bend: f32,
    /// The depth of the vibrato of LFO 2 in semitones.
    vibrato: f32,
    /// Half the depth of LFO 2 on the level.
    lfo2_amp: f32,
    /// The pitch of oscillator 2 over oscillator 1 in semitones.
    osc2_offset: f32,
    /// The pitch of the wavetable over oscillator 1 in semitones.
    table_offset: f32,
    cross_gain: f32,
    velocity_gain: f32,
    /// The time of one frame in seconds.
    frame_time: f32,
    /// The settings of oscillator 1. The LFO value changes in each frame.
    osc1: Osc1Settings,
}

impl VoiceFrame {
    /// Make the values of `voice` with the parameter values `v`.
    fn new(voice: &Voice, shared: &VoiceShared<'_>, v: &[f32; PARAM_COUNT]) -> Self {
        let layer_b = voice.layer == 1;
        let block = shared.block;
        let expression = shared.expression;
        Self {
            layer_b,
            bend: expression.bend * v[index::BEND_RANGE],
            vibrato: v[index::LFO2_PITCH] + expression.modulation * v[index::WHEEL_VIBRATO],
            lfo2_amp: v[index::LFO2_AMP] * 0.5,
            osc2_offset: v[index::OSC2_COARSE].round() + v[index::OSC2_FINE] / 100.0,
            table_offset: v[index::TABLE_COARSE].round() + v[index::TABLE_FINE] / 100.0,
            cross_gain: CROSS_GAIN * v[index::CROSS_MOD],
            velocity_gain: 1.0 - v[index::VELOCITY_AMP] * (1.0 - voice.velocity),
            frame_time: 1.0 / shared.rate,
            osc1: Osc1Settings::new(
                if layer_b { block.wave_b } else { block.wave_a },
                v[index::OSC1_CTRL1],
                v[index::OSC1_CTRL2],
                if shared.kit_supersaw {
                    voice.supersaw
                } else {
                    block.supersaw
                },
                shared.rate,
            ),
        }
    }
}

impl Voice {
    /// Give the left and right output of the voice for one frame. `frame`
    /// is the frame in the control block: each [`FILTER_FRAMES`] frame sets
    /// the filter and high-pass coefficients. `fixed` has the values of the slice.
    #[expect(
        clippy::too_many_arguments,
        reason = "the parts of the engine that a voice reads"
    )]
    fn next_frame(
        &mut self,
        shared: &VoiceShared<'_>,
        fixed: &mut VoiceFrame,
        v: &[f32; PARAM_COUNT],
        now: &FrameValues,
        frame: usize,
        lines: &mut [f32],
        length: usize,
    ) -> (f32, f32) {
        let VoiceShared {
            block,
            rate,
            kit_on,
            kit_supersaw,
            expression,
            ..
        } = *shared;
        let voice = self;
        let layer_b = fixed.layer_b;
        let vibrato = now.lfo2 * fixed.vibrato;
        let fade_time = v[index::LFO1_FADE];
        let balance = v[index::BALANCE];
        let lfo2_gain = 1.0 - fixed.lfo2_amp * (1.0 - now.lfo2);
        voice.age += fixed.frame_time;
        let fade = if fade_time > 0.0 {
            (voice.age / fade_time).min(1.0)
        } else {
            1.0
        };
        let pitch_env = voice.pitch_env.next_level() * v[index::PITCH_ENV_DEPTH];
        let filter_level = voice.filter_env.next_level();
        let amp_level = voice.amp_env.next_level();
        let note = voice.glide.next_note()
            + voice.detune
            + if layer_b { block.b_offset } else { 0.0 }
            + fixed.bend
            + vibrato
            + now.lfo1 * fade * v[index::LFO1_PITCH];
        let note1 = note + if block.pitch1 { pitch_env } else { 0.0 };
        let note2 = note + fixed.osc2_offset + if block.pitch2 { pitch_env } else { 0.0 };
        let base1 = voice.frequencies[0].of(note1) / rate;
        let increment2 = (voice.frequencies[1].of(note2) / rate).min(0.45);
        if frame.is_multiple_of(FILTER_FRAMES) || voice.control_due {
            voice.control_due = false;
            let mut octaves = filter_level * v[index::FILTER_ENV_AMOUNT]
                + v[index::KEY_TRACK] * (note - 60.0) / 12.0
                + v[index::VELOCITY_CUTOFF] * (voice.velocity - 1.0)
                + now.lfo1 * fade * v[index::LFO1_CUTOFF]
                + now.lfo2 * v[index::LFO2_CUTOFF]
                + expression.pressure
                + if layer_b { v[index::B_CUTOFF] } else { 0.0 };
            if kit_on {
                // The base cutoff has a ramp: the kit moves it in octaves.
                octaves += (v[index::CUTOFF] / shared.base_cutoff).log2();
            }
            if kit_supersaw {
                voice.supersaw = SupersawShape::new(v[index::OSC1_CTRL1], v[index::OSC1_CTRL2]);
                fixed.osc1.supersaw = voice.supersaw;
            }
            voice
                .filter
                .set(now.cutoff * octaves.exp2(), v[index::RESONANCE], rate);
            voice.osc1.set_high_pass(base1);
        }
        let out2 = voice.osc2.next_sample(block.wave2, increment2);
        let increment1 = (base1 * (1.0 + fixed.cross_gain * out2)).clamp(0.0, 0.45);
        let before = voice.osc1.phase();
        fixed.osc1.lfo = now.lfo1 * fade;
        let out1 = voice.osc1.next_sample(&fixed.osc1, increment1);
        let after = voice.osc1.phase();
        if block.sync && after < before && increment1 > 0.0 {
            // Oscillator 2 starts again where oscillator 1 started its new cycle.
            voice.osc2.sync(after / increment1 * increment2);
        }
        let mut mixed = (1.0 - balance) * out1 + balance * out2 + v[index::RING] * out1 * out2;
        if block.table_on {
            let note = note + fixed.table_offset + if block.pitch1 { pitch_env } else { 0.0 };
            let frequency = voice.frequencies[2].of(note);
            let wave = voice.table.next_sample(shared.table, frequency / rate);
            mixed += voice.table.mix.next_value() * (wave - mixed);
        }
        let mut filtered = voice.filter.process(mixed, block.kind.tap(), block.steep);
        if block.inserts_on {
            let parts = voice.inserts.iter_mut().zip(&voice.insert_frames);
            for ((side, insert), line) in parts.zip(lines.chunks_mut(length)) {
                if insert.is_on() {
                    filtered = side.process(filtered, line, insert);
                }
            }
        }
        let tremolo = 1.0 - v[index::LFO1_AMP] * fade * 0.5 * (1.0 - now.lfo1);
        let layer_gain = if layer_b { block.b_gain } else { 1.0 };
        let out = filtered * amp_level * fixed.velocity_gain * tremolo * lfo2_gain * layer_gain;
        (out * voice.pan.0, out * voice.pan.1)
    }
}

/// The voice settings of one control block.
struct BlockSettings {
    wave_a: Osc1Wave,
    wave_b: Osc1Wave,
    wave2: Osc2Wave,
    supersaw: SupersawShape,
    sync: bool,
    kind: FilterType,
    steep: bool,
    /// Tells if the pitch envelope moves oscillator 1.
    pitch1: bool,
    /// Tells if the pitch envelope moves oscillator 2.
    pitch2: bool,
    /// The pitch of layer B over layer A in semitones.
    b_offset: f32,
    b_gain: f32,
    /// Tells if the wavetable oscillator plays.
    table_on: bool,
    /// Tells if an insert has a type.
    inserts_on: bool,
}

/// The values of one frame that all voices share.
#[derive(Clone, Copy, Default)]
struct FrameValues {
    lfo1: f32,
    lfo2: f32,
    /// The base cutoff in Hz (the knob or the motion, with a ramp).
    cutoff: f32,
}

/// The settings for a voice start.
struct StartContext<'a> {
    layer: usize,
    /// Tells if the tone mode is dual or split: the layers use separate voices.
    layered: bool,
    unison: usize,
    values: &'a [f32; PARAMS.len()],
    sample_rate: f32,
}

/// Give the voice index of slot `slot` of a layer.
fn voice_index(layer: usize, slot: usize) -> usize {
    (if layer == 1 { LAYER_B_VOICE } else { 0 } + slot).min(VOICES - 1)
}

/// Start the release of the voice in slot `slot` of a layer.
fn release_slot(voices: &mut [Voice; VOICES], layer: usize, slot: usize) {
    let voice = &mut voices[voice_index(layer, slot)];
    voice.pitch_env.gate_off();
    voice.filter_env.gate_off();
    voice.amp_env.gate_off();
    voice.kit_release = true;
}

/// Do one voice action.
fn apply(voices: &mut [Voice; VOICES], action: VoiceAction, start: &StartContext, seed: &mut u32) {
    match action {
        VoiceAction::Start {
            voice: slot,
            key,
            velocity,
            retrigger,
            unison: position,
        } => {
            let values = start.values;
            let voice = &mut voices[voice_index(start.layer, slot)];
            // The unison voices spread from -1 to 1 in pitch and in the stereo field.
            let spread = if start.unison > 1 {
                2.0 * position as f32 / (start.unison - 1) as f32 - 1.0
            } else {
                0.0
            };
            voice.detune = spread * values[index::UNISON_DETUNE] / 100.0;
            let side = if !start.layered {
                0.0
            } else if start.layer == 1 {
                1.0
            } else {
                -1.0
            };
            let position = (0.5 * spread + side * values[index::LAYER_SPREAD]).clamp(-1.0, 1.0);
            let angle = (0.5 * position + 1.0) * FRAC_PI_4;
            voice.pan = (
                angle.cos() * std::f32::consts::SQRT_2,
                angle.sin() * std::f32::consts::SQRT_2,
            );
            if voice.active {
                voice
                    .glide
                    .set_target(f32::from(key), values[index::GLIDE], start.sample_rate);
            } else {
                voice.glide.jump(f32::from(key));
                voice.osc1.start();
                voice.osc2.start();
                voice.filter.reset();
                voice.table.start();
                voice.inserts_fresh = true;
            }
            voice.layer = start.layer;
            voice.slot = slot;
            voice.control_due = true;
            voice.velocity = velocity;
            voice.key = key;
            if retrigger || !voice.active {
                voice.pitch_env.gate_on();
                voice.filter_env.gate_on();
                voice.amp_env.gate_on();
                voice.age = 0.0;
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                voice.random = (*seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
                voice.kit_start = true;
                voice.kit_release = false;
            }
            voice.active = true;
        }
        VoiceAction::Release { voice } => release_slot(voices, start.layer, voice),
    }
}

impl SynthEngine for SupernovaEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        let changed = *slot != value;
        *slot = value;
        match index {
            index::VOLUME => {
                let silent = self.silent();
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::PITCH_ENV_ATTACK | index::PITCH_ENV_DECAY => self.update_envelopes(),
            index::FILTER_ATTACK..=index::AMP_RELEASE => self.update_envelopes(),
            index::VOICE_MODE | index::VOICES | index::UNISON | index::TONE_MODE if changed => {
                self.configure_voices();
            }
            index::ARP_MODE if changed => self.switch_arp(),
            index::CHORUS_TYPE..=index::DELAY_MIX => self.update_effect(index, value),
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let first = self.keys.is_empty();
        self.keys.press(key, velocity);
        if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.start_note(key, velocity);
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() {
            self.stop_note(key);
        }
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        let values = self.effective;
        self.voice_values.fill(values);
    }

    fn swap_waves(&mut self, banks: &mut WaveBanks) {
        std::mem::swap(&mut self.banks, banks);
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let rate = self.sample_rate;
        let mut start = 0;
        while start < left.len() {
            let end = (start + CONTROL_FRAMES).min(left.len());
            let block = transport.advanced(start as u32);
            self.update_motion(&block, end - start);
            self.update_kit(&block, end - start);
            self.delay.set_tempo(block.tempo);
            if self.is_idle() {
                self.render_idle(
                    &mut left[start..end],
                    &mut right[start..end],
                    start,
                    transport,
                );
                start = end;
                continue;
            }
            let v = self.effective;
            let settings = self.block_settings();
            self.update_voice_parts(&settings, end - start);
            let arp = self.arp_settings();
            let shape1 = LfoShape::from_step(v[index::LFO1_SHAPE]);
            let sync1 = lfo::sync_beats(v[index::LFO1_SYNC]);
            let sync2 = lfo::sync_beats(v[index::LFO2_SYNC]);
            let chorus_on = v[index::CHORUS_MIX] > 0.0;
            let delay_on = v[index::DELAY_MIX] > 0.0;
            let frames = end - start;
            let mut now = [FrameValues::default(); CONTROL_FRAMES];
            let mut gains = [0.0; CONTROL_FRAMES];
            let mut sums = [(0.0, 0.0); CONTROL_FRAMES];
            // The voices render the slices between the notes of the arpeggiator.
            let mut first = 0;
            for frame in 0..frames {
                let time = transport.advanced((start + frame) as u32);
                if arp.mode != ArpMode::Off {
                    let beats = time.playing.then_some(time.beats);
                    let clock = time.tempo / 60.0 / f64::from(rate);
                    if let Some(event) = self.arp.next_event(&self.keys, &arp, beats, clock) {
                        self.render_voices(&settings, &now, first..frame, &mut sums);
                        first = frame;
                        match event {
                            ArpEvent::Play(key, velocity) => {
                                self.release_arp_note();
                                self.start_note(key, velocity);
                                self.arp_key = Some(key);
                            }
                            ArpEvent::Release => self.release_arp_note(),
                        }
                    }
                }
                now[frame] = FrameValues {
                    lfo1: self
                        .lfo1
                        .next_value(shape1, v[index::LFO1_RATE], sync1, &time, rate),
                    lfo2: self.lfo2.next_value(
                        LfoShape::Sine,
                        v[index::LFO2_RATE],
                        sync2,
                        &time,
                        rate,
                    ),
                    cutoff: self.cutoff.next_value(),
                };
                self.lfo_values = [now[frame].lfo1, now[frame].lfo2];
                gains[frame] = self.volume.next_value();
            }
            self.render_voices(&settings, &now, first..frames, &mut sums);
            for (frame, ((sum_l, sum_r), gain)) in
                sums.into_iter().zip(gains).take(frames).enumerate()
            {
                let mut out = (sum_l * gain, sum_r * gain);
                if chorus_on {
                    out = self.chorus.process(out.0, out.1);
                }
                if delay_on {
                    out = self.delay.process(out.0, out.1);
                }
                left[start + frame] = out.0;
                right[start + frame] = out.1;
            }
            start = end;
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.pitch_env.kill();
            voice.filter_env.kill();
            voice.amp_env.kill();
            voice.filter.reset();
            voice.active = false;
        }
        for allocator in &mut self.allocators {
            allocator.clear();
        }
        self.keys.clear();
        self.arp.restart();
        self.arp_key = None;
        self.chorus.reset();
        self.delay.reset();
    }

    fn extra_state(&self) -> &[f32] {
        &self.motion
    }

    fn load_extra_state(&mut self, values: &[f32]) {
        for (slot, value) in self.motion.iter_mut().zip(values) {
            *slot = *value;
        }
    }

    fn take_extra_state_change(&mut self) -> bool {
        std::mem::take(&mut self.motion_changed)
    }
}

#[cfg(test)]
mod tests;

//! The parameters of Supernova: their indices, their list and the targets of the motion control
//! and of the Mod kit.

use sounder_dsp::effects::echo;
use sounder_dsp::lfo::{self, LfoShape};
use sounder_dsp::synth2::insert::INSERT_TYPES;
use sounder_dsp::synth2::{INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_MIX, UNISON_STEPS};
use sounder_synths::VoiceMode;
use sounder_synths::arp::{self, ArpMode};
use sounder_synths::params::ParamSpec;

use crate::filter::FilterType;
use crate::motion::{self, MotionMode};
use crate::osc::{Osc1Wave, Osc2Wave};
use crate::table::TABLE_NAMES;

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
/// table mix move each sample (see [`crate::table`]).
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
    ParamSpec::new(5, "Osc 2 coarse", -24.0, 24.0, 0.0, "st").kept(),
    ParamSpec::new(6, "Osc 2 fine", -50.0, 50.0, 0.0, "ct").kept(),
    ParamSpec::stepped(7, "Osc 2 sync", &["Off", "On"], 0),
    ParamSpec::new(8, "Ring mod", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(9, "Cross mod", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(10, "Balance", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(11, "Pitch env depth", -24.0, 24.0, 0.0, "st").kept(),
    ParamSpec::stepped(12, "Pitch env target", &PITCH_TARGETS, 0),
    ParamSpec::new(13, "Pitch env attack", 0.001, 5.0, 0.001, "s").gentle(),
    ParamSpec::new(14, "Pitch env decay", 0.001, 5.0, 0.2, "s").gentle(),
    ParamSpec::stepped(15, "Filter type", &FilterType::NAMES, 0),
    ParamSpec::stepped(16, "Filter slope", &["12 dB", "24 dB"], 1),
    ParamSpec::new(17, "Cutoff", 20.0, 20_000.0, 3_000.0, "Hz").gentle(),
    ParamSpec::new(18, "Resonance", 0.0, 1.0, 0.2, "%").gentle(),
    ParamSpec::new(19, "Key track", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(20, "Filter env", -6.0, 6.0, 2.0, "oct").gentle(),
    ParamSpec::new(21, "Filter attack", 0.001, 5.0, 0.005, "s").gentle(),
    ParamSpec::new(22, "Filter decay", 0.001, 5.0, 0.4, "s").gentle(),
    ParamSpec::new(23, "Filter sustain", 0.0, 1.0, 0.3, "%").gentle(),
    ParamSpec::new(24, "Filter release", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(25, "Amp attack", 0.001, 5.0, 0.005, "s").gentle(),
    ParamSpec::new(26, "Amp decay", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(27, "Amp sustain", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(28, "Amp release", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(29, "Velocity to amp", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(30, "Velocity to cutoff", 0.0, 4.0, 0.5, "oct").gentle(),
    ParamSpec::stepped(31, "LFO 1 shape", &LfoShape::NAMES, 1),
    ParamSpec::new(32, "LFO 1 rate", 0.05, 30.0, 3.0, "Hz"),
    ParamSpec::stepped(33, "LFO 1 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(34, "LFO 1 fade", 0.0, 5.0, 0.0, "s").gentle(),
    ParamSpec::new(35, "LFO 1 to pitch", 0.0, 12.0, 0.0, "st").kept(),
    ParamSpec::new(36, "LFO 1 to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(37, "LFO 1 to amp", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(38, "LFO 2 rate", 0.05, 30.0, 5.5, "Hz"),
    ParamSpec::stepped(39, "LFO 2 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(40, "LFO 2 to pitch", 0.0, 2.0, 0.0, "st").kept(),
    ParamSpec::new(41, "Wheel to vibrato", 0.0, 2.0, 0.3, "st").kept(),
    ParamSpec::new(42, "LFO 2 to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(43, "LFO 2 to amp", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(44, "Voice mode", &VoiceMode::NAMES, 0),
    ParamSpec::stepped(45, "Voices", &["4", "8", "12", "16"], 3),
    ParamSpec::stepped(46, "Unison", &["1", "2", "3", "4"], 0),
    ParamSpec::new(47, "Unison detune", 0.0, 50.0, 12.0, "ct").kept(),
    ParamSpec::new(48, "Glide", 0.0, 2.0, 0.0, "s").gentle(),
    ParamSpec::new(49, "Bend range", 0.0, 12.0, 2.0, "st").kept(),
    ParamSpec::stepped(50, "Tone mode", &TONE_MODES, 0),
    ParamSpec::new(51, "Split key", 24.0, 96.0, 60.0, "").kept(),
    ParamSpec::new(52, "B transpose", -24.0, 24.0, 0.0, "st").kept(),
    ParamSpec::new(53, "B detune", -50.0, 50.0, 7.0, "ct").kept(),
    ParamSpec::stepped(54, "B osc 1 wave", &Osc1Wave::NAMES, 0),
    ParamSpec::new(55, "B cutoff", -4.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(56, "B level", -24.0, 6.0, 0.0, "dB").gentle(),
    ParamSpec::new(57, "Layer spread", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(58, "Arp mode", &ArpMode::NAMES, 0),
    ParamSpec::stepped(59, "Arp rate", &arp::RATE_NAMES, 3),
    ParamSpec::stepped(60, "Arp octaves", &["1", "2", "3", "4"], 0),
    ParamSpec::new(61, "Arp swing", 50.0, 75.0, 50.0, "%").kept(),
    ParamSpec::new(62, "Arp gate", 0.1, 1.0, 0.5, "%").gentle(),
    ParamSpec::stepped(63, "Motion 1 target", &MOTION_TARGET_NAMES, 0),
    ParamSpec::stepped(64, "Motion 1 mode", &MotionMode::NAMES, 0),
    ParamSpec::stepped(65, "Motion 1 length", &motion::LENGTH_NAMES, 1),
    ParamSpec::stepped(66, "Motion 2 target", &MOTION_TARGET_NAMES, 1),
    ParamSpec::stepped(67, "Motion 2 mode", &MotionMode::NAMES, 0),
    ParamSpec::stepped(68, "Motion 2 length", &motion::LENGTH_NAMES, 1),
    ParamSpec::stepped(69, "Chorus type", &["Chorus", "Flanger"], 0),
    ParamSpec::new(70, "Chorus rate", 0.05, 8.0, 0.6, "Hz"),
    ParamSpec::new(71, "Chorus depth", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(72, "Chorus mix", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(73, "Delay sync", echo::SYNC_STEPS, 3),
    ParamSpec::new(74, "Delay time", 0.001, 2.0, 0.3, "s"),
    ParamSpec::new(75, "Delay feedback", 0.0, 0.95, 0.35, "%").gentle(),
    ParamSpec::new(76, "Delay mix", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(77, "Volume", -48.0, 6.0, -12.0, "dB").kept(),
    ParamSpec::new(78, "Table mix", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(79, "Table", &TABLE_NAMES, 0),
    ParamSpec::new(80, "Table position", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(81, "Table coarse", -24.0, 24.0, 0.0, "st").kept(),
    ParamSpec::new(82, "Table fine", -50.0, 50.0, 0.0, "ct").kept(),
    ParamSpec::stepped(83, "Table unison", UNISON_STEPS, 0),
    ParamSpec::new(84, "Table detune", 0.0, 100.0, 20.0, "ct").kept(),
    ParamSpec::new(85, "Table blend", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(86, "Insert 1 type", &INSERT_TYPES, 0),
    ParamSpec::new(87, "Insert 1 amount", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(88, "Insert 1 freq", 20.0, 20_000.0, 261.63, "Hz").gentle(),
    ParamSpec::new(89, "Insert 1 key track", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(90, "Insert 1 feedback", -1.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(91, "Insert 1 mix", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::stepped(92, "Insert 2 type", &INSERT_TYPES, 0),
    ParamSpec::new(93, "Insert 2 amount", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(94, "Insert 2 freq", 20.0, 20_000.0, 261.63, "Hz").gentle(),
    ParamSpec::new(95, "Insert 2 key track", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(96, "Insert 2 feedback", -1.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(97, "Insert 2 mix", 0.0, 1.0, 1.0, "%").gentle(),
];

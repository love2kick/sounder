//! The parameters of Mono: their indices, their list and the targets of the Mod kit.

use sounder_dsp::filter::FILTER_TYPES;
use sounder_dsp::lfo::{self, LfoShape};
use sounder_synths::params::ParamSpec;

use crate::arp::{self, ArpMode, Priority};
use crate::filter::FilterMode;

/// The number of parameters.
pub const PARAM_COUNT: usize = 66;

/// The number of the first LFO of the Mod kit (LFO 3): LFO 1 and 2 are the
/// LFOs of the synth.
pub const FIRST_KIT_LFO: usize = 2;

/// The number of the first envelope of the Mod kit (Env 3): Env 1 and 2 are
/// the amp and filter envelopes of the synth.
pub const FIRST_KIT_ENVELOPE: usize = 2;

/// The names of the envelopes of the synth for the Mod kit, from Env 1.
pub const ENVELOPE_NAMES: [&str; 2] = ["Amp env", "Filter env"];

/// The parameters that the routes of the Mod kit can modulate.
pub const MOD_TARGETS: [usize; 25] = [
    index::SAW,
    index::ULTRA,
    index::PULSE,
    index::WIDTH,
    index::TRIANGLE,
    index::METAL,
    index::SUB,
    index::NOISE,
    index::CUTOFF,
    index::RESONANCE,
    index::DRIVE,
    index::BRUTE,
    index::KEY_TRACK,
    index::ENV_AMOUNT,
    index::LFO1_PITCH,
    index::LFO1_WIDTH,
    index::LFO1_METAL,
    index::LFO1_CUTOFF,
    index::LFO1_AMP,
    index::VIBRATO,
    index::FILTER2_CUTOFF,
    index::FILTER2_RESONANCE,
    index::FILTER2_MORPH,
    index::FILTER_BALANCE,
    index::SEQ_ACCENT,
];

/// The parameter indices of Mono, in the order of [`PARAMS`]. The parameter ID is the index + 1.
pub mod index {
    /// The saw level.
    pub const SAW: usize = 0;
    /// The ultrasaw amount.
    pub const ULTRA: usize = 1;
    /// The ultrasaw rate in Hz.
    pub const ULTRA_RATE: usize = 2;
    /// The pulse level.
    pub const PULSE: usize = 3;
    /// The pulse width (0.5 is a square).
    pub const WIDTH: usize = 4;
    /// The triangle level.
    pub const TRIANGLE: usize = 5;
    /// The metalizer amount.
    pub const METAL: usize = 6;
    /// The sub oscillator level.
    pub const SUB: usize = 7;
    /// The sub oscillator octave.
    pub const SUB_OCTAVE: usize = 8;
    /// The sub oscillator wave.
    pub const SUB_WAVE: usize = 9;
    /// The noise level.
    pub const NOISE: usize = 10;
    /// The filter mode.
    pub const FILTER_MODE: usize = 11;
    /// The filter cutoff in Hz.
    pub const CUTOFF: usize = 12;
    /// The filter resonance.
    pub const RESONANCE: usize = 13;
    /// The drive at the filter input.
    pub const DRIVE: usize = 14;
    /// The brute factor: the feedback of the filter output into its input.
    pub const BRUTE: usize = 15;
    /// The key tracking of the cutoff (1 = the cutoff follows the pitch).
    pub const KEY_TRACK: usize = 16;
    /// The filter envelope amount on the cutoff in octaves.
    pub const ENV_AMOUNT: usize = 17;
    /// The velocity amount on the cutoff in octaves.
    pub const VELOCITY_CUTOFF: usize = 18;
    /// The filter envelope attack in seconds.
    pub const FILTER_ATTACK: usize = 19;
    /// The filter envelope decay in seconds.
    pub const FILTER_DECAY: usize = 20;
    /// The filter envelope sustain level.
    pub const FILTER_SUSTAIN: usize = 21;
    /// The filter envelope release in seconds.
    pub const FILTER_RELEASE: usize = 22;
    /// The amplifier envelope attack in seconds.
    pub const AMP_ATTACK: usize = 23;
    /// The amplifier envelope decay in seconds.
    pub const AMP_DECAY: usize = 24;
    /// The amplifier envelope sustain level.
    pub const AMP_SUSTAIN: usize = 25;
    /// The amplifier envelope release in seconds.
    pub const AMP_RELEASE: usize = 26;
    /// The velocity amount on the level.
    pub const VELOCITY_AMP: usize = 27;
    /// The shape of LFO 1.
    pub const LFO1_SHAPE: usize = 28;
    /// The free rate of LFO 1 in Hz.
    pub const LFO1_RATE: usize = 29;
    /// The sync step of LFO 1 (0 = free rate).
    pub const LFO1_SYNC: usize = 30;
    /// The LFO 1 amount on the pitch in semitones.
    pub const LFO1_PITCH: usize = 31;
    /// The LFO 1 amount on the pulse width.
    pub const LFO1_WIDTH: usize = 32;
    /// The LFO 1 amount on the metalizer.
    pub const LFO1_METAL: usize = 33;
    /// The LFO 1 amount on the cutoff in octaves.
    pub const LFO1_CUTOFF: usize = 34;
    /// The LFO 1 amount on the level.
    pub const LFO1_AMP: usize = 35;
    /// The shape of LFO 2 (vibrato).
    pub const LFO2_SHAPE: usize = 36;
    /// The free rate of LFO 2 in Hz.
    pub const LFO2_RATE: usize = 37;
    /// The sync step of LFO 2 (0 = free rate).
    pub const LFO2_SYNC: usize = 38;
    /// The vibrato depth in semitones.
    pub const VIBRATO: usize = 39;
    /// The added vibrato depth at full mod wheel, in semitones.
    pub const WHEEL_VIBRATO: usize = 40;
    /// The filter envelope amount on the pulse width.
    pub const ENV_WIDTH: usize = 41;
    /// The filter envelope amount on the metalizer.
    pub const ENV_METAL: usize = 42;
    /// The note priority.
    pub const PRIORITY: usize = 43;
    /// Legato: a note that comes while another note is held does not start the envelopes again.
    pub const LEGATO: usize = 44;
    /// The glide time in seconds.
    pub const GLIDE: usize = 45;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 46;
    /// The arpeggiator mode.
    pub const ARP_MODE: usize = 47;
    /// The arpeggiator rate.
    pub const ARP_RATE: usize = 48;
    /// The arpeggiator octaves.
    pub const ARP_OCTAVES: usize = 49;
    /// The arpeggiator swing in percent.
    pub const ARP_SWING: usize = 50;
    /// The arpeggiator note length as a part of a step.
    pub const ARP_GATE: usize = 51;
    /// The channel pressure (aftertouch) amount on the cutoff in octaves.
    pub const PRESSURE_CUTOFF: usize = 52;
    /// The output level in dB.
    pub const VOLUME: usize = 53;
    /// The note sequencer: off or on (phase 110).
    pub const SEQUENCER: usize = 54;
    /// Hold: the sequencer plays while the transport plays, also without keys.
    pub const SEQ_HOLD: usize = 55;
    /// The accent amount of the sequencer: more filter envelope and level.
    pub const SEQ_ACCENT: usize = 56;
    /// The glide time of a slide of the sequencer in seconds.
    pub const SEQ_SLIDE: usize = 57;
    /// The type of filter 2: off, then the filter types of the synths.
    pub const FILTER2_TYPE: usize = 58;
    /// Serial (filter 1 into filter 2) or parallel.
    pub const FILTER_ROUTING: usize = 59;
    /// The cutoff of filter 2 in Hz.
    pub const FILTER2_CUTOFF: usize = 60;
    /// The resonance of filter 2.
    pub const FILTER2_RESONANCE: usize = 61;
    /// The morph of filter 2 (the SVF morph, the comb damping, the vowel).
    pub const FILTER2_MORPH: usize = 62;
    /// The filter envelope amount on filter 2 in octaves.
    pub const FILTER2_ENV: usize = 63;
    /// The key tracking of filter 2.
    pub const FILTER2_KEY_TRACK: usize = 64;
    /// The parallel mix: 0 is filter 1, 1 is filter 2.
    pub const FILTER_BALANCE: usize = 65;
}

/// The steps of filter 2: "Off", then the filter types of the synths.
pub const FILTER2_TYPES: [&str; 18] = {
    let mut names = ["Off"; 18];
    let mut i = 0;
    while i < FILTER_TYPES.len() {
        names[i + 1] = FILTER_TYPES[i];
        i += 1;
    }
    names
};

/// The parameters of Mono. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; PARAM_COUNT] = [
    ParamSpec::new(1, "Saw", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(2, "Ultrasaw", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(3, "Ultrasaw rate", 0.05, 10.0, 0.8, "Hz"),
    ParamSpec::new(4, "Pulse", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(5, "Pulse width", 0.05, 0.95, 0.5, "%").gentle(),
    ParamSpec::new(6, "Triangle", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(7, "Metalizer", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(8, "Sub", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(9, "Sub octave", &["-1 oct", "-2 oct"], 0),
    ParamSpec::stepped(10, "Sub wave", &["Square", "Sine"], 0),
    ParamSpec::new(11, "Noise", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(12, "Filter mode", &FilterMode::NAMES, 0),
    ParamSpec::new(13, "Cutoff", 20.0, 20_000.0, 2_000.0, "Hz").gentle(),
    ParamSpec::new(14, "Resonance", 0.0, 1.0, 0.2, "%").gentle(),
    ParamSpec::new(15, "Drive", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(16, "Brute factor", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(17, "Key track", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(18, "Env amount", -6.0, 6.0, 2.0, "oct").gentle(),
    ParamSpec::new(19, "Velocity to cutoff", 0.0, 4.0, 0.5, "oct").gentle(),
    ParamSpec::new(20, "Filter attack", 0.001, 5.0, 0.005, "s").gentle(),
    ParamSpec::new(21, "Filter decay", 0.001, 5.0, 0.4, "s").gentle(),
    ParamSpec::new(22, "Filter sustain", 0.0, 1.0, 0.3, "%").gentle(),
    ParamSpec::new(23, "Filter release", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(24, "Amp attack", 0.001, 5.0, 0.003, "s").gentle(),
    ParamSpec::new(25, "Amp decay", 0.001, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(26, "Amp sustain", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(27, "Amp release", 0.001, 5.0, 0.2, "s").gentle(),
    ParamSpec::new(28, "Velocity to amp", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::stepped(29, "LFO 1 shape", &LfoShape::NAMES, 1),
    ParamSpec::new(30, "LFO 1 rate", 0.05, 30.0, 2.0, "Hz"),
    ParamSpec::stepped(31, "LFO 1 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(32, "LFO 1 to pitch", 0.0, 12.0, 0.0, "st").kept(),
    ParamSpec::new(33, "LFO 1 to width", 0.0, 0.45, 0.0, "%"),
    ParamSpec::new(34, "LFO 1 to metal", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(35, "LFO 1 to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(36, "LFO 1 to amp", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(37, "LFO 2 shape", &LfoShape::NAMES, 0),
    ParamSpec::new(38, "LFO 2 rate", 0.05, 30.0, 5.5, "Hz"),
    ParamSpec::stepped(39, "LFO 2 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(40, "Vibrato", 0.0, 2.0, 0.0, "st").kept(),
    ParamSpec::new(41, "Wheel to vibrato", 0.0, 2.0, 0.5, "st").kept(),
    ParamSpec::new(42, "Env to width", 0.0, 0.45, 0.0, "%").gentle(),
    ParamSpec::new(43, "Env to metal", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(44, "Note priority", &Priority::NAMES, 0),
    ParamSpec::stepped(45, "Legato", &["Off", "On"], 0),
    ParamSpec::new(46, "Glide", 0.0, 2.0, 0.0, "s").gentle(),
    ParamSpec::new(47, "Bend range", 0.0, 12.0, 2.0, "st").kept(),
    ParamSpec::stepped(48, "Arp mode", &ArpMode::NAMES, 0),
    ParamSpec::stepped(49, "Arp rate", &arp::RATE_NAMES, 3),
    ParamSpec::stepped(50, "Arp octaves", &["1", "2", "3", "4"], 0),
    ParamSpec::new(51, "Arp swing", 50.0, 75.0, 50.0, "%").kept(),
    ParamSpec::new(52, "Arp gate", 0.1, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(53, "Pressure to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(54, "Volume", -48.0, 6.0, -12.0, "dB").kept(),
    ParamSpec::stepped(55, "Sequencer", &["Off", "On"], 0),
    ParamSpec::stepped(56, "Seq hold", &["Off", "On"], 0),
    ParamSpec::new(57, "Seq accent", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(58, "Seq slide", 0.0, 1.0, 0.06, "s"),
    ParamSpec::stepped(59, "Filter 2 type", &FILTER2_TYPES, 0),
    ParamSpec::stepped(60, "Filter routing", &["Serial", "Parallel"], 0),
    ParamSpec::new(61, "Filter 2 cutoff", 20.0, 20_000.0, 1_000.0, "Hz").gentle(),
    ParamSpec::new(62, "Filter 2 resonance", 0.0, 1.0, 0.2, "%").gentle(),
    ParamSpec::new(63, "Filter 2 morph", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(64, "Filter 2 env", -6.0, 6.0, 0.0, "oct").gentle(),
    ParamSpec::new(65, "Filter 2 key track", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(66, "Filter balance", 0.0, 1.0, 0.5, "%").gentle(),
];

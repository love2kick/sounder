//! Mono: a monophonic synth plugin of the analog type.
//!
//! The reference for the sound and the controls is a small monophonic analog
//! synth with one oscillator (see `dev_plan.md`, phase 19). Mono has:
//!
//! - An oscillator mixer: saw with "ultrasaw", pulse with PWM, triangle with
//!   the "metalizer" wave folder, sub oscillator, noise ([`osc`]).
//! - A 12 dB/octave multimode filter with self-oscillation and drive ([`filter`]).
//! - "Brute factor": the filter output goes back into the filter input.
//! - Two ADSR envelopes (filter and amplifier), two LFOs (one for vibrato).
//! - One voice with a note priority, legato and glide, and an arpeggiator
//!   with tempo sync, octaves and swing ([`arp`], shared with the other synths).
//!
//! The drive, the brute factor and the filter run at twice the sample rate.
//!
//! The Mod kit ([`sounder_synths::kit`]) adds routes from LFO 1 and 2, the
//! amp and filter envelopes, LFOs 3 to 8, envelopes 3 to 6, the lanes and
//! the controllers to the parameters of [`MOD_TARGETS`]. The routes are in
//! the plugin state.
//!
//! Phase 110 adds a note sequencer ([`sequencer`]: a kit lane in the note
//! mode plays the voice) and a second filter with all filter types of the
//! synths ([`sounder_dsp::filter::kind`]), in series or parallel. Both are
//! off in older states: the old sound stays.

pub mod filter;
mod kit_presets;
pub mod sequencer;

pub use sounder_synths::arp;
pub mod osc;

use sounder_dsp::approx;
use sounder_dsp::filter::{FILTER_TYPES, FilterKind, FilterUnit};
use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_dsp::silence;
use sounder_dsp::{Adsr, Oversampler2x, SmoothedValue, TransportInfo};
use sounder_modkit::{Kit, Source, SourceValues};
use sounder_synths::kit::KitVoices;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{
    Expression, Glide, SynthDef, SynthEngine, db_to_gain, note_frequency, set_smoothed,
};

use crate::arp::{ArpEvent, ArpMode, ArpSettings, Arpeggiator, HeldKeys, Priority};
use crate::filter::{FilterMode, MonoFilter};
use crate::osc::{OscSettings, Oscillator};
use crate::sequencer::{SeqEvent, Sequencer, note_lane};

/// The plugin ID.
pub const ID: &str = "org.sounder.mono";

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

/// The frames of one control block of the Mod kit.
const KIT_FRAMES: u32 = 16;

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
    ParamSpec::new(1, "Saw", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(2, "Ultrasaw", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(3, "Ultrasaw rate", 0.05, 10.0, 0.8, "Hz"),
    ParamSpec::new(4, "Pulse", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(5, "Pulse width", 0.05, 0.95, 0.5, "%"),
    ParamSpec::new(6, "Triangle", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(7, "Metalizer", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(8, "Sub", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(9, "Sub octave", &["-1 oct", "-2 oct"], 0),
    ParamSpec::stepped(10, "Sub wave", &["Square", "Sine"], 0),
    ParamSpec::new(11, "Noise", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(12, "Filter mode", &FilterMode::NAMES, 0),
    ParamSpec::new(13, "Cutoff", 20.0, 20_000.0, 2_000.0, "Hz"),
    ParamSpec::new(14, "Resonance", 0.0, 1.0, 0.2, "%"),
    ParamSpec::new(15, "Drive", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(16, "Brute factor", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(17, "Key track", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(18, "Env amount", -6.0, 6.0, 2.0, "oct"),
    ParamSpec::new(19, "Velocity to cutoff", 0.0, 4.0, 0.5, "oct"),
    ParamSpec::new(20, "Filter attack", 0.001, 5.0, 0.005, "s"),
    ParamSpec::new(21, "Filter decay", 0.001, 5.0, 0.4, "s"),
    ParamSpec::new(22, "Filter sustain", 0.0, 1.0, 0.3, "%"),
    ParamSpec::new(23, "Filter release", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(24, "Amp attack", 0.001, 5.0, 0.003, "s"),
    ParamSpec::new(25, "Amp decay", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(26, "Amp sustain", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(27, "Amp release", 0.001, 5.0, 0.2, "s"),
    ParamSpec::new(28, "Velocity to amp", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(29, "LFO 1 shape", &LfoShape::NAMES, 1),
    ParamSpec::new(30, "LFO 1 rate", 0.05, 30.0, 2.0, "Hz"),
    ParamSpec::stepped(31, "LFO 1 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(32, "LFO 1 to pitch", 0.0, 12.0, 0.0, "st"),
    ParamSpec::new(33, "LFO 1 to width", 0.0, 0.45, 0.0, "%"),
    ParamSpec::new(34, "LFO 1 to metal", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(35, "LFO 1 to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(36, "LFO 1 to amp", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(37, "LFO 2 shape", &LfoShape::NAMES, 0),
    ParamSpec::new(38, "LFO 2 rate", 0.05, 30.0, 5.5, "Hz"),
    ParamSpec::stepped(39, "LFO 2 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(40, "Vibrato", 0.0, 2.0, 0.0, "st"),
    ParamSpec::new(41, "Wheel to vibrato", 0.0, 2.0, 0.5, "st"),
    ParamSpec::new(42, "Env to width", 0.0, 0.45, 0.0, "%"),
    ParamSpec::new(43, "Env to metal", 0.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(44, "Note priority", &Priority::NAMES, 0),
    ParamSpec::stepped(45, "Legato", &["Off", "On"], 0),
    ParamSpec::new(46, "Glide", 0.0, 2.0, 0.0, "s"),
    ParamSpec::new(47, "Bend range", 0.0, 12.0, 2.0, "st"),
    ParamSpec::stepped(48, "Arp mode", &ArpMode::NAMES, 0),
    ParamSpec::stepped(49, "Arp rate", &arp::RATE_NAMES, 3),
    ParamSpec::stepped(50, "Arp octaves", &["1", "2", "3", "4"], 0),
    ParamSpec::new(51, "Arp swing", 50.0, 75.0, 50.0, "%"),
    ParamSpec::new(52, "Arp gate", 0.1, 1.0, 0.5, "%"),
    ParamSpec::new(53, "Pressure to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(54, "Volume", -48.0, 6.0, -12.0, "dB"),
    ParamSpec::stepped(55, "Sequencer", &["Off", "On"], 0),
    ParamSpec::stepped(56, "Seq hold", &["Off", "On"], 0),
    ParamSpec::new(57, "Seq accent", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(58, "Seq slide", 0.0, 1.0, 0.06, "s"),
    ParamSpec::stepped(59, "Filter 2 type", &FILTER2_TYPES, 0),
    ParamSpec::stepped(60, "Filter routing", &["Serial", "Parallel"], 0),
    ParamSpec::new(61, "Filter 2 cutoff", 20.0, 20_000.0, 1_000.0, "Hz"),
    ParamSpec::new(62, "Filter 2 resonance", 0.0, 1.0, 0.2, "%"),
    ParamSpec::new(63, "Filter 2 morph", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(64, "Filter 2 env", -6.0, 6.0, 0.0, "oct"),
    ParamSpec::new(65, "Filter 2 key track", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(66, "Filter balance", 0.0, 1.0, 0.5, "%"),
];

/// Give a preset change for the parameter at `index`: (ID, value).
pub(crate) const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

use index as i;

/// The factory presets: a name and the values that differ from the defaults (ID, value).
pub const PRESETS: [(&str, &[(u32, f64)]); 24] = [
    ("Init", &[]),
    (
        "Brute Bass",
        &[
            p(i::SUB, 0.8),
            p(i::CUTOFF, 250.0),
            p(i::RESONANCE, 0.35),
            p(i::ENV_AMOUNT, 3.0),
            p(i::FILTER_DECAY, 0.25),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::BRUTE, 0.4),
            p(i::DRIVE, 0.3),
            p(i::AMP_DECAY, 0.4),
            p(i::AMP_SUSTAIN, 0.6),
            p(i::AMP_RELEASE, 0.08),
        ],
    ),
    (
        "Squelch Line",
        &[
            p(i::SAW, 0.0),
            p(i::PULSE, 1.0),
            p(i::CUTOFF, 300.0),
            p(i::RESONANCE, 0.85),
            p(i::ENV_AMOUNT, 4.0),
            p(i::FILTER_DECAY, 0.2),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::DRIVE, 0.4),
            p(i::LEGATO, 1.0),
            p(i::GLIDE, 0.06),
        ],
    ),
    (
        "Ultra Lead",
        &[
            p(i::ULTRA, 0.8),
            p(i::ULTRA_RATE, 0.7),
            p(i::CUTOFF, 3_000.0),
            p(i::RESONANCE, 0.3),
            p(i::GLIDE, 0.05),
            p(i::AMP_RELEASE, 0.3),
        ],
    ),
    (
        "Metal Pluck",
        &[
            p(i::SAW, 0.0),
            p(i::TRIANGLE, 1.0),
            p(i::METAL, 0.7),
            p(i::ENV_METAL, 0.3),
            p(i::CUTOFF, 5_000.0),
            p(i::RESONANCE, 0.1),
            p(i::FILTER_DECAY, 0.3),
            p(i::FILTER_SUSTAIN, 0.1),
            p(i::AMP_DECAY, 0.5),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 0.4),
        ],
    ),
    (
        "Fold Bass",
        &[
            p(i::SAW, 0.0),
            p(i::TRIANGLE, 1.0),
            p(i::SUB, 0.7),
            p(i::METAL, 0.4),
            p(i::LFO1_METAL, 0.3),
            p(i::LFO1_RATE, 0.3),
            p(i::CUTOFF, 1_200.0),
            p(i::AMP_SUSTAIN, 0.8),
        ],
    ),
    (
        "Sub Drone",
        &[
            p(i::SAW, 0.3),
            p(i::ULTRA, 0.5),
            p(i::SUB, 1.0),
            p(i::SUB_WAVE, 1.0),
            p(i::CUTOFF, 600.0),
            p(i::RESONANCE, 0.4),
            p(i::LFO1_CUTOFF, 1.0),
            p(i::LFO1_RATE, 0.1),
            p(i::AMP_ATTACK, 1.5),
            p(i::AMP_RELEASE, 2.0),
        ],
    ),
    (
        "PWM Strings",
        &[
            p(i::SAW, 0.0),
            p(i::PULSE, 1.0),
            p(i::WIDTH, 0.3),
            p(i::LFO1_WIDTH, 0.2),
            p(i::LFO1_RATE, 0.8),
            p(i::CUTOFF, 2_500.0),
            p(i::VIBRATO, 0.1),
            p(i::AMP_ATTACK, 0.4),
            p(i::AMP_RELEASE, 0.8),
        ],
    ),
    (
        "Whistle",
        &[
            p(i::SAW, 0.0),
            p(i::FILTER_MODE, 1.0),
            p(i::CUTOFF, 261.63),
            p(i::RESONANCE, 1.0),
            p(i::KEY_TRACK, 1.0),
            p(i::ENV_AMOUNT, 0.0),
            p(i::VELOCITY_CUTOFF, 0.0),
            p(i::VIBRATO, 0.15),
            p(i::AMP_ATTACK, 0.05),
            p(i::AMP_RELEASE, 0.3),
            p(i::VOLUME, -18.0),
        ],
    ),
    (
        "Screamer",
        &[
            p(i::CUTOFF, 1_500.0),
            p(i::RESONANCE, 0.92),
            p(i::BRUTE, 0.7),
            p(i::DRIVE, 0.6),
            p(i::VOLUME, -16.0),
        ],
    ),
    (
        "Laser Zap",
        &[
            p(i::PULSE, 0.5),
            p(i::CUTOFF, 200.0),
            p(i::RESONANCE, 0.8),
            p(i::ENV_AMOUNT, 6.0),
            p(i::FILTER_DECAY, 0.08),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::AMP_DECAY, 0.25),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 0.1),
        ],
    ),
    (
        "Wind",
        &[
            p(i::SAW, 0.0),
            p(i::NOISE, 1.0),
            p(i::FILTER_MODE, 1.0),
            p(i::CUTOFF, 800.0),
            p(i::RESONANCE, 0.7),
            p(i::ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 6.0),
            p(i::LFO1_RATE, 0.3),
            p(i::LFO1_CUTOFF, 1.5),
            p(i::AMP_ATTACK, 1.0),
            p(i::AMP_RELEASE, 1.5),
        ],
    ),
    (
        "Noise Hat",
        &[
            p(i::SAW, 0.0),
            p(i::NOISE, 1.0),
            p(i::FILTER_MODE, 2.0),
            p(i::CUTOFF, 7_000.0),
            p(i::ENV_AMOUNT, 0.0),
            p(i::KEY_TRACK, 0.0),
            p(i::AMP_DECAY, 0.06),
            p(i::AMP_SUSTAIN, 0.0),
            p(i::AMP_RELEASE, 0.05),
        ],
    ),
    (
        "Wobble Bass",
        &[
            p(i::SUB, 0.6),
            p(i::CUTOFF, 200.0),
            p(i::RESONANCE, 0.5),
            p(i::ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 0.0),
            p(i::LFO1_SYNC, 6.0),
            p(i::LFO1_CUTOFF, 3.0),
        ],
    ),
    (
        "Rubber Bass",
        &[
            p(i::SAW, 0.0),
            p(i::PULSE, 1.0),
            p(i::WIDTH, 0.35),
            p(i::SUB, 0.5),
            p(i::CUTOFF, 400.0),
            p(i::RESONANCE, 0.5),
            p(i::ENV_AMOUNT, 2.5),
            p(i::FILTER_DECAY, 0.15),
            p(i::FILTER_SUSTAIN, 0.1),
            p(i::GLIDE, 0.03),
        ],
    ),
    (
        "Soft Flute",
        &[
            p(i::SAW, 0.0),
            p(i::TRIANGLE, 1.0),
            p(i::NOISE, 0.05),
            p(i::CUTOFF, 3_000.0),
            p(i::ENV_AMOUNT, 0.5),
            p(i::VIBRATO, 0.1),
            p(i::AMP_ATTACK, 0.08),
            p(i::AMP_RELEASE, 0.25),
        ],
    ),
    (
        "Up Arp",
        &[
            p(i::CUTOFF, 1_500.0),
            p(i::RESONANCE, 0.5),
            p(i::FILTER_DECAY, 0.15),
            p(i::FILTER_SUSTAIN, 0.1),
            p(i::ARP_MODE, 1.0),
            p(i::ARP_RATE, 3.0),
            p(i::ARP_OCTAVES, 1.0),
        ],
    ),
    (
        "Swing Arp",
        &[
            p(i::SAW, 0.0),
            p(i::PULSE, 1.0),
            p(i::WIDTH, 0.25),
            p(i::CUTOFF, 2_200.0),
            p(i::ARP_MODE, 3.0),
            p(i::ARP_RATE, 3.0),
            p(i::ARP_SWING, 62.0),
            p(i::ARP_GATE, 0.4),
        ],
    ),
    (
        "Random Arp",
        &[
            p(i::SAW, 0.7),
            p(i::SUB, 0.5),
            p(i::RESONANCE, 0.6),
            p(i::FILTER_DECAY, 0.2),
            p(i::FILTER_SUSTAIN, 0.0),
            p(i::ARP_MODE, 4.0),
            p(i::ARP_RATE, 4.0),
            p(i::ARP_OCTAVES, 2.0),
            p(i::ARP_GATE, 0.3),
        ],
    ),
    (
        "Order Arp",
        &[
            p(i::ULTRA, 0.4),
            p(i::CUTOFF, 1_800.0),
            p(i::ARP_MODE, 5.0),
            p(i::ARP_RATE, 1.0),
            p(i::ARP_GATE, 0.8),
        ],
    ),
    (
        "Notch Sweep",
        &[
            p(i::FILTER_MODE, 3.0),
            p(i::CUTOFF, 800.0),
            p(i::RESONANCE, 0.5),
            p(i::ENV_AMOUNT, 0.0),
            p(i::LFO1_SHAPE, 1.0),
            p(i::LFO1_SYNC, 3.0),
            p(i::LFO1_CUTOFF, 2.0),
        ],
    ),
    (
        "High Pass Pulse",
        &[
            p(i::SAW, 0.0),
            p(i::PULSE, 1.0),
            p(i::FILTER_MODE, 2.0),
            p(i::CUTOFF, 400.0),
            p(i::RESONANCE, 0.6),
            p(i::ENV_AMOUNT, 1.0),
        ],
    ),
    (
        "Glide Lead",
        &[
            p(i::ULTRA, 0.3),
            p(i::CUTOFF, 2_500.0),
            p(i::RESONANCE, 0.4),
            p(i::PRIORITY, 2.0),
            p(i::LEGATO, 1.0),
            p(i::GLIDE, 0.15),
            p(i::WHEEL_VIBRATO, 0.8),
        ],
    ),
    (
        "Brass Stab",
        &[
            p(i::ULTRA, 0.2),
            p(i::CUTOFF, 500.0),
            p(i::ENV_AMOUNT, 3.5),
            p(i::FILTER_ATTACK, 0.05),
            p(i::FILTER_DECAY, 0.4),
            p(i::FILTER_SUSTAIN, 0.3),
            p(i::DRIVE, 0.3),
            p(i::AMP_ATTACK, 0.01),
            p(i::AMP_SUSTAIN, 0.8),
            p(i::AMP_RELEASE, 0.2),
        ],
    ),
];

pub use kit_presets::kit_presets;

/// Give the state text of a factory preset.
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// The plugin description of Mono.
pub struct Mono;

impl SynthDef for Mono {
    const ID: &'static str = ID;
    const NAME: &'static str = "Mono";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A monophonic analog type synth with a multimode filter.";
    const FEATURES: &'static [&'static std::ffi::CStr] =
        &[c"instrument", c"synthesizer", c"mono", c"stereo"];
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const KIT: bool = true;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillator"),
        (11, "Filter"),
        (19, "Filter envelope"),
        (23, "Amp envelope"),
        (28, "LFO 1"),
        (36, "LFO 2"),
        (41, "Modulation"),
        (43, "Voice"),
        (47, "Arpeggiator"),
        (52, "Output"),
        (54, "Sequencer"),
        (58, "Filter 2"),
    ];
    type Engine = MonoEngine;

    fn engine(sample_rate: f32) -> MonoEngine {
        MonoEngine::new(sample_rate)
    }
}

/// The time of the cutoff and volume ramps in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The largest gain of the drive at drive 1.
const DRIVE_GAIN: f32 = 8.0;

/// The feedback gain of the brute factor at 1.
const BRUTE_GAIN: f32 = 1.5;

/// The level of the noise at the filter input that starts a self-oscillation (-80 dB).
const NOISE_FLOOR: f32 = 1e-4;

/// The sound engine of Mono.
pub struct MonoEngine {
    sample_rate: f32,
    values: [f32; PARAMS.len()],
    keys: HeldKeys,
    arp: Arpeggiator,
    oscillator: Oscillator,
    oversampler: Oversampler2x,
    filter: MonoFilter,
    /// The filter output of the last oversampled sample, for the brute factor.
    feedback: f32,
    filter_env: Adsr,
    amp_env: Adsr,
    glide: Glide,
    lfo1: Lfo,
    lfo2: Lfo,
    cutoff: SmoothedValue,
    volume: SmoothedValue,
    expression: Expression,
    /// The key that plays now (also during the release).
    key: Option<u8>,
    velocity: f32,
    /// Tells if the voice makes sound (the amplifier envelope is not idle).
    active: bool,
    /// Tells if the note is held (the envelopes are not in the release).
    gated: bool,
    /// The Mod kit of the voice.
    kit: KitVoices<1, PARAM_COUNT>,
    /// The parameter values with the modulation of the Mod kit.
    kit_values: [f32; PARAM_COUNT],
    /// The frames until the next control block of the Mod kit.
    kit_left: u32,
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    random: f32,
    /// The state of the random numbers of the notes.
    seed: u32,
    /// The note sequencer.
    sequencer: Sequencer,
    /// The key that transposes the sequence while no key is held (hold).
    seq_key: u8,
    /// The accent of the note that plays (0, or the accent amount).
    accent: f32,
    /// Filter 2, at twice the sample rate.
    filter2: FilterUnit,
    /// The frames until the next coefficients of filter 2.
    filter2_left: u32,
}

/// The default key of the sequencer before the first key (C3).
const SEQ_KEY: u8 = 48;

/// The extra filter envelope of an accent at the accent amount 1, in octaves.
const ACCENT_OCTAVES: f32 = 2.0;

/// The settings of filter 2 for one block.
#[derive(Debug, Clone, Copy)]
struct Filter2 {
    kind: FilterKind,
    parallel: bool,
}

impl Filter2 {
    /// Give the settings of the values `v`, or `None` while filter 2 is off.
    fn new(v: &[f32; PARAM_COUNT]) -> Option<Self> {
        let step = v[index::FILTER2_TYPE].round() as usize;
        (step > 0).then(|| Self {
            kind: FilterKind::from_step(step - 1),
            parallel: v[index::FILTER_ROUTING] >= 0.5,
        })
    }
}

/// The settings of the voice that come from the parameter values.
struct Settings {
    shape1: LfoShape,
    sync1: Option<f64>,
    shape2: LfoShape,
    sync2: Option<f64>,
    mode: FilterMode,
    resonance: f32,
    drive: f32,
    brute: f32,
    bend: f32,
    vibrato_depth: f32,
    pressure: f32,
    base: OscSettings,
}

impl Settings {
    /// Give the settings of the values `v` and the controllers.
    fn new(v: &[f32; PARAM_COUNT], expression: &Expression) -> Self {
        Self {
            shape1: LfoShape::from_step(v[index::LFO1_SHAPE]),
            sync1: lfo::sync_beats(v[index::LFO1_SYNC]),
            shape2: LfoShape::from_step(v[index::LFO2_SHAPE]),
            sync2: lfo::sync_beats(v[index::LFO2_SYNC]),
            mode: FilterMode::from_step(v[index::FILTER_MODE]),
            resonance: v[index::RESONANCE],
            drive: 1.0 + (DRIVE_GAIN - 1.0) * v[index::DRIVE],
            brute: BRUTE_GAIN * v[index::BRUTE],
            bend: expression.bend * v[index::BEND_RANGE],
            vibrato_depth: v[index::VIBRATO] + expression.modulation * v[index::WHEEL_VIBRATO],
            pressure: expression.pressure * v[index::PRESSURE_CUTOFF],
            base: OscSettings {
                saw: v[index::SAW],
                ultra: v[index::ULTRA],
                ultra_rate: v[index::ULTRA_RATE],
                pulse: v[index::PULSE],
                width: v[index::WIDTH],
                triangle: v[index::TRIANGLE],
                metal: v[index::METAL],
                sub: v[index::SUB],
                sub_divider: if v[index::SUB_OCTAVE] >= 0.5 {
                    4.0
                } else {
                    2.0
                },
                sub_sine: v[index::SUB_WAVE] >= 0.5,
                noise: v[index::NOISE],
            },
        }
    }
}

impl MonoEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let envelope = Adsr::new(sample_rate, 0.01, 0.3, 1.0, 0.2);
        let mut engine = Self {
            sample_rate,
            values,
            keys: HeldKeys::default(),
            arp: Arpeggiator::default(),
            oscillator: Oscillator::new(),
            oversampler: Oversampler2x::new(),
            filter: MonoFilter::new(),
            feedback: 0.0,
            filter_env: envelope,
            amp_env: envelope,
            glide: Glide::new(60.0),
            lfo1: Lfo::new(0.0, 0x00b2_07e1),
            lfo2: Lfo::new(0.0, 0x00b2_07e2),
            cutoff: SmoothedValue::new(values[index::CUTOFF], ramp),
            volume: SmoothedValue::new(db_to_gain(values[index::VOLUME]), ramp),
            expression: Expression::default(),
            key: None,
            velocity: 0.0,
            active: false,
            gated: false,
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            kit_values: values,
            kit_left: 0,
            release_velocity: [0.5; 128],
            random: 0.0,
            seed: 0x00b2_07e3,
            sequencer: Sequencer::default(),
            seq_key: SEQ_KEY,
            accent: 0.0,
            filter2: FilterUnit::new(2.0 * sample_rate),
            filter2_left: 0,
        };
        engine.update_envelopes();
        engine
    }

    /// The key that plays now, or `None` if the voice is silent.
    pub fn playing_key(&self) -> Option<u8> {
        self.key.filter(|_| self.active)
    }

    /// Tell if a note is held (the envelopes are not in the release).
    pub fn is_gated(&self) -> bool {
        self.gated
    }

    fn update_envelopes(&mut self) {
        let v = &self.values;
        self.filter_env.set(
            v[index::FILTER_ATTACK],
            v[index::FILTER_DECAY],
            v[index::FILTER_SUSTAIN],
            v[index::FILTER_RELEASE],
        );
        self.amp_env.set(
            v[index::AMP_ATTACK],
            v[index::AMP_DECAY],
            v[index::AMP_SUSTAIN],
            v[index::AMP_RELEASE],
        );
    }

    fn arp_on(&self) -> bool {
        ArpMode::from_step(self.values[index::ARP_MODE]) != ArpMode::Off
    }

    fn legato(&self) -> bool {
        self.values[index::LEGATO] >= 0.5
    }

    /// Play `key` on the voice. `retrigger` starts the envelopes again.
    ///
    /// A voice in the release always starts its envelopes again.
    fn play(&mut self, key: u8, velocity: f32, retrigger: bool) {
        self.play_with_glide(key, velocity, retrigger, self.values[index::GLIDE]);
    }

    /// Play `key` like [`Self::play`] with a glide of `glide` seconds.
    fn play_with_glide(&mut self, key: u8, velocity: f32, retrigger: bool, glide: f32) {
        if self.active {
            self.glide
                .set_target(f32::from(key), glide, self.sample_rate);
        } else {
            self.glide.jump(f32::from(key));
        }
        if retrigger || !self.gated {
            self.filter_env.gate_on();
            self.amp_env.gate_on();
            self.velocity = velocity;
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            self.kit.start(0);
            self.kit_left = 0;
            self.filter2_left = 0;
        }
        self.key = Some(key);
        self.active = true;
        self.gated = true;
    }

    fn release(&mut self) {
        self.filter_env.gate_off();
        self.amp_env.gate_off();
        if self.gated {
            self.kit.release(0);
        }
        self.gated = false;
    }

    /// Run the Mod kit for one control block: the modulated values.
    fn update_kit(&mut self, transport: &TransportInfo, lfos: [f32; 2]) {
        let Self {
            kit,
            amp_env,
            filter_env,
            expression,
            ..
        } = self;
        let key = self.key.unwrap_or(60);
        let (velocity, release, random) = (
            self.velocity,
            self.release_velocity[usize::from(key)],
            self.random,
        );
        let seconds = KIT_FRAMES as f32 / self.sample_rate;
        kit.run(0, transport, seconds, |sources: &mut SourceValues| {
            let mut set = |source: Source, value: f32| sources[source.index()] = value;
            set(Source::Lfo(0), lfos[0]);
            set(Source::Lfo(1), lfos[1]);
            set(Source::Env(0), amp_env.level());
            set(Source::Env(1), filter_env.level());
            set(Source::Velocity, velocity);
            set(Source::ReleaseVelocity, release);
            set(Source::Key, (f32::from(key) - 64.0) / 64.0);
            set(Source::ModWheel, expression.modulation);
            set(Source::PitchBend, expression.bend);
            set(Source::Aftertouch, expression.pressure);
            set(Source::NotePressure, expression.pressure);
            set(Source::Random, random);
        });
        kit.values(0, &PARAMS, &self.values, &mut self.kit_values);
    }

    /// Play the key that the priority chooses, if it is not the key that plays now.
    fn follow_keys(&mut self) {
        let priority = Priority::from_step(self.values[index::PRIORITY]);
        match self.keys.chosen(priority) {
            None => self.release(),
            Some((key, velocity)) => {
                if Some(key) != self.key || !self.gated {
                    let retrigger = !self.legato() || !self.gated;
                    self.play(key, velocity, retrigger);
                }
            }
        }
    }

    fn seq_on(&self) -> bool {
        self.values[index::SEQUENCER] >= 0.5
    }

    /// Run one frame of the note sequencer at the transport `now`.
    fn run_sequencer(&mut self, now: &TransportInfo) {
        let Some(lane) = note_lane(self.kit.kit()).copied() else {
            return;
        };
        let hold = self.values[index::SEQ_HOLD] >= 0.5 && now.playing;
        if self.keys.is_empty() && !hold {
            if self.sequencer.step().is_some() {
                self.sequencer.restart();
                self.release();
            }
            return;
        }
        let priority = Priority::from_step(self.values[index::PRIORITY]);
        if let Some((key, _)) = self.keys.chosen(priority) {
            self.seq_key = key;
        }
        match self
            .sequencer
            .next_event(&lane, self.seq_key, now, self.sample_rate)
        {
            Some(SeqEvent::Play {
                key,
                velocity,
                accent,
                slide,
            }) => {
                self.accent = if accent {
                    self.values[index::SEQ_ACCENT]
                } else {
                    0.0
                };
                let glide = if slide {
                    self.values[index::SEQ_SLIDE]
                } else {
                    0.0
                };
                self.play_with_glide(key, velocity, !slide, glide);
            }
            Some(SeqEvent::Release) => self.release(),
            None => {}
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
}

impl SynthEngine for MonoEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        let changed = *slot != value;
        *slot = value;
        match index {
            index::CUTOFF => set_smoothed(&mut self.cutoff, value, !self.active),
            index::VOLUME => set_smoothed(&mut self.volume, db_to_gain(value), !self.active),
            index::FILTER_ATTACK..=index::AMP_RELEASE => self.update_envelopes(),
            index::SEQUENCER if changed => {
                // The notes of the sequencer and of the keys must not mix.
                self.release();
                self.sequencer.restart();
                self.accent = 0.0;
                if !self.seq_on() && !self.keys.is_empty() {
                    self.follow_keys();
                }
            }
            index::ARP_MODE if changed => {
                // The notes of the arpeggiator and of the keys must not mix.
                self.release();
                self.arp.restart();
                if !self.arp_on() && !self.keys.is_empty() {
                    self.follow_keys();
                }
            }
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        let first = self.keys.is_empty();
        self.keys.press(key, velocity);
        if self.seq_on() {
            // The sequencer reads the keys at each frame.
        } else if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.follow_keys();
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() && !self.seq_on() {
            self.follow_keys();
        }
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        self.kit_values = self.values;
        self.kit_left = 0;
    }

    fn live_step(&self) -> Option<usize> {
        self.sequencer.step().filter(|_| self.seq_on())
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let mut v = self.values;
        let rate = self.sample_rate;
        let oversampled_rate = 2.0 * rate;
        let arp = self.arp_settings();
        let kit_on = self.kit.is_on();
        let seq_on = self.seq_on();
        let filter2 = Filter2::new(&self.values);
        let mut settings = Settings::new(&v, &self.expression);
        let mut lfos = [0.0; 2];
        // Only the arpeggiator and the sequencer start a note inside the call.
        let arp_idle = arp.mode == ArpMode::Off || self.arp.is_idle(&self.keys);
        // Without a key the sequencer waits, if it does not play on in the song.
        let seq_idle = self.keys.is_empty()
            && self.values[index::SEQ_HOLD] < 0.5
            && self.sequencer.step().is_none();
        let idle = if seq_on { seq_idle } else { arp_idle };
        if silence::skips() && !self.active && idle {
            if !seq_on && arp.mode != ArpMode::Off {
                self.arp.restart();
            }
            // Nothing reads the LFO values: the phases move on without the
            // slow wave functions.
            let frames = 0..left.len() as u32;
            let (rate1, rate2) = (v[index::LFO1_RATE], v[index::LFO2_RATE]);
            self.lfo1
                .skip(frames.clone(), rate1, settings.sync1, transport, rate);
            self.lfo2
                .skip(frames, rate2, settings.sync2, transport, rate);
            self.cutoff.skip(left.len());
            self.volume.skip(left.len());
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        for (frame, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = transport.advanced(frame as u32);
            if seq_on {
                self.run_sequencer(&now);
            } else if arp.mode != ArpMode::Off {
                let beats = now.playing.then_some(now.beats);
                let clock = now.tempo / 60.0 / f64::from(rate);
                match self.arp.next_event(&self.keys, &arp, beats, clock) {
                    Some(ArpEvent::Play(key, velocity)) => self.play(key, velocity, true),
                    Some(ArpEvent::Release) => self.release(),
                    None => {}
                }
            }
            if kit_on && self.active {
                if self.kit_left == 0 {
                    self.kit_left = KIT_FRAMES;
                    self.update_kit(&now, lfos);
                    v = self.kit_values;
                    settings = Settings::new(&v, &self.expression);
                }
                self.kit_left -= 1;
            }
            let Settings {
                shape1,
                sync1,
                shape2,
                sync2,
                mode,
                resonance,
                drive,
                brute,
                bend,
                vibrato_depth,
                pressure,
                base,
            } = settings;
            let lfo1 = self
                .lfo1
                .next_value(shape1, v[index::LFO1_RATE], sync1, &now, rate);
            let lfo2 = self
                .lfo2
                .next_value(shape2, v[index::LFO2_RATE], sync2, &now, rate);
            lfos = [lfo1, lfo2];
            let base_cutoff = self.cutoff.next_value();
            let gain = self.volume.next_value();
            if !self.active {
                *l = 0.0;
                *r = 0.0;
                continue;
            }

            let filter_level = self.filter_env.next_level();
            let amp_level = self.amp_env.next_level();
            let note =
                self.glide.next_note() + bend + lfo1 * v[index::LFO1_PITCH] + lfo2 * vibrato_depth;
            let increment = (note_frequency(note) / rate).min(0.45);
            let settings = OscSettings {
                width: (base.width
                    + lfo1 * v[index::LFO1_WIDTH]
                    + filter_level * v[index::ENV_WIDTH])
                    .clamp(0.05, 0.95),
                metal: (base.metal
                    + lfo1 * v[index::LFO1_METAL]
                    + filter_level * v[index::ENV_METAL])
                    .clamp(0.0, 1.0),
                ..base
            };
            let mixed = self.oscillator.next_sample(&settings, increment, rate)
                + NOISE_FLOOR * self.oscillator.noise();

            let mut octaves = filter_level * v[index::ENV_AMOUNT]
                + v[index::KEY_TRACK] * (note - 60.0) / 12.0
                + v[index::VELOCITY_CUTOFF] * (self.velocity - 1.0)
                + lfo1 * v[index::LFO1_CUTOFF]
                + pressure;
            if kit_on {
                // The base cutoff has a ramp: the kit moves it in octaves.
                octaves += (v[index::CUTOFF] / self.values[index::CUTOFF]).log2();
            }
            if self.accent > 0.0 {
                octaves += self.accent * ACCENT_OCTAVES * filter_level;
            }
            let cutoff = base_cutoff * octaves.exp2();
            let filtered = match filter2 {
                None => {
                    let Self {
                        oversampler,
                        filter,
                        feedback,
                        ..
                    } = self;
                    oversampler.process(mixed, |x| {
                        let input = approx::tanh_fine(drive * (x + brute * *feedback));
                        let out = filter.process(input, mode, cutoff, resonance, oversampled_rate);
                        *feedback = approx::tanh_fine(out);
                        out
                    })
                }
                Some(second) => {
                    if self.filter2_left == 0 {
                        self.filter2_left = KIT_FRAMES;
                        let octaves = filter_level * v[index::FILTER2_ENV]
                            + v[index::FILTER2_KEY_TRACK] * (note - 60.0) / 12.0;
                        self.filter2.set(
                            second.kind,
                            v[index::FILTER2_CUTOFF] * octaves.exp2(),
                            v[index::FILTER2_RESONANCE],
                            v[index::FILTER2_MORPH],
                            oversampled_rate,
                        );
                    }
                    self.filter2_left -= 1;
                    let balance = v[index::FILTER_BALANCE];
                    let Self {
                        oversampler,
                        filter,
                        filter2,
                        feedback,
                        ..
                    } = self;
                    oversampler.process(mixed, |x| {
                        let input = approx::tanh_fine(drive * (x + brute * *feedback));
                        let first =
                            filter.process(input, mode, cutoff, resonance, oversampled_rate);
                        let out = if second.parallel {
                            first * (1.0 - balance) + filter2.process(input) * balance
                        } else {
                            filter2.process(first)
                        };
                        *feedback = approx::tanh_fine(out);
                        out
                    })
                }
            };

            let velocity_gain = 1.0 - v[index::VELOCITY_AMP] * (1.0 - self.velocity);
            let tremolo = 1.0 - v[index::LFO1_AMP] * 0.5 * (1.0 - lfo1);
            let mut out = filtered * amp_level * velocity_gain * tremolo * gain;
            if self.accent > 0.0 {
                out *= 1.0 + self.accent;
            }
            *l = out;
            *r = out;
            if self.amp_env.is_idle() {
                self.active = false;
            }
        }
    }

    fn reset(&mut self) {
        self.keys.clear();
        self.arp.restart();
        self.sequencer.restart();
        self.accent = 0.0;
        self.filter2.reset();
        self.filter_env.reset();
        self.amp_env.reset();
        self.filter.reset();
        self.oversampler.reset();
        self.feedback = 0.0;
        self.active = false;
        self.gated = false;
        self.key = None;
    }
}

#[cfg(test)]
mod tests;

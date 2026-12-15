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

pub mod filter;

pub use sounder_synths::arp;
pub mod osc;

use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_dsp::{Adsr, Oversampler2x, SmoothedValue, TransportInfo};
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{
    Expression, Glide, SynthDef, SynthEngine, db_to_gain, export_synth, note_frequency,
    set_smoothed,
};

use crate::arp::{ArpEvent, ArpMode, ArpSettings, Arpeggiator, HeldKeys, Priority};
use crate::filter::{FilterMode, MonoFilter};
use crate::osc::{OscSettings, Oscillator};

/// The plugin ID.
pub const ID: &str = "org.sounder.mono";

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
}

/// The parameters of Mono. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; 54] = [
    ParamSpec::new(1, "Saw", 0.0, 1.0, 1.0, ""),
    ParamSpec::new(2, "Ultrasaw", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(3, "Ultrasaw rate", 0.05, 10.0, 0.8, "Hz"),
    ParamSpec::new(4, "Pulse", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(5, "Pulse width", 0.05, 0.95, 0.5, ""),
    ParamSpec::new(6, "Triangle", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(7, "Metalizer", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(8, "Sub", 0.0, 1.0, 0.0, ""),
    ParamSpec::stepped(9, "Sub octave", &["-1 oct", "-2 oct"], 0),
    ParamSpec::stepped(10, "Sub wave", &["Square", "Sine"], 0),
    ParamSpec::new(11, "Noise", 0.0, 1.0, 0.0, ""),
    ParamSpec::stepped(12, "Filter mode", &FilterMode::NAMES, 0),
    ParamSpec::new(13, "Cutoff", 20.0, 20_000.0, 2_000.0, "Hz"),
    ParamSpec::new(14, "Resonance", 0.0, 1.0, 0.2, ""),
    ParamSpec::new(15, "Drive", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(16, "Brute factor", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(17, "Key track", 0.0, 1.0, 0.5, ""),
    ParamSpec::new(18, "Env amount", -6.0, 6.0, 2.0, "oct"),
    ParamSpec::new(19, "Velocity to cutoff", 0.0, 4.0, 0.5, "oct"),
    ParamSpec::new(20, "Filter attack", 0.001, 5.0, 0.005, "s"),
    ParamSpec::new(21, "Filter decay", 0.001, 5.0, 0.4, "s"),
    ParamSpec::new(22, "Filter sustain", 0.0, 1.0, 0.3, ""),
    ParamSpec::new(23, "Filter release", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(24, "Amp attack", 0.001, 5.0, 0.003, "s"),
    ParamSpec::new(25, "Amp decay", 0.001, 5.0, 0.3, "s"),
    ParamSpec::new(26, "Amp sustain", 0.0, 1.0, 1.0, ""),
    ParamSpec::new(27, "Amp release", 0.001, 5.0, 0.2, "s"),
    ParamSpec::new(28, "Velocity to amp", 0.0, 1.0, 0.5, ""),
    ParamSpec::stepped(29, "LFO 1 shape", &LfoShape::NAMES, 1),
    ParamSpec::new(30, "LFO 1 rate", 0.05, 30.0, 2.0, "Hz"),
    ParamSpec::stepped(31, "LFO 1 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(32, "LFO 1 to pitch", 0.0, 12.0, 0.0, "st"),
    ParamSpec::new(33, "LFO 1 to width", 0.0, 0.45, 0.0, ""),
    ParamSpec::new(34, "LFO 1 to metal", 0.0, 1.0, 0.0, ""),
    ParamSpec::new(35, "LFO 1 to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(36, "LFO 1 to amp", 0.0, 1.0, 0.0, ""),
    ParamSpec::stepped(37, "LFO 2 shape", &LfoShape::NAMES, 0),
    ParamSpec::new(38, "LFO 2 rate", 0.05, 30.0, 5.5, "Hz"),
    ParamSpec::stepped(39, "LFO 2 sync", &lfo::SYNC_NAMES, 0),
    ParamSpec::new(40, "Vibrato", 0.0, 2.0, 0.0, "st"),
    ParamSpec::new(41, "Wheel to vibrato", 0.0, 2.0, 0.5, "st"),
    ParamSpec::new(42, "Env to width", 0.0, 0.45, 0.0, ""),
    ParamSpec::new(43, "Env to metal", 0.0, 1.0, 0.0, ""),
    ParamSpec::stepped(44, "Note priority", &Priority::NAMES, 0),
    ParamSpec::stepped(45, "Legato", &["Off", "On"], 0),
    ParamSpec::new(46, "Glide", 0.0, 2.0, 0.0, "s"),
    ParamSpec::new(47, "Bend range", 0.0, 12.0, 2.0, "st"),
    ParamSpec::stepped(48, "Arp mode", &ArpMode::NAMES, 0),
    ParamSpec::stepped(49, "Arp rate", &arp::RATE_NAMES, 3),
    ParamSpec::stepped(50, "Arp octaves", &["1", "2", "3", "4"], 0),
    ParamSpec::new(51, "Arp swing", 50.0, 75.0, 50.0, "%"),
    ParamSpec::new(52, "Arp gate", 0.1, 1.0, 0.5, ""),
    ParamSpec::new(53, "Pressure to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(54, "Volume", -48.0, 6.0, -12.0, "dB"),
];

/// Give a preset change for the parameter at `index`: (ID, value).
const fn p(index: usize, value: f64) -> (u32, f64) {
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
    ];
    type Engine = MonoEngine;

    fn engine(sample_rate: f32) -> MonoEngine {
        MonoEngine::new(sample_rate)
    }
}

export_synth!(Mono);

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
        let glide = self.values[index::GLIDE];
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
        }
        self.key = Some(key);
        self.active = true;
        self.gated = true;
    }

    fn release(&mut self) {
        self.filter_env.gate_off();
        self.amp_env.gate_off();
        self.gated = false;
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
        if self.arp_on() {
            if first {
                self.arp.restart();
            }
        } else {
            self.follow_keys();
        }
    }

    fn note_off(&mut self, key: u8) {
        self.keys.release(key);
        if !self.arp_on() {
            self.follow_keys();
        }
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let v = self.values;
        let rate = self.sample_rate;
        let oversampled_rate = 2.0 * rate;
        let arp = self.arp_settings();
        let shape1 = LfoShape::from_step(v[index::LFO1_SHAPE]);
        let sync1 = lfo::sync_beats(v[index::LFO1_SYNC]);
        let shape2 = LfoShape::from_step(v[index::LFO2_SHAPE]);
        let sync2 = lfo::sync_beats(v[index::LFO2_SYNC]);
        let mode = FilterMode::from_step(v[index::FILTER_MODE]);
        let resonance = v[index::RESONANCE];
        let drive = 1.0 + (DRIVE_GAIN - 1.0) * v[index::DRIVE];
        let brute = BRUTE_GAIN * v[index::BRUTE];
        let bend = self.expression.bend * v[index::BEND_RANGE];
        let vibrato_depth =
            v[index::VIBRATO] + self.expression.modulation * v[index::WHEEL_VIBRATO];
        let pressure = self.expression.pressure * v[index::PRESSURE_CUTOFF];
        let base = OscSettings {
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
        };
        for (frame, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = transport.advanced(frame as u32);
            if arp.mode != ArpMode::Off {
                let beats = now.playing.then_some(now.beats);
                let clock = now.tempo / 60.0 / f64::from(rate);
                match self.arp.next_event(&self.keys, &arp, beats, clock) {
                    Some(ArpEvent::Play(key, velocity)) => self.play(key, velocity, true),
                    Some(ArpEvent::Release) => self.release(),
                    None => {}
                }
            }
            let lfo1 = self
                .lfo1
                .next_value(shape1, v[index::LFO1_RATE], sync1, &now, rate);
            let lfo2 = self
                .lfo2
                .next_value(shape2, v[index::LFO2_RATE], sync2, &now, rate);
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

            let octaves = filter_level * v[index::ENV_AMOUNT]
                + v[index::KEY_TRACK] * (note - 60.0) / 12.0
                + v[index::VELOCITY_CUTOFF] * (self.velocity - 1.0)
                + lfo1 * v[index::LFO1_CUTOFF]
                + pressure;
            let cutoff = base_cutoff * octaves.exp2();
            let Self {
                oversampler,
                filter,
                feedback,
                ..
            } = self;
            let filtered = oversampler.process(mixed, |x| {
                let input = (drive * (x + brute * *feedback)).tanh();
                let out = filter.process(input, mode, cutoff, resonance, oversampled_rate);
                *feedback = out.tanh();
                out
            });

            let velocity_gain = 1.0 - v[index::VELOCITY_AMP] * (1.0 - self.velocity);
            let tremolo = 1.0 - v[index::LFO1_AMP] * 0.5 * (1.0 - lfo1);
            let out = filtered * amp_level * velocity_gain * tremolo * gain;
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

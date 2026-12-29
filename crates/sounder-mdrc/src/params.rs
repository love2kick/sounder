//! The parameters of MDRC: their indices, their names and their list.

use sounder_synths::params::ParamSpec;

/// The number of parameters.
pub const PARAM_COUNT: usize = 66;

/// The number of the first LFO of the Mod kit (LFO 1): the synth has no other LFOs.
pub const FIRST_KIT_LFO: usize = 0;

/// The number of the first envelope of the Mod kit (Env 4): Env 1 to 3 are the envelopes of the
/// oscillators.
pub const FIRST_KIT_ENVELOPE: usize = 3;

/// The names of the envelopes of the synth for the Mod kit, from Env 1.
pub const ENVELOPE_NAMES: [&str; 3] = ["Osc 1 env", "Osc 2 env", "Osc 3 env"];

/// The parameters that the routes of the Mod kit can modulate.
pub const MOD_TARGETS: [usize; 24] = {
    let mut targets = [
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        index::CUTOFF,
        index::RESONANCE,
        index::KEY_TRACK,
        index::VELOCITY_CUTOFF,
        index::CHARACTER,
        index::NOISE_FLOOR,
        index::UNISON_DETUNE,
        index::WIDTH,
        index::GLIDE,
        index::VELOCITY_LEVEL,
        index::VIBRATO_RATE,
        index::VIBRATO_DEPTH,
        index::VIBRATO_DELAY,
        index::WHEEL_VIBRATO,
        index::LEVEL,
    ];
    let mut osc = 0;
    while osc < 3 {
        targets[3 * osc] = index::OSC[osc] + index::PULSE_WIDTH;
        targets[3 * osc + 1] = index::OSC[osc] + index::SEMITONES;
        targets[3 * osc + 2] = index::OSC[osc] + index::FINE;
        osc += 1;
    }
    targets
};

/// The parameter indices of MDRC, in the order of [`PARAMS`]. The parameter ID is the index + 1.
pub mod index {
    /// The first parameter of each oscillator. Add one of the 12 places from [`WAVE`] to
    /// [`RELEASE`].
    pub const OSC: [usize; 3] = [0, 12, 24];
    /// The place of the wave set in the parameters of an oscillator.
    pub const WAVE: usize = 0;
    /// The place of the pulse width.
    pub const PULSE_WIDTH: usize = 1;
    /// The place of the pitch in semitones.
    pub const SEMITONES: usize = 2;
    /// The place of the pitch in cents.
    pub const FINE: usize = 3;
    /// The place of the ring modulation.
    pub const RING: usize = 4;
    /// The place of the hard sync.
    pub const SYNC: usize = 5;
    /// The place of the route into the filter.
    pub const TO_FILTER: usize = 6;
    /// The place of the switch that lets the pitch follow the keys.
    pub const KEY_FOLLOW: usize = 7;
    /// The place of the attack.
    pub const ATTACK: usize = 8;
    /// The place of the decay.
    pub const DECAY: usize = 9;
    /// The place of the sustain level.
    pub const SUSTAIN: usize = 10;
    /// The place of the release.
    pub const RELEASE: usize = 11;

    /// The low-pass output of the filter.
    pub const LOW_PASS: usize = 36;
    /// The band-pass output of the filter.
    pub const BAND_PASS: usize = 37;
    /// The high-pass output of the filter.
    pub const HIGH_PASS: usize = 38;
    /// The cutoff.
    pub const CUTOFF: usize = 39;
    /// The resonance.
    pub const RESONANCE: usize = 40;
    /// The key tracking of the cutoff.
    pub const KEY_TRACK: usize = 41;
    /// The velocity amount on the cutoff.
    pub const VELOCITY_CUTOFF: usize = 42;
    /// The version of the chip.
    pub const CHIP: usize = 43;
    /// The clock of the chip.
    pub const CLOCK: usize = 44;
    /// The character of the 6581, dark to bright.
    pub const CHARACTER: usize = 45;
    /// The 4-bit volume of the chip.
    pub const VOLUME: usize = 46;
    /// The clicks of a volume change.
    pub const VOLUME_CLICKS: usize = 47;
    /// The output filter of the computer.
    pub const COMPUTER_OUTPUT: usize = 48;
    /// The noise floor.
    pub const NOISE_FLOOR: usize = 49;
    /// The delay fault of the envelopes.
    pub const ENVELOPE_FAULT: usize = 50;
    /// The voice mode.
    pub const VOICE_MODE: usize = 51;
    /// The number of chips, as a step from 0.
    pub const VOICES: usize = 52;
    /// The unison detune in cents.
    pub const UNISON_DETUNE: usize = 53;
    /// The stereo width of the unison.
    pub const WIDTH: usize = 54;
    /// The glide time in seconds.
    pub const GLIDE: usize = 55;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 56;
    /// The hard restart in frames of the frame clock.
    pub const HARD_RESTART: usize = 57;
    /// The velocity amount on the level.
    pub const VELOCITY_LEVEL: usize = 58;
    /// The vibrato rate in Hz.
    pub const VIBRATO_RATE: usize = 59;
    /// The vibrato depth in cents.
    pub const VIBRATO_DEPTH: usize = 60;
    /// The vibrato delay in seconds.
    pub const VIBRATO_DELAY: usize = 61;
    /// The added vibrato depth at full mod wheel, in cents.
    pub const WHEEL_VIBRATO: usize = 62;
    /// The frame clock of the frame tables and the hard restart.
    pub const FRAME_CLOCK: usize = 63;
    /// The start of the frame tables: with each key, or only with a new start of the envelopes.
    pub const TABLE_START: usize = 64;
    /// The output level in dB.
    pub const LEVEL: usize = 65;
}

/// The names of the wave sets. The step is the set of the chip bits.
pub const WAVE_NAMES: [&str; 16] = [
    "Off",
    "Triangle",
    "Saw",
    "Tri+Saw",
    "Pulse",
    "Tri+Pulse",
    "Saw+Pulse",
    "Tri+Saw+Pulse",
    "Noise",
    "Tri+Noise",
    "Saw+Noise",
    "Tri+Saw+Noise",
    "Pulse+Noise",
    "Tri+Pulse+Noise",
    "Saw+Pulse+Noise",
    "All waves",
];

/// The attack times (data sheet).
const ATTACK_NAMES: [&str; 16] = [
    "2 ms", "8 ms", "16 ms", "24 ms", "38 ms", "56 ms", "68 ms", "80 ms", "100 ms", "250 ms",
    "500 ms", "800 ms", "1 s", "3 s", "5 s", "8 s",
];

/// The decay and release times: three times the attack (data sheet).
const DECAY_NAMES: [&str; 16] = [
    "6 ms", "24 ms", "48 ms", "72 ms", "114 ms", "168 ms", "204 ms", "240 ms", "300 ms", "750 ms",
    "1.5 s", "2.4 s", "3 s", "9 s", "15 s", "24 s",
];

/// The 16 levels of a 4-bit register.
const LEVEL_NAMES: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

/// The names of a switch.
const SWITCH: [&str; 2] = ["Off", "On"];

/// The names of the voice modes.
const MODE_NAMES: [&str; 4] = ["Poly", "Three notes", "Mono", "Unison"];

/// The names of the frame clocks: in Hz, and in notes of the project.
const FRAME_NAMES: [&str; 9] = [
    "50 Hz", "60 Hz", "100 Hz", "200 Hz", "1/16", "1/32", "1/64", "1/16T", "1/32T",
];

/// Give the 12 parameters of an oscillator with its number as a text, its first ID and its wave.
macro_rules! oscillator {
    ($number:literal, $id:literal, $wave:literal) => {
        [
            ParamSpec::stepped($id, concat!("Osc ", $number, " wave"), &WAVE_NAMES, $wave),
            ParamSpec::new(
                $id + 1,
                concat!("Osc ", $number, " pulse width"),
                0.0,
                1.0,
                0.5,
                "%",
            )
            .gentle(),
            ParamSpec::new(
                $id + 2,
                concat!("Osc ", $number, " semitones"),
                -48.0,
                48.0,
                0.0,
                "st",
            )
            .kept(),
            ParamSpec::new(
                $id + 3,
                concat!("Osc ", $number, " fine"),
                -100.0,
                100.0,
                0.0,
                "ct",
            )
            .kept(),
            ParamSpec::stepped($id + 4, concat!("Osc ", $number, " ring"), &SWITCH, 0),
            ParamSpec::stepped($id + 5, concat!("Osc ", $number, " sync"), &SWITCH, 0),
            ParamSpec::stepped($id + 6, concat!("Osc ", $number, " to filter"), &SWITCH, 1),
            ParamSpec::stepped($id + 7, concat!("Osc ", $number, " key follow"), &SWITCH, 1),
            ParamSpec::stepped(
                $id + 8,
                concat!("Osc ", $number, " attack"),
                &ATTACK_NAMES,
                0,
            ),
            ParamSpec::stepped($id + 9, concat!("Osc ", $number, " decay"), &DECAY_NAMES, 6),
            ParamSpec::stepped(
                $id + 10,
                concat!("Osc ", $number, " sustain"),
                &LEVEL_NAMES,
                10,
            ),
            ParamSpec::stepped(
                $id + 11,
                concat!("Osc ", $number, " release"),
                &DECAY_NAMES,
                6,
            ),
        ]
    };
}

/// The parameters of the three oscillators.
const OSCILLATORS: [[ParamSpec; 12]; 3] = [
    oscillator!("1", 1, 4),
    oscillator!("2", 13, 0),
    oscillator!("3", 25, 0),
];

/// The parameters after the oscillators.
const SHARED: [ParamSpec; PARAM_COUNT - 36] = [
    ParamSpec::stepped(37, "Low pass", &SWITCH, 1),
    ParamSpec::stepped(38, "Band pass", &SWITCH, 0),
    ParamSpec::stepped(39, "High pass", &SWITCH, 0),
    ParamSpec::new(40, "Cutoff", 0.0, 1.0, 0.75, "%").gentle(),
    ParamSpec::new(41, "Resonance", 0.0, 1.0, 0.2, "%").gentle(),
    ParamSpec::new(42, "Key track", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(43, "Velocity to cutoff", -1.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(44, "Chip", &["6581", "8580"], 0),
    ParamSpec::stepped(45, "Clock", &["PAL", "NTSC"], 0),
    ParamSpec::new(46, "Character", -1.0, 1.0, 0.0, "%"),
    ParamSpec::stepped(47, "Volume", &LEVEL_NAMES, 15),
    ParamSpec::stepped(48, "Volume clicks", &SWITCH, 1),
    ParamSpec::stepped(49, "Computer output", &SWITCH, 1),
    ParamSpec::new(50, "Noise floor", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::stepped(51, "Envelope fault", &SWITCH, 0),
    ParamSpec::stepped(52, "Voice mode", &MODE_NAMES, 0),
    ParamSpec::stepped(53, "Voices", &["1", "2", "3", "4", "5", "6", "7", "8"], 5),
    ParamSpec::new(54, "Unison detune", 0.0, 100.0, 12.0, "ct").kept(),
    ParamSpec::new(55, "Width", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(56, "Glide", 0.0, 5.0, 0.0, "s").gentle(),
    ParamSpec::new(57, "Bend range", 0.0, 24.0, 2.0, "st").kept(),
    ParamSpec::stepped(58, "Hard restart", &["Off", "1 frame", "2 frames"], 0),
    ParamSpec::new(59, "Velocity to level", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(60, "Vibrato rate", 0.1, 20.0, 6.0, "Hz").gentle(),
    ParamSpec::new(61, "Vibrato depth", 0.0, 200.0, 0.0, "ct").kept(),
    ParamSpec::new(62, "Vibrato delay", 0.0, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(63, "Wheel to vibrato", 0.0, 200.0, 30.0, "ct").kept(),
    ParamSpec::stepped(64, "Frame clock", &FRAME_NAMES, 0),
    ParamSpec::stepped(65, "Table start", &["Each note", "First note"], 0),
    ParamSpec::new(66, "Level", -36.0, 12.0, -6.0, "dB").kept(),
];

/// The parameters of MDRC. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; PARAM_COUNT] = {
    let mut all = [SHARED[0]; PARAM_COUNT];
    let mut at = 0;
    while at < PARAM_COUNT {
        all[at] = if at < 36 {
            OSCILLATORS[at / 12][at % 12]
        } else {
            SHARED[at - 36]
        };
        at += 1;
    }
    all
};

/// The sections of [`PARAMS`]: the index of the first parameter and the name.
pub(crate) const GROUPS: [(usize, &str); 9] = [
    (0, "Osc 1"),
    (12, "Osc 2"),
    (24, "Osc 3"),
    (36, "Filter"),
    (43, "Chip"),
    (51, "Voice"),
    (59, "Vibrato"),
    (63, "Frames"),
    (65, "Output"),
];

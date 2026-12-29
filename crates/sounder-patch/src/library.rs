//! The module library: the kinds of modules with their ports and parameters.
//!
//! A port has a rate. An audio signal has a value for each frame. A control
//! signal has one value for each block of frames (at most [`crate::BLOCK`],
//! and a new block starts at each note event, so a control change is exact to
//! the frame). An audio input takes both rates: a control signal stays the
//! same over the block. A control input takes only control signals (see
//! [`ModuleKind::ToControl`]).
//!
//! A module runs once for each voice (per voice) or once for all voices (one
//! for all). The compiler finds it from the cables (see [`VoiceMode`]).
//!
//! The parameters of a module are [`ParamInfo`] lists. Their indices never
//! change: a new parameter goes at the end.

use serde::{Deserialize, Serialize};
use sounder_dsp::effects::{compressor, echo, ensemble, eq, phaser, redux, reverb, saturator};
use sounder_dsp::lfo::{LfoShape, SYNC_NAMES};
use sounder_dsp::param::{ParamInfo, Snap, Unit};

/// The rate of a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rate {
    /// A value for each frame.
    Audio,
    /// One value for each block of frames.
    Control,
}

impl Rate {
    /// The short name for people: `audio` or `control`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Control => "control",
        }
    }
}

/// The rate of an output port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutRate {
    /// Always audio.
    Audio,
    /// Always control.
    Control,
    /// Audio if a cable brings an audio signal into the module, else control.
    Same,
}

/// An input port of a module kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InPort {
    /// The name for people.
    pub name: &'static str,
    /// The rate: an audio input takes both rates, a control input only control.
    pub rate: Rate,
    /// The value without a cable.
    pub default: f32,
}

/// An output port of a module kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutPort {
    /// The name for people.
    pub name: &'static str,
    /// The rate.
    pub rate: OutRate,
}

/// How a kind runs for the voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMode {
    /// A source of voices: one instance for each voice.
    Poly,
    /// Always one instance for all voices: the cables from voices add up.
    Mono,
    /// Per voice if a cable brings a per-voice signal, else one for all.
    Auto,
}

/// The group of a kind in the menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Inputs, outputs and panel controls.
    Io,
    /// Oscillators and noise.
    Source,
    /// Filters.
    Filter,
    /// Envelopes.
    Envelope,
    /// LFOs, clocks and sequencers.
    Modulation,
    /// Math on signals.
    Math,
    /// Logic and events.
    Logic,
    /// Delays.
    Delay,
    /// Spectral processors.
    Spectral,
    /// The Sounder effects.
    Effect,
    /// Sub-patches.
    Structure,
    /// DSP code in the "Core" language.
    Core,
}

impl Category {
    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Io => "In/out",
            Self::Source => "Sources",
            Self::Filter => "Filters",
            Self::Envelope => "Envelopes",
            Self::Modulation => "Modulation",
            Self::Math => "Math",
            Self::Logic => "Logic",
            Self::Delay => "Delays",
            Self::Spectral => "Spectral",
            Self::Effect => "Effects",
            Self::Structure => "Sub-patches",
            Self::Core => "Core",
        }
    }
}

/// The number of panel knobs of a patch device: the device parameters.
pub const KNOBS: usize = 16;

/// The parameters of a patch device: the panel knobs.
pub const DEVICE_PARAMS: [ParamInfo; KNOBS] = [
    ParamInfo::linear("Knob 1", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 2", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 3", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 4", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 5", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 6", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 7", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 8", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 9", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 10", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 11", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 12", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 13", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 14", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 15", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Knob 16", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The kind of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModuleKind {
    /// The note of a voice: pitch, gate, velocity, trigger.
    VoiceIn,
    /// The MPE expression of a voice: pressure, slide, bend.
    MpeIn,
    /// The controllers of the track: pitch bend, mod wheel, pressure, one CC.
    MidiIn,
    /// The audio input of an effect patch.
    AudioIn,
    /// The audio output of the patch.
    AudioOut,
    /// A panel knob: one of the [`KNOBS`] device parameters, in a range.
    Knob,
    /// A fixed value.
    Constant,
    /// A band-limited oscillator: saw, square, triangle, sine.
    Osc,
    /// A sine operator for FM: a pitch ratio, phase modulation and feedback.
    Operator,
    /// A wavetable oscillator with a factory table.
    Wavetable,
    /// Noise: white, pink and the noise loops of Synth v2.
    Noise,
    /// A granular player: grains of a sample of the instrument or of its input.
    Grain,
    /// A filter: state variable, ladder, diode, Sallen-Key.
    Filter,
    /// An ADSR envelope.
    Adsr,
    /// An attack-decay envelope for hits.
    Decay,
    /// A low-frequency oscillator, free or synced to the tempo.
    Lfo,
    /// A clock: gate pulses at a rate or on the tempo grid.
    Clock,
    /// A step sequencer of 16 steps.
    StepSeq,
    /// A + B.
    Add,
    /// A - B.
    Subtract,
    /// A × B.
    Multiply,
    /// In × gain + offset.
    Scale,
    /// A crossfade from A to B.
    Mix,
    /// A hard, soft or folded clip.
    Clip,
    /// A curve: power, exponent, pitch to Hz, Hz to pitch, dB to gain.
    Curve,
    /// 1 if a comparison of A and B is true, else 0.
    Compare,
    /// B if the selector is above 0.5, else A.
    Select,
    /// A glide to the input with a time.
    Slew,
    /// Holds the input at each rising edge of the trigger.
    SampleHold,
    /// The last value of an audio signal in a block, as a control signal.
    ToControl,
    /// 1 if the input is above a threshold, else 0.
    Gate,
    /// A pulse of one frame at each rising edge.
    Trigger,
    /// Counts rising edges up to a limit.
    Counter,
    /// Passes one of N pulses.
    ClockDivider,
    /// AND, OR, XOR or NOT of gates.
    Logic,
    /// A delay line with feedback and a modulated time.
    Delay,
    /// A spectral processor: blur, shift, freeze and whisper of the spectrum.
    Spectral,
    /// The Sounder reverb.
    Reverb,
    /// The Sounder echo (delay effect).
    Echo,
    /// The Sounder chorus-ensemble.
    Chorus,
    /// The Sounder phaser-flanger.
    Phaser,
    /// The Sounder compressor.
    Compressor,
    /// The Sounder EQ.
    Eq,
    /// The Sounder saturator.
    Saturator,
    /// The Sounder redux (bits and sample rate).
    Redux,
    /// A sub-patch (a macro): a graph inside a module.
    SubPatch,
    /// An input port of a sub-patch, inside the sub-patch.
    SubIn,
    /// An output port of a sub-patch, inside the sub-patch.
    SubOut,
    /// DSP code in the "Core" language (see [`crate::core`]).
    Core,
}

const fn audio(name: &'static str, default: f32) -> InPort {
    InPort {
        name,
        rate: Rate::Audio,
        default,
    }
}

const fn control(name: &'static str, default: f32) -> InPort {
    InPort {
        name,
        rate: Rate::Control,
        default,
    }
}

const fn out(name: &'static str, rate: OutRate) -> OutPort {
    OutPort { name, rate }
}

const AUDIO_OUT: [OutPort; 1] = [out("Out", OutRate::Audio)];
const SAME_OUT: [OutPort; 1] = [out("Out", OutRate::Same)];
const AB: [InPort; 2] = [audio("A", 0.0), audio("B", 0.0)];
const STEREO_IN: [InPort; 2] = [audio("L", 0.0), audio("R", 0.0)];
const STEREO_OUT: [OutPort; 2] = [out("L", OutRate::Audio), out("R", OutRate::Audio)];

/// The names of the oscillator waves, in the order of [`sounder_dsp::Waveform::ALL`].
const OSC_WAVES: [&str; 4] = ["Saw", "Square", "Triangle", "Sine"];

/// The names of the filter types.
pub const FILTER_TYPES: [&str; 7] = [
    "Low pass",
    "Band pass",
    "High pass",
    "Notch",
    "Ladder",
    "Diode",
    "Sallen-Key",
];

/// The names of the clip modes.
const CLIP_MODES: [&str; 3] = ["Hard", "Soft", "Fold"];

/// The names of the curve modes.
const CURVE_MODES: [&str; 5] = [
    "Power",
    "Exponent",
    "Pitch to Hz",
    "Hz to pitch",
    "dB to gain",
];

/// The names of the comparisons.
const COMPARE_MODES: [&str; 6] = ["A > B", "A < B", "A >= B", "A <= B", "A = B", "A != B"];

/// The names of the logic modes.
const LOGIC_MODES: [&str; 4] = ["AND", "OR", "XOR", "NOT A"];

/// The number of steps of a step sequencer.
pub const SEQ_STEPS: usize = 16;

const OPERATOR_PARAMS: [ParamInfo; 4] = [
    ParamInfo::log("Ratio", 0.125, 32.0, 1.0, Unit::None).snapping(Snap::Factor),
    ParamInfo::linear("Detune", -50.0, 50.0, 0.0, Unit::Hertz),
    ParamInfo::linear("Feedback", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Level", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The number of samples that a patch instrument keeps for its [`ModuleKind::Grain`] modules.
pub const SAMPLES: usize = 8;

/// The names of the sources of a [`ModuleKind::Grain`]: its input or a sample.
const GRAIN_SOURCES: [&str; SAMPLES + 1] = [
    "Input", "Sample 1", "Sample 2", "Sample 3", "Sample 4", "Sample 5", "Sample 6", "Sample 7",
    "Sample 8",
];

/// The index of the source parameter of a [`ModuleKind::Grain`].
pub const GRAIN_SOURCE: usize = 0;

const GRAIN_PARAMS: [ParamInfo; 9] = [
    ParamInfo::stepped("Source", &GRAIN_SOURCES, 0),
    ParamInfo::linear("Position", 0.0, 1.0, 0.3, Unit::Percent),
    ParamInfo::linear("Spray", 0.0, 1.0, 0.1, Unit::Percent),
    ParamInfo::log("Size", 0.005, 1.0, 0.08, Unit::Seconds),
    ParamInfo::log("Density", 1.0, 200.0, 30.0, Unit::Hertz),
    ParamInfo::linear("Pitch spread", 0.0, 24.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Root", 0.0, 127.0, 60.0, Unit::Integer),
    ParamInfo::linear("Width", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Scan", -2.0, 2.0, 0.0, Unit::None),
];

/// The names of the freeze switch of a [`ModuleKind::Spectral`].
pub const OFF_ON: [&str; 2] = ["Off", "On"];

const SPECTRAL_PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Blur", 0.0, 0.99, 0.5, Unit::Percent),
    ParamInfo::linear("Shift", -24.0, 24.0, 0.0, Unit::Semitones),
    ParamInfo::stepped("Freeze", &OFF_ON, 0),
    ParamInfo::linear("Whisper", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

const OSC_PARAMS: [ParamInfo; 3] = [
    ParamInfo::stepped("Wave", &OSC_WAVES, 0),
    ParamInfo::linear("Tune", -48.0, 48.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Fine", -100.0, 100.0, 0.0, Unit::Cents),
];

/// The index of the table parameter of a wavetable module.
pub const WAVETABLE_TABLE: usize = 0;

const WAVETABLE_PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Table", 0.0, 63.0, 0.0, Unit::Integer),
    ParamInfo::linear("Position", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Tune", -48.0, 48.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Fine", -100.0, 100.0, 0.0, Unit::Cents),
];

const NOISE_PARAMS: [ParamInfo; 1] = [ParamInfo::stepped(
    "Type",
    &sounder_dsp::synth2::noise::NAMES,
    0,
)];

const FILTER_PARAMS: [ParamInfo; 3] = [
    ParamInfo::stepped("Type", &FILTER_TYPES, 0),
    ParamInfo::log("Cutoff", 20.0, 20_000.0, 1_000.0, Unit::Hertz),
    ParamInfo::linear("Resonance", 0.0, 1.0, 0.2, Unit::Percent),
];

const ADSR_PARAMS: [ParamInfo; 4] = [
    ParamInfo::log("Attack", 0.001, 10.0, 0.005, Unit::Seconds),
    ParamInfo::log("Decay", 0.001, 10.0, 0.3, Unit::Seconds),
    ParamInfo::linear("Sustain", 0.0, 1.0, 0.7, Unit::Percent),
    ParamInfo::log("Release", 0.001, 10.0, 0.3, Unit::Seconds),
];

const DECAY_PARAMS: [ParamInfo; 2] = [
    ParamInfo::log("Attack", 0.0005, 2.0, 0.001, Unit::Seconds),
    ParamInfo::log("Decay", 0.005, 10.0, 0.25, Unit::Seconds),
];

const LFO_PARAMS: [ParamInfo; 3] = [
    ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
    ParamInfo::log("Rate", 0.01, 50.0, 2.0, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
];

const CLOCK_PARAMS: [ParamInfo; 3] = [
    ParamInfo::log("Rate", 0.05, 1_000.0, 4.0, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 8),
    ParamInfo::linear("Width", 0.01, 0.99, 0.5, Unit::Percent),
];

/// The index of the step count of a step sequencer. The step values follow it.
pub const SEQ_COUNT: usize = 0;

const SEQ_PARAMS: [ParamInfo; 17] = [
    ParamInfo::linear("Steps", 1.0, 16.0, 8.0, Unit::Integer),
    ParamInfo::linear("Step 1", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 2", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 3", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 4", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 5", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 6", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 7", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 8", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 9", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 10", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 11", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 12", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 13", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 14", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 15", -1.0, 1.0, 0.0, Unit::None),
    ParamInfo::linear("Step 16", -1.0, 1.0, 0.0, Unit::None),
];

/// The largest offset of a [`ModuleKind::Scale`] and value of a [`ModuleKind::Constant`].
const VALUE_RANGE: f32 = 100_000.0;

const SCALE_PARAMS: [ParamInfo; 2] = [
    ParamInfo::linear("Gain", -1_000.0, 1_000.0, 1.0, Unit::None),
    ParamInfo::linear("Offset", -VALUE_RANGE, VALUE_RANGE, 0.0, Unit::None),
];

const CONSTANT_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Value",
    -VALUE_RANGE,
    VALUE_RANGE,
    0.0,
    Unit::None,
)];

const MIX_PARAMS: [ParamInfo; 1] = [ParamInfo::linear("Amount", 0.0, 1.0, 0.5, Unit::Percent)];

const CLIP_PARAMS: [ParamInfo; 3] = [
    ParamInfo::stepped("Mode", &CLIP_MODES, 0),
    ParamInfo::linear("Min", -VALUE_RANGE, VALUE_RANGE, -1.0, Unit::None),
    ParamInfo::linear("Max", -VALUE_RANGE, VALUE_RANGE, 1.0, Unit::None),
];

const CURVE_PARAMS: [ParamInfo; 2] = [
    ParamInfo::stepped("Mode", &CURVE_MODES, 0),
    ParamInfo::linear("Amount", -1.0, 1.0, 0.0, Unit::Percent),
];

const COMPARE_PARAMS: [ParamInfo; 1] = [ParamInfo::stepped("Mode", &COMPARE_MODES, 0)];

const SLEW_PARAMS: [ParamInfo; 1] = [ParamInfo::log("Time", 0.0001, 10.0, 0.05, Unit::Seconds)];

const GATE_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Threshold",
    -VALUE_RANGE,
    VALUE_RANGE,
    0.5,
    Unit::None,
)];

const COUNTER_PARAMS: [ParamInfo; 1] = [ParamInfo::linear("Max", 1.0, 64.0, 4.0, Unit::Integer)];

const DIVIDER_PARAMS: [ParamInfo; 1] = [ParamInfo::linear("Divide", 1.0, 64.0, 2.0, Unit::Integer)];

const LOGIC_PARAMS: [ParamInfo; 1] = [ParamInfo::stepped("Mode", &LOGIC_MODES, 0)];

/// The longest time of a [`ModuleKind::Delay`] in seconds.
pub const DELAY_MAX_SECONDS: f32 = 4.0;

const DELAY_PARAMS: [ParamInfo; 3] = [
    ParamInfo::log("Time", 0.0001, DELAY_MAX_SECONDS, 0.25, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.99, 0.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The index of the knob number of a [`ModuleKind::Knob`].
pub const KNOB_SLOT: usize = 0;

const KNOB_PARAMS: [ParamInfo; 3] = [
    ParamInfo::linear("Knob", 1.0, KNOBS as f32, 1.0, Unit::Integer),
    ParamInfo::linear("Min", -VALUE_RANGE, VALUE_RANGE, 0.0, Unit::None),
    ParamInfo::linear("Max", -VALUE_RANGE, VALUE_RANGE, 1.0, Unit::None),
];

const MIDI_PARAMS: [ParamInfo; 1] = [ParamInfo::linear("CC", 0.0, 127.0, 1.0, Unit::Integer)];

/// The index of the port number of a [`ModuleKind::SubIn`] or [`ModuleKind::SubOut`].
pub const SUB_PORT: usize = 0;

/// The largest number of ports of a sub-patch on each side.
pub const MAX_SUB_PORTS: usize = 8;

const SUB_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Port",
    1.0,
    MAX_SUB_PORTS as f32,
    1.0,
    Unit::Integer,
)];

impl ModuleKind {
    /// All kinds, in the order of the menus.
    pub const ALL: [Self; 49] = [
        Self::VoiceIn,
        Self::MpeIn,
        Self::MidiIn,
        Self::AudioIn,
        Self::AudioOut,
        Self::Knob,
        Self::Constant,
        Self::Osc,
        Self::Operator,
        Self::Wavetable,
        Self::Noise,
        Self::Grain,
        Self::Filter,
        Self::Adsr,
        Self::Decay,
        Self::Lfo,
        Self::Clock,
        Self::StepSeq,
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Scale,
        Self::Mix,
        Self::Clip,
        Self::Curve,
        Self::Compare,
        Self::Select,
        Self::Slew,
        Self::SampleHold,
        Self::ToControl,
        Self::Gate,
        Self::Trigger,
        Self::Counter,
        Self::ClockDivider,
        Self::Logic,
        Self::Delay,
        Self::Spectral,
        Self::Reverb,
        Self::Echo,
        Self::Chorus,
        Self::Phaser,
        Self::Compressor,
        Self::Eq,
        Self::Saturator,
        Self::Redux,
        Self::SubPatch,
        Self::SubIn,
        Self::SubOut,
        Self::Core,
    ];

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::VoiceIn => "voice",
            Self::MpeIn => "mpe",
            Self::MidiIn => "midi",
            Self::AudioIn => "in",
            Self::AudioOut => "out",
            Self::Knob => "knob",
            Self::Constant => "const",
            Self::Osc => "osc",
            Self::Operator => "operator",
            Self::Wavetable => "wavetable",
            Self::Noise => "noise",
            Self::Grain => "grain",
            Self::Filter => "filter",
            Self::Adsr => "adsr",
            Self::Decay => "decay",
            Self::Lfo => "lfo",
            Self::Clock => "clock",
            Self::StepSeq => "seq",
            Self::Add => "add",
            Self::Subtract => "sub",
            Self::Multiply => "mul",
            Self::Scale => "scale",
            Self::Mix => "mix",
            Self::Clip => "clip",
            Self::Curve => "curve",
            Self::Compare => "compare",
            Self::Select => "select",
            Self::Slew => "slew",
            Self::SampleHold => "hold",
            Self::ToControl => "tocontrol",
            Self::Gate => "gate",
            Self::Trigger => "trigger",
            Self::Counter => "counter",
            Self::ClockDivider => "divider",
            Self::Logic => "logic",
            Self::Delay => "delay",
            Self::Spectral => "spectral",
            Self::Reverb => "reverb",
            Self::Echo => "echo",
            Self::Chorus => "chorus",
            Self::Phaser => "phaser",
            Self::Compressor => "compressor",
            Self::Eq => "eq",
            Self::Saturator => "saturator",
            Self::Redux => "redux",
            Self::SubPatch => "subpatch",
            Self::SubIn => "subin",
            Self::SubOut => "subout",
            Self::Core => "core",
        }
    }

    /// Read a lower-case name (see [`Self::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.to_ascii_lowercase();
        Self::ALL.into_iter().find(|k| k.label() == text)
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::VoiceIn => "Voice in",
            Self::MpeIn => "MPE in",
            Self::MidiIn => "MIDI in",
            Self::AudioIn => "Audio in",
            Self::AudioOut => "Audio out",
            Self::Knob => "Knob",
            Self::Constant => "Constant",
            Self::Osc => "Oscillator",
            Self::Operator => "FM operator",
            Self::Wavetable => "Wavetable",
            Self::Noise => "Noise",
            Self::Grain => "Granular",
            Self::Filter => "Filter",
            Self::Adsr => "ADSR",
            Self::Decay => "Decay envelope",
            Self::Lfo => "LFO",
            Self::Clock => "Clock",
            Self::StepSeq => "Step sequencer",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Multiply => "Multiply",
            Self::Scale => "Scale",
            Self::Mix => "Mix",
            Self::Clip => "Clip",
            Self::Curve => "Curve",
            Self::Compare => "Compare",
            Self::Select => "Select",
            Self::Slew => "Slew",
            Self::SampleHold => "Sample and hold",
            Self::ToControl => "To control",
            Self::Gate => "Gate",
            Self::Trigger => "Trigger",
            Self::Counter => "Counter",
            Self::ClockDivider => "Clock divider",
            Self::Logic => "Logic",
            Self::Delay => "Delay",
            Self::Spectral => "Spectral",
            Self::Reverb => "Reverb",
            Self::Echo => "Echo",
            Self::Chorus => "Chorus-ensemble",
            Self::Phaser => "Phaser-flanger",
            Self::Compressor => "Compressor",
            Self::Eq => "EQ",
            Self::Saturator => "Saturator",
            Self::Redux => "Redux",
            Self::SubPatch => "Sub-patch",
            Self::SubIn => "Sub-patch input",
            Self::SubOut => "Sub-patch output",
            Self::Core => "Core code",
        }
    }

    /// The group in the menus.
    pub fn category(self) -> Category {
        match self {
            Self::VoiceIn
            | Self::MpeIn
            | Self::MidiIn
            | Self::AudioIn
            | Self::AudioOut
            | Self::Knob
            | Self::Constant => Category::Io,
            Self::Osc | Self::Operator | Self::Wavetable | Self::Noise | Self::Grain => {
                Category::Source
            }
            Self::Filter => Category::Filter,
            Self::Adsr | Self::Decay => Category::Envelope,
            Self::Lfo | Self::Clock | Self::StepSeq => Category::Modulation,
            Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Scale
            | Self::Mix
            | Self::Clip
            | Self::Curve
            | Self::Compare
            | Self::Select
            | Self::Slew
            | Self::SampleHold
            | Self::ToControl => Category::Math,
            Self::Gate | Self::Trigger | Self::Counter | Self::ClockDivider | Self::Logic => {
                Category::Logic
            }
            Self::Delay => Category::Delay,
            Self::Spectral => Category::Spectral,
            Self::Reverb
            | Self::Echo
            | Self::Chorus
            | Self::Phaser
            | Self::Compressor
            | Self::Eq
            | Self::Saturator
            | Self::Redux => Category::Effect,
            Self::SubPatch | Self::SubIn | Self::SubOut => Category::Structure,
            Self::Core => Category::Core,
        }
    }

    /// How the kind runs for the voices.
    pub fn voice_mode(self) -> VoiceMode {
        match self {
            Self::VoiceIn | Self::MpeIn => VoiceMode::Poly,
            Self::MidiIn | Self::AudioIn | Self::AudioOut | Self::Knob => VoiceMode::Mono,
            kind if kind.category() == Category::Effect => VoiceMode::Mono,
            _ => VoiceMode::Auto,
        }
    }

    /// Tell if the kind is a Sounder effect (stereo in and out).
    pub fn is_effect(self) -> bool {
        self.category() == Category::Effect
    }

    /// The input ports. [`Self::Core`] and [`Self::SubPatch`] have ports
    /// from their code or their graph: see [`crate::model::Module::inputs`].
    pub fn inputs(self) -> &'static [InPort] {
        const OSC: [InPort; 3] = [audio("Pitch", 60.0), audio("FM", 0.0), audio("Sync", 0.0)];
        const WAVETABLE: [InPort; 3] = [
            audio("Pitch", 60.0),
            audio("Position", 0.0),
            audio("FM", 0.0),
        ];
        const FILTER: [InPort; 3] = [
            audio("In", 0.0),
            audio("Cutoff", 0.0),
            audio("Resonance", 0.0),
        ];
        const ADSR: [InPort; 2] = [audio("Gate", 0.0), audio("Retrigger", 0.0)];
        const LFO: [InPort; 2] = [control("Rate", 0.0), control("Reset", 0.0)];
        const SEQ: [InPort; 2] = [audio("Clock", 0.0), audio("Reset", 0.0)];
        const IN: [InPort; 1] = [audio("In", 0.0)];
        const MIX: [InPort; 3] = [audio("A", 0.0), audio("B", 0.0), audio("Amount", 0.0)];
        const SELECT: [InPort; 3] = [audio("Select", 0.0), audio("A", 0.0), audio("B", 0.0)];
        const HOLD: [InPort; 2] = [audio("In", 0.0), audio("Trigger", 0.0)];
        const COUNTER: [InPort; 2] = [audio("Trigger", 0.0), audio("Reset", 0.0)];
        const DELAY: [InPort; 2] = [audio("In", 0.0), audio("Time", 0.0)];
        const DECAY: [InPort; 1] = [audio("Trigger", 0.0)];
        const DIVIDER: [InPort; 2] = [audio("Clock", 0.0), audio("Reset", 0.0)];
        const OPERATOR: [InPort; 4] = [
            audio("Pitch", 60.0),
            audio("PM", 0.0),
            audio("Amp", 1.0),
            audio("Feedback", 0.0),
        ];
        const GRAIN: [InPort; 7] = [
            audio("Pitch", 60.0),
            audio("Position", 0.0),
            audio("In", 0.0),
            audio("Trigger", 0.0),
            audio("Spray", 0.0),
            audio("Size", 0.0),
            audio("Density", 0.0),
        ];
        const SPECTRAL: [InPort; 6] = [
            audio("In", 0.0),
            audio("Freeze", 0.0),
            audio("Blur", 0.0),
            audio("Shift", 0.0),
            audio("Whisper", 0.0),
            audio("Mix", 0.0),
        ];
        match self {
            Self::VoiceIn
            | Self::MpeIn
            | Self::MidiIn
            | Self::AudioIn
            | Self::Knob
            | Self::Constant
            | Self::Noise
            | Self::Clock
            | Self::SubIn
            | Self::SubPatch
            | Self::Core => &[],
            Self::AudioOut => &STEREO_IN,
            Self::Osc => &OSC,
            Self::Operator => &OPERATOR,
            Self::Grain => &GRAIN,
            Self::Spectral => &SPECTRAL,
            Self::Wavetable => &WAVETABLE,
            Self::Filter => &FILTER,
            Self::Adsr => &ADSR,
            Self::Decay => &DECAY,
            Self::Lfo => &LFO,
            Self::StepSeq => &SEQ,
            Self::Add | Self::Subtract | Self::Multiply | Self::Compare | Self::Logic => &AB,
            Self::Scale
            | Self::Clip
            | Self::Curve
            | Self::Slew
            | Self::ToControl
            | Self::Gate
            | Self::Trigger
            | Self::SubOut => &IN,
            Self::Mix => &MIX,
            Self::Select => &SELECT,
            Self::SampleHold => &HOLD,
            Self::Counter => &COUNTER,
            Self::ClockDivider => &DIVIDER,
            Self::Delay => &DELAY,
            kind if kind.is_effect() => &STEREO_IN,
            _ => &[],
        }
    }

    /// The output ports. [`Self::Core`] and [`Self::SubPatch`] have ports
    /// from their code or their graph: see [`crate::model::Module::outputs`].
    pub fn outputs(self) -> &'static [OutPort] {
        const VOICE: [OutPort; 4] = [
            out("Pitch", OutRate::Control),
            out("Gate", OutRate::Control),
            out("Velocity", OutRate::Control),
            out("Trigger", OutRate::Control),
        ];
        const MPE: [OutPort; 3] = [
            out("Pressure", OutRate::Control),
            out("Slide", OutRate::Control),
            out("Bend", OutRate::Control),
        ];
        const MIDI: [OutPort; 4] = [
            out("Bend", OutRate::Control),
            out("Mod wheel", OutRate::Control),
            out("Pressure", OutRate::Control),
            out("CC", OutRate::Control),
        ];
        const CONTROL_OUT: [OutPort; 1] = [out("Out", OutRate::Control)];
        const SEQ: [OutPort; 2] = [out("Value", OutRate::Same), out("Step", OutRate::Same)];
        match self {
            Self::VoiceIn => &VOICE,
            Self::MpeIn => &MPE,
            Self::MidiIn => &MIDI,
            Self::AudioIn => &STEREO_OUT,
            Self::AudioOut | Self::SubOut | Self::SubPatch | Self::Core => &[],
            Self::Knob | Self::Constant | Self::Lfo | Self::ToControl => &CONTROL_OUT,
            Self::Osc
            | Self::Operator
            | Self::Spectral
            | Self::Wavetable
            | Self::Noise
            | Self::Filter
            | Self::Adsr
            | Self::Decay
            | Self::Clock
            | Self::Delay => &AUDIO_OUT,
            Self::StepSeq => &SEQ,
            Self::Grain => &STEREO_OUT,
            Self::SubIn => &SAME_OUT,
            kind if kind.is_effect() => &STEREO_OUT,
            _ => &SAME_OUT,
        }
    }

    /// The parameters. A [`Self::Core`] module has the params of its code.
    pub fn params(self) -> &'static [ParamInfo] {
        match self {
            Self::MidiIn => &MIDI_PARAMS,
            Self::Knob => &KNOB_PARAMS,
            Self::Constant => &CONSTANT_PARAMS,
            Self::Osc => &OSC_PARAMS,
            Self::Operator => &OPERATOR_PARAMS,
            Self::Grain => &GRAIN_PARAMS,
            Self::Spectral => &SPECTRAL_PARAMS,
            Self::Wavetable => &WAVETABLE_PARAMS,
            Self::Noise => &NOISE_PARAMS,
            Self::Filter => &FILTER_PARAMS,
            Self::Adsr => &ADSR_PARAMS,
            Self::Decay => &DECAY_PARAMS,
            Self::Lfo => &LFO_PARAMS,
            Self::Clock => &CLOCK_PARAMS,
            Self::StepSeq => &SEQ_PARAMS,
            Self::Scale => &SCALE_PARAMS,
            Self::Mix => &MIX_PARAMS,
            Self::Clip => &CLIP_PARAMS,
            Self::Curve => &CURVE_PARAMS,
            Self::Compare => &COMPARE_PARAMS,
            Self::Slew => &SLEW_PARAMS,
            Self::Gate => &GATE_PARAMS,
            Self::Counter => &COUNTER_PARAMS,
            Self::ClockDivider => &DIVIDER_PARAMS,
            Self::Logic => &LOGIC_PARAMS,
            Self::Delay => &DELAY_PARAMS,
            Self::Reverb => &reverb::CLASSIC_PARAMS,
            Self::Echo => &echo::OLD_PARAMS,
            Self::Chorus => &ensemble::OLD_PARAMS,
            Self::Phaser => &phaser::OLD_PARAMS,
            Self::Compressor => &compressor::OLD_PARAMS,
            Self::Eq => &eq::OLD_PARAMS,
            Self::Saturator => &saturator::OLD_PARAMS,
            Self::Redux => &redux::OLD_PARAMS,
            Self::SubIn | Self::SubOut => &SUB_PARAMS,
            Self::VoiceIn
            | Self::MpeIn
            | Self::AudioIn
            | Self::AudioOut
            | Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Select
            | Self::SampleHold
            | Self::ToControl
            | Self::Trigger
            | Self::SubPatch
            | Self::Core => &[],
        }
    }

    /// The parameters that change what the module makes at its start (the
    /// table of a wavetable). A change needs a new program with a fade.
    pub fn structural_params(self) -> &'static [usize] {
        match self {
            Self::Wavetable => &[WAVETABLE_TABLE],
            _ => &[],
        }
    }

    /// Tell if the kind makes sound or events without a note: then an
    /// instrument with it must not sleep.
    pub fn runs_free(self) -> bool {
        matches!(self, Self::Clock | Self::Lfo | Self::AudioIn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_parse_their_labels_and_have_defaults_in_range() {
        for kind in ModuleKind::ALL {
            assert_eq!(ModuleKind::parse(kind.label()), Some(kind));
            for info in kind.params() {
                assert!(
                    info.min <= info.default && info.default <= info.max,
                    "{kind:?}"
                );
            }
        }
        assert_eq!(ModuleKind::parse("OSC"), Some(ModuleKind::Osc));
        assert_eq!(ModuleKind::parse("flute"), None);
    }
}

//! The drum machine: 16 pads, each with a sample or a synthesized drum voice.
//!
//! Each pad has a MIDI note, a voice, an ADSR envelope, a filter, drive, level,
//! pan, a send and an output. A pad in a choke group stops the other pads of
//! the group. A pad can play to the main output of the instrument or to its
//! own effect chain (see [`DrumMachine::next_frame_pads`]).
//!
//! [`pad_param`] gives the index of a pad parameter. The list has the older
//! parameters of all pads, the output volume of the instrument, the mute and
//! the solo of each pad (see [`mute_param`] and [`solo_param`]), then the newer
//! parameters of all pads. So the index of a parameter never changes.
//!
//! A pad plays the part of its sample between [`START`] and [`END`], whichever
//! of the two is the lower one. Both count in the play direction: with
//! [`REVERSE`], the start is at the last frame of the sample. If both have the
//! same value, the pad is silent. [`START`], [`END`] and the pitch envelope act
//! on the next hit: a hit that sounds keeps its values, so a change has no click.
//!
//! A pad is silent when its mute is on, or when another pad has a solo and it
//! has none. The notes of a silent pad do nothing: they do not sound, and they
//! do not choke other pads.

use std::sync::{Arc, LazyLock};

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_core::midi::NoteOffsets;

use crate::device::Device;
use crate::envelope::{Adsr, Stage, curve_coefficient};
use crate::filter::Svf;
use crate::instrument::{Instrument, velocity_gain};
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::smoothed::SmoothedValue;

/// The number of pads.
pub const PADS: usize = 16;

/// The number of voices for all pads together.
pub const VOICES: usize = 32;

/// The highest number of return tracks that a pad can play to.
pub const MAX_RETURNS: usize = 8;

/// The note of pad 1 in the default map (the General MIDI bass drum).
pub const FIRST_NOTE: u8 = 36;

/// Pad parameter: the MIDI note that plays the pad.
pub const NOTE: usize = 0;
/// Pad parameter: the voice, a step of [`VOICE_NAMES`].
pub const VOICE: usize = 1;
/// Pad parameter: the tune in semitones.
pub const TUNE: usize = 2;
/// Pad parameter: the start position in the sample, from 0 to 1.
pub const START: usize = 3;
/// Pad parameter: the attack time in seconds.
pub const ATTACK: usize = 4;
/// Pad parameter: the decay time in seconds.
pub const DECAY: usize = 5;
/// Pad parameter: the sustain level, from 0 to 1.
pub const SUSTAIN: usize = 6;
/// Pad parameter: the release time in seconds.
pub const RELEASE: usize = 7;
/// Pad parameter: the tone of a synthesized voice, from 0 to 1.
pub const TONE: usize = 8;
/// Pad parameter: the filter type, a step of [`FILTER_NAMES`].
pub const FILTER: usize = 9;
/// Pad parameter: the filter cutoff in Hz.
pub const CUTOFF: usize = 10;
/// Pad parameter: the filter resonance, from 0 to 1.
pub const RESONANCE: usize = 11;
/// Pad parameter: the drive in dB.
pub const DRIVE: usize = 12;
/// Pad parameter: the level in dB.
pub const LEVEL: usize = 13;
/// Pad parameter: the pan, from -1 (left) to 1 (right).
pub const PAN: usize = 14;
/// Pad parameter: the send level, from 0 to 1.
pub const SEND: usize = 15;
/// Pad parameter: the return track of the send, a step of [`RETURN_NAMES`].
pub const SEND_TO: usize = 16;
/// Pad parameter: the output, a step of [`OUTPUT_NAMES`].
pub const OUTPUT: usize = 17;
/// Pad parameter: reverse playback of the sample (0 or 1).
pub const REVERSE: usize = 18;
/// Pad parameter: the effect of the velocity on the level, from 0 to 1.
pub const VELOCITY_LEVEL: usize = 19;
/// Pad parameter: the effect of the velocity on the filter cutoff, from 0 to 1.
pub const VELOCITY_FILTER: usize = 20;
/// Pad parameter: the choke group, a step of [`CHOKE_NAMES`] (0 is none).
pub const CHOKE: usize = 21;
/// Pad parameter: the play mode, a step of [`MODE_NAMES`].
///
/// A one-shot pad ignores the note end: a synthesized voice releases after
/// its decay, a sample plays at the sustain level to its end.
pub const MODE: usize = 22;
/// Pad parameter: the end position in the sample, from 0 to 1.
pub const END: usize = 23;
/// Pad parameter: the pitch at the start of a hit in semitones, added to the
/// tune. It goes back to the tune in [`PITCH_TIME`].
pub const PITCH_AMOUNT: usize = 24;
/// Pad parameter: the time of the pitch envelope in seconds.
pub const PITCH_TIME: usize = 25;

/// The number of parameters of each pad.
pub const PAD_PARAMS: usize = 26;

/// The number of the older pad parameters: they are before [`VOLUME`], the
/// others after the mutes and the solos.
const OLD_PAD_PARAMS: usize = 23;

/// The number of the newer pad parameters.
const NEW_PAD_PARAMS: usize = PAD_PARAMS - OLD_PAD_PARAMS;

/// Parameter index: the output volume of the instrument in dB.
pub const VOLUME: usize = PADS * OLD_PAD_PARAMS;

/// The index of the first of the newer pad parameters.
const NEW_PARAMS: usize = VOLUME + 1 + 2 * PADS;

/// The number of parameters.
pub const PARAM_COUNT: usize = NEW_PARAMS + PADS * NEW_PAD_PARAMS;

/// The names of the pad voices.
pub const VOICE_NAMES: [&str; 10] = [
    "Sample",
    "Kick",
    "Snare",
    "Clap",
    "Closed hat",
    "Open hat",
    "Tom",
    "Rim",
    "Cymbal",
    "Noise",
];

/// The names of the filter types.
pub const FILTER_NAMES: [&str; 4] = ["Off", "Low pass", "High pass", "Band pass"];

/// The names of the return tracks that a send can go to.
pub const RETURN_NAMES: [&str; MAX_RETURNS] = [
    "Return 1", "Return 2", "Return 3", "Return 4", "Return 5", "Return 6", "Return 7", "Return 8",
];

/// The names of the pad outputs: the instrument output or the effect chain of the pad.
pub const OUTPUT_NAMES: [&str; 2] = ["Main", "Pad chain"];

/// The names of the choke groups.
pub const CHOKE_NAMES: [&str; 9] = ["None", "1", "2", "3", "4", "5", "6", "7", "8"];

/// The names of the play modes. A one-shot pad ignores the note end.
pub const MODE_NAMES: [&str; 2] = ["One-shot", "Gate"];

const OFF_ON: [&str; 2] = ["Off", "On"];

/// The voice of each pad in the default kit: the General MIDI drum map from note 36.
pub const DEFAULT_VOICES: [Voice; PADS] = [
    Voice::Kick,
    Voice::Rim,
    Voice::Snare,
    Voice::Clap,
    Voice::Snare,
    Voice::Tom,
    Voice::ClosedHat,
    Voice::Tom,
    Voice::ClosedHat,
    Voice::Tom,
    Voice::OpenHat,
    Voice::Tom,
    Voice::Tom,
    Voice::Cymbal,
    Voice::Tom,
    Voice::Cymbal,
];

/// The tune of each pad in the default kit, in semitones: the toms go up.
const DEFAULT_TUNES: [f32; PADS] = [
    0.0, 0.0, 0.0, 0.0, 3.0, -5.0, 0.0, -2.0, 0.0, 0.0, 0.0, 2.0, 4.0, 0.0, 7.0, -3.0,
];

/// The fade before the end of the part of the sample, in seconds. A part that does not end in silence has no click.
const END_FADE_SECONDS: f32 = 0.002;

/// The pitch envelope ends under this change in octaves (0.1 cent).
const BEND_END: f32 = 1e-4;

/// The length of the volume ramp in seconds.
const VOLUME_RAMP_SECONDS: f32 = 0.02;

/// The number of octaves that the cutoff goes down at velocity 1 with a velocity effect of 1.
const VELOCITY_FILTER_OCTAVES: f32 = 4.0;

/// The base frequencies of the six square waves of the metal voices (hats and cymbal), in Hz.
const METAL_FREQUENCIES: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

/// A pad voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// The sample of the pad.
    Sample,
    /// A sine with a fast pitch drop.
    Kick,
    /// Two sines and noise.
    Snare,
    /// Band-pass noise in four short bursts.
    Clap,
    /// Six square waves through a high-pass filter, short.
    ClosedHat,
    /// Six square waves through a high-pass filter, long.
    OpenHat,
    /// A sine with a small pitch drop.
    Tom,
    /// Two high sines, short.
    Rim,
    /// Six square waves and noise through a high-pass filter, long.
    Cymbal,
    /// White noise.
    Noise,
}

impl Voice {
    const ALL: [Self; 10] = [
        Self::Sample,
        Self::Kick,
        Self::Snare,
        Self::Clap,
        Self::ClosedHat,
        Self::OpenHat,
        Self::Tom,
        Self::Rim,
        Self::Cymbal,
        Self::Noise,
    ];

    /// Give the voice of a parameter value (a step of [`VOICE_NAMES`]).
    pub fn from_value(value: f32) -> Self {
        Self::ALL[(value.round().max(0.0) as usize).min(Self::ALL.len() - 1)]
    }

    /// The parameter value of the voice.
    pub fn value(self) -> f32 {
        Self::ALL.iter().position(|v| *v == self).unwrap_or(0) as f32
    }

    /// The default decay time of the voice in seconds.
    fn default_decay(self) -> f32 {
        match self {
            Self::Sample => 2.0,
            Self::Kick => 0.5,
            Self::Snare => 0.25,
            Self::Clap => 0.3,
            Self::ClosedHat => 0.06,
            Self::OpenHat => 0.4,
            Self::Tom => 0.4,
            Self::Rim => 0.05,
            Self::Cymbal => 1.2,
            Self::Noise => 0.3,
        }
    }
}

/// Give the index of parameter `param` (for example [`TUNE`]) of pad `pad`.
pub const fn pad_param(pad: usize, param: usize) -> usize {
    if param < OLD_PAD_PARAMS {
        pad * OLD_PAD_PARAMS + param
    } else {
        NEW_PARAMS + pad * NEW_PAD_PARAMS + param - OLD_PAD_PARAMS
    }
}

/// Give the pad and the pad parameter (for example [`TUNE`]) of parameter
/// `index`: the inverse of [`pad_param`]. `None` for [`VOLUME`], a mute and a solo.
pub const fn split_pad_param(index: usize) -> Option<(usize, usize)> {
    if index < VOLUME {
        Some((index / OLD_PAD_PARAMS, index % OLD_PAD_PARAMS))
    } else if index >= NEW_PARAMS && index < PARAM_COUNT {
        let new = index - NEW_PARAMS;
        Some((new / NEW_PAD_PARAMS, OLD_PAD_PARAMS + new % NEW_PAD_PARAMS))
    } else {
        None
    }
}

/// Give the values of the parameters of pad `pad` in the order of the pad
/// parameters. `values` has a value for each parameter of the drum machine.
fn pad_values(values: &[f32; PARAM_COUNT], pad: usize) -> [f32; PAD_PARAMS] {
    std::array::from_fn(|param| values[pad_param(pad, param)])
}

/// Give the index of the mute parameter (0 or 1) of pad `pad`.
///
/// The mutes and the solos come after [`VOLUME`]: the indices of the other
/// parameters are the same as in older projects.
pub const fn mute_param(pad: usize) -> usize {
    VOLUME + 1 + 2 * pad
}

/// Give the index of the solo parameter (0 or 1) of pad `pad`.
pub const fn solo_param(pad: usize) -> usize {
    mute_param(pad) + 1
}

/// Tell if parameter `index` is the mute or the solo of a pad.
pub const fn is_pad_mute(index: usize) -> bool {
    index > VOLUME && index < NEW_PARAMS
}

/// Give the pad of parameter `index`, or `None` for [`VOLUME`].
pub const fn pad_of_param(index: usize) -> Option<usize> {
    if is_pad_mute(index) {
        return Some((index - VOLUME - 1) / 2);
    }
    match split_pad_param(index) {
        Some((pad, _)) => Some(pad),
        None => None,
    }
}

/// The mutes and the solos of all pads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PadMutes {
    /// The pads with a mute.
    pub muted: [bool; PADS],
    /// The pads with a solo.
    pub soloed: [bool; PADS],
}

impl PadMutes {
    /// Read the mutes and the solos from parameter values in index order. A
    /// value that is missing is off.
    pub fn of(values: &[f32]) -> Self {
        let on = |index: usize| values.get(index).is_some_and(|v| *v >= 0.5);
        Self {
            muted: std::array::from_fn(|pad| on(mute_param(pad))),
            soloed: std::array::from_fn(|pad| on(solo_param(pad))),
        }
    }

    /// Tell if a pad has a mute or a solo.
    pub fn any(&self) -> bool {
        self.muted.contains(&true) || self.soloed.contains(&true)
    }

    /// Tell for each pad if its notes are silent: the pad has a mute, or
    /// another pad has a solo and this pad has none.
    pub fn silent(&self) -> [bool; PADS] {
        let solo = self.soloed.contains(&true);
        std::array::from_fn(|pad| self.muted[pad] || (solo && !self.soloed[pad]))
    }
}

/// The parameters of the drum machine, in index order.
///
/// The names start with the pad number, for example "Pad 3 Tune". The list is
/// made one time. Its names live until the program ends.
pub fn params() -> &'static [ParamInfo] {
    static PARAMS: LazyLock<Vec<ParamInfo>> = LazyLock::new(|| {
        let mut list = Vec::with_capacity(PARAM_COUNT);
        let add = |list: &mut Vec<ParamInfo>, new: bool| {
            for (pad, voice) in DEFAULT_VOICES.into_iter().enumerate() {
                let infos = pad_params(pad, voice);
                let (old, newer) = infos.split_at(OLD_PAD_PARAMS);
                for info in if new { newer } else { old } {
                    let name = format!("Pad {} {}", pad + 1, info.name);
                    let name: &'static str = Box::leak(name.into());
                    list.push(ParamInfo { name, ..*info });
                }
            }
        };
        add(&mut list, false);
        // -6 dB: all pads together stay below full scale in most patterns.
        list.push(ParamInfo::linear(
            "Volume",
            -48.0,
            6.0,
            -6.0,
            Unit::Decibels,
        ));
        for pad in 1..=PADS {
            for name in ["Mute", "Solo"] {
                let name: &'static str = Box::leak(format!("Pad {pad} {name}").into());
                list.push(ParamInfo::stepped(name, &OFF_ON, 0));
            }
        }
        add(&mut list, true);
        list
    });
    &PARAMS
}

/// Give the parameters of one pad without the pad number in the names.
fn pad_params(pad: usize, voice: Voice) -> [ParamInfo; PAD_PARAMS] {
    [
        ParamInfo::linear(
            "Note",
            0.0,
            127.0,
            f32::from(FIRST_NOTE) + pad as f32,
            Unit::Note,
        ),
        ParamInfo::stepped("Voice", &VOICE_NAMES, voice.value() as u8),
        ParamInfo::linear("Tune", -24.0, 24.0, DEFAULT_TUNES[pad], Unit::Semitones),
        ParamInfo::linear("Start", 0.0, 1.0, 0.0, Unit::Percent),
        ParamInfo::log("Attack", 0.0005, 2.0, 0.0005, Unit::Seconds),
        ParamInfo::log("Decay", 0.01, 5.0, voice.default_decay(), Unit::Seconds),
        ParamInfo::linear("Sustain", 0.0, 1.0, 0.0, Unit::Percent),
        ParamInfo::log("Release", 0.005, 5.0, 0.05, Unit::Seconds),
        ParamInfo::linear("Tone", 0.0, 1.0, 0.5, Unit::Percent),
        ParamInfo::stepped("Filter", &FILTER_NAMES, 0),
        ParamInfo::log("Cutoff", 20.0, 20_000.0, 8_000.0, Unit::Hertz),
        ParamInfo::linear("Resonance", 0.0, 1.0, 0.1, Unit::Percent),
        ParamInfo::linear("Drive", 0.0, 24.0, 0.0, Unit::Decibels),
        ParamInfo::linear("Level", -48.0, 12.0, 0.0, Unit::Decibels),
        ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent),
        ParamInfo::linear("Send", 0.0, 1.0, 0.0, Unit::Percent),
        ParamInfo::stepped("Send to", &RETURN_NAMES, 0),
        ParamInfo::stepped("Output", &OUTPUT_NAMES, 0),
        ParamInfo::stepped("Reverse", &OFF_ON, 0),
        ParamInfo::linear("Velocity to level", 0.0, 1.0, 1.0, Unit::Percent),
        ParamInfo::linear("Velocity to filter", 0.0, 1.0, 0.0, Unit::Percent),
        // The closed hats (pads 7 and 9) stop the open hat (pad 11), as in the General MIDI map.
        ParamInfo::stepped(
            "Choke",
            &CHOKE_NAMES,
            if matches!(pad, 6 | 8 | 10) { 1 } else { 0 },
        ),
        ParamInfo::stepped("Mode", &MODE_NAMES, 0),
        ParamInfo::linear("End", 0.0, 1.0, 1.0, Unit::Percent),
        ParamInfo::linear("Pitch envelope", -48.0, 48.0, 0.0, Unit::Semitones),
        ParamInfo::log("Pitch envelope time", 0.005, 2.0, 0.1, Unit::Seconds),
    ]
}

/// The values of a pad that the voices read, calculated from the parameters.
#[derive(Debug, Clone, Copy)]
struct Pad {
    voice: Voice,
    /// The speed factor from the tune.
    speed: f32,
    tone: f32,
    filter: u8,
    cutoff: f32,
    resonance: f32,
    /// The drive gain, or 1 for no drive.
    drive: f32,
    /// The gain from the level.
    level: f32,
    /// The pan, from -1 to 1.
    pan: f32,
    send: f32,
    send_to: usize,
    /// Tells if the pad plays to its effect chain.
    chain: bool,
    reverse: bool,
    velocity_level: f32,
    velocity_filter: f32,
    choke: u8,
    gate: bool,
}

impl Pad {
    fn new(values: &[f32]) -> Self {
        let step = |index: usize| values[index].round().max(0.0) as usize;
        Self {
            voice: Voice::from_value(values[VOICE]),
            speed: 2.0_f32.powf(values[TUNE] / 12.0),
            tone: values[TONE],
            filter: step(FILTER) as u8,
            cutoff: values[CUTOFF],
            resonance: values[RESONANCE],
            drive: db_to_gain(values[DRIVE]),
            level: db_to_gain(values[LEVEL]),
            pan: values[PAN],
            send: values[SEND],
            send_to: step(SEND_TO),
            chain: step(OUTPUT) == 1,
            reverse: values[REVERSE] >= 0.5,
            velocity_level: values[VELOCITY_LEVEL],
            velocity_filter: values[VELOCITY_FILTER],
            choke: step(CHOKE) as u8,
            gate: step(MODE) == 1,
        }
    }

    /// Give the left and right gain of a note with a pan change of `pan` percent.
    fn gains(&self, pan: i8) -> (f32, f32) {
        let pan = (self.pan + f32::from(pan) / 100.0).clamp(-1.0, 1.0);
        let (left, right) = constant_power_pan(pan);
        (left * self.level, right * self.level)
    }
}

/// Set the envelope of a voice from the parameter values of its pad and the
/// decay change of its note.
fn set_envelope(voice: &mut DrumVoice, values: &[f32]) {
    voice.amp.set(
        values[ATTACK],
        values[DECAY] * voice.offsets.decay_factor(),
        values[SUSTAIN],
        values[RELEASE],
    );
}

/// The state of a synthesized voice.
#[derive(Debug, Clone, Copy, Default)]
struct SynthState {
    /// The phases of the oscillators, from 0 to 1.
    phases: [f32; 6],
    /// An envelope that goes from 1 to 0: the pitch drop or the tone part.
    env: f32,
    /// The factor of `env` for each sample.
    env_coefficient: f32,
    /// The samples since the voice start.
    time: u32,
    /// The filter of the voice (the band pass of the clap, the high pass of the metal voices).
    filter: Svf,
}

/// One voice of the drum machine.
#[derive(Debug, Clone, Copy)]
struct DrumVoice {
    pad: usize,
    amp: Adsr,
    /// The gain from the velocity.
    velocity: f32,
    /// The cutoff factor from the velocity.
    cutoff_factor: f32,
    /// Tells if the note is held (only gate pads use it).
    held: bool,
    /// The start order: a higher value is a newer note.
    age: u64,
    /// The read position in the sample, in frames.
    position: f64,
    /// The first and the last position that the hit plays, in frames.
    part: (f64, f64),
    /// The change of the pitch envelope now, in octaves. 0 after its end.
    bend: f32,
    /// The factor of `bend` for each sample.
    bend_coefficient: f32,
    synth: SynthState,
    /// The pad filter for the left and the right channel.
    filters: [Svf; 2],
    /// The changes of the note against the pad.
    offsets: NoteOffsets,
    /// The speed factor from the pitch change of the note.
    speed: f32,
    /// The left and right gain from the level and the pan of the pad and the pan change of the note.
    gains: (f32, f32),
    /// The voice type of a hit that fades out after a sample change: it plays the
    /// sample in [`DrumMachine::leaving`]. `None` for a hit of the current sample.
    leaving: Option<Voice>,
}

/// A small white noise generator (xorshift32).
#[derive(Debug, Clone, Copy)]
struct Noise(u32);

impl Noise {
    /// Give the next value from -1 to 1.
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// The drum machine. See the module documentation.
pub struct DrumMachine {
    sample_rate: f32,
    params: [f32; PARAM_COUNT],
    pads: [Pad; PADS],
    /// The pads whose notes do not sound (see [`PadMutes::silent`]).
    silent: [bool; PADS],
    samples: [Option<Arc<AudioBuffer>>; PADS],
    /// The last sample of each pad, for the hits that fade out after a change.
    leaving: [Option<Arc<AudioBuffer>>; PADS],
    /// The pad of each MIDI note, or `None`.
    note_map: [Option<u8>; 128],
    voices: [DrumVoice; VOICES],
    clock: u64,
    volume: SmoothedValue,
    end_fade: f64,
    noise: Noise,
    /// The pads that started a hit since the last [`Instrument::take_pad_hits`].
    hits: u16,
}

// Each pad has a bit in the hits.
const _: () = assert!(PADS <= u16::BITS as usize);

impl DrumMachine {
    /// Make a drum machine for a sample rate in Hz with parameter values in index order.
    ///
    /// `samples` has the sample of each pad. A sample must have the same sample
    /// rate. A pad with the voice "Sample" and no sample is silent.
    pub fn new(
        sample_rate: f32,
        values: &[f32],
        samples: [Option<Arc<AudioBuffer>>; PADS],
    ) -> Self {
        let infos = params();
        let params: [f32; PARAM_COUNT] = std::array::from_fn(|i| {
            infos[i].clamp(values.get(i).copied().unwrap_or(infos[i].default))
        });
        let voice = DrumVoice {
            pad: 0,
            amp: Adsr::new(sample_rate, 0.001, 0.1, 0.0, 0.05),
            velocity: 0.0,
            cutoff_factor: 1.0,
            held: false,
            age: 0,
            position: 0.0,
            part: (0.0, 0.0),
            bend: 0.0,
            bend_coefficient: 0.0,
            synth: SynthState::default(),
            filters: [Svf::new(); 2],
            offsets: NoteOffsets::default(),
            speed: 1.0,
            gains: (0.0, 0.0),
            leaving: None,
        };
        let ramp = SmoothedValue::ramp_samples_for(VOLUME_RAMP_SECONDS, sample_rate);
        let mut machine = Self {
            sample_rate,
            pads: std::array::from_fn(|pad| Pad::new(&pad_values(&params, pad))),
            silent: PadMutes::of(&params).silent(),
            samples,
            leaving: Default::default(),
            note_map: [None; 128],
            voices: [voice; VOICES],
            clock: 0,
            volume: SmoothedValue::new(db_to_gain(params[VOLUME]), ramp),
            end_fade: f64::from(END_FADE_SECONDS * sample_rate).max(1.0),
            noise: Noise(0x1234_5678),
            hits: 0,
            params,
        };
        machine.update_note_map();
        machine
    }

    /// The current parameter values in index order.
    pub fn params(&self) -> &[f32] {
        &self.params
    }

    /// Give the pad that a MIDI note plays, or `None`.
    pub fn pad_for_note(&self, note: u8) -> Option<usize> {
        self.note_map
            .get(usize::from(note))
            .copied()
            .flatten()
            .map(usize::from)
    }

    /// Make the note map again. The lowest pad wins when two pads have the same note.
    fn update_note_map(&mut self) {
        self.note_map = [None; 128];
        for pad in (0..PADS).rev() {
            let note = self.params[pad_param(pad, NOTE)].round() as usize;
            if let Some(entry) = self.note_map.get_mut(note) {
                *entry = Some(pad as u8);
            }
        }
    }

    /// Read the mutes and the solos again. The notes of a pad that becomes
    /// silent fade out in a few milliseconds, also in its pad chain.
    fn update_silent(&mut self) {
        let silent = PadMutes::of(&self.params).silent();
        for voice in &mut self.voices {
            if silent[voice.pad] && !self.silent[voice.pad] {
                voice.amp.kill();
            }
        }
        self.silent = silent;
    }

    /// Take the samples of `fresh`, a machine of the same kit after a change, and give
    /// it the old ones. The hits of a changed pad fade out in a few milliseconds with
    /// the old sample. The other pads play on.
    ///
    /// The samples only change places: this neither allocates nor frees memory. One old
    /// sample for each pad stays here until the next call.
    pub fn take_samples_from(&mut self, fresh: &mut Self) {
        let address = |sample: &Option<Arc<AudioBuffer>>| sample.as_ref().map(Arc::as_ptr);
        for pad in 0..PADS {
            let sounds = |leaving: bool| {
                let hit = |v: &DrumVoice| v.pad == pad && !v.amp.is_idle();
                let mut voices = self.voices.iter();
                voices.any(|v| hit(v) && v.leaving.is_some() == leaving)
            };
            let (fades, plays) = (sounds(true), sounds(false));
            if address(&self.samples[pad]) == address(&fresh.samples[pad]) {
                if !fades {
                    std::mem::swap(&mut self.leaving[pad], &mut fresh.leaving[pad]);
                }
                continue;
            }
            std::mem::swap(&mut self.samples[pad], &mut fresh.samples[pad]);
            if fades && !plays {
                // Two changes at once: no hit plays the sample between them.
                continue;
            }
            std::mem::swap(&mut self.leaving[pad], &mut fresh.samples[pad]);
            for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                if voice.leaving.is_some() {
                    // The sample of this hit goes away. It is almost silent.
                    voice.amp.reset();
                } else if !voice.amp.is_idle() {
                    voice.leaving = Some(self.pads[pad].voice);
                    voice.amp.kill();
                }
            }
        }
    }

    /// Start a voice of `pad` with the changes `offsets` of the note.
    fn trigger(&mut self, pad: usize, velocity: u8, offsets: NoteOffsets) {
        let settings = self.pads[pad];
        if settings.voice == Voice::Sample && self.samples[pad].is_none() {
            return;
        }
        for voice in &mut self.voices {
            if voice.amp.is_idle() {
                continue;
            }
            let other = self.pads[voice.pad];
            // A new note of the pad replaces its old note, and the pad stops its choke group.
            // The test note of a silent pad stops only the pad.
            let chokes = settings.choke != 0 && !self.silent[pad];
            if voice.pad == pad || (chokes && other.choke == settings.choke) {
                voice.amp.kill();
            }
        }
        self.clock += 1;
        self.hits |= 1 << pad;
        let index = self
            .voices
            .iter()
            .position(|v| v.amp.is_idle())
            .or_else(|| {
                // All voices play: take the oldest. It can click, but 32 voices rarely end.
                (0..VOICES).min_by_key(|&i| self.voices[i].age)
            })
            .unwrap_or(0);
        let p = &pad_values(&self.params, pad);
        let gain = velocity_gain(velocity);
        let frames = self.samples[pad].as_ref().map_or(0, |s| s.frames()) as f64;
        let start = f64::from(p[START].min(p[END])) * frames;
        let end = f64::from(p[START].max(p[END])) * frames;
        let voice = &mut self.voices[index];
        voice.pad = pad;
        voice.leaving = None;
        voice.offsets = offsets;
        voice.speed = (f32::from(offsets.pitch) / 12.0).exp2();
        voice.gains = settings.gains(offsets.pan);
        set_envelope(voice, p);
        voice.amp.reset();
        voice.amp.gate_on();
        voice.velocity = 1.0 - settings.velocity_level + settings.velocity_level * gain;
        voice.cutoff_factor =
            2.0_f32.powf(settings.velocity_filter * VELOCITY_FILTER_OCTAVES * (gain - 1.0));
        voice.held = true;
        voice.age = self.clock;
        // The limit is only at the end of the hit: a hit whose direction
        // changes can go back to the sample start.
        (voice.position, voice.part) = if settings.reverse {
            let position = (frames - 1.0 - start).max(0.0);
            (position, (frames - end, frames - 1.0))
        } else {
            (start, (0.0, end - 1.0))
        };
        voice.bend = p[PITCH_AMOUNT] / 12.0;
        voice.bend_coefficient = curve_coefficient(p[PITCH_TIME], self.sample_rate);
        voice.synth = SynthState::default();
        voice.filters = [Svf::new(); 2];
        let pitch_drop_seconds = match settings.voice {
            Voice::Kick => 0.03 + 0.05 * (1.0 - settings.tone),
            Voice::Tom => 0.06,
            Voice::Snare | Voice::Rim => 0.08 * (p[DECAY] * offsets.decay_factor()).min(1.0) / 0.25,
            _ => 0.01,
        };
        voice.synth.env = 1.0;
        voice.synth.env_coefficient = (-1.0 / (pitch_drop_seconds * self.sample_rate)).exp();
    }

    /// Give the mono signal of a synthesized voice for one sample. `speed` is
    /// the pitch factor of the pad and the note.
    fn synth_sample(
        voice: &mut SynthState,
        kind: Voice,
        pad: &Pad,
        speed: f32,
        noise: &mut Noise,
        rate: f32,
    ) -> f32 {
        let env = voice.env;
        voice.env *= voice.env_coefficient;
        let time = voice.time;
        voice.time = voice.time.saturating_add(1);
        let mut sine = |index: usize, frequency: f32| {
            let phase = voice.phases[index];
            voice.phases[index] = (phase + frequency / rate).fract();
            (phase * std::f32::consts::TAU).sin()
        };
        match kind {
            Voice::Sample => 0.0,
            Voice::Kick => {
                let depth = 1.0 + 6.0 * pad.tone;
                let body = sine(0, 50.0 * speed * (1.0 + depth * env));
                let click = if time < (0.002 * rate) as u32 {
                    noise.next() * 0.3 * pad.tone
                } else {
                    0.0
                };
                body + click
            }
            Voice::Tom => {
                let body = sine(0, 110.0 * speed * (1.0 + 0.6 * env));
                body + noise.next() * 0.15 * pad.tone * env
            }
            Voice::Snare => {
                let drum = 0.6 * sine(0, 185.0 * speed) + 0.4 * sine(1, 330.0 * speed);
                let hiss = voice
                    .filter
                    .process_all(noise.next(), 2_000.0 * speed, 0.0, rate)
                    .high;
                drum * env * (1.0 - pad.tone) + hiss * (0.3 + pad.tone)
            }
            Voice::Rim => (0.6 * sine(0, 1_700.0 * speed) + 0.4 * sine(1, 480.0 * speed)) * env,
            Voice::Clap => {
                // Three short bursts 10 ms apart, then the tail (the amp envelope shapes it).
                let burst = (0.01 * rate) as u32;
                let shape = if time < 3 * burst {
                    let inside = (time % burst) as f32 / (0.003 * rate);
                    (-inside).exp()
                } else {
                    0.7
                };
                let center = (800.0 + 1_200.0 * pad.tone) * speed;
                let band = voice
                    .filter
                    .process_all(noise.next(), center, 0.3, rate)
                    .band;
                band * shape * 3.0
            }
            Voice::ClosedHat | Voice::OpenHat | Voice::Cymbal => {
                let mut metal = 0.0;
                for (index, base) in METAL_FREQUENCIES.iter().enumerate() {
                    let phase = voice.phases[index];
                    voice.phases[index] = (phase + base * speed / rate).fract();
                    metal += if phase < 0.5 { 1.0 } else { -1.0 };
                }
                metal /= METAL_FREQUENCIES.len() as f32;
                if kind == Voice::Cymbal {
                    metal = 0.7 * metal + 0.3 * noise.next();
                }
                let cutoff = if kind == Voice::Cymbal {
                    3_500.0
                } else {
                    6_000.0
                };
                let cutoff = cutoff * (0.6 + 0.8 * pad.tone);
                voice.filter.process_all(metal, cutoff, 0.2, rate).high * 1.5
            }
            Voice::Noise => noise.next() * 0.5,
        }
    }

    /// Give the next frame of the main output, and add the output of each pad
    /// that plays to its chain to its entry in `pads` (one entry for each pad).
    /// The sends to return tracks add to `aux` (one entry for each return track).
    ///
    /// The volume of the instrument applies to the main output and to the pad outputs.
    pub fn next_frame_pads(
        &mut self,
        aux: &mut [(f32, f32)],
        pads: &mut [(f32, f32)],
    ) -> (f32, f32) {
        self.render(Some(aux), Some(pads))
    }

    /// Give the next frame of all voices. Sends to return tracks go to `aux`,
    /// and the pads that play to their chains go to `pads`.
    ///
    /// Without `aux`, the sends are not used. Without `pads`, all pads go to the main output.
    fn render(
        &mut self,
        mut aux: Option<&mut [(f32, f32)]>,
        mut pads: Option<&mut [(f32, f32)]>,
    ) -> (f32, f32) {
        let volume = self.volume.next_value();
        let rate = self.sample_rate;
        let mut main = (0.0, 0.0);
        for voice in &mut self.voices {
            if voice.amp.is_idle() {
                continue;
            }
            let pad = &self.pads[voice.pad];
            let kind = voice.leaving.unwrap_or(pad.voice);
            if !pad.gate && kind != Voice::Sample && voice.amp.stage() == Stage::Sustain {
                // A one-shot pad ignores the note end. A synthesized voice has no
                // end, so its release starts after the decay. A sample plays to its end.
                voice.amp.gate_off();
            }
            let mut speed = pad.speed * voice.speed;
            if voice.bend != 0.0 {
                speed *= voice.bend.exp2();
                voice.bend *= voice.bend_coefficient;
                if voice.bend.abs() < BEND_END {
                    voice.bend = 0.0;
                }
            }
            let (mut left, mut right) = if kind == Voice::Sample {
                let samples = match voice.leaving {
                    Some(_) => &self.leaving,
                    None => &self.samples,
                };
                let Some(sample) = &samples[voice.pad] else {
                    voice.amp.reset();
                    continue;
                };
                let remaining = if pad.reverse {
                    voice.position - voice.part.0
                } else {
                    voice.part.1 - voice.position
                };
                if remaining <= 0.0 {
                    // The part ended. The end fade already brought the level to 0.
                    voice.amp.reset();
                    continue;
                }
                let index = voice.position.floor();
                let fraction = (voice.position - index) as f32;
                let (l0, r0) = sample.stereo_frame(index as usize);
                let (l1, r1) = sample.stereo_frame(index as usize + 1);
                let end_gain = (remaining / self.end_fade).min(1.0) as f32;
                let speed = f64::from(speed);
                voice.position += if pad.reverse { -speed } else { speed };
                (
                    (l0 + (l1 - l0) * fraction) * end_gain,
                    (r0 + (r1 - r0) * fraction) * end_gain,
                )
            } else {
                let state = &mut voice.synth;
                let mono = Self::synth_sample(state, kind, pad, speed, &mut self.noise, rate);
                (mono, mono)
            };
            if pad.drive > 1.0 {
                left = (left * pad.drive).tanh();
                right = (right * pad.drive).tanh();
            }
            if pad.filter != 0 {
                let cutoff = pad.cutoff * voice.cutoff_factor;
                let [filter_left, filter_right] = &mut voice.filters;
                let pick = |out: crate::filter::SvfOutput| match pad.filter {
                    1 => out.low,
                    2 => out.high,
                    _ => out.band,
                };
                left = pick(filter_left.process_all(left, cutoff, pad.resonance, rate));
                right = pick(filter_right.process_all(right, cutoff, pad.resonance, rate));
            }
            let gain = voice.amp.next_level() * voice.velocity;
            let out = (
                left * gain * voice.gains.0 * volume,
                right * gain * voice.gains.1 * volume,
            );
            let target = match pads.as_deref_mut().and_then(|p| p.get_mut(voice.pad)) {
                Some(slot) if pad.chain => slot,
                _ => &mut main,
            };
            target.0 += out.0;
            target.1 += out.1;
            if pad.send > 0.0
                && let Some(slot) = aux.as_deref_mut().and_then(|a| a.get_mut(pad.send_to))
            {
                slot.0 += out.0 * pad.send;
                slot.1 += out.1 * pad.send;
            }
        }
        main
    }
}

impl Instrument for DrumMachine {
    fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.amp.is_idle()).count()
    }

    fn take_pad_hits(&mut self) -> u16 {
        std::mem::take(&mut self.hits)
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.note_on_offsets(pitch, velocity, NoteOffsets::default());
    }

    fn note_on_offsets(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Some(pad) = self.pad_for_note(pitch).filter(|&pad| !self.silent[pad]) {
            self.trigger(pad, velocity, offsets);
        }
    }

    fn test_note_on(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Some(pad) = self.pad_for_note(pitch) {
            self.trigger(pad, velocity, offsets);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        let Some(pad) = self.pad_for_note(pitch) else {
            return;
        };
        if !self.pads[pad].gate {
            return;
        }
        for voice in &mut self.voices {
            if voice.pad == pad && voice.held {
                voice.held = false;
                voice.amp.gate_off();
            }
        }
    }

    fn release_all(&mut self) {
        for voice in &mut self.voices {
            voice.held = false;
            voice.amp.gate_off();
        }
    }

    fn skip_silence_frames(&mut self, frames: usize) -> bool {
        let silent = self.voices.iter().all(|v| v.amp.is_idle());
        if silent {
            self.volume.skip(frames);
        }
        silent
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.render(None, None)
    }

    fn next_frame_aux(&mut self, aux: &mut [(f32, f32)]) -> (f32, f32) {
        self.render(Some(aux), None)
    }
}

impl Device for DrumMachine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = params().get(index) else {
            return;
        };
        self.params[index] = info.clamp(value);
        if index == VOLUME {
            self.volume.set_target(db_to_gain(self.params[VOLUME]));
            return;
        }
        let Some((pad, param)) = split_pad_param(index) else {
            self.update_silent();
            return;
        };
        let values = &pad_values(&self.params, pad);
        self.pads[pad] = Pad::new(values);
        match param {
            NOTE => self.update_note_map(),
            ATTACK | DECAY | SUSTAIN | RELEASE => {
                for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                    if voice.amp.stage() != Stage::Release {
                        set_envelope(voice, values);
                    }
                }
            }
            LEVEL | PAN => {
                for voice in self.voices.iter_mut().filter(|v| v.pad == pad) {
                    voice.gains = self.pads[pad].gains(voice.offsets.pan);
                }
            }
            _ => {}
        }
    }

    /// Add the instrument signal to the input.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (l, r) = self.next_frame();
        (left + l, right + r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn machine() -> DrumMachine {
        DrumMachine::new(RATE, &defaults(params()), Default::default())
    }

    fn peak(machine: &mut DrumMachine, frames: usize) -> f32 {
        (0..frames)
            .map(|_| machine.next_frame().0.abs())
            .fold(0.0, f32::max)
    }

    fn note(pad: usize) -> u8 {
        FIRST_NOTE + pad as u8
    }

    #[test]
    fn params_have_pad_names_and_default_map() {
        let list = params();
        assert_eq!(list.len(), PARAM_COUNT);
        assert_eq!(list[pad_param(2, TUNE)].name, "Pad 3 Tune");
        assert_eq!(list[VOLUME].name, "Volume");
        let machine = machine();
        assert_eq!(machine.pad_for_note(36), Some(0));
        assert_eq!(machine.pad_for_note(51), Some(15));
        assert_eq!(machine.pad_for_note(52), None);
    }

    /// D-2: a hit is a note that starts a voice. A silent pad, a pad without a
    /// sample and a note of no pad give no hit.
    #[test]
    fn the_hits_are_the_pads_that_sound() {
        let mut machine = machine();
        machine.set_param(mute_param(1), 1.0);
        machine.set_param(pad_param(2, VOICE), Voice::Sample.value());
        for pad in 0..4 {
            machine.note_on(note(pad), 100);
        }
        machine.note_on(100, 100);
        assert_eq!(machine.take_pad_hits(), 0b1001);
        assert_eq!(machine.take_pad_hits(), 0, "each hit comes one time");
        machine.set_param(solo_param(3), 1.0);
        machine.note_on(note(0), 100);
        assert_eq!(machine.take_pad_hits(), 0, "another pad has a solo");
        machine.test_note_on(note(1), 100, NoteOffsets::default());
        assert_eq!(machine.take_pad_hits(), 0b10, "a click plays a muted pad");
        // The closed hat stops the open hat: only the closed hat is a new hit.
        machine.set_param(solo_param(3), 0.0);
        machine.note_on(note(10), 100);
        machine.take_pad_hits();
        machine.note_on(note(6), 100);
        assert_eq!(machine.take_pad_hits(), 1 << 6);
    }

    #[test]
    fn each_synthesized_voice_makes_sound_and_ends() {
        for voice in Voice::ALL.into_iter().skip(1) {
            let mut machine = machine();
            machine.set_param(pad_param(0, VOICE), voice.value());
            machine.note_on(36, 127);
            let level = peak(&mut machine, 4_800);
            assert!(level > 0.05 && level < 2.0, "{voice:?}: {level}");
            assert!(
                (0..RATE as usize * 8).all(|_| machine.next_frame().0.is_finite()),
                "{voice:?}"
            );
            assert_eq!(machine.active_voices(), 0, "{voice:?} ended");
        }
    }

    /// A tone of 440 Hz for `seconds` on pad 1, held at full level by the sustain.
    fn tone_machine(seconds: f32) -> DrumMachine {
        let frames = (seconds * RATE) as usize;
        let tone = (0..frames)
            .map(|n| 0.5 * (std::f32::consts::TAU * 440.0 * n as f32 / RATE).sin())
            .collect();
        let sample = AudioBuffer::new(RATE as u32, vec![tone]);
        let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
        samples[0] = Some(Arc::new(sample));
        let mut values = defaults(params());
        values[pad_param(0, VOICE)] = Voice::Sample.value();
        DrumMachine::new(RATE, &values, samples)
    }

    fn render(machine: &mut DrumMachine, frames: usize) -> (Vec<f32>, Vec<f32>) {
        (0..frames).map(|_| machine.next_frame()).unzip()
    }

    #[test]
    fn only_a_machine_without_a_voice_skips_frames() {
        let (mut full, mut skipping) = (tone_machine(0.1), tone_machine(0.1));
        for machine in [&mut full, &mut skipping] {
            machine.note_on(36, 127);
            assert!(!machine.skip_silence_frames(64));
            render(machine, 48_000);
            // The volume moves in the silence.
            machine.set_param(VOLUME, -9.0);
        }
        render(&mut full, 64);
        assert!(skipping.skip_silence_frames(64));
        full.note_on(36, 127);
        skipping.note_on(36, 127);
        assert_eq!(render(&mut full, 2_000), render(&mut skipping, 2_000));
    }

    #[test]
    fn a_pitch_offset_changes_the_pitch_of_its_hit() {
        for (pitch, expected) in [(0, 440.0), (12, 880.0), (-12, 220.0), (7, 659.3)] {
            let mut machine = tone_machine(2.0);
            let offsets = NoteOffsets {
                pitch,
                ..Default::default()
            };
            machine.note_on_offsets(36, 127, offsets);
            let (left, _) = render(&mut machine, 9_600);
            let found = crate::analysis::detect_pitch(&left[2_400..], RATE).unwrap();
            assert!((found / expected - 1.0).abs() < 0.01, "{pitch}: {found}");
        }
    }

    #[test]
    fn pan_and_decay_offsets_add_to_the_pad() {
        let hit = |pan: i8, decay: i8| {
            let mut machine = tone_machine(4.0);
            machine.set_param(pad_param(0, PAN), 0.5);
            machine.set_param(pad_param(0, DECAY), 0.4);
            let offsets = NoteOffsets {
                pan,
                decay,
                ..Default::default()
            };
            machine.note_on_offsets(36, 127, offsets);
            let (left, right) = render(&mut machine, 48_000);
            let level = |s: &[f32]| crate::analysis::rms(&s[..4_800]);
            let end = left.iter().rposition(|s| s.abs() > 0.005).unwrap_or(0);
            (level(&left), level(&right), end)
        };
        let (left, right, _) = hit(-50, 0);
        assert!((left - right).abs() < 1e-6, "back in the middle");
        let (left, right, _) = hit(100, 0);
        assert!(left < 1e-6 && right > 0.1, "at most hard right");
        let (.., plain) = hit(0, 0);
        let (.., half) = hit(0, -50);
        let ratio = plain as f32 / half as f32;
        assert!((ratio - 2.0).abs() < 0.1, "half the decay: {ratio}");
    }

    #[test]
    fn a_new_hit_keeps_the_changes_of_the_hits_that_sound() {
        // Pad 1 and pad 2 have the same tone. The second hit has other changes.
        let play = |second: Option<NoteOffsets>| {
            let mut machine = tone_machine(2.0);
            let first = NoteOffsets {
                pitch: 5,
                pan: -100,
                decay: 100,
            };
            machine.note_on_offsets(36, 127, first);
            let mut out = render(&mut machine, 1_000).0;
            if let Some(offsets) = second {
                // The second hit is on the right only: the left is the first hit alone.
                machine.set_param(pad_param(1, VOICE), Voice::Kick.value());
                machine.note_on_offsets(37, 127, offsets);
            }
            out.extend(render(&mut machine, 4_000).0);
            // An edit of the level reaches both hits and keeps their pans.
            machine.set_param(pad_param(0, LEVEL), -6.0);
            out.extend(render(&mut machine, 1_000).0);
            out
        };
        let alone = play(None);
        let both = play(Some(NoteOffsets {
            pitch: -7,
            pan: 100,
            decay: -100,
        }));
        let error = (alone.iter().zip(&both)).fold(0.0_f32, |e, (a, b)| e.max((a - b).abs()));
        assert!(error < 1e-6, "{error}");
    }

    #[test]
    fn kick_pitch_follows_tune() {
        let crossings = |tune: f32| {
            let mut machine = machine();
            machine.set_param(pad_param(0, TUNE), tune);
            machine.set_param(pad_param(0, DECAY), 5.0);
            machine.note_on(36, 127);
            // Skip the pitch drop.
            peak(&mut machine, 9_600);
            let samples: Vec<f32> = (0..48_000).map(|_| machine.next_frame().0).collect();
            samples
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count()
        };
        let base = crossings(0.0);
        let octave = crossings(12.0);
        assert!((48..=53).contains(&base), "{base}");
        assert!((96..=106).contains(&octave), "{octave}");
    }

    #[test]
    fn sample_pad_plays_sample_forward_and_reverse() {
        let ramp: Vec<f32> = (0..1_000).map(|n| n as f32 / 1_000.0).collect();
        let buffer = Arc::new(AudioBuffer::new(48_000, vec![ramp]));
        let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
        samples[0] = Some(buffer);
        let mut values = defaults(params());
        values[pad_param(0, VOICE)] = Voice::Sample.value();
        values[pad_param(0, SUSTAIN)] = 1.0;
        values[pad_param(0, PAN)] = 0.0;
        let mut machine = DrumMachine::new(RATE, &values, samples.clone());
        machine.note_on(36, 127);
        let forward: Vec<f32> = (0..1_000).map(|_| machine.next_frame().0).collect();
        assert!(forward[500] > forward[100]);
        assert_eq!(machine.active_voices(), 0, "the sample ended");
        values[pad_param(0, REVERSE)] = 1.0;
        let mut machine = DrumMachine::new(RATE, &values, samples);
        machine.note_on(36, 127);
        let reverse: Vec<f32> = (0..1_000).map(|_| machine.next_frame().0).collect();
        assert!(reverse[100] > reverse[500]);
    }

    /// A new sample of pad 1 fades its hit out without a click, and pad 2 plays on.
    #[test]
    fn a_new_sample_ends_only_the_hits_of_its_pad() {
        let tone = |step: f32| {
            let wave = (0..48_000).map(|n| (n as f32 * step).sin() * 0.5);
            Arc::new(AudioBuffer::new(RATE as u32, vec![wave.collect()]))
        };
        let values = crate::param::defaults(params());
        let second = tone(0.02);
        let machine = |values: &[f32], first: Option<&Arc<AudioBuffer>>| {
            let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
            samples[0] = first.cloned();
            samples[1] = Some(Arc::clone(&second));
            DrumMachine::new(RATE, values, samples)
        };
        // Pad 1 has a sample, or a synthesized voice and then its first sample.
        for (voice, old) in [(Voice::Sample, Some(tone(0.03))), (Voice::Kick, None)] {
            let [before, after] = [voice, Voice::Sample].map(|voice| {
                let mut values = values.clone();
                values[pad_param(0, VOICE)] = voice.value();
                values[pad_param(1, VOICE)] = Voice::Sample.value();
                values[pad_param(0, SUSTAIN)] = 1.0;
                values[pad_param(1, SUSTAIN)] = 1.0;
                values
            });
            let mut running = machine(&before, old.as_ref());
            let mut alone = machine(&before, old.as_ref());
            running.note_on(note(0), 127);
            for m in [&mut running, &mut alone] {
                m.note_on(note(1), 127);
                render(m, 700);
            }
            let new = tone(0.05);
            running.take_samples_from(&mut machine(&after, Some(&new)));
            crate::device::load_params(&mut running, &after);
            let (left, _) = render(&mut running, 4_800);
            let (other, _) = render(&mut alone, 4_800);
            let hit: Vec<f32> = left.iter().zip(&other).map(|(a, b)| a - b).collect();
            let steps = hit.windows(2).map(|w| (w[1] - w[0]).abs());
            let step = steps.fold(0.0, f32::max);
            assert!(step < 0.05, "{voice:?}: a click of {step}");
            assert!(hit[0].abs() > 0.0, "{voice:?}: the old hit plays");
            let rest = hit[1_000..].iter().fold(0.0_f32, |p, x| p.max(x.abs()));
            assert!(rest < 1e-4, "{voice:?}: the old hit still plays: {rest}");
            // The next hit plays the new sample.
            running.note_on(note(0), 127);
            assert!(peak(&mut running, 480) > 0.2);
            assert_eq!(Arc::strong_count(&new), 2);
        }
    }

    /// Two changes in one block: the hit fades with its own sample, and each old sample
    /// leaves the machine at one of the next changes.
    #[test]
    fn old_samples_leave_the_machine() {
        let sample = || {
            let wave = vec![0.5; 48_000];
            Arc::new(AudioBuffer::new(RATE as u32, vec![wave]))
        };
        let mut values = crate::param::defaults(params());
        values[pad_param(0, VOICE)] = Voice::Sample.value();
        values[pad_param(0, SUSTAIN)] = 1.0;
        let make = |sample: &Arc<AudioBuffer>| {
            let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
            samples[0] = Some(Arc::clone(sample));
            DrumMachine::new(RATE, &values, samples)
        };
        let [a, b, c] = [sample(), sample(), sample()];
        let mut running = make(&a);
        running.note_on(note(0), 127);
        let level = render(&mut running, 500).0[499];
        running.take_samples_from(&mut make(&b));
        running.take_samples_from(&mut make(&c));
        assert_eq!(Arc::strong_count(&b), 1, "nobody heard it");
        let next = render(&mut running, 1).0[0];
        assert!((next - level).abs() < 0.06 * level, "{level} {next}");
        render(&mut running, 4_800);
        // A change of something else takes the last old sample along.
        running.take_samples_from(&mut make(&c));
        assert_eq!(Arc::strong_count(&a), 1);
        assert_eq!(Arc::strong_count(&c), 2);
    }

    #[test]
    fn pad_without_sample_is_silent() {
        let mut machine = machine();
        machine.set_param(pad_param(0, VOICE), Voice::Sample.value());
        machine.note_on(36, 127);
        assert_eq!(machine.active_voices(), 0);
    }

    #[test]
    fn closed_hat_chokes_open_hat() {
        let mut machine = machine();
        machine.note_on(note(10), 127);
        peak(&mut machine, 480);
        assert_eq!(machine.active_voices(), 1);
        machine.note_on(note(6), 127);
        peak(&mut machine, 480);
        assert_eq!(machine.active_voices(), 1, "the open hat stopped in 3 ms");
        assert_eq!(
            machine
                .voices
                .iter()
                .find(|v| !v.amp.is_idle())
                .unwrap()
                .pad,
            6
        );
    }

    #[test]
    fn same_pad_again_replaces_its_voice() {
        let mut machine = machine();
        machine.note_on(36, 127);
        peak(&mut machine, 480);
        machine.note_on(36, 127);
        peak(&mut machine, 480);
        assert_eq!(machine.active_voices(), 1);
    }

    #[test]
    fn gate_pad_stops_at_note_end_and_one_shot_does_not() {
        let mut machine = machine();
        for pad in [0, 1] {
            machine.set_param(pad_param(pad, VOICE), Voice::Noise.value());
            machine.set_param(pad_param(pad, SUSTAIN), 1.0);
            machine.set_param(pad_param(pad, RELEASE), 0.005);
        }
        machine.set_param(pad_param(1, MODE), 1.0);
        machine.note_on(note(0), 127);
        machine.note_on(note(1), 127);
        peak(&mut machine, 4_800);
        machine.note_off(note(0));
        machine.note_off(note(1));
        peak(&mut machine, 4_800);
        let pads: Vec<usize> = machine
            .voices
            .iter()
            .filter(|v| !v.amp.is_idle())
            .map(|v| v.pad)
            .collect();
        // The one-shot pad is in its release (one decay of 0.3 s after the note start).
        assert!(!pads.contains(&1), "{pads:?}");
    }

    #[test]
    fn velocity_changes_level() {
        let level = |velocity: u8| {
            let mut machine = machine();
            machine.note_on(36, velocity);
            peak(&mut machine, 4_800)
        };
        assert!(level(30) < level(127) * 0.6);
    }

    #[test]
    fn pad_chain_output_and_send_are_separate() {
        let mut machine = machine();
        machine.set_param(pad_param(0, OUTPUT), 1.0);
        machine.set_param(pad_param(2, SEND), 0.5);
        machine.set_param(pad_param(2, SEND_TO), 0.0);
        machine.note_on(note(0), 127);
        machine.note_on(note(2), 127);
        let mut peaks = [0.0_f32; 3];
        for _ in 0..4_800 {
            let mut aux = [(0.0, 0.0); 2];
            let mut pads = [(0.0, 0.0); PADS];
            let main = machine.next_frame_pads(&mut aux, &mut pads);
            peaks[0] = peaks[0].max(main.0.abs());
            peaks[1] = peaks[1].max(aux[0].0.abs());
            peaks[2] = peaks[2].max(pads[0].0.abs());
            assert_eq!(pads[2], (0.0, 0.0), "the snare plays to the main output");
        }
        assert!(peaks[0] > 0.05, "the snare plays to the main output");
        assert!(peaks[1] > 0.02, "the snare send");
        assert!(peaks[2] > 0.05, "the kick plays to its pad chain");
    }

    #[test]
    fn all_pads_at_once_stay_finite() {
        let mut machine = machine();
        for pad in 0..PADS {
            machine.note_on(note(pad), 127);
        }
        let level = peak(&mut machine, 48_000);
        // Pads 7, 9 and 11 are in one choke group: only the last one plays.
        assert!(
            machine
                .voices
                .iter()
                .all(|v| v.amp.is_idle() || ![6, 8].contains(&v.pad))
        );
        assert!(level.is_finite() && level < 16.0, "{level}");
    }

    #[test]
    fn mute_params_come_after_the_volume() {
        // The migration to project format 26 (`sounder-model`) uses these numbers.
        let list = params();
        assert_eq!(VOLUME, 368, "the older indices stay");
        assert_eq!(list[mute_param(0)].name, "Pad 1 Mute");
        assert_eq!(list[solo_param(15)].name, "Pad 16 Solo");
        assert_eq!(solo_param(15), 400, "the older indices stay");
        assert_eq!(list[mute_param(3)].format(1.0), "On");
        assert_eq!(pad_of_param(pad_param(4, TUNE)), Some(4));
        assert_eq!(pad_of_param(VOLUME), None);
        assert_eq!(pad_of_param(solo_param(4)), Some(4));
        assert_eq!(pad_of_param(PARAM_COUNT), None);
    }

    /// The migration to project format 31 (`sounder-model`) uses this order.
    #[test]
    fn the_newer_pad_params_come_after_the_solos() {
        let list = params();
        assert_eq!(list.len(), PARAM_COUNT);
        let names: Vec<&str> = list[401..405].iter().map(|info| info.name).collect();
        let expected = [
            "Pad 1 End",
            "Pad 1 Pitch envelope",
            "Pad 1 Pitch envelope time",
            "Pad 2 End",
        ];
        assert_eq!(names, expected);
        let defaults: Vec<f32> = list[401..404].iter().map(|info| info.default).collect();
        assert_eq!(
            defaults,
            [1.0, 0.0, 0.1],
            "the migration has the same values"
        );
        for (index, info) in list.iter().enumerate() {
            let pad = pad_of_param(index).map(|pad| format!("Pad {} ", pad + 1));
            assert_eq!(pad.is_none(), index == VOLUME);
            assert!(info.name.starts_with(pad.as_deref().unwrap_or("Volume")));
            if let Some((pad, param)) = split_pad_param(index) {
                assert_eq!(pad_param(pad, param), index);
            }
        }
        assert_eq!(split_pad_param(mute_param(2)), None);
        assert_eq!(split_pad_param(VOLUME), None);
        assert_eq!(split_pad_param(PARAM_COUNT), None);
    }

    /// Render a hit of pad 1 with a ramp of 48000 frames from 0.2 to 0.7 as
    /// its sample, so a level tells the place in the sample.
    fn ramp_hit(changes: &[(usize, f32)]) -> Vec<f32> {
        let ramp = (0..48_000).map(|n| 0.2 + n as f32 / 96_000.0).collect();
        let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
        samples[0] = Some(Arc::new(AudioBuffer::new(48_000, vec![ramp])));
        let mut values = defaults(params());
        for (param, value) in [(VOICE, Voice::Sample.value()), (SUSTAIN, 1.0)]
            .iter()
            .chain(changes)
        {
            values[pad_param(0, *param)] = *value;
        }
        let mut machine = DrumMachine::new(RATE, &values, samples);
        machine.note_on(36, 127);
        let mut out = Vec::new();
        while machine.active_voices() > 0 && out.len() < 100_000 {
            out.push(machine.next_frame().0);
        }
        out
    }

    #[test]
    fn a_pad_plays_the_part_between_the_start_and_the_end() {
        let full = ramp_hit(&[]);
        let part = ramp_hit(&[(START, 0.25), (END, 0.5)]);
        assert!((part.len() as i32 - 12_000).abs() <= 1, "{}", part.len());
        for at in [2_000, 6_000, 11_000] {
            assert!((part[at] - full[12_000 + at]).abs() < 1e-5, "{at}");
        }
        // The start is the first sound, also in reverse.
        let back = ramp_hit(&[(REVERSE, 1.0), (START, 0.25), (END, 0.5)]);
        assert!((back.len() as i32 - 12_000).abs() <= 1, "{}", back.len());
        let full_back = ramp_hit(&[(REVERSE, 1.0)]);
        for at in [2_000, 6_000, 11_000] {
            assert!((back[at] - full_back[12_000 + at]).abs() < 1e-5, "{at}");
        }
        // The order of the two does not matter, and an empty part is silent.
        for reverse in [0.0, 1.0] {
            let swapped = ramp_hit(&[(REVERSE, reverse), (START, 0.5), (END, 0.25)]);
            assert_eq!(swapped, if reverse > 0.0 { &back } else { &part }.clone());
            for place in [0.0, 0.4, 1.0] {
                let empty = ramp_hit(&[(REVERSE, reverse), (START, place), (END, place)]);
                assert!(empty.iter().all(|x| *x == 0.0), "{place}");
            }
        }
    }

    #[test]
    fn the_end_of_the_part_has_no_click() {
        for changes in [
            vec![(END, 0.3)],
            vec![(END, 0.3), (REVERSE, 1.0)],
            vec![(END, 0.3), (TUNE, 12.0)],
            vec![(END, 0.3), (PITCH_AMOUNT, -12.0), (PITCH_TIME, 1.0)],
        ] {
            let out = ramp_hit(&changes);
            let last = out[out.len() - 2_000..].windows(2);
            let step = last.map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            // The fade of 96 frames makes the steps small.
            assert!(step < 0.02, "{changes:?}: {step}");
            assert!(out[out.len() - 2].abs() < 0.02, "{changes:?}");
        }
    }

    /// A change of the start, the end or the pitch envelope acts on the next hit.
    #[test]
    fn a_hit_that_sounds_keeps_its_part() {
        let play = |change: bool| {
            let mut machine = tone_machine(1.0);
            machine.note_on(36, 127);
            let mut out = render(&mut machine, 4_800).0;
            if change {
                for (param, value) in [(START, 0.8), (END, 0.01), (PITCH_AMOUNT, 24.0)] {
                    machine.set_param(pad_param(0, param), value);
                }
            }
            out.extend(render(&mut machine, 48_000).0);
            out
        };
        assert_eq!(play(false), play(true));
    }

    #[test]
    fn the_pitch_envelope_starts_at_its_amount_and_ends_at_the_tune() {
        for amount in [12.0, -12.0] {
            let mut machine = tone_machine(2.0);
            machine.set_param(pad_param(0, SUSTAIN), 1.0);
            machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
            machine.set_param(pad_param(0, PITCH_TIME), 2.0);
            machine.note_on(36, 127);
            let start = render(&mut machine, 1_440).0;
            let pitch = crate::analysis::detect_pitch(&start, RATE).unwrap();
            let expected = 440.0 * (amount / 12.0).exp2();
            assert!((pitch / expected).log2().abs() < 0.12, "{amount}: {pitch}");

            let mut machine = tone_machine(2.0);
            machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
            machine.set_param(pad_param(0, PITCH_TIME), 0.05);
            machine.note_on(36, 127);
            render(&mut machine, 4_800);
            assert_eq!(
                machine.voices[0].bend, 0.0,
                "it costs nothing after its end"
            );
            let end = render(&mut machine, 9_600).0;
            let pitch = crate::analysis::detect_pitch(&end, RATE).unwrap();
            assert!((pitch / 440.0 - 1.0).abs() < 0.01, "{amount}: {pitch}");
        }
    }

    /// The synthesized voices follow the pitch envelope, and the highest
    /// values stay finite.
    #[test]
    fn each_synthesized_voice_follows_the_pitch_envelope() {
        for voice in Voice::ALL.into_iter().skip(1) {
            let play = |amount: f32, tune: f32| {
                let mut machine = machine();
                machine.set_param(pad_param(0, VOICE), voice.value());
                machine.set_param(pad_param(0, TUNE), tune);
                machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
                machine.note_on(36, 127);
                render(&mut machine, 9_600).0
            };
            let same = play(24.0, 0.0) == play(0.0, 0.0);
            assert_eq!(same, voice == Voice::Noise, "{voice:?}");
            let loudest = play(48.0, 24.0).iter().fold(0.0_f32, |m, x| m.max(x.abs()));
            assert!(loudest.is_finite() && loudest < 4.0, "{voice:?}: {loudest}");
        }
    }

    #[test]
    fn a_solo_silences_the_pads_without_a_solo_and_a_mute_wins() {
        let mut values = defaults(params());
        assert!(!PadMutes::of(&values).any());
        assert!(!PadMutes::of(&values[..=VOLUME]).any(), "an old project");
        values[solo_param(2)] = 1.0;
        values[solo_param(5)] = 1.0;
        values[mute_param(5)] = 1.0;
        let mutes = PadMutes::of(&values);
        assert!(mutes.any());
        let heard: Vec<usize> = (0..PADS).filter(|&pad| !mutes.silent()[pad]).collect();
        assert_eq!(heard, [2]);
    }

    #[test]
    fn a_silent_pad_gets_no_new_hit_and_starts_again_with_the_next_one() {
        let mut machine = machine();
        machine.set_param(mute_param(0), 1.0);
        machine.note_on(note(0), 127);
        assert_eq!(peak(&mut machine, 4_800), 0.0);
        machine.set_param(mute_param(0), 0.0);
        assert_eq!(peak(&mut machine, 4_800), 0.0, "only the next hit sounds");
        machine.note_on(note(0), 127);
        assert!(peak(&mut machine, 4_800) > 0.05);
        // Two solos: these pads play, the others do not.
        machine.set_param(solo_param(2), 1.0);
        machine.set_param(solo_param(3), 1.0);
        for (pad, plays) in [(0, false), (2, true), (3, true), (4, false)] {
            peak(&mut machine, 48_000);
            machine.note_on(note(pad), 127);
            assert_eq!(peak(&mut machine, 4_800) > 0.02, plays, "pad {pad}");
        }
    }

    #[test]
    fn a_mute_fades_the_hit_that_sounds_without_a_click() {
        for param in [mute_param(0), solo_param(9)] {
            let mut machine = tone_machine(2.0);
            machine.set_param(pad_param(0, SUSTAIN), 1.0);
            machine.note_on(note(0), 127);
            let before = render(&mut machine, 4_801).0;
            let step = |s: &[f32]| {
                s.windows(2)
                    .map(|w| (w[1] - w[0]).abs())
                    .fold(0.0, f32::max)
            };
            let normal = step(&before[2_400..]);
            machine.set_param(param, 1.0);
            let after = render(&mut machine, 4_800).0;
            let joined = [&before[4_800..], &after[..]].concat();
            assert!(after[..48].iter().any(|s| s.abs() > 0.02), "a fade");
            assert!(step(&joined) < normal * 1.5, "no click");
            assert!(after[240..].iter().all(|s| s.abs() < 1e-3), "5 ms");
            assert_eq!(machine.active_voices(), 0);
        }
    }

    #[test]
    fn a_silent_pad_does_not_choke() {
        let mut machine = machine();
        machine.set_param(mute_param(6), 1.0);
        let playing = |machine: &DrumMachine, pad: usize| {
            machine
                .voices
                .iter()
                .any(|v| v.pad == pad && !v.amp.is_idle())
        };
        machine.note_on(note(10), 127);
        peak(&mut machine, 480);
        machine.note_on(note(6), 127);
        peak(&mut machine, 480);
        assert!(playing(&machine, 10) && !playing(&machine, 6));
        // The test note sounds and does not choke.
        machine.test_note_on(note(6), 127, NoteOffsets::default());
        peak(&mut machine, 480);
        assert!(playing(&machine, 10) && playing(&machine, 6));
        // Without the mute, the closed hat chokes again.
        machine.set_param(mute_param(6), 0.0);
        machine.note_on(note(6), 127);
        peak(&mut machine, 480);
        assert!(!playing(&machine, 10));
    }

    #[test]
    fn a_test_note_plays_a_silent_pad_and_other_mutes_do_not_stop_it() {
        let mut machine = machine();
        machine.set_param(mute_param(0), 1.0);
        machine.test_note_on(note(0), 127, NoteOffsets::default());
        machine.set_param(mute_param(1), 1.0);
        machine.set_param(solo_param(2), 1.0);
        assert!(peak(&mut machine, 4_800) > 0.05);
    }

    #[test]
    fn a_mute_stops_the_pad_chain_output_and_the_send() {
        let mut machine = machine();
        machine.set_param(pad_param(0, OUTPUT), 1.0);
        machine.set_param(pad_param(0, SEND), 0.5);
        let level = |machine: &mut DrumMachine| {
            machine.note_on(note(0), 127);
            let mut peak = 0.0_f32;
            for _ in 0..4_800 {
                let mut aux = [(0.0, 0.0); 1];
                let mut pads = [(0.0, 0.0); PADS];
                machine.next_frame_pads(&mut aux, &mut pads);
                peak = peak.max(aux[0].0.abs()).max(pads[0].0.abs());
            }
            peak
        };
        assert!(level(&mut machine) > 0.05);
        machine.set_param(mute_param(0), 1.0);
        for _ in 0..480 {
            machine.next_frame();
        }
        assert_eq!(level(&mut machine), 0.0);
    }
}

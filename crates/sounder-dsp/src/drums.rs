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
mod tests;

//! The parameters of the drum machine, their indices and the voices of the default kit.

use std::sync::LazyLock;

use crate::param::{ParamInfo, Unit};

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
pub(super) const NEW_PARAMS: usize = VOLUME + 1 + 2 * PADS;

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
const DEFAULT_VOICES: [Voice; PADS] = [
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
    pub(super) const ALL: [Self; 10] = [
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
pub(super) fn pad_values(values: &[f32; PARAM_COUNT], pad: usize) -> [f32; PAD_PARAMS] {
    std::array::from_fn(|param| values[pad_param(pad, param)])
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
        list.push(ParamInfo::linear("Volume", -48.0, 6.0, -6.0, Unit::Decibels).kept());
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
        )
        .kept(),
        ParamInfo::stepped("Voice", &VOICE_NAMES, voice.value() as u8),
        ParamInfo::linear("Tune", -24.0, 24.0, DEFAULT_TUNES[pad], Unit::Semitones).kept(),
        ParamInfo::linear("Start", 0.0, 1.0, 0.0, Unit::Percent).gentle(),
        ParamInfo::log("Attack", 0.0005, 2.0, 0.0005, Unit::Seconds).gentle(),
        ParamInfo::log("Decay", 0.01, 5.0, voice.default_decay(), Unit::Seconds).gentle(),
        ParamInfo::linear("Sustain", 0.0, 1.0, 0.0, Unit::Percent).gentle(),
        ParamInfo::log("Release", 0.005, 5.0, 0.05, Unit::Seconds).gentle(),
        ParamInfo::linear("Tone", 0.0, 1.0, 0.5, Unit::Percent),
        ParamInfo::stepped("Filter", &FILTER_NAMES, 0),
        ParamInfo::log("Cutoff", 20.0, 20_000.0, 8_000.0, Unit::Hertz).gentle(),
        ParamInfo::linear("Resonance", 0.0, 1.0, 0.1, Unit::Percent).gentle(),
        ParamInfo::linear("Drive", 0.0, 24.0, 0.0, Unit::Decibels).gentle(),
        ParamInfo::linear("Level", -48.0, 12.0, 0.0, Unit::Decibels).gentle(),
        ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent).gentle(),
        ParamInfo::linear("Send", 0.0, 1.0, 0.0, Unit::Percent),
        ParamInfo::stepped("Send to", &RETURN_NAMES, 0),
        ParamInfo::stepped("Output", &OUTPUT_NAMES, 0),
        ParamInfo::stepped("Reverse", &OFF_ON, 0),
        ParamInfo::linear("Velocity to level", 0.0, 1.0, 1.0, Unit::Percent).gentle(),
        ParamInfo::linear("Velocity to filter", 0.0, 1.0, 0.0, Unit::Percent),
        // The closed hats (pads 7 and 9) stop the open hat (pad 11), as in the General MIDI map.
        ParamInfo::stepped(
            "Choke",
            &CHOKE_NAMES,
            if matches!(pad, 6 | 8 | 10) { 1 } else { 0 },
        ),
        ParamInfo::stepped("Mode", &MODE_NAMES, 0),
        ParamInfo::linear("End", 0.0, 1.0, 1.0, Unit::Percent).gentle(),
        ParamInfo::linear("Pitch envelope", -48.0, 48.0, 0.0, Unit::Semitones).gentle(),
        ParamInfo::log("Pitch envelope time", 0.005, 2.0, 0.1, Unit::Seconds).gentle(),
    ]
}

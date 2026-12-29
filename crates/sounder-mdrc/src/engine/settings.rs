//! The parameter values in the units of the engine.

use crate::params::{PARAM_COUNT, index};
use crate::{VOICES, Waves};

/// The octaves of the cutoff are counted from this key (C4).
pub(super) const TRACK_KEY: f32 = 60.0;

/// The key of an oscillator that does not follow the keys (C3).
const FIXED_KEY: f32 = 48.0;

/// How the synth plays notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Each note has a chip.
    Poly,
    /// Each note has an oscillator of the first chip.
    ThreeNotes,
    /// One note on the first chip.
    Mono,
    /// One note on all chips.
    Unison,
}

/// The length of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum FrameClock {
    /// Frames in one second.
    Rate(f64),
    /// Beats of the project in one frame.
    Beats(f64),
}

impl FrameClock {
    /// Give the clock of a parameter step.
    fn from_step(step: f32) -> Self {
        match step as usize {
            0 => Self::Rate(50.0),
            1 => Self::Rate(60.0),
            2 => Self::Rate(100.0),
            3 => Self::Rate(200.0),
            4 => Self::Beats(1.0 / 4.0),
            5 => Self::Beats(1.0 / 8.0),
            6 => Self::Beats(1.0 / 16.0),
            7 => Self::Beats(1.0 / 6.0),
            _ => Self::Beats(1.0 / 12.0),
        }
    }

    /// Give the seconds of a frame at `tempo` in BPM.
    pub(super) fn seconds(self, tempo: f64) -> f64 {
        match self {
            Self::Rate(rate) => 1.0 / rate,
            Self::Beats(beats) => beats * 60.0 / tempo,
        }
    }
}

/// The settings of one oscillator. The pulse width is not here, because it glides.
#[derive(Clone, Copy, Debug)]
pub(super) struct OscSettings {
    pub(super) waves: Waves,
    /// The distance from the key in semitones, with the cents.
    pub(super) semitones: f32,
    pub(super) ring: bool,
    pub(super) sync: bool,
    /// The test bit. Only the wave table sets it.
    pub(super) test: bool,
    /// The oscillator has a wave or a wave table. Without both it is only a source, and its
    /// envelope stays closed.
    pub(super) sounds: bool,
    pub(super) filtered: bool,
    /// The key that plays in place of the note.
    pub(super) fixed_key: Option<f32>,
    pub(super) attack: u8,
    pub(super) decay: u8,
    pub(super) sustain: u8,
    pub(super) release: u8,
}

/// The settings that the chips read at each control block.
#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    pub(super) oscillators: [OscSettings; VOICES],
    /// The outputs of the filter: low, band, high.
    pub(super) outputs: [bool; 3],
    pub(super) resonance: u8,
    pub(super) key_track: f32,
    pub(super) velocity_cutoff: f32,
    pub(super) character: f32,
    pub(super) volume: u8,
    pub(super) volume_clicks: bool,
    pub(super) computer_output: bool,
    pub(super) noise_floor: f32,
    /// The detune of the outer chips in semitones.
    pub(super) detune: f32,
    pub(super) width: f32,
    pub(super) glide: f32,
    pub(super) bend_range: f32,
    pub(super) restart_frames: u8,
    pub(super) velocity_level: f32,
    pub(super) vibrato_rate: f32,
    /// The vibrato depth and the added depth at full mod wheel, in semitones.
    pub(super) vibrato_depth: f32,
    pub(super) wheel_vibrato: f32,
    pub(super) vibrato_delay: f32,
    pub(super) frame: FrameClock,
}

impl Settings {
    /// Read the settings from the parameter values.
    pub(super) fn new(values: &[f32; PARAM_COUNT]) -> Self {
        let on = |at: usize| values[at] >= 0.5;
        // The steps of the 4-bit registers. The conversion stops at 0.
        let step = |at: usize| values[at].round() as u8;
        Self {
            oscillators: index::OSC.map(|first| OscSettings {
                waves: Waves::from_bits(step(first + index::WAVE)),
                sounds: step(first + index::WAVE) != 0,
                test: false,
                semitones: values[first + index::SEMITONES] + values[first + index::FINE] / 100.0,
                ring: on(first + index::RING),
                sync: on(first + index::SYNC),
                filtered: on(first + index::TO_FILTER),
                fixed_key: (!on(first + index::KEY_FOLLOW)).then_some(FIXED_KEY),
                attack: step(first + index::ATTACK),
                decay: step(first + index::DECAY),
                sustain: step(first + index::SUSTAIN),
                release: step(first + index::RELEASE),
            }),
            outputs: [index::LOW_PASS, index::BAND_PASS, index::HIGH_PASS].map(on),
            resonance: (values[index::RESONANCE] * 15.0).round() as u8,
            key_track: values[index::KEY_TRACK],
            velocity_cutoff: values[index::VELOCITY_CUTOFF],
            character: values[index::CHARACTER],
            volume: step(index::VOLUME),
            volume_clicks: on(index::VOLUME_CLICKS),
            computer_output: on(index::COMPUTER_OUTPUT),
            noise_floor: values[index::NOISE_FLOOR],
            detune: values[index::UNISON_DETUNE] / 100.0,
            width: values[index::WIDTH],
            glide: values[index::GLIDE],
            bend_range: values[index::BEND_RANGE],
            restart_frames: step(index::HARD_RESTART),
            velocity_level: values[index::VELOCITY_LEVEL],
            vibrato_rate: values[index::VIBRATO_RATE],
            vibrato_depth: values[index::VIBRATO_DEPTH] / 100.0,
            wheel_vibrato: values[index::WHEEL_VIBRATO] / 100.0,
            vibrato_delay: values[index::VIBRATO_DELAY],
            frame: FrameClock::from_step(values[index::FRAME_CLOCK].round()),
        }
    }

    /// Give the voice mode of a parameter step.
    pub(super) fn mode(step: f32) -> Mode {
        match step.round() as u8 {
            0 => Mode::Poly,
            1 => Mode::ThreeNotes,
            2 => Mode::Mono,
            _ => Mode::Unison,
        }
    }
}

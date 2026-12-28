//! The programs and the timbres of Workstation, read from the parameter values.

use sounder_dsp::LfoShape;
use sounder_dsp::filter::FilterKind;
use sounder_synths::db_to_gain;

use crate::index;

/// The settings of one oscillator of a program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct OscSettings {
    pub(super) multisample: usize,
    pub(super) gain: f32,
    /// The transpose in semitones (octave, transpose or interval, detune).
    pub(super) semitones: f32,
}

/// A program: the sound settings of the first [`index::PROGRAM_SIZE`] parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Program {
    pub(super) double: bool,
    pub(super) osc: [OscSettings; 2],
    pub(super) pitch_start: f32,
    pub(super) pitch_attack: f32,
    pub(super) pitch_release_level: f32,
    pub(super) pitch_release: f32,
    pub(super) cutoff: f32,
    pub(super) resonance: f32,
    pub(super) filter_env: f32,
    pub(super) key_track: f32,
    pub(super) velocity_cutoff: f32,
    pub(super) osc2_cutoff: f32,
    pub(super) filter_adsr: [f32; 4],
    pub(super) amp_adsr: [f32; 4],
    pub(super) velocity_level: f32,
    pub(super) key_level: f32,
    pub(super) lfo_shape: LfoShape,
    pub(super) lfo_rate: f32,
    pub(super) lfo_delay: f32,
    pub(super) lfo_pitch: f32,
    pub(super) lfo_filter: f32,
    pub(super) wheel_pitch: f32,
    pub(super) gain: f32,
    pub(super) pan: f32,
    pub(super) bend_range: f32,
    pub(super) pressure_cutoff: f32,
    /// The filter type, `None` for the classic low pass.
    pub(super) filter: Option<FilterKind>,
    pub(super) filter_morph: f32,
}

impl Program {
    /// Read a program from parameter values ([`crate::PARAM_COUNT`] values).
    #[inline]
    pub fn from_values(v: &[f32]) -> Self {
        use index::*;
        let octave = |step: f32| 12.0 * (step.round() - 2.0);
        let adsr = |start: usize| [v[start], v[start + 1], v[start + 2], v[start + 3]];
        Self {
            double: v[OSC_MODE] >= 0.5,
            osc: [
                OscSettings {
                    multisample: v[OSC1_SAMPLE].round().max(0.0) as usize,
                    gain: db_to_gain(v[OSC1_LEVEL]),
                    semitones: octave(v[OSC1_OCTAVE]) + v[OSC1_TUNE],
                },
                OscSettings {
                    multisample: v[OSC2_SAMPLE].round().max(0.0) as usize,
                    gain: db_to_gain(v[OSC2_LEVEL]),
                    semitones: octave(v[OSC2_OCTAVE]) + v[OSC2_INTERVAL] + v[OSC2_DETUNE] / 100.0,
                },
            ],
            pitch_start: v[PITCH_START],
            pitch_attack: v[PITCH_ATTACK],
            pitch_release_level: v[PITCH_RELEASE_LEVEL],
            pitch_release: v[PITCH_RELEASE],
            cutoff: v[CUTOFF],
            resonance: v[RESONANCE],
            filter_env: v[FILTER_ENV],
            key_track: v[KEY_TRACK],
            velocity_cutoff: v[VELOCITY_CUTOFF],
            osc2_cutoff: v[OSC2_CUTOFF],
            filter_adsr: adsr(FILTER_ATTACK),
            amp_adsr: adsr(AMP_ATTACK),
            velocity_level: v[VELOCITY_LEVEL],
            key_level: v[KEY_LEVEL],
            lfo_shape: LfoShape::from_step(v[LFO_WAVE]),
            lfo_rate: v[LFO_RATE],
            lfo_delay: v[LFO_DELAY],
            lfo_pitch: v[LFO_PITCH],
            lfo_filter: v[LFO_FILTER],
            wheel_pitch: v[WHEEL_PITCH],
            gain: db_to_gain(v[LEVEL]),
            pan: v[PAN],
            bend_range: v[BEND_RANGE],
            pressure_cutoff: v[PRESSURE_CUTOFF],
            filter: match v[FILTER_TYPE].round() as usize {
                0 => None,
                step => Some(FilterKind::from_step(step - 1)),
            },
            filter_morph: v[FILTER_MORPH],
        }
    }

    /// The number of oscillators.
    #[inline]
    pub(super) fn oscillators(&self) -> usize {
        if self.double { 2 } else { 1 }
    }
}

/// Give the program of a voice: `None` is the Edit program, else a factory program.
#[inline]
pub(super) fn program_of<'a>(
    edit: &'a Program,
    factory: &'a [Program],
    program: Option<usize>,
) -> &'a Program {
    program.and_then(|p| factory.get(p)).unwrap_or(edit)
}

/// One timbre of a combi.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Timbre {
    /// 0 = off, 1 = the Edit program, 2 and up = factory program `program - 2`.
    pub(super) program: usize,
    pub(super) keys: (u8, u8),
    pub(super) velocities: (u8, u8),
    /// 0 = any channel, else the channel 1 to 16.
    pub(super) channel: u8,
    pub(super) transpose: f32,
    pub(super) gain: f32,
    pub(super) pan: f32,
}

impl Timbre {
    pub(super) fn from_values(v: &[f32], t: usize) -> Self {
        use index::*;
        let get = |field| v[timbre(t, field)];
        let byte = |field| get(field).round().clamp(0.0, 127.0) as u8;
        Self {
            program: get(T_PROGRAM).round().max(0.0) as usize,
            keys: (byte(T_KEY_LOW), byte(T_KEY_HIGH)),
            velocities: (byte(T_VELOCITY_LOW), byte(T_VELOCITY_HIGH)),
            channel: byte(T_CHANNEL),
            transpose: get(T_TRANSPOSE),
            gain: db_to_gain(get(T_LEVEL)),
            pan: get(T_PAN),
        }
    }

    /// Tell if the timbre plays a note on `channel` (0 to 15) with `key` and `velocity` (1 to 127).
    pub(super) fn accepts(&self, channel: u8, key: u8, velocity: u8) -> bool {
        self.program > 0
            && (self.channel == 0 || self.channel == channel + 1)
            && (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

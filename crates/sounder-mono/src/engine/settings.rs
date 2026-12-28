//! The settings of the voice of Mono that come from the parameter values.

use sounder_dsp::filter::FilterKind;
use sounder_dsp::lfo::{self, LfoShape};
use sounder_synths::Expression;

use crate::filter::FilterMode;
use crate::osc::OscSettings;
use crate::{PARAM_COUNT, index};

/// The largest gain of the drive at drive 1.
const DRIVE_GAIN: f32 = 8.0;

/// The feedback gain of the brute factor at 1.
const BRUTE_GAIN: f32 = 1.5;

/// The settings of filter 2 for one block.
#[derive(Debug, Clone, Copy)]
pub(super) struct Filter2 {
    pub(super) kind: FilterKind,
    pub(super) parallel: bool,
}

impl Filter2 {
    /// Give the settings of the values `v`, or `None` while filter 2 is off.
    pub(super) fn new(v: &[f32; PARAM_COUNT]) -> Option<Self> {
        let step = v[index::FILTER2_TYPE].round() as usize;
        (step > 0).then(|| Self {
            kind: FilterKind::from_step(step - 1),
            parallel: v[index::FILTER_ROUTING] >= 0.5,
        })
    }
}

/// The settings of the voice that come from the parameter values.
pub(super) struct Settings {
    pub(super) shape1: LfoShape,
    pub(super) sync1: Option<f64>,
    pub(super) shape2: LfoShape,
    pub(super) sync2: Option<f64>,
    pub(super) mode: FilterMode,
    pub(super) resonance: f32,
    pub(super) drive: f32,
    pub(super) brute: f32,
    pub(super) bend: f32,
    pub(super) vibrato_depth: f32,
    pub(super) pressure: f32,
    pub(super) base: OscSettings,
}

impl Settings {
    /// Give the settings of the values `v` and the controllers.
    pub(super) fn new(v: &[f32; PARAM_COUNT], expression: &Expression) -> Self {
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

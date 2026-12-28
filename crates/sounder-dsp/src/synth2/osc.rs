//! The oscillators: waves, unison copies, warps, and their settings.

use sounder_modkit::Matrix;

use super::frame::{Frame, Values};
use super::params::{
    FINE, LEVEL, MAX_UNISON, OCTAVE, PAN, PARAM_COUNT, SEMI, SHAPE, TABLE, TABLE_NAMES,
    UNISON_BLEND, UNISON_CURVE, UNISON_DETUNE, UNISON_SPREAD, UNISON_VOICES, UNISON_WARP_SPREAD,
    WARP_SOURCE, WARP1_AMOUNT, WARP1_MODE, WARP2_AMOUNT, WARP2_MODE, WAVE, osc_param, warp_param,
};
use super::warp::{TableRef, WARP_SOURCES, Warp};
use crate::oscillator::poly_blep;
use crate::wavetable::Wavetable;
use crate::{approx, wavetable};

/// The wave of an oscillator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Wave {
    #[default]
    Saw,
    Pulse,
    Triangle,
    Sine,
    Table,
}

impl Wave {
    pub(super) fn from_step(step: f32) -> Self {
        match step as usize {
            1 => Self::Pulse,
            2 => Self::Triangle,
            3 => Self::Sine,
            4 => Self::Table,
            _ => Self::Saw,
        }
    }

    /// Give the sample at phase `t` (cycles) for a phase `increment` and a `shape` from 0 to 1.
    #[inline]
    pub(super) fn sample(self, t: f32, increment: f32, shape: f32, table: TableRef<'_>) -> f32 {
        match self {
            Self::Saw => 2.0 * t - 1.0 - poly_blep(t, increment),
            Self::Pulse => {
                let width = 0.5 - 0.45 * shape;
                let naive = if t < width { 1.0 } else { -1.0 };
                // The mean of a narrow pulse is not 0: take it away, so the pulse has no DC.
                naive + poly_blep(t, increment)
                    - poly_blep((t + 1.0 - width).fract(), increment)
                    - (2.0 * width - 1.0)
            }
            // The triangle of the basic table has no aliasing.
            Self::Triangle => table_basic().sample(t, 1.0 / 3.0, increment),
            Self::Sine => approx::sin_cycles(t),
            Self::Table => table.sample(t, shape, increment),
        }
    }

    /// Give the table and the position that the warps read for this wave:
    /// the wave of the basic table that sounds most like it.
    #[inline]
    pub(super) fn warp_table<'a>(self, table: TableRef<'a>, shape: f32) -> (TableRef<'a>, f32) {
        let basic = TableRef::Builtin(table_basic());
        match self {
            Self::Table => (table, shape),
            Self::Sine => (basic, 0.0),
            Self::Triangle => (basic, 1.0 / 3.0),
            Self::Saw => (basic, 2.0 / 3.0),
            Self::Pulse => (basic, 1.0),
        }
    }
}

/// The basic wavetable: sine, triangle, saw and square.
#[inline]
fn table_basic() -> &'static Wavetable {
    &wavetable::tables()[0]
}

/// The unison copies of one oscillator: the detune ratio and the left and
/// right gains (with the blend, the spread, the pan and the level) of each copy.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Copies {
    pub(super) count: usize,
    /// The place of each copy from -1 to 1, for the warp spread.
    pub(super) offset: [f32; MAX_UNISON],
    pub(super) ratio: [f32; MAX_UNISON],
    pub(super) weight: [f32; MAX_UNISON],
    pub(super) left: [f32; MAX_UNISON],
    pub(super) right: [f32; MAX_UNISON],
}

impl Copies {
    /// Make the copies of oscillator `osc` with the values of `v`.
    pub(super) fn new(osc: usize, v: &Values<'_>) -> Self {
        let count = v.base[UNISON_VOICES] as usize + 1;
        let weight = unison_weights(count, v.get(UNISON_BLEND));
        let detune = v.get(UNISON_DETUNE);
        let curve = v.base[UNISON_CURVE];
        let spread = v.get(UNISON_SPREAD);
        let pan = v.get(osc_param(osc, PAN));
        let level = v.get(osc_param(osc, LEVEL));
        let mut copies = Self {
            count,
            weight,
            ..Self::default()
        };
        for (copy, weight) in weight.iter().enumerate().take(count) {
            let offset = if count == 1 {
                0.0
            } else {
                copy as f32 / (count - 1) as f32 * 2.0 - 1.0
            };
            let shaped = if curve == 0.0 {
                offset
            } else {
                offset.signum() * offset.abs().powf(approx::exp2(2.0 * curve))
            };
            copies.offset[copy] = offset;
            copies.ratio[copy] = approx::exp2(detune * shaped / 1_200.0);
            let (l, r) = pan_gains(pan + spread * offset);
            copies.left[copy] = l * level * weight;
            copies.right[copy] = r * level * weight;
        }
        copies
    }

    /// Tell if the copies of oscillator `osc` have a modulation: then each voice makes its own.
    fn modulated(osc: usize, matrix: &Matrix) -> bool {
        [
            UNISON_BLEND,
            UNISON_DETUNE,
            UNISON_SPREAD,
            osc_param(osc, PAN),
            osc_param(osc, LEVEL),
        ]
        .iter()
        .any(|index| matrix.modulates(*index))
    }
}

/// The settings of one oscillator without modulation, for all voices.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OscPlan {
    pub(super) wave: Wave,
    pub(super) table: usize,
    pub(super) shape: f32,
    /// The pitch offset (octave, semitones, fine) as a frequency ratio.
    pub(super) ratio: f32,
    /// Tells if the matrix modulates a setting of the oscillator: then each voice reads them.
    pub(super) modulated: bool,
    /// Tells if the matrix modulates a setting of the unison copies: then each voice makes its own.
    pub(super) own_copies: bool,
    /// The modes of the two warps.
    warps: [Warp; 2],
    /// The source of the FM, AM and RM warps (see [`WARP_SOURCES`]).
    source: usize,
}

impl OscPlan {
    pub(super) fn new(osc: usize, base: &[f32; PARAM_COUNT], matrix: &Matrix) -> Self {
        let offset = (base[osc_param(osc, OCTAVE)] - 3.0) * 12.0
            + base[osc_param(osc, SEMI)]
            + base[osc_param(osc, FINE)] / 100.0;
        Self {
            wave: Wave::from_step(base[osc_param(osc, WAVE)]),
            table: (base[osc_param(osc, TABLE)] as usize).min(TABLE_NAMES.len() - 1),
            shape: base[osc_param(osc, SHAPE)],
            ratio: approx::exp2(offset / 12.0),
            modulated: [SHAPE, SEMI, FINE]
                .iter()
                .any(|offset| matrix.modulates(osc_param(osc, *offset))),
            own_copies: Copies::modulated(osc, matrix),
            warps: [WARP1_MODE, WARP2_MODE].map(|m| Warp::from_step(base[warp_param(osc, m)])),
            source: (base[warp_param(osc, WARP_SOURCE)] as usize).min(WARP_SOURCES.len() - 1),
        }
    }
}

/// Give the left and right gain of a pan position from -1 to 1: 1 on both sides in the center.
fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    ((1.0 - pan).sqrt(), (1.0 + pan).sqrt())
}

/// The settings of one oscillator of a voice for one control block.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OscControl {
    /// Tells if the oscillator plays or another part reads it.
    pub(super) needed: bool,
    pub(super) wave: Wave,
    pub(super) table: usize,
    pub(super) shape: f32,
    pub(super) copies: Copies,
    pub(super) warp: OscWarp,
}

/// The warps of one oscillator of a voice for one control block.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OscWarp {
    pub(super) modes: [Warp; 2],
    pub(super) amounts: [f32; 2],
    /// The source of the FM, AM and RM warps (see [`WARP_SOURCES`]).
    pub(super) source: usize,
    /// Tells if a warp has an amount above 0: then the oscillator runs through the warps.
    pub(super) on: bool,
    /// Tells if a warp with corners changes a copy of the oscillator.
    pub(super) corners: bool,
}

impl OscWarp {
    /// Tell if a warp with an amount above 0 reads the source.
    #[inline]
    pub(super) fn reads_source(&self) -> bool {
        self.on
            && self
                .modes
                .iter()
                .zip(self.amounts)
                .any(|(mode, amount)| mode.uses_source() && amount > 0.0)
    }
}

/// Give the warps of oscillator `osc` for one control block with the values of `v`.
#[inline]
pub(super) fn osc_warp(osc: usize, frame: &Frame<'_>, v: &Values<'_>) -> OscWarp {
    let plan = &frame.plans.oscs[osc];
    if plan.warps == [Warp::Off; 2] {
        return OscWarp::default();
    }
    let amounts = [WARP1_AMOUNT, WARP2_AMOUNT].map(|offset| v.get(warp_param(osc, offset)));
    let on = plan
        .warps
        .iter()
        .zip(amounts)
        .any(|(mode, amount)| *mode != Warp::Off && amount > 0.0);
    // The spread can give a copy an amount when the knob is at 0.
    let corners = plan.warps.iter().zip(amounts).any(|(mode, amount)| {
        mode.has_corners() && (amount > 0.0 || v.get(UNISON_WARP_SPREAD) > 0.0)
    });
    OscWarp {
        modes: plan.warps,
        amounts,
        source: plan.source,
        on,
        corners: on && corners,
    }
}

/// Give the level of each unison copy: the center copies get `1 - blend`, the outer
/// ones `blend`. The sum of the squared levels is 1, so the loudness stays the same.
pub fn unison_weights(copies: usize, blend: f32) -> [f32; MAX_UNISON] {
    let mut weights = [0.0; MAX_UNISON];
    if copies <= 1 {
        weights[0] = 1.0;
        return weights;
    }
    let center = |copy: usize| {
        if copies % 2 == 1 {
            copy == copies / 2
        } else {
            copy == copies / 2 || copy + 1 == copies / 2
        }
    };
    let mut sum = 0.0;
    for (copy, weight) in weights.iter_mut().enumerate().take(copies) {
        *weight = if center(copy) { 1.0 - blend } else { blend };
        sum += *weight * *weight;
    }
    let norm = if sum > 0.0 { 1.0 / sum.sqrt() } else { 0.0 };
    for weight in &mut weights {
        *weight *= norm;
    }
    weights
}

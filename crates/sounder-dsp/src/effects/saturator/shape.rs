//! The curves of the saturator and the fade between two of them.

use super::{CURVE, PARAMS, POINT};
use crate::approx;
use crate::effects::distortion::{Curve, Kind};
use crate::effects::free_curve::{FreeCurve, POINTS};

/// The number of curves from before the drawn curve. A change between them has no fade.
pub(super) const OLD_STEPS: usize = 4;

/// The step of the curve that a person draws.
pub const FREE: f32 = 7.0;

/// The names of the curves.
pub(super) const NAMES: &[&str] = &[
    "Soft", "Tape", "Hard", "Fold", "Tube", "Diode", "Fuzz", "Free",
];

/// The length of the fade between two curves in seconds.
const FADE_SECONDS: f32 = 0.01;

/// A curve that is ready to run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    /// `x / (1 + |x|)`.
    Soft,
    /// A tanh.
    Tape,
    /// A hard clip.
    Hard,
    /// A sine fold: the peaks fold back instead of a clip.
    Fold,
    /// A curve of the distortion with a fixed shape.
    Shared(Curve),
    /// The curve that a person draws.
    Free(FreeCurve),
}

impl Shape {
    /// Give the curve of the parameter values that `value` gives.
    pub(super) fn new(value: impl Fn(usize) -> f32) -> Self {
        // The parameter has whole steps.
        match value(CURVE) as usize {
            0 => Self::Soft,
            1 => Self::Tape,
            2 => Self::Hard,
            3 => Self::Fold,
            4 => Self::Shared(Curve::new(Kind::Tube, 0.5, 0.0)),
            // The lower half has 30 % of the level: near a diode with some leak.
            5 => Self::Shared(Curve::new(Kind::Rectify, 0.35, 0.0)),
            6 => Self::Shared(Curve::new(Kind::Fuzz, 0.2, 0.0)),
            _ => {
                let points: [f32; POINTS] = std::array::from_fn(|n| value(POINT + n));
                Self::Free(FreeCurve::new(points))
            }
        }
    }

    /// Give the curve of a list of parameter values. A missing value has its default.
    pub(super) fn of(params: &[f32]) -> Self {
        Self::new(|index| {
            let info = &PARAMS[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        })
    }

    /// Give the output for a sample after the drive.
    #[inline]
    pub(super) fn at(&self, x: f32) -> f32 {
        match self {
            Self::Soft => x / (1.0 + x.abs()),
            Self::Tape => approx::tanh_fine(x),
            Self::Hard => x.clamp(-1.0, 1.0),
            Self::Fold => (x * std::f32::consts::FRAC_PI_2).sin(),
            Self::Shared(curve) => curve.at(x),
            Self::Free(curve) => curve.at(x),
        }
    }

    /// Tell if the curve is one of the first [`OLD_STEPS`].
    fn is_old(&self) -> bool {
        !matches!(self, Self::Shared(_) | Self::Free(_))
    }
}

/// The curve that runs, and the fade to the next one.
#[derive(Debug, Clone)]
pub(super) struct Shaper {
    pub(super) now: Shape,
    /// The next curve and the frames of the fade that are done.
    next: Option<(Shape, u32)>,
    fade_frames: u32,
}

impl Shaper {
    pub(super) fn new(shape: Shape, rate: f32) -> Self {
        Self {
            now: shape,
            next: None,
            fade_frames: ((FADE_SECONDS * rate) as u32).max(1),
        }
    }

    pub(super) fn is_fading(&self) -> bool {
        self.next.is_some()
    }

    /// Go to a curve. Two old curves change at once, as before the drawn
    /// curve: an old project keeps its samples.
    pub(super) fn go_to(&mut self, shape: Shape) {
        if self.now.is_old() && shape.is_old() {
            self.now = shape;
        } else if self.now != shape {
            self.next = Some((shape, 0));
        }
    }

    /// Move the fade one frame. Give the next curve and its part, or `None`
    /// while only [`Shaper::now`] sounds.
    #[inline]
    pub(super) fn advance(&mut self) -> Option<(Shape, f32)> {
        let (shape, done) = self.next.as_mut()?;
        *done += 1;
        if *done < self.fade_frames {
            return Some((*shape, *done as f32 / self.fade_frames as f32));
        }
        self.now = *shape;
        self.next = None;
        None
    }
}

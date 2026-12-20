//! A modulation route: a source, a target and how the source moves the target.

use serde::{Deserialize, Serialize};

use crate::curve;
use crate::source::Source;

/// The target of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    /// A parameter of the synth, by its parameter index.
    Param(u16),
    /// The amount of another route, by its index in the route list (the
    /// modulation of a modulation).
    Route(u16),
}

impl Default for Target {
    fn default() -> Self {
        Self::Param(0)
    }
}

/// A route from a source to a target.
///
/// The value of a route is `shape(source) × aux × amount`:
///
/// - `bipolar` moves a source from 0 to 1 to the range -1 to 1, so the
///   target moves to both sides of its knob value. A bipolar source stays.
/// - `curve` bends the source value (see [`curve::shape`]).
/// - `aux` (not [`Source::Off`]) multiplies the value by the aux source.
/// - `amount` goes from -1 to 1 of the target range. For a parameter on a
///   log scale it is a part of the octaves of the range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    /// The source.
    pub source: Source,
    /// The target.
    pub target: Target,
    /// The amount from -1 to 1.
    pub amount: f32,
    /// Tells if a source from 0 to 1 moves the target to both sides.
    pub bipolar: bool,
    /// The curve of the source value, from -1 to 1. 0 is a straight line.
    pub curve: f32,
    /// The aux source that scales the value, or [`Source::Off`] for none.
    pub aux: Source,
    /// Tells if the route plays. A route that is off keeps its settings.
    pub on: bool,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            source: Source::Off,
            target: Target::default(),
            amount: 0.0,
            bipolar: false,
            curve: 0.0,
            aux: Source::Off,
            on: true,
        }
    }
}

impl Route {
    /// Make a route from `source` to parameter `param` with `amount`.
    pub fn new(source: Source, param: u16, amount: f32) -> Self {
        Self {
            source,
            target: Target::Param(param),
            amount,
            ..Self::default()
        }
    }

    /// Give the route with its values in their ranges.
    pub fn clamped(mut self) -> Self {
        self.amount = finite_or_zero(self.amount).clamp(-1.0, 1.0);
        self.curve = finite_or_zero(self.curve).clamp(-1.0, 1.0);
        self
    }

    /// Give the source value after the polarity and the curve (not the aux and the amount).
    pub fn shaped(&self, value: f32) -> f32 {
        let value = if self.bipolar && !self.source.is_bipolar() {
            2.0 * value - 1.0
        } else {
            value
        };
        curve::shape(value, self.curve)
    }
}

/// Give `value`, or 0 for NaN and infinity.
pub(crate) fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_route_plays_the_source_as_it_is() {
        let route = Route::new(Source::Velocity, 3, 0.5);
        assert!(route.on);
        assert_eq!(route.shaped(0.25), 0.25);
    }

    #[test]
    fn bipolar_moves_a_unipolar_source_only() {
        let mut route = Route::new(Source::Velocity, 3, 0.5);
        route.bipolar = true;
        assert_eq!(route.shaped(0.0), -1.0);
        assert_eq!(route.shaped(1.0), 1.0);
        route.source = Source::Lfo(0);
        assert_eq!(route.shaped(-0.5), -0.5);
    }

    #[test]
    fn clamped_limits_the_values() {
        let mut route = Route::new(Source::Key, 1, 7.0);
        route.curve = f32::NAN;
        let route = route.clamped();
        assert_eq!(route.amount, 1.0);
        assert_eq!(route.curve, 0.0);
    }

    #[test]
    fn short_text_reads_with_defaults() {
        let route: Route =
            ron::from_str("(source: Lfo(2), target: Param(36), amount: 0.25)").expect("route text");
        assert_eq!(route, Route::new(Source::Lfo(2), 36, 0.25));
    }
}

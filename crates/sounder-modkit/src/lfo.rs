//! LFOs with a drawn shape.
//!
//! A shape is a list of points from phase 0 to 1. Each point has a value
//! from -1 to 1 and a curve to the next point, or a step (the value stays
//! until the next point). After the last point the shape goes back to the
//! first point, so the shape loops. A point at phase 1 ends the shape there.
//!
//! The modes: a new start at each note ([`LfoMode::Retrigger`]), free per
//! voice ([`LfoMode::Free`]), one cycle and then the end value
//! ([`LfoMode::OneShot`]), and an envelope ([`LfoMode::Envelope`]): one cycle
//! that waits at the sustain phase while the note is held.

use serde::{Deserialize, Serialize};
use sounder_core::transport::TransportInfo;

use crate::curve;
use crate::route::finite_or_zero;

/// The highest number of points of a shape.
pub const MAX_POINTS: usize = 32;

/// The slowest and the fastest free rate in Hz.
pub const RATE_RANGE: (f32, f32) = (0.01, 100.0);

/// One point of a shape.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    /// The phase from 0 to 1.
    pub x: f32,
    /// The value from -1 to 1.
    pub y: f32,
    /// The curve to the next point, from -1 to 1 (see [`curve::bend`]).
    pub curve: f32,
    /// Tells if the value stays until the next point (a step).
    pub step: bool,
}

impl Point {
    /// Make a point with a straight line to the next point.
    pub const fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            curve: 0.0,
            step: false,
        }
    }

    /// Give the point with its values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            x: finite_or_zero(self.x).clamp(0.0, 1.0),
            y: finite_or_zero(self.y).clamp(-1.0, 1.0),
            curve: finite_or_zero(self.curve).clamp(-1.0, 1.0),
            step: self.step,
        }
    }
}

/// A shape with a fixed size, for the audio thread.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    points: [Point; MAX_POINTS],
    count: usize,
}

impl PartialEq for Shape {
    fn eq(&self, other: &Self) -> bool {
        self.points() == other.points()
    }
}

impl Default for Shape {
    fn default() -> Self {
        Self::new(&LfoDef::triangle())
    }
}

impl Shape {
    /// Make a shape from the first [`MAX_POINTS`] points.
    pub fn new(points: &[Point]) -> Self {
        let mut shape = Self {
            points: [Point::default(); MAX_POINTS],
            count: 0,
        };
        for (index, point) in points.iter().take(MAX_POINTS).enumerate() {
            shape.set_point(index, *point);
        }
        shape.set_count(points.len());
        shape
    }

    /// The points.
    pub fn points(&self) -> &[Point] {
        &self.points[..self.count]
    }

    /// Change point `index`. An index out of range does nothing.
    pub fn set_point(&mut self, index: usize, point: Point) {
        if let Some(slot) = self.points.get_mut(index) {
            *slot = point.clamped();
        }
    }

    /// Change the number of points (at most [`MAX_POINTS`]).
    pub fn set_count(&mut self, count: usize) {
        self.count = count.min(MAX_POINTS);
    }

    /// Give the value at `phase` (from 0 to 1).
    ///
    /// The points need no order: an edit can send the points one by one.
    pub fn value_at(&self, phase: f32) -> f32 {
        let points = self.points();
        let Some(first) = points.first() else {
            return 0.0;
        };
        // The point at or before the phase, the point after it, the first and the last point.
        let (mut before, mut after) = (None::<&Point>, None::<&Point>);
        let (mut lowest, mut highest) = (first, first);
        for point in points {
            if point.x <= phase && before.is_none_or(|b| point.x >= b.x) {
                before = Some(point);
            }
            if point.x > phase && after.is_none_or(|a| point.x < a.x) {
                after = Some(point);
            }
            if point.x < lowest.x {
                lowest = point;
            }
            if point.x >= highest.x {
                highest = point;
            }
        }
        let (from, from_x) = before.map_or((highest, highest.x - 1.0), |p| (p, p.x));
        let (to, to_x) = after.map_or((lowest, lowest.x + 1.0), |p| (p, p.x));
        let length = to_x - from_x;
        if from.step || length <= 0.0 {
            return from.y;
        }
        let t = (phase - from_x) / length;
        from.y + (to.y - from.y) * curve::bend(t, from.curve)
    }
}

/// The mode of an LFO. See the module documentation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoMode {
    /// A new start at the start phase for each note.
    #[default]
    Retrigger,
    /// The phase runs on from note to note. With a sync and a playing
    /// transport, the phase follows the song position.
    Free,
    /// One cycle from the start phase, then the value at phase 1 stays.
    OneShot,
    /// One cycle that waits at the sustain phase until the note ends.
    Envelope,
}

/// The settings of an LFO without its shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LfoSettings {
    /// The free rate in Hz.
    pub rate: f32,
    /// The cycle length in quarter notes for a tempo sync, 0 for the free rate.
    pub sync: f32,
    /// The mode.
    pub mode: LfoMode,
    /// The start phase from 0 to 1.
    pub phase: f32,
    /// The time from the note start to the LFO start in seconds.
    pub delay: f32,
    /// The time of the fade-in after the delay in seconds (the "rise").
    pub rise: f32,
    /// The phase where [`LfoMode::Envelope`] waits while the note is held.
    pub sustain: f32,
}

impl Default for LfoSettings {
    fn default() -> Self {
        Self {
            rate: 2.0,
            sync: 0.0,
            mode: LfoMode::Retrigger,
            phase: 0.0,
            delay: 0.0,
            rise: 0.0,
            sustain: 0.5,
        }
    }
}

impl LfoSettings {
    /// Give the settings with the values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            rate: finite_or_zero(self.rate).clamp(RATE_RANGE.0, RATE_RANGE.1),
            sync: finite_or_zero(self.sync).clamp(0.0, 64.0),
            mode: self.mode,
            phase: finite_or_zero(self.phase).clamp(0.0, 1.0),
            delay: finite_or_zero(self.delay).clamp(0.0, 30.0),
            rise: finite_or_zero(self.rise).clamp(0.0, 30.0),
            sustain: finite_or_zero(self.sustain).clamp(0.0, 1.0),
        }
    }
}

/// An LFO as the patch keeps it: the settings and the points of the shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LfoDef {
    /// The settings.
    pub settings: LfoSettings,
    /// The points of the shape, by phase.
    pub points: Vec<Point>,
}

impl Default for LfoDef {
    fn default() -> Self {
        Self {
            settings: LfoSettings::default(),
            points: Self::triangle(),
        }
    }
}

impl LfoDef {
    /// The points of a triangle that starts at 0 and rises.
    pub fn triangle() -> Vec<Point> {
        vec![
            Point::new(0.0, 0.0),
            Point::new(0.25, 1.0),
            Point::new(0.75, -1.0),
        ]
    }

    /// The points of a sine: 16 lines.
    pub fn sine() -> Vec<Point> {
        (0..16)
            .map(|n| {
                let x = n as f32 / 16.0;
                Point::new(x, (x * std::f32::consts::TAU).sin())
            })
            .collect()
    }

    /// The points of a rising ramp.
    pub fn saw() -> Vec<Point> {
        vec![Point::new(0.0, -1.0), Point::new(1.0, 1.0)]
    }

    /// The points of a falling ramp (for an envelope or a pluck).
    pub fn ramp_down() -> Vec<Point> {
        vec![Point::new(0.0, 1.0), Point::new(1.0, -1.0)]
    }

    /// The points of a square.
    pub fn square() -> Vec<Point> {
        let step = |x, y| Point {
            step: true,
            ..Point::new(x, y)
        };
        vec![step(0.0, 1.0), step(0.5, -1.0)]
    }

    /// Give the LFO with the values in their ranges and the points in phase
    /// order (at most [`MAX_POINTS`]).
    pub fn normalized(mut self) -> Self {
        self.settings = self.settings.clamped();
        self.points.truncate(MAX_POINTS);
        for point in &mut self.points {
            *point = point.clamped();
        }
        self.points.sort_by(|a, b| a.x.total_cmp(&b.x));
        self
    }
}

/// The running state of an LFO in one voice.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LfoState {
    /// The phase in cycles.
    phase: f64,
    /// The time since the note start in seconds.
    seconds: f32,
    /// Tells if the note ended.
    released: bool,
}

impl LfoState {
    /// Start a note.
    pub fn start(&mut self, settings: &LfoSettings) {
        if settings.mode != LfoMode::Free {
            self.phase = f64::from(settings.phase);
        }
        self.seconds = 0.0;
        self.released = false;
    }

    /// End the note: an envelope LFO goes on after its sustain phase.
    pub fn release(&mut self) {
        self.released = true;
    }

    /// Give the value now and move `seconds` on.
    pub fn next_value(
        &mut self,
        settings: &LfoSettings,
        shape: &Shape,
        transport: &TransportInfo,
        seconds: f32,
    ) -> f32 {
        let value =
            shape.value_at(self.phase as f32) * fade(self.seconds, settings.delay, settings.rise);
        if self.seconds >= settings.delay {
            self.advance(settings, transport, seconds);
        }
        self.seconds += seconds;
        value
    }

    /// Move the phase `seconds` on.
    fn advance(&mut self, settings: &LfoSettings, transport: &TransportInfo, seconds: f32) {
        let sync = f64::from(settings.sync);
        if sync > 0.0 && transport.playing && settings.mode == LfoMode::Free {
            // A free synced LFO follows the song position.
            self.phase = (transport.beats / sync + f64::from(settings.phase)).rem_euclid(1.0);
            return;
        }
        let rate = if sync > 0.0 {
            transport.tempo / 60.0 / sync
        } else {
            f64::from(settings.rate)
        };
        let next = self.phase + rate * f64::from(seconds);
        self.phase = match settings.mode {
            LfoMode::Retrigger | LfoMode::Free => next.rem_euclid(1.0),
            LfoMode::OneShot => next.min(1.0),
            LfoMode::Envelope => {
                let stop = if self.released {
                    1.0
                } else {
                    f64::from(settings.sustain)
                };
                if self.phase < stop {
                    next.min(stop)
                } else {
                    self.phase
                }
            }
        };
    }
}

/// Give the gain of the delay and the rise at `seconds` after the note start.
fn fade(seconds: f32, delay: f32, rise: f32) -> f32 {
    let after = seconds - delay;
    if after < 0.0 {
        0.0
    } else if rise > 0.0 {
        (after / rise).min(1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(settings: &LfoSettings, shape: &Shape, steps: usize, seconds: f32) -> Vec<f32> {
        let mut state = LfoState::default();
        state.start(settings);
        let transport = TransportInfo::default();
        (0..steps)
            .map(|_| state.next_value(settings, shape, &transport, seconds))
            .collect()
    }

    #[test]
    fn a_triangle_shape() {
        let shape = Shape::default();
        assert_eq!(shape.value_at(0.0), 0.0);
        assert_eq!(shape.value_at(0.25), 1.0);
        assert!((shape.value_at(0.5)).abs() < 1e-6);
        assert_eq!(shape.value_at(0.75), -1.0);
        assert!((shape.value_at(0.875) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_sine_shape_is_near_a_sine() {
        let shape = Shape::new(&LfoDef::sine());
        for n in 0..32 {
            let phase = n as f32 / 32.0;
            let sine = (phase * std::f32::consts::TAU).sin();
            assert!((shape.value_at(phase) - sine).abs() < 0.03, "{phase}");
        }
    }

    #[test]
    fn steps_and_curves() {
        let shape = Shape::new(&LfoDef::square());
        assert_eq!(shape.value_at(0.3), 1.0);
        assert_eq!(shape.value_at(0.7), -1.0);
        let curved = Shape::new(&[
            Point {
                curve: 0.8,
                ..Point::new(0.0, 0.0)
            },
            Point::new(1.0, 1.0),
        ]);
        assert!(curved.value_at(0.25) > 0.25);
    }

    #[test]
    fn points_in_any_order_give_the_same_shape() {
        let mut points = LfoDef::triangle();
        let sorted = Shape::new(&points);
        points.reverse();
        let reversed = Shape::new(&points);
        for n in 0..20 {
            let phase = n as f32 / 20.0;
            assert_eq!(sorted.value_at(phase), reversed.value_at(phase));
        }
    }

    #[test]
    fn a_free_rate_moves_the_phase() {
        let settings = LfoSettings {
            rate: 1.0,
            ..LfoSettings::default()
        };
        let values = run(&settings, &Shape::default(), 5, 0.25);
        assert_eq!(values[0], 0.0);
        assert_eq!(values[1], 1.0);
        assert!(values[2].abs() < 1e-6);
        assert_eq!(values[3], -1.0);
        assert!(values[4].abs() < 1e-6);
    }

    #[test]
    fn one_shot_stays_at_the_end() {
        let settings = LfoSettings {
            rate: 1.0,
            mode: LfoMode::OneShot,
            ..LfoSettings::default()
        };
        let shape = Shape::new(&LfoDef::ramp_down());
        let values = run(&settings, &shape, 8, 0.25);
        assert_eq!(values[0], 1.0);
        assert_eq!(values[4], -1.0);
        assert_eq!(values[7], -1.0);
    }

    #[test]
    fn envelope_mode_waits_for_the_note_end() {
        let settings = LfoSettings {
            rate: 1.0,
            mode: LfoMode::Envelope,
            sustain: 0.5,
            ..LfoSettings::default()
        };
        let shape = Shape::new(&LfoDef::ramp_down());
        let transport = TransportInfo::default();
        let mut state = LfoState::default();
        state.start(&settings);
        for _ in 0..10 {
            state.next_value(&settings, &shape, &transport, 0.25);
        }
        assert_eq!(state.next_value(&settings, &shape, &transport, 0.25), 0.0);
        state.release();
        state.next_value(&settings, &shape, &transport, 0.25);
        state.next_value(&settings, &shape, &transport, 0.25);
        assert_eq!(state.next_value(&settings, &shape, &transport, 0.25), -1.0);
    }

    #[test]
    fn delay_and_rise() {
        let settings = LfoSettings {
            rate: 1.0,
            delay: 0.5,
            rise: 1.0,
            ..LfoSettings::default()
        };
        let shape = Shape::new(&[Point::new(0.0, 1.0)]);
        let values = run(&settings, &shape, 6, 0.25);
        assert_eq!(&values[..2], &[0.0, 0.0]);
        assert_eq!(values[2], 0.0);
        assert_eq!(values[3], 0.25);
        assert_eq!(values[5], 0.75);
    }

    #[test]
    fn a_synced_free_lfo_follows_the_song() {
        let settings = LfoSettings {
            sync: 4.0,
            mode: LfoMode::Free,
            ..LfoSettings::default()
        };
        let transport = TransportInfo {
            playing: true,
            beats: 1.0,
            ..TransportInfo::default()
        };
        let mut state = LfoState::default();
        state.start(&settings);
        state.next_value(&settings, &Shape::default(), &transport, 0.01);
        // Beat 1 of a cycle of 4 beats is phase 0.25, the top of the triangle.
        assert_eq!(
            state.next_value(&settings, &Shape::default(), &transport, 0.01),
            1.0
        );
    }

    #[test]
    fn normalized_sorts_and_limits_the_points() {
        let def = LfoDef {
            settings: LfoSettings {
                rate: -3.0,
                ..LfoSettings::default()
            },
            points: vec![Point::new(0.9, 3.0), Point::new(0.1, 0.0)],
        }
        .normalized();
        assert_eq!(def.points[0].x, 0.1);
        assert_eq!(def.points[1].y, 1.0);
        assert_eq!(def.settings.rate, RATE_RANGE.0);
    }
}

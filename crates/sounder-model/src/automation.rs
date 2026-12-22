//! Automation: envelopes that change a parameter over time.
//!
//! An [`AutomationLane`] connects an [`Envelope`] to one parameter of a
//! track: the volume, the pan, the mute, a send, a parameter of an effect
//! device or a parameter of the instrument.
//!
//! - A track has arrangement lanes: the point positions are ticks on the
//!   timeline.
//! - A clip slot has clip envelopes: the point positions are ticks from the
//!   launch of the clip. They repeat with the clip.
//!
//! - A return track and the master have arrangement lanes too.
//!
//! The values are in the units of the parameter: a linear gain for the volume
//! and the sends, -1 to 1 for the pan, 0 or 1 for the mute, -1 to 1 for the
//! crossfader, and the parameter value for devices and instruments.
//!
//! Each point has a curve for the segment after it: 0 is a straight line,
//! a positive value bends the line to a slow start, a negative value to a fast
//! start. See [`shape`].

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::device::DeviceId;
use crate::project::{ChannelTarget, ReturnId, TrackId};
use crate::timeline::ClipId;

/// Two points closer than this (in ticks) have the same position.
pub const POINT_EPSILON: f64 = 1e-6;

/// A parameter of a track that automation can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AutomationTarget {
    /// The volume of the channel (linear gain).
    Volume,
    /// The pan of the channel (-1 to 1).
    Pan,
    /// The mute of the channel (0 or 1).
    Mute,
    /// The level of the send to a return track (linear gain).
    Send(ReturnId),
    /// A parameter of an effect device in the chain of the track (device, parameter index).
    Device(DeviceId, usize),
    /// A parameter of the instrument of the track (parameter index).
    Instrument(usize),
    /// The crossfader position (-1 to 1). Only the master has it.
    Crossfader,
}

impl AutomationTarget {
    /// Read a target: `volume`, `pan`, `mute`, `xfade`, `send:r1`, `d3:2`
    /// (device d3, parameter 2) or `inst:4` (instrument parameter 4).
    /// Parameter numbers start at 1.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "volume" | "vol" => return Some(Self::Volume),
            "pan" => return Some(Self::Pan),
            "mute" => return Some(Self::Mute),
            "xfade" | "crossfader" => return Some(Self::Crossfader),
            _ => {}
        }
        let (kind, number) = text.split_once(':')?;
        if kind == "send" {
            let id = number.strip_prefix('r').unwrap_or(number).parse().ok()?;
            return Some(Self::Send(ReturnId(id)));
        }
        let index = number.parse::<usize>().ok()?.checked_sub(1)?;
        match kind {
            "inst" => Some(Self::Instrument(index)),
            device => {
                let id = device.strip_prefix('d')?.parse().ok()?;
                Some(Self::Device(DeviceId(id), index))
            }
        }
    }

    /// Tell if the target has only on and off values. Its envelope holds each value until the next point.
    pub fn is_toggle(self) -> bool {
        self == Self::Mute
    }
}

impl fmt::Display for AutomationTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Volume => write!(f, "volume"),
            Self::Pan => write!(f, "pan"),
            Self::Mute => write!(f, "mute"),
            Self::Send(id) => write!(f, "send:{id}"),
            Self::Device(id, index) => write!(f, "{id}:{}", index + 1),
            Self::Instrument(index) => write!(f, "inst:{}", index + 1),
            Self::Crossfader => write!(f, "xfade"),
        }
    }
}

/// The owner of automation lanes: the arrangement of a channel, or a clip slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutomationOwner {
    /// The arrangement lanes of a track.
    Track(TrackId),
    /// The clip envelopes of a slot (track, scene index).
    Slot(TrackId, usize),
    /// The clip envelopes of a timeline clip (track, clip).
    Clip(TrackId, ClipId),
    /// The arrangement lanes of a return track.
    Return(ReturnId),
    /// The arrangement lanes of the master.
    Master,
}

impl AutomationOwner {
    /// The track of the owner, or `None` for a return track and the master.
    pub fn track(self) -> Option<TrackId> {
        match self {
            Self::Track(track) | Self::Slot(track, _) | Self::Clip(track, _) => Some(track),
            Self::Return(_) | Self::Master => None,
        }
    }

    /// The mixer channel of the owner.
    pub fn channel(self) -> ChannelTarget {
        match self {
            Self::Track(track) | Self::Slot(track, _) | Self::Clip(track, _) => {
                ChannelTarget::Track(track)
            }
            Self::Return(id) => ChannelTarget::Return(id),
            Self::Master => ChannelTarget::Master,
        }
    }

    /// Give the arrangement owner of a channel.
    pub fn of_channel(channel: ChannelTarget) -> Self {
        match channel {
            ChannelTarget::Track(track) => Self::Track(track),
            ChannelTarget::Return(id) => Self::Return(id),
            ChannelTarget::Master => Self::Master,
        }
    }
}

impl fmt::Display for AutomationOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Slot(track, scene) => write!(f, "slot {track}:{}", scene + 1),
            Self::Clip(track, clip) => write!(f, "clip {track}:{clip}"),
            Self::Return(id) => write!(f, "return {id}"),
            Self::Master => write!(f, "master"),
        }
    }
}

/// The largest curve value of a point. See [`shape`].
pub const MAX_CURVE: f32 = 0.95;

/// One point of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AutomationPoint {
    /// The position in ticks.
    pub tick: f64,
    /// The value in the units of the parameter.
    pub value: f32,
    /// The curve of the segment after the point, from `-MAX_CURVE` to
    /// `MAX_CURVE`. 0 is a straight line (version 9 and later).
    #[serde(default, skip_serializing_if = "is_straight")]
    pub curve: f32,
}

impl AutomationPoint {
    /// Make a point with a straight segment after it.
    pub fn new(tick: f64, value: f32) -> Self {
        Self {
            tick,
            value,
            curve: 0.0,
        }
    }
}

fn is_straight(curve: &f32) -> bool {
    *curve == 0.0
}

/// Give the part of the way from one value to the next at the part `part`
/// (0 to 1) of a segment with the curve `curve`.
///
/// A curve of 0 gives `part` unchanged. A positive curve starts slow and ends
/// fast, a negative curve starts fast and ends slow. The shape is a power
/// curve, so the ends stay at 0 and 1.
pub fn shape(part: f32, curve: f32) -> f32 {
    if curve == 0.0 {
        return part;
    }
    let curve = curve.clamp(-MAX_CURVE, MAX_CURVE);
    // The exponent goes from 1 / 20 to 20: a strong bend at the curve limits.
    let exponent = 20.0_f32.powf(curve);
    part.clamp(0.0, 1.0).powf(exponent)
}

/// Points sorted by position. Between two points, the value moves in a
/// straight line (or holds, for a toggle target).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<AutomationPoint>", into = "Vec<AutomationPoint>")]
pub struct Envelope {
    points: Vec<AutomationPoint>,
}

impl Envelope {
    /// Make an envelope. Points before tick 0 and points with a value that is
    /// not finite are removed. Of two points at the same position, the last one stays.
    pub fn new(points: Vec<AutomationPoint>) -> Self {
        let mut envelope = Self::default();
        for point in points {
            envelope.insert(point);
        }
        envelope
    }

    /// The points, sorted by position.
    pub fn points(&self) -> &[AutomationPoint] {
        &self.points
    }

    /// Tell if the envelope has no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Add a point. A point at the same position gets the new value. Give the
    /// index of the point, or `None` if the point is not valid.
    ///
    /// A curve that is not finite becomes a straight line, and a curve
    /// outside `-MAX_CURVE` to `MAX_CURVE` is clamped.
    pub fn insert(&mut self, mut point: AutomationPoint) -> Option<usize> {
        if !is_valid(&point) {
            return None;
        }
        point.curve = clean_curve(point.curve);
        let index = self
            .points
            .partition_point(|p| p.tick < point.tick - POINT_EPSILON);
        match self.points.get_mut(index) {
            Some(existing) if (existing.tick - point.tick).abs() <= POINT_EPSILON => {
                existing.value = point.value;
            }
            _ => self.points.insert(index, point),
        }
        Some(index)
    }

    /// Remove the point at `index`. Give the removed point.
    pub fn remove(&mut self, index: usize) -> Option<AutomationPoint> {
        (index < self.points.len()).then(|| self.points.remove(index))
    }

    /// Move the point at `index` to a new position and value. Give its new index.
    pub fn move_point(&mut self, index: usize, point: AutomationPoint) -> Option<usize> {
        // Check before the removal: a bad point must not delete the old one.
        if !is_valid(&point) {
            return None;
        }
        self.remove(index)?;
        self.insert(point)
    }

    /// Change the curve of the segment after the point at `index`. Give `false`
    /// if the point does not exist.
    pub fn set_curve(&mut self, index: usize, curve: f32) -> bool {
        let Some(point) = self.points.get_mut(index) else {
            return false;
        };
        point.curve = clean_curve(curve);
        true
    }

    /// Remove the points at the indexes in `indexes`. Wrong indexes are ignored.
    pub fn remove_many(&mut self, indexes: &[usize]) {
        let mut index = 0;
        self.points.retain(|_| {
            let keep = !indexes.contains(&index);
            index += 1;
            keep
        });
    }

    /// Multiply the positions of the points by `factor`.
    pub fn stretch(&mut self, factor: f64) {
        for point in &mut self.points {
            point.tick *= factor;
        }
    }

    /// Put the time ranges `parts` (start and end ticks) one after the other
    /// from tick 0: the curve of a section edit. `hold` tells that the values
    /// hold between the points (see [`Self::value_at`]).
    ///
    /// Each part starts with its value of now. Where the value jumps between
    /// two parts, the jump takes the last tick of the first part.
    pub fn arrange(&mut self, parts: &[(f64, f64)], hold: bool) {
        if self.points.is_empty() {
            return;
        }
        let mut points = Vec::with_capacity(self.points.len());
        let mut at = 0.0;
        for &(start, end) in parts.iter().filter(|p| p.1 > p.0) {
            points.extend(self.slice(start, end, hold).into_iter().map(|mut p| {
                p.point.tick += at - start;
                p
            }));
            at += end - start;
        }
        self.points = without_idle(points);
    }

    /// Put `points` in place of the curve from `start` to `end` ticks. The curve
    /// before `start` and from `end` on does not change, also at the edges: the
    /// jumps to and from the new points take one tick inside the range.
    /// `base` is the value of an empty envelope. `hold` tells that the values
    /// hold between the points.
    pub fn replace_range(
        &mut self,
        (start, end): (f64, f64),
        points: &[AutomationPoint],
        base: f32,
        hold: bool,
    ) {
        if self.points.is_empty() {
            self.points.push(AutomationPoint::new(start, base));
        }
        let old_start = self.value_at(start, hold);
        // A jump at the start of the range needs one tick after the old value.
        let jumps = start > 0.0 && !hold && points.first().map(|p| p.value) != old_start;
        let mut new = Envelope::new(points.to_vec()).slice(start, end, hold);
        let mut all = if start > 0.0 {
            self.slice(0.0, start, hold)
        } else {
            Vec::new()
        };
        if let Some(value) = old_start.filter(|_| jumps) {
            // The old curve reaches its value at `start`, not one tick before.
            all.pop_if(|p| p.added && p.point.tick > start - 1.5);
            all.push(EdgePoint::added(start, value));
            // The first new point is one tick later and keeps its curve.
            new.retain(|p| p.point.tick <= start || p.point.tick > start + 1.0);
            if let Some(first) = new.first_mut() {
                first.point.tick = start + 1.0;
            }
        }
        all.extend(new);
        all.extend(self.slice(end, f64::INFINITY, hold));
        self.points = without_idle(all);
    }

    /// Give the curve from `start` up to `end` ticks as points. A point that
    /// the envelope does not have marks each cut: at `start`, and one tick
    /// before `end`. An `end` that is not finite has no cut.
    fn slice(&self, start: f64, end: f64, hold: bool) -> Vec<EdgePoint> {
        let index_at = |tick: f64| {
            self.points
                .partition_point(|p| p.tick < tick - POINT_EPSILON)
        };
        let (first, last) = (index_at(start), index_at(end));
        let mut points = Vec::with_capacity(last.saturating_sub(first) + 2);
        let has_start = self.points[first..last]
            .first()
            .is_some_and(|p| p.tick <= start + POINT_EPSILON);
        if !has_start && let Some(value) = self.value_at(start, hold) {
            points.push(EdgePoint::added(start, value));
            // The rest of a bent segment is no power curve: straight parts follow it.
            let bent = first > 0 && !hold && self.points[first - 1].curve != 0.0;
            if bent && let Some(next) = self.points.get(first) {
                let to = next.tick.min(end - 1.0);
                for part in 1..CUT_PARTS {
                    let tick = start + (to - start) * f64::from(part) / f64::from(CUT_PARTS);
                    let value = self.value_at(tick, hold).unwrap_or(value);
                    points.push(EdgePoint::added(tick, value));
                }
            }
        }
        points.extend(self.points[first..last].iter().map(|&point| EdgePoint {
            point,
            added: false,
        }));
        // The first part of a bent segment keeps its curve: a power curve that
        // is cut is the same power curve.
        if end.is_finite() && !hold {
            let edge = end - 1.0;
            if points
                .last()
                .is_some_and(|p| p.point.tick < edge - POINT_EPSILON)
                && let Some(value) = self.value_at(edge, hold)
            {
                points.push(EdgePoint::added(edge, value));
            }
        }
        points
    }

    /// Remove the points after `start` up to and with `end` (ticks).
    pub fn clear_range(&mut self, start: f64, end: f64) {
        self.points
            .retain(|p| p.tick <= start + POINT_EPSILON || p.tick > end + POINT_EPSILON);
    }

    /// Insert `length` ticks of time at `at`: the points at and after `at`
    /// move later. If points come before and after `at`, a point at `at`
    /// keeps the value there, so the curve before `at` does not change.
    pub fn insert_time(&mut self, at: f64, length: f64) {
        let first_after = self.points.partition_point(|p| p.tick < at - POINT_EPSILON);
        if first_after == self.points.len() || length <= 0.0 {
            return;
        }
        let value = self.value_at(at, false);
        for point in &mut self.points[first_after..] {
            point.tick += length;
        }
        if first_after > 0
            && let Some(value) = value
        {
            self.insert(AutomationPoint::new(at, value));
        }
    }

    /// Delete the time from `start` to `end` ticks: the points in the range
    /// go, and the later points move `end - start` ticks earlier. Give `true`
    /// if a point changed.
    ///
    /// The value at `start` stays for the curve before the cut, and the value
    /// at `end` follows one tick later for the curve after the cut.
    pub fn delete_time(&mut self, start: f64, end: f64) -> bool {
        let length = end - start;
        let first = self
            .points
            .partition_point(|p| p.tick < start - POINT_EPSILON);
        if first == self.points.len() || length <= 0.0 {
            return false;
        }
        let before = (first > 0).then(|| self.value_at(start, false)).flatten();
        let after = self
            .points
            .last()
            .filter(|p| p.tick > end + POINT_EPSILON)
            .and_then(|_| self.value_at(end, false));
        self.points
            .retain(|p| p.tick < start - POINT_EPSILON || p.tick > end + POINT_EPSILON);
        for point in &mut self.points[first..] {
            point.tick -= length;
        }
        if let Some(value) = before {
            self.insert(AutomationPoint::new(start, value));
        }
        if let Some(value) = after.filter(|v| Some(*v) != before) {
            let tick = if before.is_some() { start + 1.0 } else { start };
            self.insert(AutomationPoint::new(tick, value));
        }
        true
    }

    /// Give the value at `tick`, or `None` for an empty envelope.
    ///
    /// Before the first point, the value is the first value. After the last
    /// point, it is the last value. `hold` keeps each value until the next
    /// point, without a slope (for toggle targets).
    pub fn value_at(&self, tick: f64, hold: bool) -> Option<f32> {
        let first = self.points.first()?;
        let next = self.points.partition_point(|p| p.tick <= tick);
        if next == 0 {
            return Some(first.value);
        }
        let before = self.points[next - 1];
        let Some(after) = self.points.get(next) else {
            return Some(before.value);
        };
        if hold {
            return Some(before.value);
        }
        let span = after.tick - before.tick;
        let part = shape(((tick - before.tick) / span) as f32, before.curve);
        Some(before.value + (after.value - before.value) * part)
    }
}

/// The straight parts that replace the rest of a bent segment after a cut.
const CUT_PARTS: u32 = 16;

/// A point of a part of an envelope.
#[derive(Debug, Clone, Copy)]
struct EdgePoint {
    point: AutomationPoint,
    /// Tells if the cut made the point: the envelope does not have it.
    added: bool,
}

impl EdgePoint {
    fn added(tick: f64, value: f32) -> Self {
        Self {
            point: AutomationPoint::new(tick, value),
            added: true,
        }
    }
}

/// Give the points without the added points that change nothing: the points
/// before and after them have the same value. One point always stays.
fn without_idle(points: Vec<EdgePoint>) -> Vec<AutomationPoint> {
    let mut kept: Vec<AutomationPoint> = Vec::with_capacity(points.len());
    for (index, p) in points.iter().enumerate() {
        let same = |other: Option<&AutomationPoint>| other.is_none_or(|o| o.value == p.point.value);
        let next = points.get(index + 1).map(|n| &n.point);
        let idle =
            p.added && same(kept.last()) && same(next) && (next.is_some() || !kept.is_empty());
        if !idle {
            kept.push(p.point);
        }
    }
    kept
}

/// Tell if a point has a finite position at or after tick 0 and a finite value.
fn is_valid(point: &AutomationPoint) -> bool {
    point.tick.is_finite() && point.tick >= 0.0 && point.value.is_finite()
}

/// Give a curve in the range of [`shape`]. A curve that is not finite becomes 0.
fn clean_curve(curve: f32) -> f32 {
    if curve.is_finite() {
        curve.clamp(-MAX_CURVE, MAX_CURVE)
    } else {
        0.0
    }
}

// A file gives the points through `Envelope::new`, which sorts them and removes bad points.
impl From<Vec<AutomationPoint>> for Envelope {
    fn from(points: Vec<AutomationPoint>) -> Self {
        Self::new(points)
    }
}

impl From<Envelope> for Vec<AutomationPoint> {
    fn from(envelope: Envelope) -> Self {
        envelope.points
    }
}

/// An envelope for one parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationLane {
    /// The parameter.
    pub target: AutomationTarget,
    /// The points.
    pub envelope: Envelope,
    /// Tells if a manual change of the parameter stopped the automation. A
    /// "re-enable automation" clears it. A project file does not keep it.
    #[serde(skip)]
    pub overridden: bool,
}

impl AutomationLane {
    /// Make an empty lane for a target.
    pub fn new(target: AutomationTarget) -> Self {
        Self {
            target,
            envelope: Envelope::default(),
            overridden: false,
        }
    }
}

/// Give the lane for `target` in `lanes`, or `None`.
pub fn lane(lanes: &[AutomationLane], target: AutomationTarget) -> Option<&AutomationLane> {
    lanes.iter().find(|lane| lane.target == target)
}

/// Give the lane for `target` in `lanes`. A missing lane is added.
pub fn lane_or_insert(
    lanes: &mut Vec<AutomationLane>,
    target: AutomationTarget,
) -> &mut AutomationLane {
    let index = match lanes.iter().position(|lane| lane.target == target) {
        Some(index) => index,
        None => {
            lanes.push(AutomationLane::new(target));
            lanes.len() - 1
        }
    };
    &mut lanes[index]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(tick: f64, value: f32) -> AutomationPoint {
        AutomationPoint::new(tick, value)
    }

    #[test]
    fn curve_bends_the_segment_and_keeps_the_ends() {
        assert_eq!(shape(0.3, 0.0), 0.3);
        assert!(shape(0.5, 0.5) < 0.5);
        assert!(shape(0.5, -0.5) > 0.5);
        for curve in [-0.95, -0.3, 0.4, 0.95] {
            assert_eq!(shape(0.0, curve), 0.0);
            assert_eq!(shape(1.0, curve), 1.0);
        }
        let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
        assert!(envelope.set_curve(0, 0.5));
        assert!(envelope.value_at(50.0, false).unwrap() < 0.5);
        assert!(!envelope.set_curve(5, 0.5));
    }

    #[test]
    fn remove_many_removes_the_listed_points() {
        let mut envelope = Envelope::new(
            [0.0, 100.0, 200.0, 300.0]
                .into_iter()
                .map(|t| point(t, 0.0))
                .collect(),
        );
        envelope.remove_many(&[1, 3, 9]);
        let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
        assert_eq!(ticks, [0.0, 200.0]);
    }

    #[test]
    fn insert_sorts_and_replaces_same_position() {
        let mut envelope = Envelope::new(vec![point(960.0, 0.5), point(0.0, 1.0)]);
        assert_eq!(envelope.points(), [point(0.0, 1.0), point(960.0, 0.5)]);
        assert_eq!(envelope.insert(point(960.0, 0.25)), Some(1));
        assert_eq!(envelope.points().len(), 2);
        assert_eq!(envelope.points()[1].value, 0.25);
        assert_eq!(envelope.insert(point(-1.0, 0.0)), None);
        assert_eq!(envelope.insert(point(10.0, f32::NAN)), None);
    }

    #[test]
    fn value_moves_in_a_line_between_points() {
        let envelope = Envelope::new(vec![point(100.0, 0.0), point(200.0, 1.0)]);
        assert_eq!(envelope.value_at(0.0, false), Some(0.0));
        assert_eq!(envelope.value_at(150.0, false), Some(0.5));
        assert_eq!(envelope.value_at(200.0, false), Some(1.0));
        assert_eq!(envelope.value_at(5_000.0, false), Some(1.0));
        assert_eq!(Envelope::default().value_at(0.0, false), None);
    }

    #[test]
    fn hold_keeps_value_until_next_point() {
        let envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
        assert_eq!(envelope.value_at(99.0, true), Some(0.0));
        assert_eq!(envelope.value_at(100.0, true), Some(1.0));
    }

    #[test]
    fn move_and_remove_points() {
        let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
        assert_eq!(envelope.move_point(0, point(200.0, 0.5)), Some(1));
        assert_eq!(envelope.points(), [point(100.0, 1.0), point(200.0, 0.5)]);
        assert_eq!(envelope.remove(0), Some(point(100.0, 1.0)));
        assert_eq!(envelope.remove(5), None);
    }

    #[test]
    fn clear_range_keeps_start_and_removes_up_to_end() {
        let mut envelope = Envelope::new(
            [0.0, 100.0, 200.0, 300.0]
                .into_iter()
                .map(|t| point(t, 0.0))
                .collect(),
        );
        envelope.clear_range(100.0, 200.0);
        let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
        assert_eq!(ticks, [0.0, 100.0, 300.0]);
    }

    #[test]
    fn values_that_are_not_finite_are_refused() {
        // D44: a project file can hold an infinite value or a NaN curve.
        let envelope = Envelope::new(vec![
            AutomationPoint {
                tick: 0.0,
                value: 0.0,
                curve: f32::NAN,
            },
            point(100.0, 1.0),
            point(200.0, f32::INFINITY),
        ]);
        assert_eq!(envelope.points().len(), 2);
        assert_eq!(envelope.points()[0].curve, 0.0);
        assert_eq!(envelope.value_at(50.0, false), Some(0.5));
    }

    #[test]
    fn a_move_to_a_bad_point_keeps_the_old_point() {
        // D44: the move removed the point first, then the insert failed.
        let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
        assert_eq!(envelope.move_point(1, point(f64::INFINITY, 1.0)), None);
        assert_eq!(envelope.move_point(1, point(50.0, f32::NAN)), None);
        assert_eq!(envelope.points(), [point(0.0, 0.0), point(100.0, 1.0)]);
    }

    #[test]
    fn insert_time_moves_the_later_points() {
        let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(200.0, 1.0)]);
        envelope.insert_time(100.0, 50.0);
        assert_eq!(
            envelope.points(),
            [point(0.0, 0.0), point(100.0, 0.5), point(250.0, 1.0)]
        );
        // Nothing after the position: no change.
        envelope.insert_time(300.0, 50.0);
        assert_eq!(envelope.points().len(), 3);
    }

    #[test]
    fn delete_time_removes_the_range_and_keeps_both_values_at_the_cut() {
        let mut envelope = Envelope::new(vec![
            point(0.0, 0.0),
            point(100.0, 1.0),
            point(200.0, 0.0),
            point(400.0, 1.0),
        ]);
        assert!(envelope.delete_time(50.0, 250.0));
        assert_eq!(
            envelope.points(),
            [
                point(0.0, 0.0),
                point(50.0, 0.5),
                point(51.0, 0.25),
                point(200.0, 1.0)
            ]
        );
        // Nothing after the range start: no change.
        assert!(!envelope.delete_time(500.0, 600.0));
        assert_eq!(envelope.points().len(), 4);
    }

    #[test]
    fn targets_parse_their_text() {
        for target in [
            AutomationTarget::Volume,
            AutomationTarget::Pan,
            AutomationTarget::Mute,
            AutomationTarget::Send(ReturnId(2)),
            AutomationTarget::Device(DeviceId(3), 1),
            AutomationTarget::Instrument(4),
            AutomationTarget::Crossfader,
        ] {
            assert_eq!(AutomationTarget::parse(&target.to_string()), Some(target));
        }
        assert_eq!(
            AutomationTarget::parse("send:2"),
            Some(AutomationTarget::Send(ReturnId(2)))
        );
        assert_eq!(AutomationTarget::parse("inst:0"), None);
        assert_eq!(AutomationTarget::parse("x3:1"), None);
        assert_eq!(AutomationTarget::parse("gain"), None);
    }

    #[test]
    fn lane_or_insert_adds_once() {
        let mut lanes = Vec::new();
        lane_or_insert(&mut lanes, AutomationTarget::Pan)
            .envelope
            .insert(point(0.0, 0.5));
        lane_or_insert(&mut lanes, AutomationTarget::Pan);
        assert_eq!(lanes.len(), 1);
        assert!(lane(&lanes, AutomationTarget::Pan).is_some());
        assert!(lane(&lanes, AutomationTarget::Volume).is_none());
    }

    fn line(points: &[(f64, f32)]) -> Envelope {
        Envelope::new(
            points
                .iter()
                .map(|&(t, v)| AutomationPoint::new(t, v))
                .collect(),
        )
    }

    #[test]
    fn arranged_parts_keep_their_curves_and_jump_in_one_tick() {
        let old = line(&[(0.0, 0.0), (1_000.0, 1.0), (2_000.0, 0.2)]);
        let mut new = old.clone();
        new.arrange(&[(0.0, 500.0), (1_000.0, 2_000.0), (500.0, 1_000.0)], false);
        let same = |new_tick: f64, old_tick: f64| {
            let (a, b) = (new.value_at(new_tick, false), old.value_at(old_tick, false));
            assert!(
                (a.unwrap() - b.unwrap()).abs() < 1e-4,
                "{new_tick}: {a:?} {b:?}"
            );
        };
        for (new_tick, old_tick) in [
            (0.0, 0.0),
            (250.0, 250.0),
            (499.0, 499.0),
            (500.0, 1_000.0),
            (900.0, 1_400.0),
            (1_499.0, 1_999.0),
            (1_500.0, 500.0),
            (1_800.0, 800.0),
        ] {
            same(new_tick, old_tick);
        }
        // The same order changes nothing.
        let mut same = old.clone();
        same.arrange(&[(0.0, f64::INFINITY)], false);
        assert_eq!(same, old);
    }

    #[test]
    fn a_bent_segment_keeps_its_curve_at_a_cut() {
        let mut points = vec![
            AutomationPoint::new(0.0, 0.0),
            AutomationPoint::new(1_600.0, 1.0),
        ];
        points[0].curve = 0.6;
        let old = Envelope::new(points);
        let mut new = old.clone();
        new.arrange(&[(800.0, 1_600.0), (0.0, 800.0)], false);
        for tick in (0..790).step_by(37).map(f64::from) {
            let right =
                new.value_at(tick, false).unwrap() - old.value_at(tick + 800.0, false).unwrap();
            let left =
                new.value_at(tick + 800.0, false).unwrap() - old.value_at(tick, false).unwrap();
            assert!(
                right.abs() < 0.01 && left.abs() < 0.01,
                "{tick}: {right} {left}"
            );
        }
    }

    #[test]
    fn held_values_stay_steps_in_a_new_order() {
        let mut lane = line(&[(0.0, 1.0), (1_000.0, 3.0)]);
        lane.arrange(&[(1_500.0, 2_000.0), (0.0, 1_500.0)], true);
        let values: Vec<_> = lane.points().iter().map(|p| (p.tick, p.value)).collect();
        assert_eq!(values, [(0.0, 3.0), (500.0, 1.0), (1_500.0, 3.0)]);
    }

    #[test]
    fn a_new_range_does_not_change_the_values_outside() {
        let old = line(&[(0.0, 0.0), (4_000.0, 1.0)]);
        let mut new = old.clone();
        let shape = [
            AutomationPoint::new(1_000.0, 0.9),
            AutomationPoint::new(2_500.0, 0.1),
        ];
        new.replace_range((1_000.0, 2_000.0), &shape, 0.5, false);
        for tick in [
            0.0, 500.0, 999.0, 1_000.0, 2_000.0, 2_001.0, 3_000.0, 5_000.0,
        ] {
            let (a, b) = (new.value_at(tick, false), old.value_at(tick, false));
            assert!(
                (a.unwrap() - b.unwrap()).abs() < 1e-4,
                "{tick}: {a:?} {b:?}"
            );
        }
        assert!((new.value_at(1_001.0, false).unwrap() - 0.9).abs() < 0.01);
        assert!(new.value_at(1_998.0, false).unwrap() < 0.4);

        // An empty lane has the value of the fader outside the shape.
        let mut empty = Envelope::default();
        empty.replace_range((1_000.0, 2_000.0), &shape, 0.5, false);
        assert_eq!(empty.value_at(0.0, false), Some(0.5));
        assert_eq!(empty.value_at(2_000.0, false), Some(0.5));
        assert_eq!(empty.value_at(9_000.0, false), Some(0.5));
    }
}

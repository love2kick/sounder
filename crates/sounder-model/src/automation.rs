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
//! The values are in the units of the parameter: a linear gain for the volume
//! and the sends, -1 to 1 for the pan, 0 or 1 for the mute, and the parameter
//! value for devices and instruments.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::device::DeviceId;
use crate::project::{ReturnId, TrackId};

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
}

impl AutomationTarget {
    /// Read a target: `volume`, `pan`, `mute`, `send:r1`, `d3:2` (device d3,
    /// parameter 2) or `inst:4` (instrument parameter 4). Parameter numbers
    /// start at 1.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "volume" | "vol" => return Some(Self::Volume),
            "pan" => return Some(Self::Pan),
            "mute" => return Some(Self::Mute),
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
        }
    }
}

/// The owner of automation lanes: the arrangement of a track, or a clip slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutomationOwner {
    /// The arrangement lanes of a track.
    Track(TrackId),
    /// The clip envelopes of a slot (track, scene index).
    Slot(TrackId, usize),
}

impl AutomationOwner {
    /// The track of the owner.
    pub fn track(self) -> TrackId {
        match self {
            Self::Track(track) | Self::Slot(track, _) => track,
        }
    }
}

impl fmt::Display for AutomationOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Slot(track, scene) => write!(f, "slot {track}:{}", scene + 1),
        }
    }
}

/// One point of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AutomationPoint {
    /// The position in ticks.
    pub tick: f64,
    /// The value in the units of the parameter.
    pub value: f32,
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
    /// not a number are removed. Of two points at the same position, the last one stays.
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
    pub fn insert(&mut self, point: AutomationPoint) -> Option<usize> {
        if !point.tick.is_finite() || point.tick < 0.0 || point.value.is_nan() {
            return None;
        }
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
        self.remove(index)?;
        self.insert(point)
    }

    /// Remove the points after `start` up to and with `end` (ticks).
    pub fn clear_range(&mut self, start: f64, end: f64) {
        self.points
            .retain(|p| p.tick <= start + POINT_EPSILON || p.tick > end + POINT_EPSILON);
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
        let part = ((tick - before.tick) / span) as f32;
        Some(before.value + (after.value - before.value) * part)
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
        AutomationPoint { tick, value }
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
    fn targets_parse_their_text() {
        for target in [
            AutomationTarget::Volume,
            AutomationTarget::Pan,
            AutomationTarget::Mute,
            AutomationTarget::Send(ReturnId(2)),
            AutomationTarget::Device(DeviceId(3), 1),
            AutomationTarget::Instrument(4),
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
}

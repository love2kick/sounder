//! The history of the levels of dynamics devices for their pictures: the
//! detector level and the gain reduction of the last seconds.
//!
//! The engine sends the points only for the devices whose pictures the window
//! shows ([`Controller::trace_devices`]).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use sounder_engine::{Command, DeviceId, MAX_TRACED, MidiPoint, TracePoint};

use super::Controller;
use super::note_history::NoteHistory;

/// The time that the pictures of a history show in seconds.
pub const HISTORY_SECONDS: f32 = 5.0;

/// The time that a history keeps in seconds: the time shaper shows two bars.
const KEPT_SECONDS: f32 = 12.0;

/// The time after the last point in which a history counts as running.
const RUNNING: Duration = Duration::from_millis(250);

/// The level and the gain reduction of a device over the last seconds.
#[derive(Debug, Clone, Default)]
pub struct LevelHistory {
    points: VecDeque<TracePoint>,
    /// The time of all points in seconds.
    seconds: f64,
    /// The time of the last point.
    last: Option<Instant>,
}

impl LevelHistory {
    /// Add the newest point, and forget the points that are too old.
    fn push(&mut self, point: TracePoint) {
        self.points.push_back(point);
        self.seconds += f64::from(point.seconds);
        while let Some(oldest) = self.points.front().map(|point| f64::from(point.seconds))
            && self.seconds - oldest >= f64::from(KEPT_SECONDS)
        {
            self.seconds -= oldest;
            self.points.pop_front();
        }
        self.last = Some(Instant::now());
    }

    /// The points from the newest one to the oldest one.
    pub fn newest_first(&self) -> impl Iterator<Item = &TracePoint> {
        self.points.iter().rev()
    }

    /// Give the newest point while the engine sends points.
    pub fn now(&self) -> Option<&TracePoint> {
        self.points.back().filter(|_| self.is_running())
    }

    /// Tell if the last point is new.
    fn is_running(&self) -> bool {
        self.last.is_some_and(|last| last.elapsed() < RUNNING)
    }

    /// Give the extremes of the last `seconds` seconds.
    pub fn recent(&self, seconds: f32) -> TracePoint {
        let mut recent = TracePoint::SILENCE;
        for point in self.newest_first() {
            if recent.seconds >= seconds {
                break;
            }
            recent.join(*point);
        }
        recent
    }

    /// Tell if new points come and the picture still has a sound: the window
    /// must draw it again.
    pub fn moves(&self) -> bool {
        let has_sound = |point: &TracePoint| point.level > -90.0 || point.reduction < -0.05;
        let mut ago = 0.0;
        let mut shown = self.newest_first().take_while(|point| {
            ago += point.seconds;
            ago <= HISTORY_SECONDS
        });
        self.is_running() && shown.any(has_sound)
    }
}

/// The devices whose histories the engine sends.
#[derive(Debug, Default)]
pub(super) struct Histories {
    devices: HashMap<DeviceId, LevelHistory>,
    /// The notes of the MIDI effects among them.
    pub(super) notes: HashMap<DeviceId, NoteHistory>,
}

impl Histories {
    /// Add a point from the engine. A late point of a device that is not shown any more goes away.
    pub(super) fn push(&mut self, id: DeviceId, point: TracePoint) {
        if let Some(history) = self.devices.get_mut(&id) {
            history.push(point);
        }
    }

    /// Add notes or the state of a MIDI effect from the engine.
    pub(super) fn push_notes(&mut self, id: DeviceId, point: MidiPoint) {
        if self.devices.contains_key(&id) {
            self.notes.entry(id).or_default().push(point);
        }
    }
}

impl Controller {
    /// Ask the engine for the histories of the devices `ids`, and of no other
    /// one. The engine takes the first [`MAX_TRACED`] devices.
    pub fn trace_devices(&mut self, ids: &[DeviceId]) {
        let ids = &ids[..ids.len().min(MAX_TRACED)];
        self.histories.devices.retain(|id, _| ids.contains(id));
        self.histories.notes.retain(|id, _| ids.contains(id));
        for id in ids {
            self.histories.devices.entry(*id).or_default();
        }
        self.send_traced();
    }

    /// Tell if [`Self::trace_devices`] with these devices changes nothing.
    pub fn is_tracing(&self, ids: &[DeviceId]) -> bool {
        let ids = &ids[..ids.len().min(MAX_TRACED)];
        let devices = &self.histories.devices;
        ids.len() == devices.len() && ids.iter().all(|id| devices.contains_key(id))
    }

    /// The history of a device, or `None` if the engine does not send it.
    pub fn level_history(&self, id: DeviceId) -> Option<&LevelHistory> {
        self.histories.devices.get(&id)
    }

    /// Tell the engine the devices, also a new engine.
    pub(super) fn send_traced(&mut self) {
        let mut traced = [None; MAX_TRACED];
        for (place, id) in traced.iter_mut().zip(self.histories.devices.keys()) {
            *place = Some(*id);
        }
        self.send(Command::SetTraced(traced));
    }

    /// Forget the points before another project comes: its devices can have the same IDs.
    pub(super) fn forget_histories(&mut self) {
        for history in self.histories.devices.values_mut() {
            *history = LevelHistory::default();
        }
        self.histories.notes.clear();
    }

    /// Keep `points` as reports of the engine for the device `id`, for window
    /// tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_trace(&mut self, id: DeviceId, points: &[TracePoint]) {
        for point in points {
            self.histories.push(id, *point);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller;

    fn point(level: f32, reduction: f32) -> TracePoint {
        TracePoint {
            seconds: 0.01,
            level,
            reduction,
            ..TracePoint::SILENCE
        }
    }

    #[test]
    fn a_history_keeps_the_last_seconds() {
        let mut c = offline_controller();
        let id = DeviceId(1);
        c.trace_devices(&[id]);
        assert!(!c.level_history(id).unwrap().moves());
        let points: Vec<_> = (0..1_700).map(|n| point(-(n as f32) / 10.0, 0.0)).collect();
        c.report_trace(id, &points);
        let history = c.level_history(id).unwrap();
        let seconds: f32 = history.newest_first().map(|point| point.seconds).sum();
        assert!((seconds - KEPT_SECONDS).abs() < 0.02, "{seconds}");
        assert_eq!(history.newest_first().next(), Some(&points[1_699]));
        // The points of the last seconds are under -90 dB: only an older one has a sound.
        assert!(!history.moves());
        c.report_trace(id, &[point(-20.0, 0.0)]);
        let history = c.level_history(id).unwrap();
        assert!(history.moves());
        // The loudest one of the last three points.
        assert_eq!(history.recent(0.025).level, -20.0);
    }

    #[test]
    fn only_the_shown_devices_have_a_history() {
        let mut c = offline_controller();
        let [a, b] = [DeviceId(1), DeviceId(2)];
        assert!(c.is_tracing(&[]));
        c.trace_devices(&[a, b]);
        assert!(c.is_tracing(&[b, a]) && !c.is_tracing(&[a]));
        c.report_trace(a, &[point(-3.0, -1.0)]);
        c.trace_devices(&[a]);
        // A late point of the other device.
        c.report_trace(b, &[point(-3.0, -1.0)]);
        assert!(c.level_history(b).is_none());
        assert_eq!(c.level_history(a).unwrap().newest_first().count(), 1);
        c.forget_histories();
        assert_eq!(c.level_history(a).unwrap().newest_first().count(), 0);
        let many: Vec<_> = (0..20).map(DeviceId).collect();
        c.trace_devices(&many);
        assert!(c.is_tracing(&many));
    }
}

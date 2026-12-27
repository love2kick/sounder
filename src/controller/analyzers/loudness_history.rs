//! The loudness of the loudness meters over the time.
//!
//! Each report of the engine brings the values of now. The history has one point for each 100 ms:
//! the last 10 minutes, and the whole measurement in longer and longer steps. So its memory has a
//! limit. The time stands still while the song is stopped and nothing sounds.

use std::collections::{HashMap, VecDeque};

use sounder_dsp::loudness::STEP_SECONDS;
use sounder_engine::{DeviceId, Loudness};
use sounder_model::Project;

/// The points of the last 10 minutes.
const LAST_POINTS: usize = 6_000;

/// The most points of the whole measurement. Then two points become one.
const ALL_POINTS: usize = 2_048;

/// The most steps that one report can bring: the window did not run for a longer time.
const MOST_NEW: u32 = 50;

/// The most devices with a history before the ones that are gone go away.
const DEVICES: usize = 16;

/// The highest loudness of a time in LUFS, or `-inf`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessPoint {
    /// The loudness of 400 ms.
    pub momentary: f32,
    /// The loudness of 3 s.
    pub short_term: f32,
}

impl LoudnessPoint {
    /// A time without a sound.
    pub const SILENCE: Self = Self {
        momentary: f32::NEG_INFINITY,
        short_term: f32::NEG_INFINITY,
    };

    /// Give the higher values of two times.
    pub fn max(self, other: Self) -> Self {
        Self {
            momentary: self.momentary.max(other.momentary),
            short_term: self.short_term.max(other.short_term),
        }
    }
}

/// The history of one loudness meter.
#[derive(Debug, Clone)]
pub struct LoudnessHistory {
    last: VecDeque<LoudnessPoint>,
    all: Vec<LoudnessPoint>,
    /// The steps of 100 ms of one point of `all`, and the steps in its newest point.
    width: u32,
    filled: u32,
    highest: LoudnessPoint,
    /// The steps of the last report.
    seen: u32,
    /// After a reset by the user: the reports with this number of steps or more are late.
    late_from: Option<u32>,
}

impl Default for LoudnessHistory {
    fn default() -> Self {
        Self {
            last: VecDeque::new(),
            all: Vec::new(),
            width: 1,
            filled: 0,
            highest: LoudnessPoint::SILENCE,
            seen: 0,
            late_from: None,
        }
    }
}

impl LoudnessHistory {
    /// Take a report. `is_playing` tells if the song plays.
    fn report(&mut self, values: &Loudness, is_playing: bool) {
        if self.late_from.is_some_and(|steps| values.steps >= steps) {
            return;
        }
        self.late_from = None;
        if values.steps < self.seen {
            // The engine started again.
            *self = Self::default();
        }
        let new = (values.steps - self.seen).min(MOST_NEW);
        self.seen = values.steps;
        if !is_playing && values.momentary == f32::NEG_INFINITY {
            return;
        }
        let point = LoudnessPoint {
            momentary: values.momentary,
            short_term: values.short_term,
        };
        for _ in 0..new {
            self.push(point);
        }
    }

    fn push(&mut self, point: LoudnessPoint) {
        self.highest = self.highest.max(point);
        if self.last.len() == LAST_POINTS {
            self.last.pop_front();
        }
        self.last.push_back(point);
        match self.all.last_mut() {
            Some(newest) if self.filled < self.width => {
                *newest = newest.max(point);
                self.filled += 1;
            }
            _ => {
                if self.all.len() == ALL_POINTS {
                    self.halve();
                }
                self.all.push(point);
                self.filled = 1;
            }
        }
    }

    /// Make one point of each two.
    fn halve(&mut self) {
        for n in 0..ALL_POINTS / 2 {
            self.all[n] = self.all[2 * n].max(self.all[2 * n + 1]);
        }
        self.all.truncate(ALL_POINTS / 2);
        self.width *= 2;
    }

    /// The highest momentary and the highest short-term loudness since the start.
    pub fn highest(&self) -> LoudnessPoint {
        self.highest
    }

    /// The time of the measurement in seconds, without the silence of a stopped song.
    pub fn seconds(&self) -> f32 {
        let steps = match self.all.len() {
            0 => 0,
            count => (count as u32 - 1) * self.width + self.filled,
        };
        (f64::from(steps) * STEP_SECONDS) as f32
    }

    /// Give the points of the last `span` seconds, or of the whole measurement (`None`), the oldest
    /// first, and the seconds of one point.
    pub fn points(&self, span: Option<f32>) -> (Vec<LoudnessPoint>, f32) {
        let step = STEP_SECONDS as f32;
        match span {
            Some(seconds) => {
                let count = (seconds / step).round() as usize;
                let from = self.last.len().saturating_sub(count);
                (self.last.range(from..).copied().collect(), step)
            }
            None => (self.all.clone(), step * self.width as f32),
        }
    }
}

/// The histories of all loudness meters.
#[derive(Debug, Default)]
pub(in crate::controller) struct LoudnessHistories {
    devices: HashMap<DeviceId, LoudnessHistory>,
}

impl LoudnessHistories {
    /// Take the report of a device. Only the loudness meters have a history.
    pub(in crate::controller) fn report(
        &mut self,
        project: &Project,
        id: DeviceId,
        values: &Loudness,
        is_playing: bool,
    ) {
        if !self.devices.contains_key(&id) {
            let is_meter = |id| {
                (project.device(id)).is_some_and(|d| d.kind == sounder_engine::DeviceKind::Loudness)
            };
            if !is_meter(id) {
                return;
            }
            if self.devices.len() >= DEVICES {
                self.devices.retain(|id, _| is_meter(*id));
            }
        }
        let history = self.devices.entry(id).or_default();
        history.report(values, is_playing);
    }

    /// Start the history of a device again. The reports that are on their way do not count.
    pub(in crate::controller) fn clear(&mut self, id: DeviceId) {
        if let Some(history) = self.devices.get_mut(&id) {
            *history = LoudnessHistory {
                late_from: (history.seen > 0).then_some(history.seen),
                ..LoudnessHistory::default()
            };
        }
    }

    pub(super) fn of(&self, id: DeviceId) -> Option<&LoudnessHistory> {
        self.devices.get(&id)
    }
}

//! The bars of a render: times to bars and beats.

use sounder_core::time::{MusicalPosition, TempoTimeline};
use sounder_model::Locator;

/// The bar grid of a rendered file: it turns a time in the file into a bar
/// and a beat of the project.
#[derive(Debug, Clone)]
pub struct BarClock {
    timeline: TempoTimeline,
    /// The sample rate of `timeline` and of the file.
    rate: f64,
    /// The samples of the timeline at the file start.
    start_samples: f64,
    /// The locators: the time in the file in seconds and the name.
    locators: Vec<(f64, String)>,
}

impl BarClock {
    /// Make the bar grid of a file that starts at tick `start_tick` of the
    /// project. `timeline` must have the sample rate `rate` of the file.
    pub fn new(timeline: TempoTimeline, rate: f64, start_tick: f64, locators: &[Locator]) -> Self {
        let start_samples = timeline.ticks_to_samples(start_tick);
        let locators = locators
            .iter()
            .map(|l| {
                (
                    (timeline.ticks_to_samples(l.tick) - start_samples) / rate,
                    l.name.clone(),
                )
            })
            .collect();
        Self {
            timeline,
            rate,
            start_samples,
            locators,
        }
    }

    /// Give the position of the time `seconds` in the file.
    pub fn position(&self, seconds: f64) -> MusicalPosition {
        let ticks = self
            .timeline
            .samples_to_ticks(self.start_samples + seconds * self.rate);
        self.timeline.position(ticks.max(0.0))
    }

    /// Give the place of a time as `bar.beat`, for example `17.3`.
    pub fn place(&self, seconds: f64) -> String {
        let p = self.position(seconds);
        format!("{}.{}", p.bar, p.beat)
    }

    /// Give the time in the file in seconds of tick `tick` of the project.
    pub fn seconds_at(&self, tick: f64) -> f64 {
        (self.timeline.ticks_to_samples(tick) - self.start_samples) / self.rate
    }

    /// Give the grid step of `step` ticks nearest to the time `seconds` in
    /// the file: its number from the song start, its time in the file and
    /// its length, both in seconds.
    pub fn nearest_step(&self, seconds: f64, step: f64) -> (i64, f64, f64) {
        let tick = self
            .timeline
            .samples_to_ticks(self.start_samples + seconds * self.rate);
        let n = (tick / step).round();
        let at = self.seconds_at(n * step);
        (n as i64, at, self.seconds_at((n + 1.0) * step) - at)
    }

    /// Give the bars that start before `seconds`: the bar number and its
    /// start in the file in seconds. The first bar can start before 0.
    pub fn bars(&self, seconds: f64) -> Vec<(u64, f64)> {
        let first = self.position(0.0).bar;
        let mut bars = Vec::new();
        for bar in first.. {
            let at = (self.timeline.ticks_to_samples(self.timeline.bar_tick(bar))
                - self.start_samples)
                / self.rate;
            if at >= seconds || bars.len() > 10_000 {
                break;
            }
            bars.push((bar, at));
        }
        bars
    }

    /// The locators that are in the file: the time in seconds and the name.
    pub fn locators(&self, seconds: f64) -> impl Iterator<Item = (f64, &str)> {
        self.locators
            .iter()
            .filter(move |(at, _)| (0.0..seconds).contains(at))
            .map(|(at, name)| (*at, name.as_str()))
    }

    /// Give the name of the section that plays at `seconds`: the last
    /// locator before it, or `None`.
    pub fn section(&self, seconds: f64) -> Option<&str> {
        self.locators
            .iter()
            .filter(|(at, _)| *at <= seconds + 1e-6)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, name)| name.as_str())
    }
}

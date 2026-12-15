//! The CPU load of the engine and of each track, for the views.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sounder_engine::TrackId;

/// The time over which the engine load is averaged.
const WINDOW: Duration = Duration::from_millis(500);

/// The CPU load that the views show. A load of 1.0 is all of the audio time:
/// at this value or above, the output has gaps.
#[derive(Debug, Clone)]
pub struct CpuLoad {
    /// The mean engine load over the last window.
    pub average: f32,
    /// The highest engine load of one block in the last window.
    pub peak: f32,
    /// The last load of each track: its processing time as a part of the audio time.
    pub tracks: HashMap<TrackId, f32>,
    window_start: Instant,
    sum: f32,
    count: u32,
    window_peak: f32,
}

impl Default for CpuLoad {
    fn default() -> Self {
        Self {
            average: 0.0,
            peak: 0.0,
            tracks: HashMap::new(),
            window_start: Instant::now(),
            sum: 0.0,
            count: 0,
            window_peak: 0.0,
        }
    }
}

impl CpuLoad {
    /// Add the load of one engine block that ended at `now`.
    pub(crate) fn add_block(&mut self, load: f32, now: Instant) {
        self.sum += load;
        self.count += 1;
        self.window_peak = self.window_peak.max(load);
        if now.duration_since(self.window_start) >= WINDOW {
            self.average = self.sum / self.count as f32;
            self.peak = self.window_peak;
            self.sum = 0.0;
            self.count = 0;
            self.window_peak = 0.0;
            self.window_start = now;
        }
    }

    /// The load of a track, or 0 if the engine did not report it yet.
    pub fn track(&self, id: TrackId) -> f32 {
        self.tracks.get(&id).copied().unwrap_or(0.0)
    }
}

/// Give a load as a percentage text with one decimal, for example `12.5 %`.
pub fn percent(load: f32) -> String {
    format!("{:.1} %", (load * 100.0).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_gives_average_and_peak() {
        let start = Instant::now();
        let mut load = CpuLoad {
            window_start: start,
            ..CpuLoad::default()
        };
        load.add_block(0.1, start + Duration::from_millis(100));
        load.add_block(0.3, start + Duration::from_millis(200));
        assert_eq!(load.average, 0.0, "the window is not complete");
        load.add_block(0.2, start + WINDOW);
        assert!((load.average - 0.2).abs() < 1e-6);
        assert_eq!(load.peak, 0.3);
        load.add_block(0.05, start + WINDOW * 2);
        assert_eq!(load.peak, 0.05);
    }

    #[test]
    fn unknown_track_has_no_load_and_percent_rounds() {
        let load = CpuLoad::default();
        assert_eq!(load.track(TrackId(9)), 0.0);
        assert_eq!(percent(0.125), "12.5 %");
        assert_eq!(percent(1.5), "150.0 %");
    }
}

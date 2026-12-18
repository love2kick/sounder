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
    /// The mean load of one worker thread over the last window: its time on
    /// the tracks as a part of the audio time. 0 without worker threads.
    pub workers: f32,
    /// Tells if a block of the last window played: the transport ran.
    pub playing: bool,
    /// The last load of each track: its processing time as a part of the audio time.
    pub tracks: HashMap<TrackId, f32>,
    window_start: Instant,
    sum: f32,
    worker_sum: f32,
    count: u32,
    window_peak: f32,
    window_playing: bool,
}

impl Default for CpuLoad {
    fn default() -> Self {
        Self {
            average: 0.0,
            peak: 0.0,
            workers: 0.0,
            playing: false,
            tracks: HashMap::new(),
            window_start: Instant::now(),
            sum: 0.0,
            worker_sum: 0.0,
            count: 0,
            window_peak: 0.0,
            window_playing: false,
        }
    }
}

impl CpuLoad {
    /// Add the load of one engine block that ended at `now`: the load of the
    /// audio thread, the mean load of one worker, and if the transport played.
    pub(crate) fn add_block(&mut self, load: f32, workers: f32, playing: bool, now: Instant) {
        self.sum += load;
        self.worker_sum += workers;
        self.count += 1;
        self.window_peak = self.window_peak.max(load);
        self.window_playing |= playing;
        if now.duration_since(self.window_start) >= WINDOW {
            self.average = self.sum / self.count as f32;
            self.workers = self.worker_sum / self.count as f32;
            self.peak = self.window_peak;
            self.playing = self.window_playing;
            self.sum = 0.0;
            self.worker_sum = 0.0;
            self.count = 0;
            self.window_peak = 0.0;
            self.window_playing = false;
            self.window_start = now;
        }
    }

    /// Give the short text of the status bar: `CPU 8 % · workers 3 × 12 %`
    /// while the engine works, `CPU idle` while the transport stops and the
    /// engine uses under 1 %. `workers` is the number of worker threads.
    pub fn status_text(&self, workers: usize) -> String {
        if !self.playing && self.average < 0.01 && self.workers < 0.01 {
            return "CPU idle".to_owned();
        }
        let whole = |load: f32| format!("{:.0} %", (load * 100.0).max(0.0));
        if workers == 0 {
            format!("CPU {}", whole(self.average))
        } else {
            format!(
                "CPU {} · workers {workers} × {}",
                whole(self.average),
                whole(self.workers)
            )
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
        load.add_block(0.1, 0.2, true, start + Duration::from_millis(100));
        load.add_block(0.3, 0.4, false, start + Duration::from_millis(200));
        assert_eq!(load.average, 0.0, "the window is not complete");
        load.add_block(0.2, 0.0, false, start + WINDOW);
        assert!((load.average - 0.2).abs() < 1e-6);
        assert!((load.workers - 0.2).abs() < 1e-6);
        assert_eq!(load.peak, 0.3);
        assert!(load.playing);
        load.add_block(0.05, 0.0, false, start + WINDOW * 2);
        assert_eq!(load.peak, 0.05);
        assert!(!load.playing);
    }

    #[test]
    fn status_text_names_the_workers_and_says_idle() {
        let start = Instant::now();
        let mut load = CpuLoad {
            window_start: start,
            ..CpuLoad::default()
        };
        assert_eq!(load.status_text(3), "CPU idle");
        load.add_block(0.08, 0.12, true, start + WINDOW);
        assert_eq!(load.status_text(3), "CPU 8 % · workers 3 × 12 %");
        assert_eq!(load.status_text(0), "CPU 8 %");
        // A stopped transport with work, for example a monitored input.
        load.add_block(0.05, 0.0, false, start + WINDOW * 2);
        assert_eq!(load.status_text(0), "CPU 5 %");
    }

    #[test]
    fn unknown_track_has_no_load_and_percent_rounds() {
        let load = CpuLoad::default();
        assert_eq!(load.track(TrackId(9)), 0.0);
        assert_eq!(percent(0.125), "12.5 %");
        assert_eq!(percent(1.5), "150.0 %");
    }
}

//! The CPU load of the engine and of each track, for the views.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use sounder_engine::TrackId;

/// The time over which the engine load is averaged.
const WINDOW: Duration = Duration::from_millis(500);

/// The time that a warning stays after its cause is gone. A load that moves
/// around a limit thus does not make the colors blink.
const HOLD: Duration = Duration::from_secs(2);

/// The engine load of one block from which the views warn.
const HIGH_LOAD: f32 = 0.8;

/// This number of underruns in [`UNDERRUN_WINDOW`] is an overload.
const OVERLOAD_UNDERRUNS: usize = 3;

/// The time in which [`OVERLOAD_UNDERRUNS`] count.
const UNDERRUN_WINDOW: Duration = Duration::from_secs(2);

/// The load of a track from which the views warn about it.
const HEAVY_TRACK: f32 = 0.10;

/// How the engine keeps up with the audio time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadLevel {
    /// The engine has time to spare.
    Normal,
    /// A block took 80 % of its audio time or more.
    High,
    /// The output has gaps, or the engine does not take commands.
    Overloaded,
}

/// The load of one track.
#[derive(Debug, Clone)]
struct TrackLoad {
    /// The mean over the last window. The first value shows at once.
    average: f32,
    sum: f32,
    count: u32,
    window_start: Instant,
    /// The end of the warning about the track.
    heavy_until: Option<Instant>,
}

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
    tracks: HashMap<TrackId, TrackLoad>,
    window_start: Instant,
    sum: f32,
    worker_sum: f32,
    count: u32,
    window_peak: f32,
    window_playing: bool,
    /// The highest block load of the warning.
    high_load: f32,
    high_until: Option<Instant>,
    /// The mean load of the overload, under 1.0 if only underruns or a full
    /// command queue tell it.
    overload: f32,
    overloaded_until: Option<Instant>,
    /// The times of the last underruns, the newest last.
    underruns: VecDeque<Instant>,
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
            high_load: 0.0,
            high_until: None,
            overload: 0.0,
            overloaded_until: None,
            underruns: VecDeque::new(),
        }
    }
}

/// Tell if a warning that ends at `until` shows at `now`.
fn holds(until: Option<Instant>, now: Instant) -> bool {
    until.is_some_and(|until| now < until)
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
        if load >= HIGH_LOAD {
            // The first high block warns at once, not at the end of the window.
            let held = if holds(self.high_until, now) {
                self.high_load
            } else {
                0.0
            };
            self.high_load = held.max(load);
            self.high_until = Some(now + HOLD);
        }
        if now.duration_since(self.window_start) >= WINDOW {
            self.average = self.sum / self.count as f32;
            self.workers = self.worker_sum / self.count as f32;
            self.peak = self.window_peak;
            self.playing = self.window_playing;
            if self.peak >= HIGH_LOAD {
                self.high_load = self.peak;
            }
            if self.average >= 1.0 {
                self.overload = self.average;
                self.overloaded_until = Some(now + HOLD);
            }
            self.sum = 0.0;
            self.worker_sum = 0.0;
            self.count = 0;
            self.window_peak = 0.0;
            self.window_playing = false;
            self.window_start = now;
        }
    }

    /// Add the load of a track over one meter interval that ended at `now`.
    pub(crate) fn add_track(&mut self, id: TrackId, load: f32, now: Instant) {
        let track = self.tracks.entry(id).or_insert(TrackLoad {
            average: load,
            sum: 0.0,
            count: 0,
            window_start: now,
            heavy_until: (load >= HEAVY_TRACK).then_some(now + HOLD),
        });
        track.sum += load;
        track.count += 1;
        if now.duration_since(track.window_start) >= WINDOW {
            track.average = track.sum / track.count as f32;
            track.sum = 0.0;
            track.count = 0;
            track.window_start = now;
            if track.average >= HEAVY_TRACK {
                track.heavy_until = Some(now + HOLD);
            }
        }
    }

    /// Add a buffer underrun at `now`.
    pub(crate) fn add_underrun(&mut self, now: Instant) {
        self.underruns.push_back(now);
        if self.underruns.len() > OVERLOAD_UNDERRUNS {
            self.underruns.pop_front();
        }
        if self.underruns.len() == OVERLOAD_UNDERRUNS
            && now.duration_since(self.underruns[0]) <= UNDERRUN_WINDOW
        {
            self.overload_without_load(now);
        }
    }

    /// Warn about an overload that a full command queue tells at `now`.
    pub(crate) fn add_full_queue(&mut self, now: Instant) {
        self.overload_without_load(now);
    }

    /// Warn about an overload at `now` that the block loads do not tell.
    fn overload_without_load(&mut self, now: Instant) {
        if !holds(self.overloaded_until, now) {
            self.overload = 0.0;
        }
        self.overloaded_until = Some(now + HOLD);
    }

    /// Tell how the engine keeps up at `now`. A warning stays for 2 s after
    /// its cause.
    pub fn level(&self, now: Instant) -> LoadLevel {
        if holds(self.overloaded_until, now) {
            LoadLevel::Overloaded
        } else if holds(self.high_until, now) {
            LoadLevel::High
        } else {
            LoadLevel::Normal
        }
    }

    /// Give the warning text of the transport bar at `now`, for example
    /// `CPU 85 %` or `Overloaded 126 % · Fix…`, or `None` in normal use.
    pub fn warning(&self, now: Instant) -> Option<String> {
        match self.level(now) {
            LoadLevel::Normal => None,
            LoadLevel::High => Some(format!("CPU {}", whole(self.high_load))),
            LoadLevel::Overloaded if self.overload >= 1.0 => {
                Some(format!("Overloaded {} · Fix…", whole(self.overload)))
            }
            LoadLevel::Overloaded => Some("Overloaded · Fix…".to_owned()),
        }
    }

    /// Tell if an underrun came in the 2 s before `now`.
    pub fn underrun_lately(&self, now: Instant) -> bool {
        holds(self.underruns.back().map(|&last| last + HOLD), now)
    }

    /// Give the short text of the status bar: `CPU 8 % · workers 3 × 12 %`
    /// while the engine works, `CPU 8 % · workers idle` while the audio thread
    /// does the work alone, `CPU idle` while the transport stops and the
    /// engine uses under 1 %. `workers` is the number of worker threads.
    pub fn status_text(&self, workers: usize) -> String {
        if !self.playing && self.average < 0.01 && self.workers < 0.01 {
            return "CPU idle".to_owned();
        }
        let cpu = whole(self.average);
        if workers == 0 {
            format!("CPU {cpu}")
        } else if self.workers < 0.005 {
            // Under this value the text would say 0 %.
            format!("CPU {cpu} · workers idle")
        } else {
            format!("CPU {cpu} · workers {workers} × {}", whole(self.workers))
        }
    }

    /// The mean load of a track over the last window: its processing time as
    /// a part of the audio time, or 0 if the engine did not report it yet.
    pub fn track(&self, id: TrackId) -> f32 {
        self.tracks.get(&id).map_or(0.0, |track| track.average)
    }

    /// Tell if a track used 10 % of the audio time or more in the last 2 s
    /// before `now`.
    pub fn is_heavy(&self, id: TrackId, now: Instant) -> bool {
        self.tracks
            .get(&id)
            .is_some_and(|track| holds(track.heavy_until, now))
    }
}

/// Give a load as a percentage text without decimals, for example `12 %`.
pub fn whole(load: f32) -> String {
    format!("{:.0} %", (load * 100.0).max(0.0))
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
        // The pool sleeps: the audio thread does all the work.
        load.add_block(0.05, 0.0, true, start + WINDOW * 3);
        assert_eq!(load.status_text(3), "CPU 5 % · workers idle");
    }

    #[test]
    fn a_high_block_warns_at_once_and_the_warning_holds() {
        let start = Instant::now();
        let mut load = CpuLoad {
            window_start: start,
            ..CpuLoad::default()
        };
        let at = |ms| start + Duration::from_millis(ms);
        load.add_block(0.79, 0.0, true, at(10));
        assert_eq!(load.warning(at(10)), None);
        load.add_block(0.85, 0.0, true, at(20));
        assert_eq!(load.warning(at(20)).unwrap(), "CPU 85 %");
        // Loads on both sides of the limit: the level does not change.
        for block in 3..300_u64 {
            let value = if block % 2 == 0 { 0.82 } else { 0.4 };
            load.add_block(value, 0.0, true, at(block * 10));
            assert_eq!(load.level(at(block * 10)), LoadLevel::High);
        }
        assert_eq!(load.warning(at(2_990)).unwrap(), "CPU 82 %");
        load.add_block(0.4, 0.0, true, at(4_900));
        assert_eq!(load.level(at(4_900)), LoadLevel::High);
        assert_eq!(load.level(at(5_100)), LoadLevel::Normal);
    }

    #[test]
    fn a_mean_load_of_100_percent_is_an_overload() {
        let start = Instant::now();
        let mut load = CpuLoad {
            window_start: start,
            ..CpuLoad::default()
        };
        load.add_block(1.26, 0.0, true, start + Duration::from_millis(250));
        assert_eq!(
            load.level(start + Duration::from_millis(250)),
            LoadLevel::High,
            "one slow block is no overload"
        );
        load.add_block(1.26, 0.0, true, start + WINDOW);
        let text = load.warning(start + WINDOW).unwrap();
        assert_eq!(text, "Overloaded 126 % · Fix…");
        assert_eq!(load.level(start + WINDOW + HOLD), LoadLevel::Normal);
    }

    #[test]
    fn three_underruns_in_two_seconds_are_an_overload() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut load = CpuLoad::default();
        for ms in [0, 1_500, 3_000] {
            load.add_underrun(at(ms));
        }
        assert_eq!(load.level(at(3_000)), LoadLevel::Normal, "3 in 3 s");
        assert!(load.underrun_lately(at(4_900)));
        assert!(!load.underrun_lately(at(5_100)));
        load.add_underrun(at(3_400));
        assert_eq!(load.warning(at(3_400)).unwrap(), "Overloaded · Fix…");
        let mut load = CpuLoad::default();
        load.add_full_queue(at(0));
        assert_eq!(load.level(at(10)), LoadLevel::Overloaded);
    }

    #[test]
    fn a_heavy_track_stays_heavy_for_the_hold_time() {
        let start = Instant::now();
        let id = TrackId(1);
        let mut load = CpuLoad::default();
        load.add_track(id, 0.05, start);
        assert_eq!(load.track(id), 0.05, "the first value shows at once");
        assert!(!load.is_heavy(id, start));
        load.add_track(id, 0.25, start + WINDOW);
        assert!((load.track(id) - 0.15).abs() < 1e-6);
        assert!(load.is_heavy(id, start + WINDOW));
        load.add_track(id, 0.01, start + WINDOW * 2);
        assert!(load.is_heavy(id, start + WINDOW * 4));
        assert!(!load.is_heavy(id, start + WINDOW * 5));
    }

    #[test]
    fn unknown_track_has_no_load_and_percent_rounds() {
        let load = CpuLoad::default();
        assert_eq!(load.track(TrackId(9)), 0.0);
        assert_eq!(percent(0.125), "12.5 %");
        assert_eq!(percent(1.5), "150.0 %");
    }
}

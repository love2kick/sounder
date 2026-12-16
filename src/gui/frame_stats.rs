//! Frame time statistics of the window for performance checks.
//!
//! Set `SOUNDER_FRAME_STATS=<seconds>` (for example `5`) to log the frame
//! times every `<seconds>` seconds: the number of frames, the frame rate, and
//! the mean, the 95th percentile and the maximum of two times in ms:
//!
//! - `ui`: the time of the Sounder code of one frame (controller tick, layout
//!   of all views).
//! - `cpu`: the CPU time of the full previous frame as eframe measures it
//!   (also the tessellation and the paint, without the wait for the screen).

use std::time::{Duration, Instant};

/// The frame times of one interval.
pub(super) struct FrameStats {
    interval: Duration,
    start: Instant,
    ui: Vec<f32>,
    cpu: Vec<f32>,
}

impl FrameStats {
    /// Read `SOUNDER_FRAME_STATS`. Gives `None` if it is not set or not a
    /// positive number of seconds.
    pub(super) fn from_env() -> Option<Self> {
        let seconds: f32 = std::env::var("SOUNDER_FRAME_STATS").ok()?.parse().ok()?;
        (seconds > 0.0).then(|| Self {
            interval: Duration::from_secs_f32(seconds),
            start: Instant::now(),
            ui: Vec::new(),
            cpu: Vec::new(),
        })
    }

    /// Add the times of one frame in seconds. Log and start a new interval
    /// when the interval is over.
    pub(super) fn record(&mut self, ui: Duration, cpu: Option<f32>) {
        self.ui.push(ui.as_secs_f32() * 1000.0);
        if let Some(cpu) = cpu {
            self.cpu.push(cpu * 1000.0);
        }
        let elapsed = self.start.elapsed();
        if elapsed < self.interval {
            return;
        }
        let (ui_mean, ui_p95, ui_max) = summary(&mut self.ui);
        let (cpu_mean, cpu_p95, cpu_max) = summary(&mut self.cpu);
        tracing::info!(
            frames = self.ui.len(),
            fps = format!("{:.1}", self.ui.len() as f32 / elapsed.as_secs_f32()),
            ui_ms = format!("{ui_mean:.2} / {ui_p95:.2} / {ui_max:.2}"),
            cpu_ms = format!("{cpu_mean:.2} / {cpu_p95:.2} / {cpu_max:.2}"),
            "Frame times (mean / p95 / max)"
        );
        self.ui.clear();
        self.cpu.clear();
        self.start = Instant::now();
    }
}

/// The smoothed frame rate and UI time of the window, for the info view.
#[derive(Debug, Default)]
pub(super) struct FrameMeter {
    last: Option<Instant>,
    fps: f32,
    ui_ms: f32,
}

impl FrameMeter {
    /// The weight of a new frame in the smoothed values.
    const WEIGHT: f32 = 0.1;

    /// Add one frame: its start time and the time of the Sounder code.
    pub(super) fn record(&mut self, start: Instant, ui: Duration) {
        if let Some(last) = self.last.replace(start) {
            let gap = start.duration_since(last).as_secs_f32();
            if gap > 0.0 {
                self.fps += (1.0 / gap - self.fps) * Self::WEIGHT;
            }
        }
        self.ui_ms += (ui.as_secs_f32() * 1000.0 - self.ui_ms) * Self::WEIGHT;
    }

    /// The text for the info view, for example "Window: 4 fps · UI 1.3 ms".
    pub(super) fn text(&self) -> String {
        format!("Window: {:.0} fps · UI {:.1} ms", self.fps, self.ui_ms)
    }
}

/// Give the mean, the 95th percentile and the maximum of `values`, or zeros
/// for no values. Sorts `values`.
fn summary(values: &mut [f32]) -> (f32, f32, f32) {
    if values.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    values.sort_by(f32::total_cmp);
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let p95 = values[(values.len() - 1) * 95 / 100];
    (mean, p95, values[values.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_follows_the_frame_rate() {
        let mut meter = FrameMeter::default();
        let start = Instant::now();
        for frame in 0..200 {
            meter.record(
                start + Duration::from_millis(250 * frame),
                Duration::from_millis(2),
            );
        }
        assert_eq!(meter.text(), "Window: 4 fps · UI 2.0 ms");
    }

    #[test]
    fn summary_gives_mean_percentile_and_max() {
        let mut values: Vec<f32> = (1..=100).map(|v| v as f32).collect();
        values.reverse();
        assert_eq!(summary(&mut values), (50.5, 95.0, 100.0));
        assert_eq!(summary(&mut []), (0.0, 0.0, 0.0));
    }
}

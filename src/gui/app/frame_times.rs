//! The time of the frames, and the time to the next frame.

use std::time::{Duration, Instant};

use super::SounderApp;
use super::frame::FrameState;
use crate::controller::Controller;
use crate::gui::frame_stats;

/// The frame time when something moves: 60 frames per second.
pub(super) const ACTIVE_FRAME: Duration = Duration::from_millis(16);

/// The frame time when nothing moves: the controller checks the default
/// output device and the plugins. A note, a meter or a recording wakes the
/// window at once through the wake signal (see [`wake_watch`]).
pub(super) const IDLE_FRAME: Duration = Duration::from_secs(2);

/// The times of the last frames.
pub(in crate::gui) struct FrameTimes {
    /// The start of the last frame.
    last: Instant,
    /// The time of the Sounder code of the last frame: eframe gives the full
    /// CPU time of a frame one frame later.
    ui: Duration,
    /// The frame rate and the UI time for the info view.
    meter: frame_stats::FrameMeter,
    /// The frame time log that `SOUNDER_FRAME_STATS` asks for, or `None`.
    stats: Option<frame_stats::FrameStats>,
}

impl FrameTimes {
    /// Make the times of a new window.
    pub(super) fn new() -> Self {
        Self {
            last: Instant::now(),
            ui: Duration::ZERO,
            meter: frame_stats::FrameMeter::default(),
            stats: frame_stats::FrameStats::from_env(),
        }
    }

    /// Begin a frame at `start`. Give the seconds since the last one, 0.5 at most.
    pub(super) fn begin(&mut self, start: Instant) -> f32 {
        let seconds = start.duration_since(self.last).as_secs_f32().min(0.5);
        self.last = start;
        seconds
    }

    /// End the frame that began at `start`. `ui` is the time of the Sounder code, `cpu` the
    /// time that eframe gives.
    fn end(&mut self, start: Instant, ui: Duration, cpu: Option<f32>) {
        self.ui = ui;
        self.meter.record(start, ui);
        if let Some(stats) = &mut self.stats {
            stats.record(ui, cpu);
        }
    }

    /// The text for the info view, if the user (`shown`) or the log asks for it.
    pub(super) fn text(&self, shown: bool) -> Option<String> {
        (shown || self.stats.is_some()).then(|| self.meter.text())
    }

    /// The time of the Sounder code of the last frame.
    #[cfg(test)]
    pub(in crate::gui) fn last_ui(&self) -> Duration {
        self.ui
    }
}

impl SounderApp {
    /// Ask for the next frame, and give the controller back to the app.
    pub(super) fn end_frame(&mut self, frame: FrameState, window: &eframe::Frame) {
        let FrameState {
            ctx,
            controller,
            start,
            counts_in,
            ..
        } = frame;
        let busy = self.is_busy(&controller);
        let moves = self.is_moving(&controller, counts_in);
        // The paint of eframe comes after this code: the paint of the last
        // frame is the best guess for the paint of this frame.
        let ui_time = start.elapsed();
        let paint = window.info().cpu_usage.map_or(Duration::ZERO, |cpu| {
            Duration::from_secs_f32(cpu.max(0.0)).saturating_sub(self.frame_times.ui)
        });
        let rate = self.settings.saved().play_frame_rate;
        let mut delay = next_frame_delay(frame_time(moves, busy, rate), ui_time + paint);
        // A restart of the output waits for its time, not for the next idle frame.
        // A time in the past is a job that waits for something else (a failed
        // restart tries again later): it asks for no frame.
        if let Some(wait) = controller
            .next_due()
            .and_then(|due| due.checked_duration_since(Instant::now()))
        {
            delay = delay.min(wait);
        }
        ctx.request_repaint_after(delay);
        self.controller = Some(controller);
        self.frame_times
            .end(start, ui_time, window.info().cpu_usage);
    }

    /// Tell if something moves that draws at the play frame rate. `counts_in` tells that a
    /// count-in moves the lines.
    fn is_moving(&self, controller: &Controller, counts_in: bool) -> bool {
        // The spinners of the status bar turn at the play frame rate.
        let spinning = controller.pending_imports() > 0
            || controller.export_progress().is_some()
            || controller.warp_renders_pending() > 0;
        // Falling meters draw at the play frame rate: they are motion, not input.
        let falling = self.meters.is_moving();
        // The light of the lines fades after a stop, and a count-in moves it.
        let glowing = self.meters.is_fading() || counts_in;
        controller.settings().playing || spinning || falling || glowing
    }

    /// Tell if the window waits for something that ends soon.
    fn is_busy(&self, controller: &Controller) -> bool {
        // The position of the reference moves in its open window.
        let reference = self.monitor.open && controller.hears_reference();
        controller.has_queued_actions() || self.dialog.is_open() || reference
    }
}

/// The time to the next frame: the play frame rate (`rate` frames per
/// second) while the transport plays, [`ACTIVE_FRAME`] while something else
/// moves (`busy`), else [`IDLE_FRAME`].
pub(super) fn frame_time(playing: bool, busy: bool, rate: u32) -> Duration {
    if playing {
        Duration::from_secs_f64(1.0 / f64::from(rate.clamp(10, 60))).max(ACTIVE_FRAME)
    } else if busy {
        ACTIVE_FRAME
    } else {
        IDLE_FRAME
    }
}

/// Give the wait to the next frame: the frame time less the time that this
/// frame takes (`spent`), so that a frame time of 1/30 s gives 30 frames a
/// second and not fewer.
pub(super) fn next_frame_delay(frame_time: Duration, spent: Duration) -> Duration {
    frame_time.saturating_sub(spent)
}

//! The meters, the moving lines and the time to the next frame.

use std::time::Duration;

use eframe::egui;
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_engine::ChannelTarget;
use sounder_ui::level::METER_MIN_DB;

use super::SounderApp;
use crate::controller::Controller;
use crate::gui::line_light;
use crate::settings::LightMode;

/// The frame time when something moves: 60 frames per second.
pub(super) const ACTIVE_FRAME: Duration = Duration::from_millis(16);

/// The frame time when nothing moves: the controller checks the default
/// output device and the plugins. A note, a meter or a recording wakes the
/// window at once through the wake signal (see [`wake_watch`]).
pub(super) const IDLE_FRAME: Duration = Duration::from_secs(2);

/// The rise speed of the limiter display after a gain reduction, in dB for each second.
const LIMITER_RELEASE_DB_PER_SECOND: f32 = 20.0;

impl SounderApp {
    /// Move the meter displays to the newest engine values.
    pub(super) fn update_meters(&mut self, controller: &mut Controller, seconds: f32) {
        let project = controller.project();
        let targets: Vec<ChannelTarget> = project
            .tracks()
            .iter()
            .map(|t| ChannelTarget::Track(t.id))
            .chain(
                project
                    .returns()
                    .iter()
                    .map(|r| ChannelTarget::Return(r.id)),
            )
            .chain([ChannelTarget::Master])
            .collect();
        // A removed channel leaves one meter more than channels: only then the scan.
        if self.meters.len() > targets.len() {
            self.meters.retain(|target, _| targets.contains(target));
        }
        for target in targets {
            let levels = controller
                .meters()
                .levels
                .get(&target)
                .copied()
                .unwrap_or_default();
            let sides = self.meters.entry(target).or_default();
            for (index, side) in sides.iter_mut().enumerate() {
                side.peak.update(levels.peak[index], seconds);
                side.rms.update(levels.rms[index], seconds);
            }
        }

        let newest = controller.take_recent_limiter_gain();
        let released =
            db_to_gain(gain_to_db(self.limiter_gain) + LIMITER_RELEASE_DB_PER_SECOND * seconds);
        self.limiter_gain = newest.min(released.min(1.0));
    }

    /// Give the lines between the parts of the window their color for this
    /// frame (see [`line_light`]). Tell if a count-in moves them: it needs
    /// frames, and the transport does not play yet.
    pub(super) fn move_lines(&mut self, ctx: &egui::Context, controller: &Controller) -> bool {
        let saved = self.settings.saved();
        let light = saved.line_light;
        let hidden = ctx.input(|i| i.viewport().visible() == Some(false));
        let on = light.mode != LightMode::Off && !hidden;
        let heard = on.then(|| controller.heard()).flatten();
        let master = self.meters.get(&ChannelTarget::Master);
        let level = master.map_or(METER_MIN_DB, |sides| {
            sides[0].rms.level_db.max(sides[1].rms.level_db)
        });
        let now = self.start.elapsed().as_secs_f64();
        let glow = self.light.update(now, heard.as_ref(), level, &light);
        line_light::set_color(ctx, glow.map(|glow| line_light::color(glow, saved)));
        on && controller.count_in_beats() > 0
    }

    /// Tell if a meter or the limiter display moves.
    pub(super) fn meters_move(&self) -> bool {
        self.limiter_gain < 1.0
            || self
                .meters
                .values()
                .flatten()
                .any(|side| side.peak.is_active() || side.rms.is_active())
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

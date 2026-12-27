//! The meters and the moving lines.

use std::time::Instant;

use eframe::egui;
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_engine::ChannelTarget;
use sounder_ui::level::METER_MIN_DB;

use crate::controller::Controller;
use crate::gui::line_light;
use crate::gui::mixer::MeterDisplay;
use crate::settings::{LightMode, Settings};

/// The rise speed of the limiter display after a gain reduction, in dB for each second.
const LIMITER_RELEASE_DB_PER_SECOND: f32 = 20.0;

/// What the window shows of the levels: the meters, the limiter and the moving lines.
pub(super) struct Meters {
    levels: MeterDisplay,
    /// The limiter gain that the display shows.
    limiter_gain: f32,
    /// The start of the window: the zero of the time of `light`.
    start: Instant,
    /// The lines that move with the music.
    light: line_light::LightShow,
}

impl Meters {
    /// Make the meters of a new window.
    pub(super) fn new() -> Self {
        Self {
            levels: MeterDisplay::new(),
            limiter_gain: 1.0,
            start: Instant::now(),
            light: line_light::LightShow::default(),
        }
    }

    /// The levels of the channels.
    pub(super) fn levels(&self) -> &MeterDisplay {
        &self.levels
    }

    /// The limiter gain that the display shows.
    pub(super) fn limiter_gain(&self) -> f32 {
        self.limiter_gain
    }

    /// Tell if the light of the lines fades: it moves after a stop.
    pub(super) fn is_fading(&self) -> bool {
        self.light.is_fading()
    }

    /// Move the meter displays to the newest engine values.
    pub(super) fn update(&mut self, controller: &mut Controller, seconds: f32) {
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
        if self.levels.len() > targets.len() {
            self.levels.retain(|target, _| targets.contains(target));
        }
        for target in targets {
            let levels = controller
                .meters()
                .levels
                .get(&target)
                .copied()
                .unwrap_or_default();
            let sides = self.levels.entry(target).or_default();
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
    pub(super) fn move_lines(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        saved: &Settings,
    ) -> bool {
        let light = saved.line_light;
        let hidden = ctx.input(|i| i.viewport().visible() == Some(false));
        let on = light.mode != LightMode::Off && !hidden;
        let heard = on.then(|| controller.heard()).flatten();
        let master = self.levels.get(&ChannelTarget::Master);
        let level = master.map_or(METER_MIN_DB, |sides| {
            sides[0].rms.level_db.max(sides[1].rms.level_db)
        });
        let now = self.start.elapsed().as_secs_f64();
        let glow = self.light.update(now, heard.as_ref(), level, &light);
        line_light::set_color(ctx, glow.map(|glow| line_light::color(glow, saved)));
        on && controller.count_in_beats() > 0
    }

    /// Tell if a meter or the limiter display moves.
    pub(super) fn is_moving(&self) -> bool {
        self.limiter_gain < 1.0
            || self
                .levels
                .values()
                .flatten()
                .any(|side| side.peak.is_active() || side.rms.is_active())
    }
}

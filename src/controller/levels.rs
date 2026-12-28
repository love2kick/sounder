//! The levels for the views: meters, output peak, limiter gain and CPU load.

use std::collections::HashMap;

use sounder_engine::{ChannelTarget, Command, Loudness, MeterLevels};

use super::{Controller, CpuLoad};

/// The meter values that the UI thread keeps.
#[derive(Default)]
pub struct Meters {
    /// The last levels of each channel.
    pub levels: HashMap<ChannelTarget, MeterLevels>,
    /// The highest peak of each channel since the last clear.
    pub hold: HashMap<ChannelTarget, [f32; 2]>,
    /// The loudness of the master output since the last play start, or
    /// `None` before the first report.
    pub master_loudness: Option<Loudness>,
}

/// The levels of the engine for the views.
pub(super) struct Levels {
    meters: Meters,
    /// The highest output peak since the last [`Controller::take_peak`].
    peak: f32,
    /// The lowest limiter gain since the last [`Controller::take_peak`].
    limiter_gain: f32,
    /// The lowest limiter gain since the last [`Controller::take_recent_limiter_gain`].
    recent_limiter_gain: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            meters: Meters::default(),
            peak: 0.0,
            limiter_gain: 1.0,
            recent_limiter_gain: 1.0,
        }
    }
}

impl Levels {
    /// Take the output peak and the limiter gain of a block.
    pub(super) fn add_block(&mut self, peak: f32, limiter_gain: f32) {
        self.peak = self.peak.max(peak);
        self.limiter_gain = self.limiter_gain.min(limiter_gain);
        self.recent_limiter_gain = self.recent_limiter_gain.min(limiter_gain);
    }

    /// Take the levels of a channel.
    pub(super) fn add_channel(&mut self, target: ChannelTarget, levels: MeterLevels) {
        self.meters.levels.insert(target, levels);
        let hold = self.meters.hold.entry(target).or_default();
        hold[0] = hold[0].max(levels.peak[0]);
        hold[1] = hold[1].max(levels.peak[1]);
    }

    /// Take the loudness of the master output.
    pub(super) fn set_master_loudness(&mut self, loudness: Loudness) {
        self.meters.master_loudness = Some(loudness);
    }

    /// The meter values, to change them in a test.
    #[cfg(test)]
    pub(super) fn meters_mut(&mut self) -> &mut Meters {
        &mut self.meters
    }
}

impl Controller {
    /// The meter values.
    pub fn meters(&self) -> &Meters {
        &self.levels.meters
    }

    /// Clear the peak hold of all meters.
    pub fn clear_meter_hold(&mut self) {
        self.levels.meters.hold.clear();
    }

    /// Clear the peak hold of the meter of one channel.
    pub fn clear_channel_hold(&mut self, target: ChannelTarget) {
        self.levels.meters.hold.remove(&target);
    }

    /// Clear the measures of a loudness meter device, or of the master loudness (`None`).
    pub fn reset_loudness(&mut self, device: Option<sounder_engine::DeviceId>) {
        match device {
            Some(id) => {
                self.feedback.clear_loudness(id);
                self.analyzers.loudness.clear(id);
            }
            None => self.levels.meters.master_loudness = None,
        }
        self.send(Command::ResetLoudness(device));
    }

    /// The CPU load of the engine and of each track.
    pub fn cpu_load(&self) -> &CpuLoad {
        &self.load
    }

    /// Give the output peak and the lowest limiter gain since the last call, and reset them.
    pub fn take_peak(&mut self) -> (f32, f32) {
        let values = (self.levels.peak, self.levels.limiter_gain);
        self.levels.peak = 0.0;
        self.levels.limiter_gain = 1.0;
        values
    }

    /// Give the lowest limiter gain since the last call, and reset it.
    ///
    /// The window calls this at each frame. It is separate from
    /// [`Controller::take_peak`], so the console `peak` command is not affected.
    pub fn take_recent_limiter_gain(&mut self) -> f32 {
        std::mem::replace(&mut self.levels.recent_limiter_gain, 1.0)
    }
}

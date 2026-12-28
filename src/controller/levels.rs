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

impl Controller {
    /// The meter values.
    pub fn meters(&self) -> &Meters {
        &self.meters
    }

    /// Clear the peak hold of all meters.
    pub fn clear_meter_hold(&mut self) {
        self.meters.hold.clear();
    }

    /// Clear the peak hold of the meter of one channel.
    pub fn clear_channel_hold(&mut self, target: ChannelTarget) {
        self.meters.hold.remove(&target);
    }

    /// Clear the measures of a loudness meter device, or of the master loudness (`None`).
    pub fn reset_loudness(&mut self, device: Option<sounder_engine::DeviceId>) {
        match device {
            Some(id) => {
                self.feedback.clear_loudness(id);
                self.analyzers.loudness.clear(id);
            }
            None => self.meters.master_loudness = None,
        }
        self.send(Command::ResetLoudness(device));
    }

    /// The CPU load of the engine and of each track.
    pub fn cpu_load(&self) -> &CpuLoad {
        &self.load
    }

    /// Give the output peak and the lowest limiter gain since the last call, and reset them.
    pub fn take_peak(&mut self) -> (f32, f32) {
        let values = (self.peak, self.limiter_gain);
        self.peak = 0.0;
        self.limiter_gain = 1.0;
        values
    }

    /// Give the lowest limiter gain since the last call, and reset it.
    ///
    /// The window calls this at each frame. It is separate from
    /// [`Controller::take_peak`], so the console `peak` command is not affected.
    pub fn take_recent_limiter_gain(&mut self) -> f32 {
        std::mem::replace(&mut self.recent_limiter_gain, 1.0)
    }
}

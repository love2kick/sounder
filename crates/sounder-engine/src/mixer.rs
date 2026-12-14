//! Mixer channels and level meters.

use sounder_dsp::{SmoothedValue, constant_power_pan};
use sounder_model::ChannelModel;

/// The length of a volume or pan ramp in seconds.
const VALUE_RAMP_SECONDS: f32 = 0.02;

/// The length of a mute or solo fade in seconds.
const MUTE_RAMP_SECONDS: f32 = 0.005;

/// The levels of a channel over one meter interval, as linear gains.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MeterLevels {
    /// The highest absolute sample value: left, right.
    pub peak: [f32; 2],
    /// The root mean square value: left, right.
    pub rms: [f32; 2],
}

/// Collects the peak and the RMS of a stereo signal.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Meter {
    peak: [f32; 2],
    sum_squares: [f64; 2],
    count: u32,
}

impl Meter {
    pub(crate) fn add(&mut self, left: f32, right: f32) {
        self.peak[0] = self.peak[0].max(left.abs());
        self.peak[1] = self.peak[1].max(right.abs());
        self.sum_squares[0] += f64::from(left * left);
        self.sum_squares[1] += f64::from(right * right);
        self.count += 1;
    }

    /// Give the levels since the last call and start a new interval.
    pub(crate) fn take(&mut self) -> MeterLevels {
        let count = f64::from(self.count.max(1));
        let rms = |sum: f64| (sum / count).sqrt() as f32;
        let levels = MeterLevels {
            peak: self.peak,
            rms: [rms(self.sum_squares[0]), rms(self.sum_squares[1])],
        };
        *self = Self::default();
        levels
    }
}

/// A change of one mixer channel value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChannelParam {
    /// The volume as a linear gain.
    Volume(f32),
    /// The pan position: -1 is left, 0 is center, 1 is right.
    Pan(f32),
    /// Mute on or off.
    Mute(bool),
    /// Solo on or off.
    Solo(bool),
}

/// One mixer channel: volume, constant-power pan, mute and solo, with a meter.
///
/// All value changes use a short ramp, so a change has no click.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChannelStrip {
    volume: SmoothedValue,
    pan: SmoothedValue,
    /// 1 when the channel sounds, 0 when mute or solo silences it.
    activity: SmoothedValue,
    mute: bool,
    solo: bool,
    pub(crate) meter: Meter,
}

impl ChannelStrip {
    pub(crate) fn new(model: &ChannelModel, sample_rate: f32) -> Self {
        let value_ramp = SmoothedValue::ramp_samples_for(VALUE_RAMP_SECONDS, sample_rate);
        let mute_ramp = SmoothedValue::ramp_samples_for(MUTE_RAMP_SECONDS, sample_rate);
        Self {
            volume: SmoothedValue::new(model.volume.max(0.0), value_ramp),
            pan: SmoothedValue::new(model.pan.clamp(-1.0, 1.0), value_ramp),
            activity: SmoothedValue::new(if model.mute { 0.0 } else { 1.0 }, mute_ramp),
            mute: model.mute,
            solo: model.solo,
            meter: Meter::default(),
        }
    }

    pub(crate) fn is_solo(&self) -> bool {
        self.solo
    }

    pub(crate) fn set(&mut self, param: ChannelParam) {
        match param {
            ChannelParam::Volume(gain) => self.volume.set_target(gain.max(0.0)),
            ChannelParam::Pan(pan) => self.pan.set_target(pan.clamp(-1.0, 1.0)),
            ChannelParam::Mute(mute) => self.mute = mute,
            ChannelParam::Solo(solo) => self.solo = solo,
        }
    }

    /// Start a fade if mute or solo changed. `solo_active` tells if any channel
    /// in the same group (tracks or returns) is soloed.
    pub(crate) fn update_activity(&mut self, solo_active: bool) {
        let target = if self.mute || (solo_active && !self.solo) {
            0.0
        } else {
            1.0
        };
        if self.activity.target() != target {
            self.activity.set_target(target);
        }
    }

    /// Process one frame. Give the signal before the channel (pre-fader) and after it.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> ((f32, f32), (f32, f32)) {
        let volume = self.volume.next_value() * self.activity.next_value();
        let (pan_left, pan_right) = constant_power_pan(self.pan.next_value());
        let post = (left * volume * pan_left, right * volume * pan_right);
        self.meter.add(post.0, post.1);
        ((left, right), post)
    }

    /// Continue the ramps and the meter of `old`, with the targets of this channel.
    pub(crate) fn take_state_from(&mut self, old: &ChannelStrip) {
        self.volume = continued(old.volume, self.volume.target());
        self.pan = continued(old.pan, self.pan.target());
        self.activity = continued(old.activity, self.activity.target());
        self.meter = old.meter;
    }
}

/// Give `old` with a ramp from its current value to `target`.
pub(crate) fn continued(old: SmoothedValue, target: f32) -> SmoothedValue {
    let mut value = old;
    if value.target() != target || value.is_smoothing() {
        value.set_target(target);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;

    fn run(strip: &mut ChannelStrip, frames: usize) -> (f32, f32) {
        let mut out = (0.0, 0.0);
        for _ in 0..frames {
            out = strip.process(0.5, 0.5).1;
        }
        out
    }

    #[test]
    fn default_channel_does_not_change_signal() {
        let mut strip = ChannelStrip::new(&ChannelModel::default(), SAMPLE_RATE);
        let out = run(&mut strip, 10);
        assert!((out.0 - 0.5).abs() < 1e-6 && (out.1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn volume_and_pan_ramp_to_new_values() {
        let mut strip = ChannelStrip::new(&ChannelModel::default(), SAMPLE_RATE);
        strip.set(ChannelParam::Volume(0.5));
        strip.set(ChannelParam::Pan(-1.0));
        let first = run(&mut strip, 1);
        assert!(first.0 > 0.24, "the ramp starts at the old value");
        let out = run(&mut strip, 2_000);
        assert!((out.0 - 0.25 * std::f32::consts::SQRT_2).abs() < 1e-5);
        assert!(out.1.abs() < 1e-6);
    }

    #[test]
    fn mute_fades_out() {
        let mut strip = ChannelStrip::new(&ChannelModel::default(), SAMPLE_RATE);
        strip.set(ChannelParam::Mute(true));
        strip.update_activity(false);
        let first = run(&mut strip, 1);
        assert!(first.0 > 0.4);
        assert_eq!(run(&mut strip, 1_000), (0.0, 0.0));
    }

    #[test]
    fn solo_of_other_channel_silences_this_channel() {
        let mut strip = ChannelStrip::new(&ChannelModel::default(), SAMPLE_RATE);
        strip.update_activity(true);
        assert_eq!(run(&mut strip, 1_000), (0.0, 0.0));
        strip.set(ChannelParam::Solo(true));
        strip.update_activity(true);
        assert!(run(&mut strip, 1_000).0 > 0.49);
    }

    #[test]
    fn meter_gives_peak_and_rms() {
        let mut meter = Meter::default();
        for n in 0..48_000 {
            let value = (n as f32 * 0.01).sin();
            meter.add(value, value * 0.5);
        }
        let levels = meter.take();
        assert!((levels.peak[0] - 1.0).abs() < 1e-3);
        assert!((levels.rms[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-2);
        assert!((levels.rms[1] - std::f32::consts::FRAC_1_SQRT_2 * 0.5).abs() < 1e-2);
        assert_eq!(meter.take(), MeterLevels::default());
    }

    #[test]
    fn take_state_continues_ramp_from_old_value() {
        let old = ChannelStrip::new(&ChannelModel::default(), SAMPLE_RATE);
        let model = ChannelModel {
            volume: 0.0,
            ..ChannelModel::default()
        };
        let mut new = ChannelStrip::new(&model, SAMPLE_RATE);
        new.take_state_from(&old);
        assert!(run(&mut new, 1).0 > 0.49, "no jump to the new volume");
        assert!(run(&mut new, 2_000).0.abs() < 1e-6);
    }
}

//! The values that a controller or a button of a MIDI device gives to a parameter.

use std::time::{Duration, Instant};

use sounder_dsp::ParamInfo;
use sounder_dsp::effects::eq;
use sounder_engine::{
    ChannelParam, DeviceKind, InstrumentKind, instrument_model_params, param_changes_latency,
};
use sounder_model::{ChannelTarget, LearnTarget};

use crate::controller::Controller;

/// The shortest time between two values of a parameter that needs a new render graph or a new
/// impulse.
const SLOW_STEP: Duration = Duration::from_millis(100);

/// The values that wait because their parameter is slow to change.
#[derive(Debug, Default)]
pub(in crate::controller) struct SlowValues {
    /// The last value of each target from 0 to 127.
    waiting: Vec<(LearnTarget, u8)>,
    /// The time of the last change.
    changed: Option<Instant>,
}

impl SlowValues {
    /// Keep `value` as the next value of `target`.
    fn keep(&mut self, target: LearnTarget, value: u8) {
        self.waiting.retain(|(old, _)| *old != target);
        self.waiting.push((target, value));
    }

    /// The time from which the values that wait can go to their parameters.
    pub(in crate::controller) fn due(&self) -> Option<Instant> {
        let changed = self.changed.filter(|_| !self.waiting.is_empty())?;
        Some(changed + SLOW_STEP)
    }

    /// Take the values that wait if it is time for them.
    fn take(&mut self, now: Instant) -> Vec<(LearnTarget, u8)> {
        let early = (self.changed).is_some_and(|last| now.duration_since(last) < SLOW_STEP);
        if self.waiting.is_empty() || early {
            return Vec::new();
        }
        self.changed = Some(now);
        std::mem::take(&mut self.waiting)
    }

    /// Forget all values, for another project.
    pub(in crate::controller) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Controller {
    /// Give the parameter of `target` with its value, or `None` for a target that is not a
    /// parameter of a device or an instrument, or that is gone.
    fn learn_param(&self, target: LearnTarget) -> Option<(&'static ParamInfo, f32)> {
        let (infos, values, index) = match target {
            LearnTarget::Instrument(track, index) => {
                let instrument = self.project.track(track)?.instrument.as_ref()?;
                let infos = instrument_model_params(instrument);
                (infos, instrument.params.as_slice(), index)
            }
            LearnTarget::Device(id, index) => {
                let infos = self.device_param_list(id)?;
                (infos, self.device_param_values(id)?, index)
            }
            _ => return None,
        };
        let info = infos.get(index)?;
        Some((info, values.get(index).copied().unwrap_or(info.default)))
    }

    /// Tell if a press of a button changes `target`: it is a switch or a choice.
    pub fn takes_press(&self, target: LearnTarget) -> bool {
        match target {
            LearnTarget::Mute(_) | LearnTarget::Solo(_) => true,
            _ => (self.learn_param(target)).is_some_and(|(info, _)| !info.steps.is_empty()),
        }
    }

    /// Give a switch its other state, or a choice its next value. The first value comes after
    /// the last one.
    pub(in crate::controller) fn press_value(&mut self, target: LearnTarget) {
        let channel = |of: ChannelTarget| self.project.channel(of);
        let result = match target {
            LearnTarget::Mute(of) => {
                let on = channel(of).is_some_and(|channel| channel.mute);
                self.set_channel(of, ChannelParam::Mute(!on))
            }
            LearnTarget::Solo(of) => {
                let on = channel(of).is_some_and(|channel| channel.solo);
                self.set_channel(of, ChannelParam::Solo(!on))
            }
            _ => {
                let Some((info, value)) = self.learn_param(target) else {
                    return;
                };
                let next = match self.eq_state_after(target, value) {
                    Some(next) => next,
                    None => {
                        let count = info.steps.len().max(1);
                        ((value.max(0.0).round() as usize + 1) % count) as f32
                    }
                };
                if next == value {
                    return;
                }
                self.set_learned_param(target, next)
            }
        };
        if let Err(text) = result {
            tracing::debug!(text, "MIDI learn target not available");
        }
    }

    /// Give the state after a press for the state `value` of an EQ point: a press turns a point on
    /// or off, and does not remove or add one. Gives `None` for all other targets.
    fn eq_state_after(&self, target: LearnTarget, value: f32) -> Option<f32> {
        let LearnTarget::Device(id, index) = target else {
            return None;
        };
        let is_eq = (self.project.device(id)).is_some_and(|device| device.kind == DeviceKind::Eq);
        let is_state = is_eq && eq::POINT.iter().any(|point| point.state == index);
        is_state.then_some(match value {
            eq::STATE_ON => eq::STATE_OFF,
            eq::STATE_OFF => eq::STATE_ON,
            none => none,
        })
    }

    /// Set `target` from a controller value from 0 to 127. A value that needs a new render graph
    /// waits for its time (see [`Controller::apply_slow_values`]).
    pub(super) fn apply_value(&mut self, target: LearnTarget, value: u8) {
        if self.is_slow(target) {
            self.learn.slow.keep(target, value);
        } else {
            self.apply_control(target, value);
        }
    }

    /// Set the slow parameters whose time came to their last values.
    pub(super) fn apply_slow_values(&mut self, now: Instant) {
        for (target, value) in self.learn.slow.take(now) {
            self.apply_control(target, value);
        }
    }

    /// Set the parameter of `target` from a controller value from 0 to 127. The same step of a
    /// choice again changes nothing.
    ///
    /// # Errors
    ///
    /// Gives a message if the parameter does not exist.
    pub(in crate::controller) fn learn_value(
        &mut self,
        target: LearnTarget,
        value: u8,
    ) -> Result<(), String> {
        let Some((info, current)) = self.learn_param(target) else {
            return Err(format!("The {} does not exist.", self.control_name(target)));
        };
        let value = info.from_normalized(f32::from(value) / 127.0);
        let has_lane = || {
            let place = self.learn_parameter(target);
            place.is_some_and(|(channel, target)| self.has_automation_lane(channel, target))
        };
        if !info.steps.is_empty() && value == current && !self.automation_write() && !has_lane() {
            return Ok(());
        }
        self.set_learned_param(target, value)
    }

    fn set_learned_param(&mut self, target: LearnTarget, value: f32) -> Result<(), String> {
        match target {
            LearnTarget::Instrument(track, index) => {
                self.set_instrument_param(track, index, value).map(|_| ())
            }
            LearnTarget::Device(id, index) => self.set_device_param(id, index, value).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// Tell if a new value of `target` needs a new render graph or a new impulse.
    fn is_slow(&self, target: LearnTarget) -> bool {
        match target {
            LearnTarget::Device(id, index) => (self.project.device(id))
                .is_some_and(|device| param_changes_latency(device.kind, index)),
            LearnTarget::Instrument(track, _) => (self.project.track(track))
                .and_then(|track| track.instrument.as_ref())
                .is_some_and(|instrument| instrument.kind == InstrumentKind::External),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;

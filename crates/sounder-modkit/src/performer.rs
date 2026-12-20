//! The performer: lanes of steps that play in time, like a step sequencer.
//!
//! A lane has up to [`MAX_STEPS`] steps. A step has a value from -1 to 1.
//! The value stays for the step, or moves to the value of the next step with
//! a curve (a glide). The step length is a note value in quarter notes (the
//! tempo sync) or a free rate.

use serde::{Deserialize, Serialize};
use sounder_core::transport::TransportInfo;

use crate::curve::bend;
use crate::route::finite_or_zero;

/// The highest number of steps of a lane.
pub const MAX_STEPS: usize = 64;

/// One step of a lane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// The value from -1 to 1.
    pub value: f32,
    /// Tells if the value moves to the value of the next step during the step.
    pub glide: bool,
    /// The curve of the glide, from -1 to 1.
    pub curve: f32,
}

impl Step {
    /// Make a step that holds `value`.
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            glide: false,
            curve: 0.0,
        }
    }

    /// Give the step with its values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            value: finite_or_zero(self.value).clamp(-1.0, 1.0),
            glide: self.glide,
            curve: finite_or_zero(self.curve).clamp(-1.0, 1.0),
        }
    }
}

/// The settings of a lane without its steps.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaneSettings {
    /// The number of steps that play, from 1 to [`MAX_STEPS`].
    pub length: u8,
    /// The step length in quarter notes for a tempo sync, 0 for the free rate.
    pub sync: f32,
    /// The free rate in steps per second.
    pub rate: f32,
    /// Tells if each note starts the lane at step 1. Else the lane follows
    /// the song position while the transport plays.
    pub retrigger: bool,
}

impl Default for LaneSettings {
    fn default() -> Self {
        Self {
            length: 16,
            sync: 0.25,
            rate: 8.0,
            retrigger: true,
        }
    }
}

impl LaneSettings {
    /// Give the settings with the values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            length: self.length.clamp(1, MAX_STEPS as u8),
            sync: finite_or_zero(self.sync).clamp(0.0, 16.0),
            rate: finite_or_zero(self.rate).clamp(0.01, 100.0),
            retrigger: self.retrigger,
        }
    }
}

/// A lane as the patch keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaneDef {
    /// The settings.
    pub settings: LaneSettings,
    /// The steps. A missing step has the value 0.
    pub steps: Vec<Step>,
}

impl Default for LaneDef {
    fn default() -> Self {
        Self {
            settings: LaneSettings::default(),
            steps: vec![Step::default(); 16],
        }
    }
}

impl LaneDef {
    /// Give the lane with the values in their ranges (at most [`MAX_STEPS`] steps).
    pub fn normalized(mut self) -> Self {
        self.settings = self.settings.clamped();
        self.steps.truncate(MAX_STEPS);
        for step in &mut self.steps {
            *step = step.clamped();
        }
        self
    }
}

/// A lane with a fixed size, for the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    /// The settings.
    pub settings: LaneSettings,
    steps: [Step; MAX_STEPS],
}

impl Default for Lane {
    fn default() -> Self {
        Self {
            settings: LaneSettings::default(),
            steps: [Step::default(); MAX_STEPS],
        }
    }
}

impl Lane {
    /// Make a lane from a lane of the patch.
    pub fn new(def: &LaneDef) -> Self {
        let mut lane = Self {
            settings: def.settings.clamped(),
            ..Self::default()
        };
        for (index, step) in def.steps.iter().enumerate() {
            lane.set_step(index, *step);
        }
        lane
    }

    /// Change step `index`. An index out of range does nothing.
    pub fn set_step(&mut self, index: usize, step: Step) {
        if let Some(slot) = self.steps.get_mut(index) {
            *slot = step.clamped();
        }
    }

    /// Give the value at `position` (in steps from the lane start).
    pub fn value_at(&self, position: f64) -> f32 {
        let length = usize::from(self.settings.length.clamp(1, MAX_STEPS as u8));
        let position = position.rem_euclid(length as f64);
        let index = (position as usize).min(length - 1);
        let step = &self.steps[index];
        if !step.glide {
            return step.value;
        }
        let next = &self.steps[(index + 1) % length];
        let t = (position - index as f64) as f32;
        step.value + (next.value - step.value) * bend(t, step.curve)
    }
}

/// The running state of a lane in one voice: the position in steps.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LaneState {
    position: f64,
}

impl LaneState {
    /// Start a note: a retriggered lane goes to step 1.
    pub fn start(&mut self, lane: &Lane) {
        if lane.settings.retrigger {
            self.position = 0.0;
        }
    }

    /// Give the value now and move `seconds` on.
    pub fn next_value(&mut self, lane: &Lane, transport: &TransportInfo, seconds: f32) -> f32 {
        let settings = &lane.settings;
        let sync = f64::from(settings.sync);
        if !settings.retrigger && sync > 0.0 && transport.playing {
            self.position = transport.beats / sync;
        }
        let value = lane.value_at(self.position);
        let rate = if sync > 0.0 {
            transport.tempo / 60.0 / sync
        } else {
            f64::from(settings.rate)
        };
        let length = f64::from(settings.length.clamp(1, MAX_STEPS as u8));
        self.position = (self.position + rate * f64::from(seconds)).rem_euclid(length);
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(values: &[f32]) -> Lane {
        Lane::new(&LaneDef {
            settings: LaneSettings {
                length: values.len() as u8,
                sync: 0.0,
                rate: 4.0,
                retrigger: true,
            },
            steps: values.iter().map(|v| Step::new(*v)).collect(),
        })
    }

    #[test]
    fn steps_play_in_order_and_loop() {
        let lane = lane(&[1.0, -1.0, 0.5]);
        let mut state = LaneState::default();
        state.start(&lane);
        let transport = TransportInfo::default();
        let values: Vec<f32> = (0..5)
            .map(|_| state.next_value(&lane, &transport, 0.25))
            .collect();
        assert_eq!(values, [1.0, -1.0, 0.5, 1.0, -1.0]);
    }

    #[test]
    fn a_glide_moves_to_the_next_step() {
        let mut lane = lane(&[0.0, 1.0]);
        lane.set_step(
            0,
            Step {
                glide: true,
                ..Step::new(0.0)
            },
        );
        assert_eq!(lane.value_at(0.5), 0.5);
        assert_eq!(lane.value_at(1.5), 1.0);
    }

    #[test]
    fn a_synced_lane_follows_the_tempo_and_the_song() {
        let mut lane = lane(&[1.0, 0.5, -1.0, 0.0]);
        lane.settings.sync = 0.25;
        lane.settings.retrigger = false;
        let transport = TransportInfo {
            playing: true,
            beats: 0.5,
            ..TransportInfo::default()
        };
        let mut state = LaneState::default();
        // Beat 0.5 with steps of a 16th note is step 3.
        assert_eq!(state.next_value(&lane, &transport, 0.01), -1.0);
    }

    #[test]
    fn length_limits_the_steps() {
        let def = LaneDef {
            settings: LaneSettings {
                length: 200,
                ..LaneSettings::default()
            },
            steps: vec![Step::new(3.0); 100],
        }
        .normalized();
        assert_eq!(def.steps.len(), MAX_STEPS);
        assert_eq!(def.settings.length, MAX_STEPS as u8);
        assert_eq!(def.steps[0].value, 1.0);
    }
}

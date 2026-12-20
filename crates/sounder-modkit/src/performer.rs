//! The performer: lanes of steps that play in time, like a step sequencer.
//!
//! A lane has up to [`MAX_STEPS`] steps. A step has a value from -1 to 1.
//! The value stays for the step, or moves to the value of the next step with
//! a curve (a glide). The step length is a note value in quarter notes (the
//! tempo sync) or a free rate.
//!
//! A lane in the mode [`LaneMode::Notes`] is also a note sequencer for a
//! synth that plays it (Mono): each step has a note, a gate length, a
//! velocity, a slide (the glide flag) and an accent. The value stays a
//! modulation source.

use serde::{Deserialize, Serialize};
use sounder_core::transport::TransportInfo;

use crate::curve::bend;
use crate::route::finite_or_zero;

/// The highest number of steps of a lane.
pub const MAX_STEPS: usize = 64;

/// The highest note offset of a step in semitones (both directions).
pub const MAX_NOTE: i8 = 36;

/// The velocity of a new step.
pub const DEFAULT_VELOCITY: f32 = 0.8;

/// One step of a lane.
///
/// The note fields (`note`, `gate`, `velocity`, `accent`) count only in a
/// lane of [`LaneMode::Notes`]. A field with its default value is not in
/// the saved text: the text of older patches stays the same.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// The value from -1 to 1.
    pub value: f32,
    /// Tells if the value moves to the value of the next step during the
    /// step. In a note lane: the note slides into the next note.
    pub glide: bool,
    /// The curve of the glide, from -1 to 1.
    pub curve: f32,
    /// The note in semitones from the key that plays the lane, from
    /// -[`MAX_NOTE`] to [`MAX_NOTE`].
    #[serde(skip_serializing_if = "is_zero_note")]
    pub note: i8,
    /// The note length as a part of the step (0 to 1). 0 is a rest.
    #[serde(skip_serializing_if = "is_zero")]
    pub gate: f32,
    /// The velocity of the note (0 to 1).
    #[serde(skip_serializing_if = "is_default_velocity")]
    pub velocity: f32,
    /// Tells if the note has an accent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub accent: bool,
}

fn is_zero_note(note: &i8) -> bool {
    *note == 0
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_default_velocity(velocity: &f32) -> bool {
    *velocity == DEFAULT_VELOCITY
}

impl Default for Step {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl Step {
    /// Make a step that holds `value` (a rest in a note lane).
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            glide: false,
            curve: 0.0,
            note: 0,
            gate: 0.0,
            velocity: DEFAULT_VELOCITY,
            accent: false,
        }
    }

    /// Make a step of a note lane: `note` semitones from the key, the `gate`
    /// length, a `slide` into the next note and an `accent`.
    pub const fn note(note: i8, gate: f32, slide: bool, accent: bool) -> Self {
        Self {
            glide: slide,
            note,
            gate,
            accent,
            ..Self::new(0.0)
        }
    }

    /// Give the step with its values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            value: finite_or_zero(self.value).clamp(-1.0, 1.0),
            glide: self.glide,
            curve: finite_or_zero(self.curve).clamp(-1.0, 1.0),
            note: self.note.clamp(-MAX_NOTE, MAX_NOTE),
            gate: finite_or_zero(self.gate).clamp(0.0, 1.0),
            velocity: finite_or_zero(self.velocity).clamp(0.0, 1.0),
            accent: self.accent,
        }
    }
}

/// What a lane does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaneMode {
    /// A modulation source only.
    #[default]
    Mod,
    /// Also a note sequencer: the steps have notes (see [`Step`]).
    Notes,
}

fn is_mod(mode: &LaneMode) -> bool {
    *mode == LaneMode::Mod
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
    /// What the lane does. Not in the saved text for a modulation lane.
    #[serde(skip_serializing_if = "is_mod")]
    pub mode: LaneMode,
}

impl Default for LaneSettings {
    fn default() -> Self {
        Self {
            length: 16,
            sync: 0.25,
            rate: 8.0,
            retrigger: true,
            mode: LaneMode::Mod,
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
            mode: self.mode,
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

    /// Give the number of steps that play (1 to [`MAX_STEPS`]).
    pub fn length(&self) -> usize {
        usize::from(self.settings.length.clamp(1, MAX_STEPS as u8))
    }

    /// Give step `index` (a step out of range is the default step).
    pub fn step(&self, index: usize) -> Step {
        self.steps.get(index).copied().unwrap_or_default()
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
                mode: LaneMode::Mod,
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

    #[test]
    fn note_fields_stay_out_of_the_text_of_a_modulation_lane() {
        let lane = LaneDef {
            steps: vec![Step::new(0.5)],
            ..LaneDef::default()
        };
        let text = ron::to_string(&lane).unwrap();
        assert_eq!(
            text,
            "(settings:(length:16,sync:0.25,rate:8.0,retrigger:true),steps:[(value:0.5,glide:false,curve:0.0)])"
        );
        let notes = LaneDef {
            settings: LaneSettings {
                mode: LaneMode::Notes,
                ..LaneSettings::default()
            },
            steps: vec![Step::note(-12, 0.5, true, true), Step::new(0.0)],
        };
        let text = ron::to_string(&notes).unwrap();
        assert_eq!(ron::from_str::<LaneDef>(&text).unwrap(), notes);
        let wild = Step {
            note: 100,
            gate: 2.0,
            velocity: -1.0,
            ..Step::default()
        }
        .clamped();
        assert_eq!((wild.note, wild.gate, wild.velocity), (MAX_NOTE, 1.0, 0.0));
    }
}

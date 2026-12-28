//! The two sets of the motion control: they record the movement of a parameter and play it again.

use sounder_dsp::TransportInfo;

use crate::motion::{self, MotionMode};
use crate::{EXTRA_STATE, MOTION_TARGETS, PARAM_COUNT, PARAMS, index};

/// The parameters of each set: the target, the mode and the loop length.
const SETS: [(usize, usize, usize); 2] = [
    (
        index::MOTION1_TARGET,
        index::MOTION1_MODE,
        index::MOTION1_LENGTH,
    ),
    (
        index::MOTION2_TARGET,
        index::MOTION2_MODE,
        index::MOTION2_LENGTH,
    ),
];

/// The recordings of the two motion sets and their clock.
pub(super) struct MotionSets {
    /// The data of the sets (see [`crate::motion`]).
    data: [f32; EXTRA_STATE],
    /// The mode of each set in the last control update.
    modes: [MotionMode; 2],
    /// Tells if a recording changed the data.
    changed: bool,
    /// The own clock in quarter notes, for a stopped transport.
    clock: f64,
}

impl Default for MotionSets {
    fn default() -> Self {
        Self {
            data: [0.0; EXTRA_STATE],
            modes: [MotionMode::Off; 2],
            changed: false,
            clock: 0.0,
        }
    }
}

impl MotionSets {
    /// Record the parameter `values`, or put the recordings on top of them in `effective`.
    pub(super) fn update(
        &mut self,
        values: &[f32; PARAM_COUNT],
        effective: &mut [f32; PARAM_COUNT],
        transport: &TransportInfo,
    ) {
        let beats = if transport.playing {
            transport.beats
        } else {
            self.clock
        };
        for (set, (target, mode, length)) in SETS.into_iter().enumerate() {
            let mode = MotionMode::from_step(values[mode]);
            let target = MOTION_TARGETS[(values[target].round() as usize).min(7)];
            let length = motion::loop_beats(values[length], transport.bar_beats());
            let spec = &PARAMS[target];
            let (min, range) = (spec.min as f32, (spec.max - spec.min) as f32);
            let data = &mut self.data[set * motion::SET_LEN..(set + 1) * motion::SET_LEN];
            match mode {
                MotionMode::Record => {
                    let value = (values[target] - min) / range;
                    if self.modes[set] != MotionMode::Record {
                        motion::start_recording(data, value);
                    }
                    motion::record(data, beats, length, value);
                    self.changed = true;
                }
                MotionMode::Play => {
                    if let Some(value) = motion::play(data, beats, length) {
                        effective[target] = min + value * range;
                    }
                }
                MotionMode::Off => {}
            }
            self.modes[set] = mode;
        }
    }

    /// Move the clock of the stopped transport by `beats` quarter notes.
    pub(super) fn advance(&mut self, beats: f64) {
        self.clock += beats;
    }

    /// The data of the sets for the plugin state.
    pub(super) fn data(&self) -> &[f32] {
        &self.data
    }

    /// Replace the data of the sets with `values` from a plugin state.
    pub(super) fn load(&mut self, values: &[f32]) {
        for (slot, value) in self.data.iter_mut().zip(values) {
            *slot = *value;
        }
    }

    /// Tell if a recording changed the data since the last call.
    pub(super) fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

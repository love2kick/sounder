//! Modulators: devices that move parameters of other devices.
//!
//! A modulator sits in a device chain and lets the audio pass. Each frame it
//! makes one output value: from -1 to 1 for the LFO ([`lfo`]), the step modulator ([`steps`]) and
//! the random modulator ([`random`]), from 0 to 1 for the envelope follower ([`follower`]). The
//! render graph reads the output (see [`crate::Device::modulation`]) at each automation read
//! and adds it, times an amount, to the values of the target parameters.
//!
//! The rates with a note value follow the tempo of the transport. With a
//! playing transport, the phase follows the song position: a modulator stays
//! in time after a jump. A modulator that the notes start again ([`Retrigger`]) has the tempo, but
//! its own place in the cycle.
//!
//! The engine reads the output only after the last frame of a part of a block. The frames before it
//! move the phase in one step where the result is the same.

use crate::param::ParamInfo;
use crate::trace::{ModulatorTrace, Movement, TracePoint};

pub mod follower;
pub mod lfo;
mod notes;
#[cfg(test)]
mod old;
pub mod random;
pub mod steps;

pub use follower::EnvelopeFollower;
pub use lfo::LfoModulator;
pub use notes::Retrigger;
pub use random::RandomModulator;
pub use steps::StepModulator;

use notes::NoteStarts;

/// The longest time of a [`Softener`] in seconds.
const SOFTEN_MAX: f32 = 0.5;

/// The parameter of the time in which the output goes to a new value.
const SOFTEN: ParamInfo =
    ParamInfo::linear("Soften", 0.0, SOFTEN_MAX, 0.0, crate::param::Unit::Seconds);

/// Give the value of parameter `index` from `params`, or the default.
fn initial(infos: &[ParamInfo], params: &[f32], index: usize) -> f32 {
    infos[index].clamp(params.get(index).copied().unwrap_or(infos[index].default))
}

/// The parts of a block of a modulator that the notes can start again.
trait NoteParts {
    /// The notes that start in the next frames.
    fn notes(&mut self) -> &mut NoteStarts;

    /// Start again at a note.
    fn start_note(&mut self);

    /// Move over `count` frames, at least one. The output is the one of the last frame.
    fn run(&mut self, count: usize);

    /// Move over `count` frames with the starts of the notes in them.
    fn run_parts(&mut self, mut count: usize) {
        while let Some(before) = self.notes().next_in(count) {
            if before > 0 {
                self.run(before);
            }
            self.start_note();
            count -= before;
        }
        if count > 0 {
            self.run(count);
        }
    }
}

/// A smoother of one pole for the output. It needs each frame, so it runs only while it is on.
#[derive(Debug, Clone, Copy, Default)]
struct Softener {
    /// The part of the old value that stays after one frame, 0 for off.
    coefficient: f32,
}

impl Softener {
    /// Set the time in seconds, 0 for off, at a sample rate in Hz.
    fn set(&mut self, seconds: f32, rate: f32) {
        self.coefficient = if seconds > 0.0 {
            crate::effects::time_coefficient(seconds, rate)
        } else {
            0.0
        };
    }

    fn is_on(self) -> bool {
        self.coefficient > 0.0
    }

    /// Give the value after `old` on the way to `new`.
    #[inline]
    fn next(self, old: f32, new: f32) -> f32 {
        new + self.coefficient * (old - new)
    }
}

/// Give the point for the pictures of a modulator with one `output` for the time.
fn trace_point(seconds: f32, output: f32, phase: f32) -> TracePoint {
    TracePoint {
        seconds,
        movement: Movement {
            lfo: [output; 2],
            phase,
            ..Movement::NONE
        },
        modulator: Some(ModulatorTrace::of(output, 0.0)),
        ..TracePoint::SILENCE
    }
}

#[cfg(test)]
mod tests;

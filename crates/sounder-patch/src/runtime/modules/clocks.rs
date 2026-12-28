//! The modules that count: clock, step sequencer, trigger, counter and clock divider.

use sounder_dsp::lfo::sync_beats;

use super::{Dsp, Edge, Io};
use crate::BLOCK;
use crate::library::{SEQ_COUNT, SEQ_STEPS};

/// A clock: a gate that is high for the first part (the width) of each cycle.
pub(super) struct Clock {
    phase: f64,
    rate: f32,
}

impl Clock {
    pub(super) fn new(rate: f32) -> Self {
        Self { phase: 0.0, rate }
    }
}

impl Dsp for Clock {
    fn process(&mut self, io: &mut Io<'_>) {
        let width = f64::from(io.param(2));
        let transport = io.ctx.transport;
        let sync = sync_beats(io.param(1));
        let increment = match sync {
            Some(beats) => transport.tempo / 60.0 / beats / f64::from(self.rate),
            None => f64::from(io.param(0)) / f64::from(self.rate),
        };
        let len = io.len;
        for (i, out) in io.outs[..len].iter_mut().enumerate() {
            let phase = match sync {
                Some(beats) if transport.playing => {
                    ((transport.beats + transport.beats_per_frame * i as f64) / beats)
                        .rem_euclid(1.0)
                }
                _ => self.phase,
            };
            *out = if phase < width { 1.0 } else { 0.0 };
            self.phase = (phase + increment).fract();
        }
    }
}

/// A step sequencer: each rising edge of the clock moves to the next step.
#[derive(Default)]
pub(super) struct StepSeq {
    /// The current step, or `None` before the first clock.
    step: Option<usize>,
    clock: Edge,
    reset: Edge,
}

impl Dsp for StepSeq {
    fn process(&mut self, io: &mut Io<'_>) {
        let count = (io.param(SEQ_COUNT).round().max(1.0) as usize).min(SEQ_STEPS);
        let (clock, reset) = (io.input(0), io.input(1));
        for i in 0..io.len {
            if self.reset.rises(reset[i]) {
                self.step = None;
            }
            if self.clock.rises(clock[i]) {
                self.step = Some(self.step.map_or(0, |s| (s + 1) % count));
            }
            let step = self.step.unwrap_or(0).min(count - 1);
            io.outs[i] = io.params.get(SEQ_COUNT + 1 + step).copied().unwrap_or(0.0);
            io.outs[BLOCK + i] = step as f32;
        }
    }
}

/// A pulse at each rising edge: one frame long, or one block long for a control signal.
#[derive(Default)]
pub(super) struct Trigger {
    edge: Edge,
}

impl Dsp for Trigger {
    fn process(&mut self, io: &mut Io<'_>) {
        let input = io.input(0);
        let len = io.len;
        for (out, x) in io.outs[..len].iter_mut().zip(input) {
            *out = if self.edge.rises(*x) { 1.0 } else { 0.0 };
        }
    }
}

/// Counts the rising edges from 0 to max - 1.
#[derive(Default)]
pub(super) struct Counter {
    count: usize,
    trigger: Edge,
    reset: Edge,
}

impl Dsp for Counter {
    fn process(&mut self, io: &mut Io<'_>) {
        let max = (io.param(0).round().max(1.0)) as usize;
        let (trigger, reset) = (io.input(0), io.input(1));
        for i in 0..io.len {
            if self.reset.rises(reset[i]) {
                self.count = 0;
            }
            if self.trigger.rises(trigger[i]) {
                self.count = (self.count + 1) % max;
            }
            io.outs[i] = self.count.min(max - 1) as f32;
        }
    }
}

/// Passes the first of each N pulses of the clock.
#[derive(Default)]
pub(super) struct Divider {
    count: Option<usize>,
    passing: bool,
    clock: Edge,
    reset: Edge,
}

impl Dsp for Divider {
    fn process(&mut self, io: &mut Io<'_>) {
        let divide = (io.param(0).round().max(1.0)) as usize;
        let (clock, reset) = (io.input(0), io.input(1));
        for i in 0..io.len {
            if self.reset.rises(reset[i]) {
                self.count = None;
            }
            if self.clock.rises(clock[i]) {
                let count = self.count.map_or(0, |c| (c + 1) % divide);
                self.count = Some(count);
                self.passing = count == 0;
            }
            io.outs[i] = if self.passing && self.clock.high {
                1.0
            } else {
                0.0
            };
        }
    }
}

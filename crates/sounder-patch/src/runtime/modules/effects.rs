//! The modules with a device or a program: delay, effects and Core.

use std::sync::Arc;

use sounder_dsp::Device;

use super::{Dsp, Io};
use crate::BLOCK;
use crate::core::{CoreProgram, CoreState};
use crate::library::ModuleKind;

/// A delay line with feedback, a time input in seconds and a dry/wet mix.
pub(super) struct DelayModule {
    line: Box<[f32]>,
    write: usize,
    rate: f32,
}

impl DelayModule {
    pub(super) fn new(rate: f32) -> Self {
        let length = (crate::library::DELAY_MAX_SECONDS * rate).ceil() as usize + 4;
        Self {
            line: vec![0.0; length].into_boxed_slice(),
            write: 0,
            rate,
        }
    }
}

impl Dsp for DelayModule {
    fn process(&mut self, io: &mut Io<'_>) {
        let (time, feedback, mix) = (io.param(0), io.param(1), io.param(2));
        let (input, time_in) = (io.input(0), io.input(1));
        let length = self.line.len();
        let longest = (length - 3) as f32;
        for i in 0..io.len {
            let delay = ((time + time_in[i]) * self.rate).clamp(1.0, longest);
            let position = self.write as f32 + length as f32 - delay;
            let index = position as usize;
            let part = position - index as f32;
            let a = self.line[index % length];
            let b = self.line[(index + 1) % length];
            let wet = a + (b - a) * part;
            let stored = input[i] + feedback * wet;
            self.line[self.write] = if stored.is_finite() && stored.abs() > 1e-20 {
                stored
            } else {
                0.0
            };
            self.write = (self.write + 1) % length;
            io.outs[i] = input[i] + (wet - input[i]) * mix;
        }
    }
}

/// A Sounder effect device in a module.
pub(super) struct Effect {
    device: Box<dyn Device>,
    /// The parameter values that the device has now.
    values: Box<[f32]>,
    frames: Box<[(f32, f32); BLOCK]>,
}

impl Effect {
    pub(super) fn new(kind: ModuleKind, rate: f32, params: &[f32]) -> Self {
        use sounder_dsp::{Compressor, Echo, Ensemble, Eq, Phaser, Redux, Saturator};
        let device: Box<dyn Device> = match kind {
            ModuleKind::Reverb => {
                Box::new(sounder_dsp::effects::reverb::Classic::new(rate, params))
            }
            ModuleKind::Echo => Box::new(Echo::new(rate, params)),
            ModuleKind::Chorus => Box::new(Ensemble::new(rate, params)),
            ModuleKind::Phaser => Box::new(Phaser::new(rate, params)),
            ModuleKind::Compressor => Box::new(Compressor::new(rate, params)),
            ModuleKind::Eq => Box::new(Eq::new(rate, params)),
            ModuleKind::Saturator => Box::new(Saturator::new(rate, params)),
            _ => Box::new(Redux::new(rate, params)),
        };
        Self {
            device,
            values: params.into(),
            frames: Box::new([(0.0, 0.0); BLOCK]),
        }
    }
}

impl Dsp for Effect {
    fn process(&mut self, io: &mut Io<'_>) {
        for (index, (value, new)) in self.values.iter_mut().zip(io.params).enumerate() {
            if value != new {
                *value = *new;
                self.device.set_param(index, *new);
            }
        }
        let frames = &mut self.frames[..io.frames];
        let (l, r) = (io.input(0), io.input(1));
        for (i, frame) in frames.iter_mut().enumerate() {
            *frame = (l[i], r[i]);
        }
        self.device.process_frames(frames);
        let (left, right) = io.out_pair();
        for ((left, right), frame) in left.iter_mut().zip(right.iter_mut()).zip(frames.iter()) {
            (*left, *right) = *frame;
        }
    }
}

/// A Core module: the bytecode with the state of one voice.
pub(super) struct Core {
    program: Arc<CoreProgram>,
    state: CoreState,
}

impl Core {
    pub(super) fn new(program: &Arc<CoreProgram>, rate: f32, seed: u32) -> Self {
        let mut state = CoreState::new(program, rate);
        state.set_seed(seed);
        Self {
            program: Arc::clone(program),
            state,
        }
    }
}

impl Dsp for Core {
    fn process(&mut self, io: &mut Io<'_>) {
        let Some(vm) = io.vm.as_deref_mut() else {
            return;
        };
        vm.run(
            &self.program,
            &mut self.state,
            io.ins,
            io.params,
            io.outs,
            io.frames,
        );
    }
}

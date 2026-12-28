//! The modulators: envelopes, LFO, slew and sample and hold.

use sounder_dsp::lfo::{Lfo, LfoShape, sync_beats};
use sounder_dsp::{Adsr, approx};

use super::{Dsp, Edge, Io};

/// An ADSR envelope.
pub(super) struct Envelope {
    adsr: Adsr,
    gate: Edge,
    retrigger: Edge,
}

impl Envelope {
    pub(super) fn new(adsr: Adsr) -> Self {
        Self {
            adsr,
            gate: Edge::default(),
            retrigger: Edge::default(),
        }
    }
}

impl Dsp for Envelope {
    fn process(&mut self, io: &mut Io<'_>) {
        self.adsr
            .set(io.param(0), io.param(1), io.param(2), io.param(3));
        let (gate, retrigger) = (io.input(0), io.input(1));
        for i in 0..io.len {
            let was_high = self.gate.high;
            let rises = self.gate.rises(gate[i]);
            let again = self.retrigger.rises(retrigger[i]);
            if rises || (again && self.gate.high) {
                self.adsr.gate_on();
            } else if was_high && !self.gate.high {
                self.adsr.gate_off();
            }
            io.outs[i] = self.adsr.next_level();
        }
    }
}

/// An attack-decay envelope: a linear attack, then an exponential decay to
/// -60 dB in the decay time.
pub(super) struct Decay {
    level: f32,
    attacking: bool,
    trigger: Edge,
    rate: f32,
}

impl Decay {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            level: 0.0,
            attacking: false,
            trigger: Edge::default(),
            rate,
        }
    }
}

impl Dsp for Decay {
    fn process(&mut self, io: &mut Io<'_>) {
        let rise = 1.0 / (io.param(0).max(1e-4) * self.rate);
        let fall = (-6.907_755 / (io.param(1).max(1e-4) * self.rate)).exp();
        let trigger = io.input(0);
        let len = io.len;
        for (out, trigger) in io.outs[..len].iter_mut().zip(trigger) {
            if self.trigger.rises(*trigger) {
                self.attacking = true;
            }
            if self.attacking {
                self.level += rise;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.attacking = false;
                }
            } else {
                self.level *= fall;
                if self.level < 1e-6 {
                    self.level = 0.0;
                }
            }
            *out = self.level;
        }
    }
}

/// An LFO. The rate input adds octaves to the rate.
pub(super) struct LfoModule {
    lfo: Lfo,
    reset: Edge,
    rate: f32,
}

impl LfoModule {
    pub(super) fn new(seed: u32, rate: f32) -> Self {
        Self {
            lfo: Lfo::new(0.0, seed),
            reset: Edge::default(),
            rate,
        }
    }
}

impl Dsp for LfoModule {
    fn process(&mut self, io: &mut Io<'_>) {
        if self.reset.rises(io.input(1)[0]) {
            self.lfo.reset(0.0);
        }
        let shape = LfoShape::from_step(io.param(0));
        let hz = io.param(1) * approx::exp2(io.input(0)[0].clamp(-10.0, 10.0));
        let sync = sync_beats(io.param(2));
        let value = self.lfo.value_at(shape, 0.0);
        let transport = &io.ctx.transport;
        if sync.is_some() && transport.playing {
            self.lfo.advance(hz, sync, transport, self.rate);
        } else {
            self.lfo
                .advance_frames(io.frames, hz, sync, transport, self.rate);
        }
        io.set_values(&[value]);
    }
}

/// A glide: a one-pole low pass with a time constant.
pub(super) struct Slew {
    value: f32,
    rate: f32,
}

impl Slew {
    pub(super) fn new(rate: f32) -> Self {
        Self { value: 0.0, rate }
    }
}

impl Dsp for Slew {
    fn process(&mut self, io: &mut Io<'_>) {
        let coefficient = (-1.0 / (io.param(0).max(1e-5) * self.rate)).exp();
        let input = io.input(0);
        if io.len == 1 && io.frames > 1 {
            // A control signal: move the frames of the block in one step.
            let keep = coefficient.powi(io.frames as i32);
            self.value = input[0] + (self.value - input[0]) * keep;
            io.outs[0] = self.value;
            return;
        }
        for (out, x) in io.out(0).iter_mut().zip(input) {
            self.value = x + (self.value - x) * coefficient;
            *out = self.value;
        }
    }
}

/// A sample and hold.
#[derive(Default)]
pub(super) struct SampleHold {
    value: f32,
    trigger: Edge,
}

impl Dsp for SampleHold {
    fn process(&mut self, io: &mut Io<'_>) {
        let (input, trigger) = (io.input(0), io.input(1));
        for i in 0..io.len {
            if self.trigger.rises(trigger[i]) {
                self.value = input[i];
            }
            io.outs[i] = self.value;
        }
    }
}

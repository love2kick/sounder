//! The two devices before project version 44, for the comparison of the samples.

use std::f32::consts::LN_2;

use super::RATE;
use crate::effects::{Ramps, auto_filter as auto, filter, mix, time_coefficient};
use crate::filter::{Svf, SvfCoefficients, SvfOutput, damping};
use crate::lfo::{Lfo, LfoShape, sync_beats};
use crate::transport::TransportInfo;

/// Give the output of a type.
fn select(kind: usize, out: SvfOutput) -> f32 {
    match kind {
        1 => out.high,
        2 => out.band,
        3 => out.low + out.high,
        _ => out.low,
    }
}

/// The old filter.
pub(super) struct OldFilter {
    ramps: Ramps<6>,
    filters: [Svf; 2],
    kind: usize,
    previous: usize,
    fade: f32,
}

impl OldFilter {
    pub(super) fn new(params: &[f32]) -> Self {
        let ramps = Ramps::new(&filter::PARAMS, params, RATE);
        let kind = ramps.get(filter::TYPE) as usize;
        Self {
            ramps,
            filters: [Svf::new(); 2],
            kind,
            previous: kind,
            fade: 1.0,
        }
    }

    pub(super) fn set(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        let kind = self.ramps.get(filter::TYPE) as usize;
        if index == filter::TYPE && kind != self.kind {
            (self.previous, self.kind, self.fade) = (self.kind, kind, 0.0);
        }
    }

    pub(super) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let cutoff = self.ramps.get(filter::CUTOFF);
        let resonance = self.ramps.get(filter::RESONANCE);
        let (kind, previous, fade) = (self.kind, self.previous, self.fade);
        self.fade = (self.fade + 1.0 / (0.01 * RATE)).min(1.0);
        let mut run = |side: usize, input: f32| {
            let out = self.filters[side].process_all(input, cutoff, resonance, RATE);
            if fade < 1.0 {
                select(previous, out) * (1.0 - fade) + select(kind, out) * fade
            } else {
                select(kind, out)
            }
        };
        let wet = (run(0, left), run(1, right));
        mix((left, right), wet, self.ramps.get(filter::MIX))
    }
}

/// The old auto filter.
pub(super) struct OldAuto {
    ramps: Ramps<14>,
    filters: [Svf; 2],
    coefficients: [SvfCoefficients; 2],
    lfo: Lfo,
    pub(super) transport: TransportInfo,
    envelope: f32,
    countdown: u32,
}

impl OldAuto {
    pub(super) fn new(params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&auto::PARAMS, params, RATE),
            filters: [Svf::new(); 2],
            coefficients: [SvfCoefficients::new(1_000.0, 1.0, RATE); 2],
            lfo: Lfo::new(0.0, 11),
            transport: TransportInfo::default(),
            envelope: 0.0,
            countdown: 0,
        }
    }

    pub(super) fn set(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    pub(super) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let level = left.abs().max(right.abs());
        let time = if level > self.envelope {
            auto::ENV_ATTACK
        } else {
            auto::ENV_RELEASE
        };
        let coefficient = time_coefficient(self.ramps.target(time), RATE);
        self.envelope = level + coefficient * (self.envelope - level);
        let shape = LfoShape::from_step(self.ramps.get(auto::SHAPE));
        if self.countdown == 0 {
            self.countdown = 8;
            let offset = self.ramps.get(auto::PHASE) / 360.0;
            let k = damping(self.ramps.get(auto::RESONANCE));
            for (side, phase) in [0.0, offset].into_iter().enumerate() {
                let octaves = self.lfo.value_at(shape, phase) * self.ramps.get(auto::LFO_AMOUNT)
                    + self.envelope.min(1.0) * self.ramps.get(auto::ENV_AMOUNT);
                let cutoff = self.ramps.get(auto::CUTOFF) * (octaves * LN_2).exp();
                self.coefficients[side] = SvfCoefficients::new(cutoff, k, RATE);
            }
        }
        self.countdown -= 1;
        let sync = sync_beats(self.ramps.get(auto::SYNC));
        let rate = self.ramps.get(auto::RATE);
        (self.lfo).next_value(shape, rate, sync, &self.transport, RATE);
        self.transport = self.transport.advanced(1);
        let kind = self.ramps.get(auto::TYPE) as usize;
        let mut wet = [left, right];
        for (side, sample) in wet.iter_mut().enumerate() {
            let out = self.filters[side].process_with(*sample, &self.coefficients[side]);
            *sample = select(kind, out);
        }
        mix((left, right), (wet[0], wet[1]), self.ramps.get(auto::MIX))
    }
}

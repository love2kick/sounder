//! The chorus and ensemble effect, the phaser and the auto pan before project version 45, for
//! the comparison of the samples.

use std::f32::consts::{LN_2, PI, TAU};

use super::testing::Noise;
use super::{FractionalDelay, Ramps, auto_pan, ensemble, flush_tiny, mix, phaser};
use crate::device::Device;
use crate::lfo::{Lfo, LfoShape, sync_beats};
use crate::transport::TransportInfo;

/// The sample rate in Hz.
pub(super) const RATE: f32 = 48_000.0;

/// The formula of one frame of a device `T`.
type Run<T> = fn(&mut T, f32, f32) -> (f32, f32);

/// An old device with the formulas of one frame.
pub(super) struct Old<const N: usize> {
    ramps: Ramps<N>,
    stages: [[f32; 12]; 2],
    lines: [FractionalDelay; 2],
    feedback: [f32; 2],
    phase: (f32, f32),
    lfo: Lfo,
    transport: TransportInfo,
    run: Run<Self>,
}

impl<const N: usize> Old<N> {
    fn new(ramps: Ramps<N>, line: f32, seed: u32, run: Run<Self>) -> Self {
        let line = || FractionalDelay::new(line as usize + 4);
        Self {
            ramps,
            stages: [[0.0; 12]; 2],
            lines: [line(), line()],
            feedback: [0.0; 2],
            phase: (0.0, 0.0),
            lfo: Lfo::new(0.0, seed),
            transport: TransportInfo::default(),
            run,
        }
    }

    /// Move the LFO of the phaser or of the auto pan one frame.
    fn advance(&mut self, rate: usize, sync: usize) {
        let (rate, sync) = (self.ramps.get(rate), sync_beats(self.ramps.get(sync)));
        self.lfo.advance(rate, sync, &self.transport, RATE);
        self.transport = self.transport.advanced(1);
    }
}

impl<const N: usize> Device for Old<N> {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        (self.run)(self, left, right)
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }
}

/// Give the old chorus and ensemble effect.
pub(super) fn old_ensemble(params: &[f32]) -> Box<dyn Device> {
    use ensemble::{AMOUNT, DELAY, FEEDBACK, MIX, MODE, PARAMS, RATE as SPEED, WIDTH};
    let line = (PARAMS[DELAY].max + 0.004) * RATE;
    let ramps = Ramps::new(&PARAMS, params, RATE);
    Box::new(Old::new(ramps, line, 1, |old, left, right| {
        let voices = |old: &Old<10>, side: usize, mode: usize, center: f32, swing: f32| {
            let (count, spacing): (usize, f32) = match mode {
                0 => (2, 0.25),
                1 => (3, 1.0 / 3.0),
                _ => (1, 0.0),
            };
            let side_offset = side as f32 * 0.5 * spacing.max(0.25);
            let mut sum = 0.0;
            for voice in 0..count {
                let offset = side_offset + voice as f32 * spacing;
                let mut lfo = ((old.phase.0 + offset) * TAU).sin();
                if mode == 1 {
                    lfo = 0.8 * lfo + 0.2 * ((old.phase.1 + offset) * TAU).sin();
                }
                sum += old.lines[side].read(center + swing * lfo).0;
            }
            sum / count as f32
        };
        let mode = old.ramps.get(MODE) as usize;
        let swing = old.ramps.get(AMOUNT) * 0.004 * RATE;
        let center = (old.ramps.get(DELAY) * RATE).max(swing + 1.0);
        let wet = (
            voices(old, 0, mode, center, swing),
            voices(old, 1, mode, center, swing),
        );
        let feedback = old.ramps.get(FEEDBACK);
        old.lines[0].write(left + old.feedback[0] * feedback, 0.0);
        old.lines[1].write(right + old.feedback[1] * feedback, 0.0);
        old.feedback = [flush_tiny(wet.0), flush_tiny(wet.1)];
        let step = old.ramps.get(SPEED) / RATE;
        old.phase.0 = (old.phase.0 + step).fract();
        old.phase.1 = (old.phase.1 + step * 5.3).fract();
        let width = old.ramps.get(WIDTH);
        let mid = 0.5 * (wet.0 + wet.1);
        let wet = (mid + (wet.0 - mid) * width, mid + (wet.1 - mid) * width);
        let amount = if mode == 2 { 1.0 } else { old.ramps.get(MIX) };
        mix((left, right), wet, amount)
    }))
}

/// Give the old phaser and flanger.
pub(super) fn old_phaser(params: &[f32]) -> Box<dyn Device> {
    use phaser::{
        AMOUNT, CENTER, FEEDBACK, MIX, MODE, PARAMS, RATE as SPEED, SPREAD, STAGES, SYNC,
    };
    let ramps = Ramps::new(&PARAMS, params, RATE);
    let line = 4.0 * RATE / PARAMS[CENTER].min;
    Box::new(Old::new(ramps, line, 3, |old, left, right| {
        let wet = |old: &mut Old<10>, side: usize, input: f32, lfo: f32| {
            let frequency =
                old.ramps.get(CENTER) * (2.0 * lfo * old.ramps.get(AMOUNT) * LN_2).exp();
            let x = input + old.ramps.get(FEEDBACK) * old.feedback[side];
            let out = if old.ramps.get(MODE) < 0.5 {
                let t = (PI * frequency.min(RATE * 0.45) / RATE).tan();
                let a = (t - 1.0) / (t + 1.0);
                let count = [2, 4, 6, 8, 12][(old.ramps.get(STAGES) as usize).min(4)];
                let mut signal = x;
                for state in &mut old.stages[side][..count] {
                    let y = a * signal + *state;
                    *state = flush_tiny(signal - a * y);
                    signal = y;
                }
                signal
            } else {
                let out = old.lines[side].read(RATE / frequency).0;
                old.lines[side].write(x, 0.0);
                out
            };
            old.feedback[side] = flush_tiny(out);
            out
        };
        let spread = old.ramps.get(SPREAD) / 360.0;
        let lfo = [0.0, spread].map(|offset| old.lfo.value_at(LfoShape::Sine, offset));
        old.advance(SPEED, SYNC);
        let wet = (wet(old, 0, left, lfo[0]), wet(old, 1, right, lfo[1]));
        mix((left, right), wet, old.ramps.get(MIX))
    }))
}

/// Give the old auto pan.
pub(super) fn old_auto_pan(params: &[f32]) -> Box<dyn Device> {
    use auto_pan::{AMOUNT, OFFSET, PARAMS, PHASE, RATE as SPEED, SHAPE, SYNC};
    let ramps = Ramps::<41>::new(&PARAMS, params, RATE);
    Box::new(Old::new(ramps, 0.0, 5, |old, left, right| {
        let shape = LfoShape::from_step(old.ramps.get(SHAPE));
        let offset = old.ramps.get(OFFSET) / 360.0;
        let phase = old.ramps.get(PHASE) / 360.0;
        let amount = old.ramps.get(AMOUNT);
        let gain = |lfo: f32| 1.0 - amount * (0.5 - 0.5 * lfo);
        let gain_left = gain(old.lfo.value_at(shape, offset));
        let gain_right = gain(old.lfo.value_at(shape, offset + phase));
        old.advance(SPEED, SYNC);
        (left * gain_left, right * gain_right)
    }))
}

/// Compare a device with its old form while each of its `old_params` first parameters moves.
/// The parameters of `fixed` keep their values.
pub(super) fn compare(
    infos: &'static [crate::param::ParamInfo],
    old_params: usize,
    fixed: &[usize],
    make: impl Fn(&[f32]) -> [Box<dyn Device>; 2],
) {
    let mut noise = Noise(11);
    let random =
        |noise: &mut Noise, index: usize| infos[index].from_normalized(noise.next() * 0.5 + 0.5);
    for run in 0..60 {
        let mut params = crate::param::defaults(infos);
        if run > 0 {
            for (index, value) in params[..old_params].iter_mut().enumerate() {
                *value = random(&mut noise, index);
            }
        }
        let mut devices = make(&params);
        for block in 0..40 {
            let index = (noise.next().abs() * old_params as f32) as usize % old_params;
            if run > 0 && !fixed.contains(&index) {
                let value = random(&mut noise, index);
                devices.iter_mut().for_each(|d| d.set_param(index, value));
            }
            let transport = TransportInfo {
                playing: run % 3 == 0,
                beats: f64::from(block) * 0.013,
                beats_per_frame: 0.013 / 256.0,
                ..TransportInfo::default()
            };
            devices.iter_mut().for_each(|d| d.set_transport(&transport));
            if block % 16 == 15 {
                let bpm = 60.0 + f64::from(run * 7 % 120);
                devices.iter_mut().for_each(|d| d.set_tempo(bpm));
            }
            let input: Vec<(f32, f32)> = (0..256).map(|_| (noise.next(), noise.next())).collect();
            let [mut new, mut old] = [input.clone(), input];
            devices[0].process_frames(&mut new);
            devices[1].process_frames(&mut old);
            let bits = |frames: &[(f32, f32)]| -> Vec<[u32; 2]> {
                frames
                    .iter()
                    .map(|f| [f.0.to_bits(), f.1.to_bits()])
                    .collect()
            };
            assert_eq!(
                bits(&new),
                bits(&old),
                "run {run}, block {block}: {params:?}"
            );
        }
    }
}

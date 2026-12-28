//! The sound sources: oscillator, operator, wavetable and noise.

use std::sync::Arc;

use sounder_dsp::wavebank::WaveBank;
use sounder_dsp::{WaveOscillator, Waveform, approx};

use super::{Dsp, Edge, Io, high, hz};

/// A band-limited oscillator.
pub(super) struct Osc {
    osc: WaveOscillator,
    sync: Edge,
    rate: f32,
}

impl Osc {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            osc: WaveOscillator::new(0.0),
            sync: Edge::default(),
            rate,
        }
    }
}

impl Dsp for Osc {
    fn process(&mut self, io: &mut Io<'_>) {
        let wave = Waveform::from_step(io.param(0));
        let offset = io.param(1) + io.param(2) / 100.0;
        let (pitch, fm, sync) = (io.input(0), io.input(1), io.input(2));
        let synced = io.audio_in(2) || sync.first().copied().is_some_and(high);
        let scale = 1.0 / self.rate;
        let out = io.out(0);
        for (i, sample) in out.iter_mut().enumerate() {
            if synced && self.sync.rises(sync[i]) {
                self.osc = WaveOscillator::new(0.0);
            }
            let increment = (hz(pitch[i] + offset) * scale * (1.0 + fm[i])).clamp(0.0, 0.49);
            *sample = self.osc.next_sample(wave, increment);
        }
    }
}

/// A sine operator for FM: the frequency of the pitch times the ratio plus
/// the detune, a phase modulation input in radians and a feedback of its
/// own output (the mean of the last two samples, as in the classic FM
/// synths). The feedback input adds to the parameter once for each block.
pub(super) struct Operator {
    /// The phase in cycles.
    phase: f32,
    last: [f32; 2],
    rate: f32,
}

impl Operator {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            phase: 0.0,
            last: [0.0; 2],
            rate,
        }
    }
}

impl Dsp for Operator {
    fn process(&mut self, io: &mut Io<'_>) {
        let (ratio, detune) = (io.param(0), io.param(1));
        let feedback = (io.param(2) + io.input(3)[0]).clamp(0.0, 1.0) * std::f32::consts::PI;
        let level = io.param(3);
        let (pitch, pm, amp) = (io.input(0), io.input(1), io.input(2));
        let scale = 1.0 / self.rate;
        let cycles = 1.0 / std::f32::consts::TAU;
        let out = io.out(0);
        for (i, sample) in out.iter_mut().enumerate() {
            let increment = ((hz(pitch[i]) * ratio + detune) * scale).clamp(-0.49, 0.49);
            let modulation = pm[i] + feedback * 0.5 * (self.last[0] + self.last[1]);
            let value = approx::sin_cycles(self.phase + modulation * cycles);
            self.last = [self.last[1], value];
            self.phase = approx::wrap(self.phase + increment);
            *sample = value * level * amp[i];
        }
    }
}

/// A wavetable oscillator with a factory table.
pub(super) struct Wavetable {
    bank: Option<Arc<WaveBank>>,
    phase: f32,
    rate: f32,
}

impl Wavetable {
    /// Make the oscillator for factory table number `table` (from 0).
    pub(super) fn new(table: f32, rate: f32) -> Self {
        let index = table.round().max(0.0) as usize;
        let name = sounder_core::wavefactory::names().nth(index).map(|n| n.0);
        let bank = name
            .and_then(sounder_core::wavefactory::table)
            .map(|t| sounder_dsp::wavebank::bank(&t));
        Self {
            bank,
            phase: 0.0,
            rate,
        }
    }
}

impl Dsp for Wavetable {
    fn process(&mut self, io: &mut Io<'_>) {
        let Some(bank) = &self.bank else {
            io.out(0).fill(0.0);
            return;
        };
        let offset = io.param(2) + io.param(3) / 100.0;
        let base = io.param(1);
        let (pitch, position, fm) = (io.input(0), io.input(1), io.input(2));
        let scale = 1.0 / self.rate;
        let mut phase = self.phase;
        let out = io.out(0);
        for (i, sample) in out.iter_mut().enumerate() {
            let increment = (hz(pitch[i] + offset) * scale * (1.0 + fm[i])).clamp(0.0, 0.49);
            *sample = bank.sample(phase, (base + position[i]).clamp(0.0, 1.0), increment);
            phase += increment;
            phase -= phase.floor();
        }
        self.phase = phase;
    }
}

/// Noise: white, pink, or a noise loop of Synth v2.
pub(super) struct Noise {
    state: u32,
    pink: [f32; 7],
    position: f32,
    step: f32,
}

impl Noise {
    pub(super) fn new(seed: u32, rate: f32) -> Self {
        // The loops are made on the first call: not on the audio thread.
        let _ = sounder_dsp::synth2::noise::tables();
        Self {
            state: seed | 1,
            pink: [0.0; 7],
            position: (seed % 4_096) as f32,
            step: sounder_dsp::synth2::noise::TABLE_RATE / rate,
        }
    }

    /// Give white noise from -1 to 1 (xorshift).
    fn white(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Give pink noise (the filter of P. Kellet on white noise).
    fn pink(&mut self) -> f32 {
        let white = self.white();
        let b = &mut self.pink;
        b[0] = 0.99886 * b[0] + white * 0.055_517_9;
        b[1] = 0.99332 * b[1] + white * 0.075_075_9;
        b[2] = 0.969 * b[2] + white * 0.153_852;
        b[3] = 0.8665 * b[3] + white * 0.310_485_6;
        b[4] = 0.55 * b[4] + white * 0.532_952_2;
        b[5] = -0.7616 * b[5] - white * 0.016_898;
        let out = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + white * 0.5362;
        b[6] = white * 0.115_926;
        out * 0.11
    }
}

impl Dsp for Noise {
    fn process(&mut self, io: &mut Io<'_>) {
        let kind = io.param(0).round().max(0.0) as usize;
        let len = io.len;
        match kind {
            0 => {
                for out in &mut io.outs[..len] {
                    *out = self.white();
                }
            }
            1 => {
                for out in &mut io.outs[..len] {
                    *out = self.pink();
                }
            }
            _ => {
                let tables = sounder_dsp::synth2::noise::tables();
                let table =
                    &tables[(kind - sounder_dsp::synth2::noise::GENERATED).min(tables.len() - 1)];
                let length = table.len() as f32;
                for out in &mut io.outs[..len] {
                    let index = self.position as usize;
                    let part = self.position - index as f32;
                    let a = table[index % table.len()];
                    let b = table[(index + 1) % table.len()];
                    *out = a + (b - a) * part;
                    self.position += self.step;
                    if self.position >= length {
                        self.position -= length;
                    }
                }
            }
        }
    }
}

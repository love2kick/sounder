//! The DSP of each module kind.
//!
//! Each module is a [`Dsp`]: one instance for each voice of a per-voice node,
//! one for a node that runs once for all. [`make`] builds it on the UI
//! thread. [`Dsp::process`] runs on the audio thread for one block: it reads
//! the inputs and the parameters from [`Io`] and writes its outputs. It does
//! not allocate or lock.
//!
//! The modules reuse the DSP of Sounder: the oscillators, the filters, the
//! envelope and the LFO of `sounder_dsp`, the wave banks of the wavetables,
//! the noise loops of Synth v2 and the effect devices.

mod grain;
mod spectral;

use std::sync::Arc;

pub use grain::Samples;
use sounder_dsp::filter::{
    Diode, DiodeCoefficients, LadderCoefficients, SallenKey, SallenKeyCoefficients, Svf,
    SvfCoefficients, damping,
};
use sounder_dsp::lfo::{Lfo, LfoShape, sync_beats};
use sounder_dsp::wavebank::WaveBank;
use sounder_dsp::{Adsr, Device, Ladder, WaveOscillator, Waveform, approx};
#[cfg(test)]
pub(crate) use spectral::SIZE as SPECTRAL_SIZE;

use super::Ctx;
use crate::BLOCK;
use crate::compile::NodeSpec;
use crate::core::{CoreProgram, CoreState, CoreVm};
use crate::library::{KNOBS, ModuleKind, SEQ_COUNT, SEQ_STEPS, WAVETABLE_TABLE};

/// Silence for inputs without a buffer.
static ZEROS: [f32; BLOCK] = [0.0; BLOCK];

/// The inputs, outputs and parameters of one module for one block.
pub(crate) struct Io<'a> {
    /// The input signals: `frames` samples each.
    pub ins: &'a [&'a [f32]],
    /// The output buffers: [`BLOCK`] samples for each port.
    pub outs: &'a mut [f32],
    /// The frames of the block.
    pub frames: usize,
    /// The samples to write in each output: `frames`, or 1 for a node with
    /// control outputs (the runtime copies the value over the block).
    pub len: usize,
    /// The parameter values of the node.
    pub params: &'a [f32],
    /// The state of the patch: the notes, the knobs, the transport.
    pub ctx: &'a Ctx,
    /// The voice of the instance.
    pub voice: usize,
    /// Tells for each input if its signal has the audio rate.
    pub audio: &'a [bool],
    /// The register file of a Core node, which its voices share.
    pub vm: Option<&'a mut CoreVm>,
}

impl<'a> Io<'a> {
    /// Give input `index`, or silence.
    fn input(&self, index: usize) -> &'a [f32] {
        self.ins
            .get(index)
            .copied()
            .unwrap_or(&ZEROS[..self.frames])
    }

    /// Tell if input `index` has the audio rate.
    fn audio_in(&self, index: usize) -> bool {
        self.audio.get(index).copied().unwrap_or(false)
    }

    /// Give parameter `index`, or 0.
    fn param(&self, index: usize) -> f32 {
        self.params.get(index).copied().unwrap_or(0.0)
    }

    /// Give output `port` for the samples of this block.
    fn out(&mut self, port: usize) -> &mut [f32] {
        let start = port * BLOCK;
        &mut self.outs[start..start + self.len]
    }

    /// Give outputs 0 and 1 for the samples of this block.
    fn out_pair(&mut self) -> (&mut [f32], &mut [f32]) {
        let (first, second) = self.outs.split_at_mut(BLOCK);
        (&mut first[..self.len], &mut second[..self.len])
    }

    /// Set the control value of each output port.
    fn set_values(&mut self, values: &[f32]) {
        for (port, value) in values.iter().enumerate() {
            self.outs[port * BLOCK] = *value;
        }
    }
}

/// The DSP of one module instance.
pub(crate) trait Dsp: Send {
    /// Process one block (see [`Io`]).
    fn process(&mut self, io: &mut Io<'_>);
}

/// Give the frequency in Hz of a pitch in semitones (MIDI note numbers).
#[inline]
fn hz(pitch: f32) -> f32 {
    440.0 * approx::exp2((pitch - 69.0) / 12.0)
}

/// Tell if a signal is high (a gate or a trigger is on).
#[inline]
fn high(value: f32) -> bool {
    value > 0.0
}

/// The rising edges of a gate signal.
#[derive(Default)]
struct Edge {
    high: bool,
}

impl Edge {
    /// Give `true` if `value` goes high at this sample.
    #[inline]
    fn rises(&mut self, value: f32) -> bool {
        let now = high(value);
        let rises = now && !self.high;
        self.high = now;
        rises
    }
}

/// Make the DSP of one instance of node `spec` for voice `voice`, with the
/// samples of the instrument. Call this on the UI thread: it allocates.
pub(crate) fn make(spec: &NodeSpec, rate: f32, voice: usize, samples: &Samples) -> Box<dyn Dsp> {
    let seed = 0x9E37_79B9_u32.wrapping_mul(voice as u32 + 1);
    let param = |index: usize| spec.params.get(index).copied().unwrap_or(0.0);
    match spec.kind {
        ModuleKind::VoiceIn => Box::new(VoiceIn),
        ModuleKind::MpeIn => Box::new(MpeIn),
        ModuleKind::MidiIn => Box::new(MidiIn),
        ModuleKind::AudioIn => Box::new(AudioIn),
        ModuleKind::AudioOut => Box::new(AudioOut),
        ModuleKind::Knob => Box::new(Knob),
        ModuleKind::Constant => Box::new(Constant),
        ModuleKind::Osc => Box::new(Osc {
            osc: WaveOscillator::new(0.0),
            sync: Edge::default(),
            rate,
        }),
        ModuleKind::Operator => Box::new(Operator {
            phase: 0.0,
            last: [0.0; 2],
            rate,
        }),
        ModuleKind::Grain => Box::new(grain::Grain::new(samples, seed, rate)),
        ModuleKind::Spectral => Box::new(spectral::Spectral::new(seed)),
        ModuleKind::Wavetable => Box::new(Wavetable::new(param(WAVETABLE_TABLE), rate)),
        ModuleKind::Noise => Box::new(Noise::new(seed, rate)),
        ModuleKind::Filter => Box::new(Filter {
            svf: Svf::new(),
            ladder: Ladder::default(),
            diode: Diode::default(),
            sallen: SallenKey::default(),
            rate,
        }),
        ModuleKind::Adsr => Box::new(Envelope {
            adsr: Adsr::new(rate, param(0), param(1), param(2), param(3)),
            gate: Edge::default(),
            retrigger: Edge::default(),
        }),
        ModuleKind::Decay => Box::new(Decay {
            level: 0.0,
            attacking: false,
            trigger: Edge::default(),
            rate,
        }),
        ModuleKind::Lfo => Box::new(LfoModule {
            lfo: Lfo::new(0.0, seed),
            reset: Edge::default(),
            rate,
        }),
        ModuleKind::Clock => Box::new(Clock { phase: 0.0, rate }),
        ModuleKind::StepSeq => Box::new(StepSeq {
            step: None,
            clock: Edge::default(),
            reset: Edge::default(),
        }),
        ModuleKind::Add => Box::new(Binary(|a, b| a + b)),
        ModuleKind::Subtract => Box::new(Binary(|a, b| a - b)),
        ModuleKind::Multiply => Box::new(Binary(|a, b| a * b)),
        ModuleKind::Scale => Box::new(Scale),
        ModuleKind::Mix => Box::new(Mix),
        ModuleKind::Clip => Box::new(Clip),
        ModuleKind::Curve => Box::new(Curve),
        ModuleKind::Compare => Box::new(Compare),
        ModuleKind::Select => Box::new(Select),
        ModuleKind::Slew => Box::new(Slew { value: 0.0, rate }),
        ModuleKind::SampleHold => Box::new(SampleHold {
            value: 0.0,
            trigger: Edge::default(),
        }),
        ModuleKind::ToControl => Box::new(ToControl),
        ModuleKind::Gate => Box::new(Gate),
        ModuleKind::Trigger => Box::new(Trigger {
            edge: Edge::default(),
        }),
        ModuleKind::Counter => Box::new(Counter {
            count: 0,
            trigger: Edge::default(),
            reset: Edge::default(),
        }),
        ModuleKind::ClockDivider => Box::new(Divider {
            count: None,
            passing: false,
            clock: Edge::default(),
            reset: Edge::default(),
        }),
        ModuleKind::Logic => Box::new(Logic),
        ModuleKind::Delay => Box::new(DelayModule::new(rate)),
        kind if kind.is_effect() => Box::new(Effect::new(kind, rate, &spec.params)),
        ModuleKind::Core => match &spec.core {
            Some(program) => Box::new(Core::new(program, rate, seed)),
            None => Box::new(Silent),
        },
        // The compiler removes the sub-patch modules and their ports.
        _ => Box::new(Silent),
    }
}

/// A module without outputs (or one that the compiler removes).
struct Silent;

impl Dsp for Silent {
    fn process(&mut self, _io: &mut Io<'_>) {}
}

/// The note of the voice.
struct VoiceIn;

impl Dsp for VoiceIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let voice = &io.ctx.voices[io.voice.min(io.ctx.voices.len() - 1)];
        let gate = if voice.held { 1.0 } else { 0.0 };
        let trigger = if voice.trigger { 1.0 } else { 0.0 };
        let pitch = f32::from(voice.note) + io.ctx.midi.bend_semitones() + voice.bend;
        io.set_values(&[pitch, gate, voice.velocity, trigger]);
    }
}

/// The MPE expression of the voice.
struct MpeIn;

impl Dsp for MpeIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let voice = &io.ctx.voices[io.voice.min(io.ctx.voices.len() - 1)];
        io.set_values(&[voice.pressure, voice.slide, voice.bend]);
    }
}

/// The controllers of the track.
struct MidiIn;

impl Dsp for MidiIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let midi = &io.ctx.midi;
        let cc = midi.cc[(io.param(0).round().max(0.0) as usize).min(127)];
        io.set_values(&[midi.bend, midi.modulation, midi.pressure, cc]);
    }
}

/// The audio input of an effect.
struct AudioIn;

impl Dsp for AudioIn {
    fn process(&mut self, io: &mut Io<'_>) {
        let frames = io.frames;
        let input: &[[f32; BLOCK]; 2] = &io.ctx.input;
        let (left, right) = io.out_pair();
        left.copy_from_slice(&input[0][..frames]);
        right.copy_from_slice(&input[1][..frames]);
    }
}

/// The audio output: it keeps its inputs, the runtime reads them.
struct AudioOut;

impl Dsp for AudioOut {
    fn process(&mut self, io: &mut Io<'_>) {
        let (l, r) = (io.input(0), io.input(1));
        let (left, right) = io.out_pair();
        left.copy_from_slice(l);
        right.copy_from_slice(r);
    }
}

/// A panel knob.
struct Knob;

impl Dsp for Knob {
    fn process(&mut self, io: &mut Io<'_>) {
        let slot = (io.param(0).round().max(1.0) as usize - 1).min(KNOBS - 1);
        let value = io.ctx.knobs[slot];
        let (min, max) = (io.param(1), io.param(2));
        io.set_values(&[min + (max - min) * value]);
    }
}

/// A fixed value.
struct Constant;

impl Dsp for Constant {
    fn process(&mut self, io: &mut Io<'_>) {
        let value = io.param(0);
        io.set_values(&[value]);
    }
}

/// A band-limited oscillator.
struct Osc {
    osc: WaveOscillator,
    sync: Edge,
    rate: f32,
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
struct Operator {
    /// The phase in cycles.
    phase: f32,
    last: [f32; 2],
    rate: f32,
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
struct Wavetable {
    bank: Option<Arc<WaveBank>>,
    phase: f32,
    rate: f32,
}

impl Wavetable {
    /// Make the oscillator for factory table number `table` (from 0).
    fn new(table: f32, rate: f32) -> Self {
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
struct Noise {
    state: u32,
    pink: [f32; 7],
    position: f32,
    step: f32,
}

impl Noise {
    fn new(seed: u32, rate: f32) -> Self {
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

/// A filter of one of the types of [`crate::library::FILTER_TYPES`].
struct Filter {
    svf: Svf,
    ladder: Ladder,
    diode: Diode,
    sallen: SallenKey,
    rate: f32,
}

/// The frames between two coefficient changes of a filter with an audio-rate cutoff.
const FILTER_STEP: usize = 4;

/// The coefficients of the filter types.
enum Coefficients {
    Svf(SvfCoefficients),
    Ladder(LadderCoefficients),
    Diode(DiodeCoefficients),
    Sallen(SallenKeyCoefficients),
}

impl Filter {
    /// Make the coefficients of `kind` for a cutoff in Hz and a resonance from 0 to 1.
    fn coefficients(&self, kind: usize, cutoff: f32, resonance: f32) -> Coefficients {
        let cutoff = cutoff.clamp(10.0, self.rate * 0.49);
        match kind {
            4 => Coefficients::Ladder(LadderCoefficients::new(cutoff, resonance, self.rate)),
            5 => Coefficients::Diode(DiodeCoefficients::new(cutoff, resonance, self.rate)),
            6 => Coefficients::Sallen(SallenKeyCoefficients::new(cutoff, resonance, self.rate)),
            _ => Coefficients::Svf(SvfCoefficients::fast(cutoff, damping(resonance), self.rate)),
        }
    }

    /// Filter one sample.
    #[inline]
    fn tick(&mut self, kind: usize, input: f32, c: &Coefficients) -> f32 {
        match c {
            Coefficients::Svf(c) => {
                let out = self.svf.process_with(input, c);
                match kind {
                    1 => out.band,
                    2 => out.high,
                    3 => out.low + out.high,
                    _ => out.low,
                }
            }
            Coefficients::Ladder(c) => self.ladder.process_with(input, c),
            Coefficients::Diode(c) => self.diode.process_with(input, c),
            Coefficients::Sallen(c) => self.sallen.process_with(input, c),
        }
    }
}

impl Dsp for Filter {
    fn process(&mut self, io: &mut Io<'_>) {
        let kind = io.param(0).round().max(0.0) as usize;
        let (cutoff, resonance) = (io.param(1), io.param(2));
        let (input, cutoff_in, resonance_in) = (io.input(0), io.input(1), io.input(2));
        let moving = io.audio_in(1) || io.audio_in(2);
        let at = |i: usize| {
            (
                cutoff * approx::exp2(cutoff_in[i] / 12.0),
                (resonance + resonance_in[i]).clamp(0.0, 1.0),
            )
        };
        let (c, r) = at(0);
        let mut coefficients = self.coefficients(kind, c, r);
        let len = io.len;
        for (i, (out, x)) in io.outs[..len].iter_mut().zip(input).enumerate() {
            // An audio-rate cutoff moves the coefficients each few frames: they need a `tan`.
            if moving && i > 0 && i % FILTER_STEP == 0 {
                let (c, r) = at(i);
                coefficients = self.coefficients(kind, c, r);
            }
            *out = self.tick(kind, *x, &coefficients);
        }
    }
}

/// An ADSR envelope.
struct Envelope {
    adsr: Adsr,
    gate: Edge,
    retrigger: Edge,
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
struct Decay {
    level: f32,
    attacking: bool,
    trigger: Edge,
    rate: f32,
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
struct LfoModule {
    lfo: Lfo,
    reset: Edge,
    rate: f32,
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

/// A clock: a gate that is high for the first part (the width) of each cycle.
struct Clock {
    phase: f64,
    rate: f32,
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
struct StepSeq {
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

/// A function of inputs A and B.
struct Binary(fn(f32, f32) -> f32);

impl Dsp for Binary {
    fn process(&mut self, io: &mut Io<'_>) {
        let (a, b) = (io.input(0), io.input(1));
        let f = self.0;
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            *out = f(*a, *b);
        }
    }
}

/// In × gain + offset.
struct Scale;

impl Dsp for Scale {
    fn process(&mut self, io: &mut Io<'_>) {
        let (gain, offset) = (io.param(0), io.param(1));
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = x * gain + offset;
        }
    }
}

/// A crossfade from A to B by the amount (the parameter plus the input).
struct Mix;

impl Dsp for Mix {
    fn process(&mut self, io: &mut Io<'_>) {
        let amount = io.param(0);
        let (a, b, t) = (io.input(0), io.input(1), io.input(2));
        for (i, out) in io.out(0).iter_mut().enumerate() {
            let t = (amount + t[i]).clamp(0.0, 1.0);
            *out = a[i] + (b[i] - a[i]) * t;
        }
    }
}

/// A clip into the range from min to max.
struct Clip;

impl Dsp for Clip {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (low, high) = (io.param(1).min(io.param(2)), io.param(1).max(io.param(2)));
        let center = 0.5 * (low + high);
        let half = (0.5 * (high - low)).max(1e-9);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = match mode {
                1 => center + half * approx::tanh_fine((x - center) / half),
                2 => {
                    // A triangle fold: the signal turns back at each edge.
                    let t = ((x - low) / (2.0 * half)).rem_euclid(2.0);
                    low + 2.0 * half * if t > 1.0 { 2.0 - t } else { t }
                }
                _ => x.clamp(low, high),
            };
        }
    }
}

/// A curve (see [`crate::library::CURVE_MODES`]).
struct Curve;

impl Dsp for Curve {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let power = approx::exp2(io.param(1) * 3.0);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = match mode {
                1 => approx::exp2(x.clamp(-30.0, 30.0)),
                2 => hz(x.clamp(-200.0, 300.0)),
                3 if *x > 0.0 => 69.0 + 12.0 * (x / 440.0).log2(),
                3 => 0.0,
                4 => 10.0_f32.powf(x.clamp(-200.0, 60.0) / 20.0),
                _ => x.signum() * x.abs().powf(power),
            };
        }
    }
}

/// 1 if the comparison of A and B is true, else 0.
struct Compare;

impl Dsp for Compare {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (a, b) = (io.input(0), io.input(1));
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            let true_ = match mode {
                1 => a < b,
                2 => a >= b,
                3 => a <= b,
                4 => a == b,
                5 => a != b,
                _ => a > b,
            };
            *out = if true_ { 1.0 } else { 0.0 };
        }
    }
}

/// B if the selector is above 0.5, else A.
struct Select;

impl Dsp for Select {
    fn process(&mut self, io: &mut Io<'_>) {
        let (select, a, b) = (io.input(0), io.input(1), io.input(2));
        for (i, out) in io.out(0).iter_mut().enumerate() {
            *out = if select[i] > 0.5 { b[i] } else { a[i] };
        }
    }
}

/// A glide: a one-pole low pass with a time constant.
struct Slew {
    value: f32,
    rate: f32,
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
struct SampleHold {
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

/// The last value of the input in the block.
struct ToControl;

impl Dsp for ToControl {
    fn process(&mut self, io: &mut Io<'_>) {
        let input = io.input(0);
        let value = input.last().copied().unwrap_or(0.0);
        io.set_values(&[value]);
    }
}

/// 1 if the input is above the threshold, else 0.
struct Gate;

impl Dsp for Gate {
    fn process(&mut self, io: &mut Io<'_>) {
        let threshold = io.param(0);
        let input = io.input(0);
        for (out, x) in io.out(0).iter_mut().zip(input) {
            *out = if *x > threshold { 1.0 } else { 0.0 };
        }
    }
}

/// A pulse at each rising edge: one frame long, or one block long for a control signal.
struct Trigger {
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
struct Counter {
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
struct Divider {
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

/// AND, OR, XOR or NOT of gates.
struct Logic;

impl Dsp for Logic {
    fn process(&mut self, io: &mut Io<'_>) {
        let mode = io.param(0).round() as usize;
        let (a, b) = (io.input(0), io.input(1));
        for ((out, a), b) in io.out(0).iter_mut().zip(a).zip(b) {
            let (a, b) = (high(*a), high(*b));
            let value = match mode {
                1 => a || b,
                2 => a != b,
                3 => !a,
                _ => a && b,
            };
            *out = if value { 1.0 } else { 0.0 };
        }
    }
}

/// A delay line with feedback, a time input in seconds and a dry/wet mix.
struct DelayModule {
    line: Box<[f32]>,
    write: usize,
    rate: f32,
}

impl DelayModule {
    fn new(rate: f32) -> Self {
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
struct Effect {
    device: Box<dyn Device>,
    /// The parameter values that the device has now.
    values: Box<[f32]>,
    frames: Box<[(f32, f32); BLOCK]>,
}

impl Effect {
    fn new(kind: ModuleKind, rate: f32, params: &[f32]) -> Self {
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
struct Core {
    program: Arc<CoreProgram>,
    state: CoreState,
}

impl Core {
    fn new(program: &Arc<CoreProgram>, rate: f32, seed: u32) -> Self {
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

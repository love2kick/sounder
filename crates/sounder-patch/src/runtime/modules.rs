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

use sounder_dsp::filter::{Diode, SallenKey, Svf};
use sounder_dsp::lfo::Lfo;
use sounder_dsp::{Adsr, Ladder, WaveOscillator, approx};

use super::Ctx;
use crate::BLOCK;
use crate::compile::NodeSpec;
use crate::core::CoreVm;
use crate::library::{ModuleKind, WAVETABLE_TABLE};
use clocks::{Clock, Counter, Divider, StepSeq, Trigger};
use effects::{Core, DelayModule, Effect};
use filters::Filter;
use io::{AudioIn, AudioOut, Constant, Knob, MidiIn, MpeIn, Silent, VoiceIn};
use maths::{Binary, Clip, Compare, Curve, Gate, Logic, Mix, Scale, Select, ToControl};
use modulators::{Decay, Envelope, LfoModule, SampleHold, Slew};
use sources::{Noise, Operator, Osc, Wavetable};

mod clocks;
mod effects;
mod filters;
mod grain;
mod io;
mod maths;
mod modulators;
mod sources;
mod spectral;

pub use grain::Samples;
#[cfg(test)]
pub(crate) use spectral::SIZE as SPECTRAL_SIZE;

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

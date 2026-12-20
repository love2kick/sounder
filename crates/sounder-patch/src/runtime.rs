//! The engine that runs a compiled patch, and the devices around it.
//!
//! [`Engine::new`] makes all buffers and module instances of a
//! [`Program`] on the UI thread. [`Engine::process`] runs the nodes in order
//! for one block of at most [`BLOCK`] frames on the audio thread. It does not
//! allocate or lock.
//!
//! Each node owns its output buffers (one set for each voice of a per-voice
//! node). An input reads the buffer of its source in place. A node copies
//! into its own scratch only to add more cables or the voices of a per-voice
//! source, or to read itself. A source later in the run order still has the
//! buffer of the block before: that is the one block of delay of a loop.
//!
//! A per-voice node runs only for the voices that sound. A voice stops when
//! its note is off and its audio signals into the nodes for all voices stay
//! below -80 dB for 50 ms.

mod device;
mod modules;

#[cfg(test)]
mod tests;

pub use device::{Extras, PatchEffect, PatchSynth};
pub use modules::Samples;

use sounder_core::midi::{CC_MODULATION, CC_SUSTAIN, ControlKind, MPE_BEND_RANGE};
use sounder_core::transport::TransportInfo;

use crate::BLOCK;
use crate::compile::{InputSpec, NodeSpec, Program};
use crate::core::CoreVm;
use crate::library::{KNOBS, ModuleKind, Rate};
use crate::model::MAX_VOICES;
use crate::panel::Source;
use crate::probe::{AUDIO_EVERY, CONTROL_EVERY, MAX_PROBES, Probes};
use modules::{Dsp, Io};
use std::sync::Arc;

/// The largest number of inputs of a module.
const MAX_INPUTS: usize = 8;

/// The pitch bend range of the track bend in semitones to each side.
const BEND_RANGE: f32 = 2.0;

/// The level under which a released voice is quiet: -80 dB.
const QUIET_LEVEL: f32 = 1e-4;

/// The time that a released voice must be quiet before it stops, in seconds.
const QUIET_SECONDS: f32 = 0.05;

/// The note state of one voice.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VoiceInfo {
    /// The MIDI note.
    pub note: u8,
    /// Tells if the key is down (or held by the sustain pedal).
    pub held: bool,
    /// Tells if the sustain pedal holds the note after its key went up.
    pub sustained: bool,
    /// Tells if the voice runs.
    pub active: bool,
    /// Tells if the note started in this block.
    pub trigger: bool,
    /// The velocity from 0 to 1.
    pub velocity: f32,
    /// The MPE pressure from 0 to 1.
    pub pressure: f32,
    /// The MPE slide from 0 to 1.
    pub slide: f32,
    /// The MPE pitch bend in semitones.
    pub bend: f32,
    /// The start order of the note: the oldest voice has the lowest value.
    pub age: u64,
    /// The frames of quiet after the note end.
    pub quiet: usize,
}

/// The controllers of the track.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MidiState {
    /// The pitch bend from -1 to 1.
    pub bend: f32,
    /// The mod wheel from 0 to 1.
    pub modulation: f32,
    /// The channel pressure from 0 to 1.
    pub pressure: f32,
    /// Each control change from 0 to 1.
    pub cc: [f32; 128],
    /// Tells if the sustain pedal is down.
    pub sustain: bool,
}

impl MidiState {
    /// The track pitch bend in semitones.
    pub fn bend_semitones(&self) -> f32 {
        self.bend * BEND_RANGE
    }
}

impl Default for MidiState {
    fn default() -> Self {
        Self {
            bend: 0.0,
            modulation: 0.0,
            pressure: 0.0,
            cc: [0.0; 128],
            sustain: false,
        }
    }
}

/// The state that all modules read: notes, controllers, knobs, transport and input.
pub(crate) struct Ctx {
    /// The voices.
    pub voices: Box<[VoiceInfo]>,
    /// The controllers of the track.
    pub midi: MidiState,
    /// The values of the panel knobs from 0 to 1.
    pub knobs: [f32; KNOBS],
    /// The transport at the first frame of the block.
    pub transport: TransportInfo,
    /// The audio input of an effect: left and right.
    pub input: Box<[[f32; BLOCK]; 2]>,
}

/// One input of a node, ready for the audio thread.
struct Input {
    spec: InputSpec,
    /// Tells if the input reads one buffer in place.
    direct: bool,
}

/// One node of the engine.
struct Node {
    kind: ModuleKind,
    poly: bool,
    /// Tells if all outputs have the control rate.
    control: bool,
    /// The output buffers: voice × port × [`BLOCK`].
    outs: Box<[f32]>,
    outputs: usize,
    inputs: Box<[Input]>,
    /// Tells for each input if its signal has the audio rate.
    audio: Box<[bool]>,
    /// The scratch of the inputs: port × [`BLOCK`]. An input without a
    /// cable keeps its default value here.
    scratch: Box<[f32]>,
    params: Box<[f32]>,
    /// One instance for each voice, or one.
    dsp: Box<[Box<dyn Dsp>]>,
    /// The register file of a Core node.
    vm: Option<CoreVm>,
}

impl Node {
    fn new(spec: &NodeSpec, voices: usize, rate: f32, samples: &Samples) -> Self {
        let instances = if spec.poly { voices } else { 1 };
        // The audio output keeps its two inputs as outputs, for the engine.
        let outputs = if spec.kind == ModuleKind::AudioOut {
            2
        } else {
            spec.out_rates.len()
        };
        let mut scratch = vec![0.0; spec.inputs.len() * BLOCK].into_boxed_slice();
        for (input, chunk) in spec.inputs.iter().zip(scratch.chunks_mut(BLOCK)) {
            chunk.fill(input.default);
        }
        let inputs: Box<[Input]> = spec
            .inputs
            .iter()
            .map(|input| Input {
                direct: input.sources.len() == 1 && !input.sources[0].sum_voices,
                spec: input.clone(),
            })
            .collect();
        Self {
            kind: spec.kind,
            poly: spec.poly,
            control: spec.control(),
            outs: vec![0.0; instances * outputs * BLOCK].into_boxed_slice(),
            outputs,
            audio: spec.inputs.iter().map(|i| i.audio).collect(),
            inputs,
            scratch,
            params: spec.params.clone().into_boxed_slice(),
            dsp: (0..instances)
                .map(|voice| modules::make(spec, rate, voice, samples))
                .collect(),
            vm: spec.core.as_ref().map(|p| CoreVm::new(p, rate)),
        }
    }

    /// Give the output buffer of `port` for `voice` (0 for a node for all voices).
    fn out(&self, voice: usize, port: usize) -> &[f32] {
        let voice = if self.poly { voice } else { 0 };
        let start = (voice * self.outputs + port) * BLOCK;
        self.outs.get(start..start + BLOCK).unwrap_or(&[])
    }
}

/// The nodes around the node that runs: the ones before it and the ones after it.
struct Others<'a> {
    before: &'a [Node],
    after: &'a [Node],
    index: usize,
}

impl Others<'_> {
    /// Give node `node`, or `None` for the node that runs.
    fn get(&self, node: usize) -> Option<&Node> {
        match node.cmp(&self.index) {
            std::cmp::Ordering::Less => self.before.get(node),
            std::cmp::Ordering::Greater => self.after.get(node - self.index - 1),
            std::cmp::Ordering::Equal => None,
        }
    }
}

/// The engine of one compiled patch.
pub struct Engine {
    nodes: Box<[Node]>,
    ctx: Ctx,
    /// The audio output nodes.
    out_nodes: Box<[usize]>,
    /// The output of the last block: left and right.
    output: Box<[[f32; BLOCK]; 2]>,
    /// The structure key of the program.
    key: u64,
    free_running: bool,
    /// The age of the next note.
    next_age: u64,
    quiet_frames: usize,
    /// The probes of the panel displays, or `None`.
    probes: Option<Arc<Probes>>,
    /// The module output of each probe slot.
    taps: [Option<EngineTap>; MAX_PROBES],
}

/// A module output that the engine writes into a probe slot.
#[derive(Debug, Clone, Copy)]
struct EngineTap {
    node: usize,
    port: usize,
    every: usize,
    /// The frames to the next point.
    phase: usize,
}

/// Give the structure key of an engine: the key of the program, and the
/// samples if a granular module plays them (a new sample needs a new engine).
fn engine_key(program: &Program, samples: &Samples) -> u64 {
    if !program.nodes.iter().any(|n| n.kind == ModuleKind::Grain) {
        return program.key;
    }
    samples
        .iter()
        .flatten()
        .fold(program.key, |key, sample| {
            (key ^ Arc::as_ptr(sample) as u64).wrapping_mul(0x0100_0000_01b3)
        })
        .max(1)
}

impl Engine {
    /// Make the engine of `program` at `rate` Hz with the samples of the
    /// instrument. Call this on the UI thread.
    pub fn new(program: &Program, rate: f32, samples: &Samples) -> Self {
        let voices = program.voices.clamp(1, usize::from(MAX_VOICES));
        let nodes: Box<[Node]> = program
            .nodes
            .iter()
            .map(|spec| Node::new(spec, voices, rate, samples))
            .collect();
        Self {
            out_nodes: nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.kind == ModuleKind::AudioOut)
                .map(|(i, _)| i)
                .collect(),
            nodes,
            ctx: Ctx {
                voices: vec![VoiceInfo::default(); voices].into_boxed_slice(),
                midi: MidiState::default(),
                knobs: [0.0; KNOBS],
                transport: TransportInfo::default(),
                input: Box::new([[0.0; BLOCK]; 2]),
            },
            output: Box::new([[0.0; BLOCK]; 2]),
            key: engine_key(program, samples),
            free_running: program.free_running,
            next_age: 0,
            quiet_frames: (QUIET_SECONDS * rate) as usize,
            probes: None,
            taps: [None; MAX_PROBES],
        }
    }

    /// Write the module outputs `sources` (in the order of the probe slots)
    /// of `program`, the program of this engine, into `probes` after each
    /// block. A source that is not a node (a sub-patch module) stays empty.
    pub fn set_probes(&mut self, program: &Program, probes: Arc<Probes>, sources: &[Source]) {
        for (slot, source) in self.taps.iter_mut().zip(sources) {
            let port = usize::from(source.output);
            *slot = program
                .nodes
                .iter()
                .position(|n| n.path == source.module)
                .filter(|node| port < self.nodes[*node].outputs)
                .map(|node| EngineTap {
                    node,
                    port,
                    every: match program.nodes[node].out_rates.get(port) {
                        Some(Rate::Audio) => AUDIO_EVERY,
                        _ => CONTROL_EVERY,
                    },
                    phase: 0,
                });
        }
        self.probes = Some(probes);
    }

    /// Write the outputs of the taps into the probes. A per-voice output
    /// shows the newest voice that sounds.
    fn write_probes(&mut self, frames: usize) {
        let Some(probes) = &self.probes else {
            return;
        };
        let newest = (0..self.ctx.voices.len())
            .filter(|v| self.ctx.voices[*v].active)
            .max_by_key(|v| self.ctx.voices[*v].age)
            .unwrap_or(0);
        for (slot, tap) in self.taps.iter_mut().enumerate() {
            let Some(tap) = tap else { continue };
            let node = &self.nodes[tap.node];
            let signal = node.out(newest, tap.port);
            let signal = &signal[..frames.min(signal.len())];
            probes.write(slot, signal, tap.every, &mut tap.phase);
        }
    }

    /// The structure key of the program (see [`Program::key`]).
    pub fn key(&self) -> u64 {
        self.key
    }

    /// Tell if a module makes sound or events without a note.
    pub fn free_running(&self) -> bool {
        self.free_running
    }

    /// Take the parameter values and the probe taps of `other`, an engine
    /// of the same structure. Does not allocate: the probes change places,
    /// so the UI thread frees the old ones with `other`.
    pub fn take_values(&mut self, other: &mut Engine) {
        for (node, new) in self.nodes.iter_mut().zip(other.nodes.iter()) {
            if node.params.len() == new.params.len() {
                node.params.copy_from_slice(&new.params);
            }
        }
        self.taps = other.taps;
        std::mem::swap(&mut self.probes, &mut other.probes);
    }

    /// Take the held notes, the controllers and the knobs of `other`, an
    /// engine of another structure: its notes start again here. Does not allocate.
    pub fn take_notes(&mut self, other: &Engine) {
        self.ctx.midi = other.ctx.midi;
        self.ctx.knobs = other.ctx.knobs;
        self.ctx.transport = other.ctx.transport;
        let held = other.ctx.voices.iter().filter(|v| v.held);
        for (voice, old) in self.ctx.voices.iter_mut().zip(held) {
            *voice = VoiceInfo {
                trigger: true,
                active: true,
                quiet: 0,
                ..*old
            };
        }
        self.next_age = other.next_age;
    }

    /// Set the value of knob `index` (from 0 to 1).
    pub fn set_knob(&mut self, index: usize, value: f32) {
        if let Some(knob) = self.ctx.knobs.get_mut(index) {
            *knob = value.clamp(0.0, 1.0);
        }
    }

    /// Set the transport at the first frame of the next block.
    pub fn set_transport(&mut self, transport: &TransportInfo) {
        self.ctx.transport = *transport;
    }

    /// The audio input buffers of the next block: left and right.
    pub fn input_mut(&mut self) -> &mut [[f32; BLOCK]; 2] {
        &mut self.ctx.input
    }

    /// The output of the last block: left and right, [`BLOCK`] frames.
    pub fn output(&self) -> &[[f32; BLOCK]; 2] {
        &self.output
    }

    /// The number of voices that sound.
    pub fn active_voices(&self) -> usize {
        self.ctx.voices.iter().filter(|v| v.active).count()
    }

    /// Start a note. `velocity` is from 1 to 127.
    pub fn note_on(&mut self, pitch: u8, velocity: u8) {
        let voices = &mut self.ctx.voices;
        // The same note again, a free voice, the oldest released voice, the oldest voice.
        let index = voices
            .iter()
            .position(|v| v.active && v.note == pitch)
            .or_else(|| voices.iter().position(|v| !v.active))
            .or_else(|| {
                (0..voices.len())
                    .filter(|i| !voices[*i].held)
                    .min_by_key(|i| voices[*i].age)
            })
            .or_else(|| (0..voices.len()).min_by_key(|i| voices[*i].age))
            .unwrap_or(0);
        self.next_age += 1;
        voices[index] = VoiceInfo {
            note: pitch,
            held: true,
            active: true,
            trigger: true,
            velocity: f32::from(velocity.min(127)) / 127.0,
            age: self.next_age,
            ..VoiceInfo::default()
        };
    }

    /// End a note. With the sustain pedal down, the note waits for the pedal.
    pub fn note_off(&mut self, pitch: u8) {
        let sustain = self.ctx.midi.sustain;
        for voice in self.ctx.voices.iter_mut() {
            if voice.held && voice.note == pitch && !voice.sustained {
                if sustain {
                    voice.sustained = true;
                } else {
                    voice.held = false;
                }
            }
        }
    }

    /// End all notes.
    pub fn release_all(&mut self) {
        for voice in self.ctx.voices.iter_mut() {
            voice.held = false;
            voice.sustained = false;
        }
    }

    /// Change a controller value (see [`ControlKind`] for the ranges).
    pub fn control(&mut self, kind: ControlKind, value: u16) {
        let normal = kind.normalized(value);
        let midi = &mut self.ctx.midi;
        match kind {
            ControlKind::PitchBend => midi.bend = normal * 2.0 - 1.0,
            ControlKind::ChannelPressure => midi.pressure = normal,
            ControlKind::Cc(number) => {
                midi.cc[usize::from(number & 0x7f)] = normal;
                if number == CC_MODULATION {
                    midi.modulation = normal;
                }
                if number == CC_SUSTAIN {
                    let down = value >= 64;
                    if midi.sustain && !down {
                        for voice in self.ctx.voices.iter_mut().filter(|v| v.sustained) {
                            voice.sustained = false;
                            voice.held = false;
                        }
                    }
                    self.ctx.midi.sustain = down;
                }
            }
            ControlKind::PolyPressure(pitch) => self.each_note(pitch, |v| v.pressure = normal),
            ControlKind::NoteSlide(pitch) => self.each_note(pitch, |v| v.slide = normal),
            ControlKind::NoteBend(pitch) => {
                self.each_note(pitch, |v| v.bend = (normal * 2.0 - 1.0) * MPE_BEND_RANGE);
            }
        }
    }

    /// Change each voice that plays note `pitch`.
    fn each_note(&mut self, pitch: u8, change: impl Fn(&mut VoiceInfo)) {
        for voice in self.ctx.voices.iter_mut() {
            if voice.active && voice.note == pitch {
                change(voice);
            }
        }
    }

    /// Process `frames` frames (at most [`BLOCK`]). The input of an effect
    /// must be in [`Self::input_mut`]. The result is in [`Self::output`].
    pub fn process(&mut self, frames: usize) {
        let frames = frames.min(BLOCK);
        let mut active = [0_u8; MAX_VOICES as usize];
        let mut count = 0;
        for (index, voice) in self.ctx.voices.iter().enumerate() {
            if voice.active {
                active[count] = index as u8;
                count += 1;
            }
        }
        let active = &active[..count];
        let mut peaks = [0.0_f32; MAX_VOICES as usize];
        for index in 0..self.nodes.len() {
            let (before, rest) = self.nodes.split_at_mut(index);
            let Some((node, after)) = rest.split_first_mut() else {
                break;
            };
            let others = Others {
                before,
                after,
                index,
            };
            run_node(node, &others, &self.ctx, active, frames, &mut peaks);
        }
        self.mix_output(frames);
        self.write_probes(frames);
        self.end_block(frames, &peaks);
        let transport = &mut self.ctx.transport;
        if transport.playing {
            transport.beats += transport.beats_per_frame * frames as f64;
        }
    }

    /// Add the audio output nodes into the output.
    fn mix_output(&mut self, frames: usize) {
        let [left, right] = &mut *self.output;
        left[..frames].fill(0.0);
        right[..frames].fill(0.0);
        for &index in self.out_nodes.iter() {
            let node = &self.nodes[index];
            for (out, x) in left[..frames].iter_mut().zip(node.out(0, 0)) {
                *out += x;
            }
            for (out, x) in right[..frames].iter_mut().zip(node.out(0, 1)) {
                *out += x;
            }
        }
    }

    /// Clear the note starts and stop the voices that are quiet.
    fn end_block(&mut self, frames: usize, peaks: &[f32]) {
        for (index, voice) in self.ctx.voices.iter_mut().enumerate() {
            voice.trigger = false;
            if !voice.active || voice.held {
                continue;
            }
            if peaks[index] < QUIET_LEVEL {
                voice.quiet += frames;
            } else {
                voice.quiet = 0;
            }
            if voice.quiet >= self.quiet_frames {
                voice.active = false;
                for node in self.nodes.iter_mut().filter(|n| n.poly) {
                    let size = node.outputs * BLOCK;
                    if let Some(outs) = node.outs.get_mut(index * size..(index + 1) * size) {
                        outs.fill(0.0);
                    }
                }
            }
        }
    }
}

/// Run one node for its voices.
fn run_node(
    node: &mut Node,
    others: &Others<'_>,
    ctx: &Ctx,
    active: &[u8],
    frames: usize,
    peaks: &mut [f32; MAX_VOICES as usize],
) {
    let voices: &[u8] = if node.poly { active } else { &[0] };
    let Node {
        inputs,
        scratch,
        outs,
        outputs,
        audio,
        params,
        dsp,
        vm,
        control,
        ..
    } = node;
    let len = if *control { 1 } else { frames };
    let size = *outputs * BLOCK;
    for &voice in voices {
        let voice = usize::from(voice);
        gather(
            inputs,
            scratch,
            &outs[..],
            size,
            others,
            ctx,
            active,
            voice,
            frames,
            peaks,
        );
        let mut refs: [&[f32]; MAX_INPUTS] = [&[]; MAX_INPUTS];
        for (port, input) in inputs.iter().enumerate().take(MAX_INPUTS) {
            let own = &scratch[port * BLOCK..port * BLOCK + frames];
            refs[port] = if input.direct {
                let source = input.spec.sources[0];
                others
                    .get(source.node)
                    .map_or(own, |n| &n.out(voice, source.port)[..frames])
            } else {
                own
            };
        }
        let instance = if dsp.len() > 1 { voice } else { 0 };
        let start = if dsp.len() > 1 { voice * size } else { 0 };
        let Some(out) = outs.get_mut(start..start + size) else {
            continue;
        };
        let Some(module) = dsp.get_mut(instance) else {
            continue;
        };
        let mut io = Io {
            ins: &refs[..inputs.len().min(MAX_INPUTS)],
            outs: out,
            frames,
            len,
            params,
            ctx,
            voice,
            audio,
            vm: vm.as_mut(),
        };
        module.process(&mut io);
        if *control {
            for port in out.chunks_mut(BLOCK) {
                let value = port[0];
                port[1..frames].fill(value);
            }
        }
    }
}

/// Put the inputs of `voice` that do not read in place into the scratch:
/// the sum of more cables, the sum of the voices of a per-voice source, or
/// the output of the node itself (a loop on one module).
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of a node that the borrow rules keep apart"
)]
fn gather(
    inputs: &[Input],
    scratch: &mut [f32],
    own_outs: &[f32],
    size: usize,
    others: &Others<'_>,
    ctx: &Ctx,
    active: &[u8],
    voice: usize,
    frames: usize,
    peaks: &mut [f32; MAX_VOICES as usize],
) {
    for (port, input) in inputs.iter().enumerate() {
        let sources = &input.spec.sources;
        let self_read = sources.iter().any(|s| others.get(s.node).is_none());
        if sources.is_empty() || (input.direct && !self_read) {
            continue;
        }
        let buffer = &mut scratch[port * BLOCK..port * BLOCK + frames];
        buffer.fill(0.0);
        for source in sources {
            let Some(node) = others.get(source.node) else {
                // The node reads its own output of the block before.
                let start = if own_outs.len() > size {
                    voice * size
                } else {
                    0
                } + source.port * BLOCK;
                if let Some(own) = own_outs.get(start..start + frames) {
                    add(buffer, own);
                }
                continue;
            };
            if !source.sum_voices {
                add(buffer, &node.out(voice, source.port)[..frames]);
                continue;
            }
            for &v in active {
                let v = usize::from(v);
                let signal = &node.out(v, source.port)[..frames];
                add(buffer, signal);
                // Only sound keeps a released voice: not its pitch or gate.
                if !node.control && !ctx.voices[v].held {
                    let peak = signal.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
                    peaks[v] = peaks[v].max(peak);
                }
            }
        }
    }
}

/// Add `signal` into `buffer`.
#[inline]
fn add(buffer: &mut [f32], signal: &[f32]) {
    for (out, x) in buffer.iter_mut().zip(signal) {
        *out += x;
    }
}

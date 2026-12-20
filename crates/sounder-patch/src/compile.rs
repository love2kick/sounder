//! The compiler: from a patch to a flat schedule. It runs on the UI thread.
//!
//! The steps:
//!
//! 1. Flatten the sub-patches. A sub-patch input or output is a pass-through
//!    that goes away: the cables go straight from the source to the targets.
//! 2. Check the cables and the kinds (an effect has no voices, a patch has an
//!    audio output).
//! 3. Find the voices: a module that a per-voice signal reaches runs for each
//!    voice, the others once for all (see [`crate::library::VoiceMode`]).
//! 4. Find the rates: an output of the rate "same" is audio if an audio
//!    signal comes in. An audio signal into a control input is an error.
//! 5. Put the modules in order (topological order). A loop of cables gets
//!    one block of delay at the cable that closes it.
//!
//! The result is a [`Program`]: a list of nodes in run order, each with the
//! places of its input signals. The runtime makes the buffers from it once.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::core::CoreProgram;
use crate::library::{ModuleKind, OutRate, Rate, VoiceMode};
use crate::model::{Graph, Module, Patch, PatchKind, Voicing};

/// The errors of a compile, one line for each.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", .lines.join("\n"))]
pub struct CompileError {
    /// The errors for people, in the order of the modules.
    pub lines: Vec<String>,
}

/// One signal into an input: an output of an earlier (or, with a delay, a later) node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Source {
    /// The index of the node in [`Program::nodes`].
    pub node: usize,
    /// The output port of the node.
    pub port: usize,
    /// Tells if the signals of all voices add up: a per-voice source into a
    /// node that runs once for all.
    pub sum_voices: bool,
    /// Tells if the signal comes from the block before (a loop of cables).
    pub delayed: bool,
}

/// One input of a node.
#[derive(Debug, Clone, PartialEq)]
pub struct InputSpec {
    /// The signals that add up. Empty: [`Self::default`].
    pub sources: Vec<Source>,
    /// The value without a cable.
    pub default: f32,
    /// Tells if a source has the audio rate.
    pub audio: bool,
}

/// One node of a program: a module of the flat graph.
#[derive(Debug, Clone)]
pub struct NodeSpec {
    /// The module path in the patch, for example `5/2`.
    pub path: String,
    /// The kind.
    pub kind: ModuleKind,
    /// The parameter values.
    pub params: Vec<f32>,
    /// The bytecode of a Core module.
    pub core: Option<Arc<CoreProgram>>,
    /// Tells if the node runs once for each voice.
    pub poly: bool,
    /// The rate of each output.
    pub out_rates: Vec<Rate>,
    /// The inputs.
    pub inputs: Vec<InputSpec>,
}

impl NodeSpec {
    /// Tell if all outputs have the control rate: then the node makes one
    /// value for each block.
    pub fn control(&self) -> bool {
        !self.out_rates.is_empty() && self.out_rates.iter().all(|r| *r == Rate::Control)
    }
}

/// A compiled patch: the nodes in run order.
#[derive(Debug, Clone)]
pub struct Program {
    /// What the patch is.
    pub kind: PatchKind,
    /// The number of voices: 1 for an effect.
    pub voices: usize,
    /// The nodes in run order.
    pub nodes: Vec<NodeSpec>,
    /// A key of the structure: the nodes, the cables, the voices, the rates,
    /// the code and the structural parameters, without the other parameter
    /// values. Two programs with the same key differ only in values.
    pub key: u64,
    /// The number of cables with one block of delay (loops).
    pub delayed: usize,
    /// Tells if a node makes sound or events without a note (a clock, an LFO).
    pub free_running: bool,
}

impl Program {
    /// A program without nodes: silence.
    pub fn silent(kind: PatchKind) -> Self {
        Self {
            kind,
            voices: 1,
            nodes: Vec::new(),
            key: 0,
            delayed: 0,
            free_running: false,
        }
    }
}

/// A module of the flat graph before the order.
struct FlatNode {
    path: String,
    kind: ModuleKind,
    params: Vec<f32>,
    voicing: Voicing,
    core: Option<Arc<CoreProgram>>,
    /// A sub-patch input or output: it passes its input.
    through: bool,
    /// The sources of each input: (flat node, output port).
    inputs: Vec<Vec<(usize, usize)>>,
    defaults: Vec<f32>,
    in_rates: Vec<Rate>,
    out_rates: Vec<OutRate>,
}

/// The pass-through nodes of a sub-patch module, by port.
#[derive(Default)]
struct SubPorts {
    inputs: Vec<Vec<usize>>,
    outputs: Vec<Option<usize>>,
}

/// The flat graph and the errors on the way.
#[derive(Default)]
struct Flat {
    nodes: Vec<FlatNode>,
    errors: Vec<String>,
}

impl Flat {
    /// Add the modules and cables of `graph` with the path prefix `prefix`.
    /// Give the pass-through nodes of the sub-patch ports of this graph.
    fn add_graph(&mut self, graph: &Graph, prefix: &str) -> SubPorts {
        let mut places: HashMap<u32, usize> = HashMap::new();
        let mut subs: HashMap<u32, SubPorts> = HashMap::new();
        let mut ports = SubPorts::default();
        for module in &graph.modules {
            let path = format!("{prefix}{}", module.id);
            if module.kind == ModuleKind::SubPatch {
                let inner = module.sub.as_deref().cloned().unwrap_or_default();
                subs.insert(module.id.0, self.add_graph(&inner, &format!("{path}/")));
                continue;
            }
            let index = self.nodes.len();
            match self.flat_node(module, path) {
                Some(node) => self.nodes.push(node),
                None => continue,
            }
            places.insert(module.id.0, index);
            match module.kind {
                ModuleKind::SubIn => {
                    let port = module.sub_port();
                    if ports.inputs.len() <= port {
                        ports.inputs.resize(port + 1, Vec::new());
                    }
                    ports.inputs[port].push(index);
                }
                ModuleKind::SubOut => {
                    let port = module.sub_port();
                    if ports.outputs.len() <= port {
                        ports.outputs.resize(port + 1, None);
                    }
                    if ports.outputs[port].is_some() {
                        self.errors.push(format!(
                            "Module {prefix}{}: a sub-patch has one output module for each port.",
                            module.id
                        ));
                    }
                    ports.outputs[port] = Some(index);
                }
                _ => {}
            }
        }
        for cable in &graph.cables {
            let name = |id: u32| format!("{prefix}{id}");
            let source = if let Some(sub) = subs.get(&cable.from.0) {
                match sub
                    .outputs
                    .get(usize::from(cable.output))
                    .copied()
                    .flatten()
                {
                    Some(node) => (node, 0),
                    None => {
                        self.errors.push(format!(
                            "Module {}: the sub-patch has no output {}.",
                            name(cable.from.0),
                            cable.output + 1
                        ));
                        continue;
                    }
                }
            } else if let Some(&node) = places.get(&cable.from.0) {
                if usize::from(cable.output) >= self.nodes[node].out_rates.len() {
                    self.errors.push(format!(
                        "Module {} has no output {}.",
                        name(cable.from.0),
                        cable.output + 1
                    ));
                    continue;
                }
                (node, usize::from(cable.output))
            } else {
                self.errors.push(format!(
                    "A cable comes from module {}, which does not exist or has errors.",
                    name(cable.from.0)
                ));
                continue;
            };
            let targets: Vec<(usize, usize)> = if let Some(sub) = subs.get(&cable.to.0) {
                let inputs = sub.inputs.get(usize::from(cable.input));
                inputs.map_or_else(Vec::new, |nodes| nodes.iter().map(|n| (*n, 0)).collect())
            } else if let Some(&node) = places.get(&cable.to.0) {
                if usize::from(cable.input) >= self.nodes[node].inputs.len() {
                    self.errors.push(format!(
                        "Module {} has no input {}.",
                        name(cable.to.0),
                        cable.input + 1
                    ));
                    continue;
                }
                vec![(node, usize::from(cable.input))]
            } else {
                self.errors.push(format!(
                    "A cable goes to module {}, which does not exist or has errors.",
                    name(cable.to.0)
                ));
                continue;
            };
            for (node, input) in targets {
                self.nodes[node].inputs[input].push(source);
            }
        }
        ports
    }

    /// Make the flat node of a module that is not a sub-patch. A Core module
    /// with bad code gives an error and no node.
    fn flat_node(&mut self, module: &Module, path: String) -> Option<FlatNode> {
        let core = match module.core() {
            Ok(program) => program.map(Arc::new),
            Err(error) => {
                self.errors
                    .push(format!("Module {path} ({}): {error}", module.title()));
                return None;
            }
        };
        let through = matches!(module.kind, ModuleKind::SubIn | ModuleKind::SubOut);
        let inputs = if through {
            vec![crate::model::InputInfo {
                name: "In".into(),
                rate: Rate::Audio,
                default: 0.0,
            }]
        } else {
            module.inputs()
        };
        let out_rates = if through {
            vec![OutRate::Same]
        } else {
            module.outputs().iter().map(|o| o.rate).collect()
        };
        let specs = module.param_specs();
        let params = specs
            .iter()
            .enumerate()
            .map(|(i, spec)| spec.clamp(module.params.get(i).copied().unwrap_or(spec.default)))
            .collect();
        Some(FlatNode {
            path,
            kind: module.kind,
            params,
            voicing: module.voicing,
            core,
            through,
            inputs: vec![Vec::new(); inputs.len()],
            defaults: inputs.iter().map(|i| i.default).collect(),
            in_rates: inputs.iter().map(|i| i.rate).collect(),
            out_rates,
        })
    }

    /// Replace each source that is a pass-through by the sources of the
    /// pass-through, then remove the pass-through nodes.
    fn remove_throughs(&mut self) {
        let throughs: Vec<Option<Vec<(usize, usize)>>> = self
            .nodes
            .iter()
            .map(|n| n.through.then(|| n.inputs[0].clone()))
            .collect();
        let mut loops = false;
        for node in self.nodes.iter_mut().filter(|n| !n.through) {
            for input in &mut node.inputs {
                let mut resolved = Vec::new();
                for source in input.drain(..) {
                    loops |= !resolve(source, &throughs, 0, &mut resolved);
                }
                *input = resolved;
            }
        }
        if loops {
            self.errors
                .push("Sub-patch ports form a loop without a module.".into());
        }
        let mut new_index = vec![usize::MAX; self.nodes.len()];
        let mut next = 0;
        for (index, node) in self.nodes.iter().enumerate() {
            if !node.through {
                new_index[index] = next;
                next += 1;
            }
        }
        self.nodes.retain(|n| !n.through);
        for node in &mut self.nodes {
            for input in &mut node.inputs {
                for source in input.iter_mut() {
                    source.0 = new_index[source.0];
                }
            }
        }
    }
}

/// The deepest chain of pass-throughs (sub-patches in sub-patches).
const MAX_DEPTH: usize = 64;

/// Add the real sources of `source` to `out`. Give `false` for a loop of pass-throughs.
fn resolve(
    source: (usize, usize),
    throughs: &[Option<Vec<(usize, usize)>>],
    depth: usize,
    out: &mut Vec<(usize, usize)>,
) -> bool {
    match &throughs[source.0] {
        None => {
            out.push(source);
            true
        }
        Some(_) if depth >= MAX_DEPTH => false,
        Some(inner) => inner.iter().all(|s| resolve(*s, throughs, depth + 1, out)),
    }
}

/// Compile a patch into a program.
///
/// # Errors
///
/// Gives all errors that it finds: bad code, cables to ports that do not
/// exist, an audio signal into a control input, per-voice modules in an
/// effect, a patch without an audio output.
pub fn compile(patch: &Patch) -> Result<Program, CompileError> {
    let mut flat = Flat::default();
    flat.add_graph(&patch.graph, "");
    flat.remove_throughs();
    check_kinds(patch.kind, &flat.nodes, &mut flat.errors);
    let poly = find_voices(patch.kind, &flat.nodes, &mut flat.errors);
    let rates = find_rates(&flat.nodes);
    check_rates(&flat.nodes, &rates, &mut flat.errors);
    if !flat.errors.is_empty() {
        return Err(CompileError { lines: flat.errors });
    }
    let order = run_order(&flat.nodes);
    let mut place = vec![0; order.len()];
    for (position, node) in order.iter().enumerate() {
        place[*node] = position;
    }
    let mut delayed = 0;
    let nodes: Vec<NodeSpec> = order
        .iter()
        .enumerate()
        .map(|(position, &index)| {
            let node = &flat.nodes[index];
            let inputs = node
                .inputs
                .iter()
                .zip(&node.defaults)
                .map(|(sources, default)| {
                    let sources: Vec<Source> = sources
                        .iter()
                        .map(|&(from, port)| Source {
                            node: place[from],
                            port,
                            sum_voices: poly[from] && !poly[index],
                            delayed: place[from] >= position,
                        })
                        .collect();
                    delayed += sources.iter().filter(|s| s.delayed).count();
                    InputSpec {
                        audio: sources
                            .iter()
                            .any(|s| rates[order[s.node]].get(s.port) == Some(&Rate::Audio)),
                        sources,
                        default: *default,
                    }
                })
                .collect();
            NodeSpec {
                path: node.path.clone(),
                kind: node.kind,
                params: node.params.clone(),
                core: node.core.clone(),
                poly: poly[index],
                out_rates: rates[index].clone(),
                inputs,
            }
        })
        .collect();
    let voices = match patch.kind {
        PatchKind::Instrument => usize::from(patch.voices.clamp(1, crate::model::MAX_VOICES)),
        PatchKind::Effect => 1,
    };
    Ok(Program {
        kind: patch.kind,
        voices,
        free_running: nodes.iter().any(|n| n.kind.runs_free()),
        key: structure_key(patch.kind, voices, &nodes),
        delayed,
        nodes,
    })
}

/// Check the kinds against the patch kind.
fn check_kinds(kind: PatchKind, nodes: &[FlatNode], errors: &mut Vec<String>) {
    if !nodes.iter().any(|n| n.kind == ModuleKind::AudioOut) {
        errors.push("The patch has no audio output module (`out`).".into());
    }
    if kind == PatchKind::Effect {
        for node in nodes
            .iter()
            .filter(|n| n.kind.voice_mode() == VoiceMode::Poly)
        {
            errors.push(format!(
                "Module {} ({}): an effect patch has no voices.",
                node.path,
                node.kind.name()
            ));
        }
    }
}

/// Find the nodes that run once for each voice.
fn find_voices(kind: PatchKind, nodes: &[FlatNode], errors: &mut Vec<String>) -> Vec<bool> {
    let mut poly: Vec<bool> = nodes
        .iter()
        .map(|n| match (n.kind.voice_mode(), n.voicing) {
            (VoiceMode::Mono, Voicing::Poly) => {
                errors.push(format!(
                    "Module {} ({}) runs once for all voices.",
                    n.path,
                    n.kind.name()
                ));
                false
            }
            (VoiceMode::Poly, Voicing::Mono) => {
                errors.push(format!(
                    "Module {} ({}) runs for each voice.",
                    n.path,
                    n.kind.name()
                ));
                true
            }
            (VoiceMode::Poly, _) | (VoiceMode::Auto, Voicing::Poly) => true,
            _ => false,
        })
        .collect();
    if kind == PatchKind::Effect {
        return vec![false; nodes.len()];
    }
    // A loop can carry a voice signal around: repeat until nothing changes.
    let mut changed = true;
    while changed {
        changed = false;
        for (index, node) in nodes.iter().enumerate() {
            if poly[index]
                || node.kind.voice_mode() != VoiceMode::Auto
                || node.voicing != Voicing::Auto
            {
                continue;
            }
            if node.inputs.iter().flatten().any(|(from, _)| poly[*from]) {
                poly[index] = true;
                changed = true;
            }
        }
    }
    poly
}

/// Find the rate of each output of each node.
fn find_rates(nodes: &[FlatNode]) -> Vec<Vec<Rate>> {
    let mut rates: Vec<Vec<Rate>> = nodes
        .iter()
        .map(|n| {
            n.out_rates
                .iter()
                .map(|r| match r {
                    OutRate::Audio => Rate::Audio,
                    OutRate::Control | OutRate::Same => Rate::Control,
                })
                .collect()
        })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (index, node) in nodes.iter().enumerate() {
            let audio_in = node
                .inputs
                .iter()
                .flatten()
                .any(|(from, port)| rates[*from].get(*port) == Some(&Rate::Audio));
            if !audio_in {
                continue;
            }
            for (port, rate) in node.out_rates.iter().enumerate() {
                if *rate == OutRate::Same && rates[index][port] == Rate::Control {
                    rates[index][port] = Rate::Audio;
                    changed = true;
                }
            }
        }
    }
    rates
}

/// Check that no audio signal goes into a control input.
fn check_rates(nodes: &[FlatNode], rates: &[Vec<Rate>], errors: &mut Vec<String>) {
    for node in nodes {
        for (input, sources) in node.inputs.iter().enumerate() {
            if node.in_rates[input] != Rate::Control {
                continue;
            }
            for (from, port) in sources {
                if rates[*from].get(*port) == Some(&Rate::Audio) {
                    errors.push(format!(
                        "Module {} ({}): the audio output {} of module {} goes into the control \
                         input {}. Put a `tocontrol` module between them.",
                        node.path,
                        node.kind.name(),
                        port + 1,
                        nodes[*from].path,
                        input + 1
                    ));
                }
            }
        }
    }
}

/// Give the run order: each node after its sources. A loop is cut at the
/// first node (in patch order) that waits: its inputs from later nodes read
/// the block before.
fn run_order(nodes: &[FlatNode]) -> Vec<usize> {
    let count = nodes.len();
    let mut targets: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut waiting = vec![0_usize; count];
    for (index, node) in nodes.iter().enumerate() {
        for (from, _) in node.inputs.iter().flatten() {
            if *from != index {
                targets[*from].push(index);
                waiting[index] += 1;
            }
        }
    }
    let mut ready: BinaryHeap<Reverse<usize>> = (0..count)
        .filter(|i| waiting[*i] == 0)
        .map(Reverse)
        .collect();
    let mut done = vec![false; count];
    let mut order = Vec::with_capacity(count);
    let mut next_cut = 0;
    while order.len() < count {
        let index = match ready.pop() {
            Some(Reverse(index)) if !done[index] => index,
            Some(_) => continue,
            None => {
                // A loop: the first node that is not done starts it.
                while done[next_cut] {
                    next_cut += 1;
                }
                next_cut
            }
        };
        done[index] = true;
        order.push(index);
        for &target in &targets[index] {
            waiting[target] = waiting[target].saturating_sub(1);
            if waiting[target] == 0 && !done[target] {
                ready.push(Reverse(target));
            }
        }
    }
    order
}

/// Give the structure key of a program (see [`Program::key`]).
fn structure_key(kind: PatchKind, voices: usize, nodes: &[NodeSpec]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    kind.hash(&mut hasher);
    voices.hash(&mut hasher);
    for node in nodes {
        node.kind.hash(&mut hasher);
        node.poly.hash(&mut hasher);
        node.out_rates.hash(&mut hasher);
        node.params.len().hash(&mut hasher);
        for &index in node.kind.structural_params() {
            node.params
                .get(index)
                .map(|v| v.to_bits())
                .hash(&mut hasher);
        }
        if let Some(core) = &node.core {
            core.inputs().hash(&mut hasher);
            core.outputs().hash(&mut hasher);
            format!("{core:?}").hash(&mut hasher);
        }
        for input in &node.inputs {
            input.sources.hash(&mut hasher);
            input.audio.hash(&mut hasher);
        }
    }
    hasher.finish().max(1)
}

#[cfg(test)]
pub(crate) mod tests;

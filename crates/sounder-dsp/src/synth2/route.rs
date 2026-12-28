//! The voice route of Synth v2 (phase 106): the compile of a [`RoutePatch`]
//! into a flat schedule, the run of the schedule in a voice, and the swap of
//! a new route into a running synth.
//!
//! The compile runs in the window thread (the graph build of
//! [`super::Synth2::with_route`]). It orders the filters and the inserts so
//! that each node comes after the nodes it reads. A link that closes a loop
//! reads the output of the frame before (one frame of delay) through a soft
//! clip. A link into an oscillator modulates its phase with the output of
//! the frame before. Nodes that reach neither the output nor an oscillator
//! do not run. The result is a [`Schedule`]: fixed arrays, no heap.
//!
//! A [`RouteData`] holds a schedule with the state of each voice (the node
//! outputs, the inserts, their delay lines). The synth keeps two of them in a
//! [`VoiceRoute`]. A graph swap moves the new data in without an allocation
//! (see [`VoiceRoute::take_from`]). A new topology fades the voices out in 5
//! ms, swaps, and fades them in: no click. New levels or a new drawn
//! response go into the running data, and the levels glide.
//!
//! An empty patch is the fixed flow of the older synth: the voices take
//! their older code, so old projects keep their sound sample by sample.

use std::hash::{Hash, Hasher};

use sounder_core::route::{FILTERS, INSERTS, MAX_LINKS, NODES, Node, OSCILLATORS, RoutePatch};

use super::filters::{FilterChannel, More};
use super::insert::{self, InsertSide};
use super::voice::{VoiceControl, VoiceMore};
use crate::approx;
use crate::filter::{DRAWN_BANDS, drawn_gains};

/// The number of nodes that a schedule can run: the filters, the inserts and the output.
const STEPS: usize = FILTERS + INSERTS + 1;

/// The fade time of the voices around a swap to a new topology, in seconds.
const FADE_SECONDS: f32 = 0.005;

/// The glide time of a link level, in seconds.
const GLIDE_SECONDS: f32 = 0.005;

/// What a link does with the balance of the filters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Balance {
    /// The level stays.
    #[default]
    None,
    /// The level times 1 - balance: filter 1 next to filter 2 into the same node.
    First,
    /// The level times the balance.
    Second,
}

/// A link of a schedule.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Step {
    /// The index of the node that runs.
    node: u8,
    /// The range of its links in [`Schedule::links`].
    start: u8,
    end: u8,
}

/// A compiled link.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct CompiledLink {
    /// The index of the node that gives the signal.
    from: u8,
    /// The index of the node that gets the signal.
    to: u8,
    level: f32,
    balance: Balance,
    /// Tells if the link closes a loop: it reads the frame before through a soft clip.
    feedback: bool,
}

/// The flat schedule of a voice route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Schedule {
    /// Tells if the voices run the schedule. `false`: the fixed flow.
    graph: bool,
    steps: [Step; STEPS],
    step_count: u8,
    /// The links into the steps (in step order), then the links into the oscillators.
    links: [CompiledLink; MAX_LINKS],
    link_count: u8,
    /// The range of the links into each oscillator in `links`.
    phase: [(u8, u8); OSCILLATORS],
    /// Tells if each insert runs.
    inserts: [bool; INSERTS],
    /// The key of the nodes and the links without the levels.
    topology: u64,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            graph: false,
            steps: [Step::default(); STEPS],
            step_count: 0,
            links: [CompiledLink::default(); MAX_LINKS],
            link_count: 0,
            phase: [(0, 0); OSCILLATORS],
            inserts: [false; INSERTS],
            topology: 0,
        }
    }
}

impl Schedule {
    /// Compile the links of `patch` (see the module documentation). A patch
    /// without links gives the fixed flow.
    pub fn compile(patch: &RoutePatch) -> Self {
        let patch = patch.clone().normalized();
        let mut schedule = Self::default();
        if patch.links.is_empty() {
            return schedule;
        }
        schedule.graph = true;
        let live = live_nodes(&patch);
        let order = order(&patch, &live);
        let position = |node: Node| order.iter().position(|n| *n == node);
        let mut links = Vec::with_capacity(MAX_LINKS);
        for (step, node) in order.iter().enumerate() {
            let start = links.len();
            let into = patch
                .links
                .iter()
                .filter(|l| l.to == *node && live[l.from.index()]);
            for link in into {
                let feedback = position(link.from).is_some_and(|from| from >= step);
                links.push(CompiledLink {
                    from: link.from.index() as u8,
                    to: node.index() as u8,
                    level: link.level,
                    balance: balance(&patch, link.from, link.to),
                    feedback,
                });
            }
            schedule.steps[step] = Step {
                node: node.index() as u8,
                start: start as u8,
                end: links.len() as u8,
            };
            if let Node::Insert(n) = node {
                schedule.inserts[usize::from(*n)] = true;
            }
        }
        schedule.step_count = order.len() as u8;
        for (osc, phase) in schedule.phase.iter_mut().enumerate() {
            let start = links.len();
            let into = patch
                .links
                .iter()
                .filter(|l| l.to == Node::Osc(osc as u8) && live[l.from.index()]);
            links.extend(into.map(|link| CompiledLink {
                from: link.from.index() as u8,
                to: link.to.index() as u8,
                level: link.level,
                balance: Balance::None,
                feedback: false,
            }));
            *phase = (start as u8, links.len() as u8);
        }
        schedule.link_count = links.len() as u8;
        schedule.links[..links.len()].copy_from_slice(&links);
        schedule.topology = schedule.topology_key();
        schedule
    }

    /// Tell if the voices run the schedule (`false`: the fixed flow).
    pub fn is_graph(&self) -> bool {
        self.graph
    }

    /// Give the nodes that run, in their order. The window thread shows it.
    pub fn order(&self) -> Vec<Node> {
        self.steps[..usize::from(self.step_count)]
            .iter()
            .map(|step| Node::ALL[usize::from(step.node)])
            .collect()
    }

    /// Give the links that read the frame before: the loops and the links into the oscillators.
    pub fn delayed_links(&self) -> Vec<(Node, Node)> {
        let steps_end = self.phase[0].0;
        self.links()
            .iter()
            .enumerate()
            .filter(|(i, link)| link.feedback || *i >= usize::from(steps_end))
            .map(|(_, link)| {
                (
                    Node::ALL[usize::from(link.from)],
                    Node::ALL[usize::from(link.to)],
                )
            })
            .collect()
    }

    /// Tell if insert `n` runs.
    pub fn runs_insert(&self, n: usize) -> bool {
        self.inserts.get(n).copied().unwrap_or(false)
    }

    fn links(&self) -> &[CompiledLink] {
        &self.links[..usize::from(self.link_count)]
    }

    /// Give the key of the nodes and the links without the levels.
    fn topology_key(&self) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        self.graph.hash(&mut hasher);
        for step in &self.steps[..usize::from(self.step_count)] {
            (step.node, step.start, step.end).hash(&mut hasher);
        }
        for link in self.links() {
            (link.from, link.to, link.balance, link.feedback).hash(&mut hasher);
        }
        self.phase.hash(&mut hasher);
        hasher.finish()
    }
}

/// Give the nodes that run: the output and the oscillators, and each node with a link into a node that runs.
fn live_nodes(patch: &RoutePatch) -> [bool; NODES] {
    let mut live = [false; NODES];
    live[Node::Out.index()] = true;
    live[..OSCILLATORS].fill(true);
    loop {
        let mut changed = false;
        for link in &patch.links {
            if live[link.to.index()] && !live[link.from.index()] {
                live[link.from.index()] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // An oscillator runs anyway: only a link from it into a live node counts.
    live
}

/// Give the order of the filters and inserts that run, then the output.
///
/// Each step takes the first node (filters, then inserts) whose inputs from
/// other waiting nodes are all placed. In a loop no node is free: the first
/// waiting node goes next, and its links from later nodes read the frame before.
fn order(patch: &RoutePatch, live: &[bool; NODES]) -> Vec<Node> {
    let mut waiting: Vec<Node> = Node::ALL
        .iter()
        .copied()
        .filter(|n| matches!(n, Node::Filter(_) | Node::Insert(_)) && live[n.index()])
        .collect();
    let mut order = Vec::with_capacity(STEPS);
    while !waiting.is_empty() {
        let free = |node: &Node| {
            !patch.links.iter().any(|l| {
                l.to == *node
                    && l.from != *node
                    && waiting.contains(&l.from)
                    && live[l.from.index()]
            })
        };
        let next = waiting.iter().position(free).unwrap_or(0);
        order.push(waiting.remove(next));
    }
    order.push(Node::Out);
    order
}

/// Give what the balance of the filters does with the link from `from` to
/// `to`: both filters into the same node crossfade.
fn balance(patch: &RoutePatch, from: Node, to: Node) -> Balance {
    let both =
        patch.level(Node::Filter(0), to).is_some() && patch.level(Node::Filter(1), to).is_some();
    match from {
        Node::Filter(0) if both => Balance::First,
        Node::Filter(1) if both => Balance::Second,
        _ => Balance::None,
    }
}

/// The route state of one voice.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RouteVoice {
    /// The output of each node in the last frame: the sources of the loops
    /// and of the links into the oscillators.
    pub outs: [[f32; 2]; NODES],
    inserts: [[InsertSide; 2]; INSERTS],
}

/// A compiled route with the state of the voices.
pub struct RouteData {
    schedule: Schedule,
    /// The gains of the links now: they glide to the levels of the schedule.
    gains: [f32; MAX_LINKS],
    /// Tells if a gain glides.
    gliding: bool,
    /// The band gains of the drawn response of each filter.
    drawn: [[f32; DRAWN_BANDS]; FILTERS],
    /// The state of each voice (graph mode only).
    voices: Box<[RouteVoice]>,
    /// The delay lines of the inserts: for each voice, each insert that
    /// runs and each side, `line` samples.
    lines: Box<[f32]>,
    line: usize,
    /// The place of the lines of each insert inside the lines of a voice.
    insert_lines: [Option<usize>; INSERTS],
    /// The length of the lines of one voice.
    stride: usize,
    /// The key of the schedule with the levels, the responses and the rate.
    key: u64,
}

impl RouteData {
    /// Compile `patch` for `voices` voices at `sample_rate`. It allocates:
    /// call it outside the audio thread.
    pub fn new(patch: &RoutePatch, voices: usize, sample_rate: f32) -> Self {
        let schedule = Schedule::compile(patch);
        let drawn: [[f32; DRAWN_BANDS]; FILTERS] =
            std::array::from_fn(|f| match patch.responses[f].as_slice() {
                [] => drawn_gains(&sounder_core::route::DEFAULT_RESPONSE),
                points => drawn_gains(points),
            });
        let line = insert::line_length(sample_rate);
        let mut insert_lines = [None; INSERTS];
        let mut stride = 0;
        for (n, place) in insert_lines.iter_mut().enumerate() {
            if schedule.inserts[n] {
                *place = Some(stride);
                stride += 2 * line;
            }
        }
        let graph_voices = if schedule.graph { voices } else { 0 };
        let mut gains = [0.0; MAX_LINKS];
        for (gain, link) in gains.iter_mut().zip(schedule.links()) {
            *gain = link.level;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        schedule.topology.hash(&mut hasher);
        for link in schedule.links() {
            link.level.to_bits().hash(&mut hasher);
        }
        for band in drawn.iter().flatten() {
            band.to_bits().hash(&mut hasher);
        }
        sample_rate.to_bits().hash(&mut hasher);
        Self {
            schedule,
            gains,
            gliding: false,
            drawn,
            voices: vec![RouteVoice::default(); graph_voices].into_boxed_slice(),
            lines: vec![0.0; graph_voices * stride].into_boxed_slice(),
            line,
            insert_lines,
            stride: if schedule.graph { stride } else { 0 },
            key: hasher.finish(),
        }
    }

    /// Take the levels and the drawn responses of `other`, a route with the
    /// same topology. The levels glide from the gains now.
    fn take_levels(&mut self, other: &Self) {
        self.schedule = other.schedule;
        self.drawn = other.drawn;
        self.key = other.key;
        self.gliding = true;
    }

    /// Move the link gains one frame to their levels with the glide coefficient `coefficient`.
    fn glide(&mut self, coefficient: f32) {
        let mut moving = false;
        for (gain, link) in self.gains.iter_mut().zip(self.schedule.links()) {
            let distance = link.level - *gain;
            if distance.abs() < 1e-5 {
                *gain = link.level;
            } else {
                *gain += distance * coefficient;
                moving = true;
            }
        }
        self.gliding = moving;
    }

    /// Give the schedule.
    pub fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    /// Give the parts that a frame reads and the state of each voice.
    pub(super) fn split(&mut self) -> (RouteView<'_>, RouteVoices<'_>) {
        let stride = self.stride;
        (
            RouteView {
                schedule: &self.schedule,
                gains: &self.gains,
                drawn: &self.drawn,
            },
            RouteVoices {
                voices: &mut self.voices,
                lines: &mut self.lines,
                stride,
                line: self.line,
                insert_lines: self.insert_lines,
            },
        )
    }
}

/// The parts of a [`RouteData`] that all voices read in a frame.
#[derive(Clone, Copy)]
pub(super) struct RouteView<'a> {
    pub schedule: &'a Schedule,
    gains: &'a [f32; MAX_LINKS],
    pub drawn: &'a [[f32; DRAWN_BANDS]; FILTERS],
}

/// The state of the voices of a [`RouteData`].
pub(super) struct RouteVoices<'a> {
    voices: &'a mut [RouteVoice],
    lines: &'a mut [f32],
    stride: usize,
    line: usize,
    insert_lines: [Option<usize>; INSERTS],
}

impl RouteVoices<'_> {
    /// Give the state of voice `index`, or `None` for the fixed flow.
    pub fn voice(&mut self, index: usize) -> Option<VoiceState<'_>> {
        let voice = self.voices.get_mut(index)?;
        let start = index * self.stride;
        let lines = self.lines.get_mut(start..start + self.stride)?;
        Some(VoiceState {
            voice,
            lines,
            line: self.line,
            insert_lines: self.insert_lines,
        })
    }
}

/// The route state of one voice for one frame.
pub(super) struct VoiceState<'a> {
    pub voice: &'a mut RouteVoice,
    lines: &'a mut [f32],
    line: usize,
    insert_lines: [Option<usize>; INSERTS],
}

impl VoiceState<'_> {
    /// Clear the node outputs, the insert states and the delay lines: a new note.
    pub fn clear(&mut self) {
        *self.voice = RouteVoice::default();
        self.lines.fill(0.0);
    }

    /// Give the phase modulation of oscillator `osc` from the outputs of the frame before.
    pub fn phase_input(&self, view: &RouteView<'_>, osc: usize) -> f32 {
        let (start, end) = view.schedule.phase[osc];
        let mut sum = 0.0;
        for i in usize::from(start)..usize::from(end) {
            let out = self.voice.outs[usize::from(view.schedule.links[i].from)];
            sum += 0.5 * (out[0] + out[1]) * view.gains[i];
        }
        sum
    }

    /// Give the links that modulate the phase of oscillator `osc`: the index
    /// of the source node, the gain, and the output of the node in the frame before.
    pub fn phase_links(
        &self,
        view: &RouteView<'_>,
        osc: usize,
    ) -> impl Iterator<Item = (usize, f32, f32)> {
        let (start, end) = view.schedule.phase[osc];
        (usize::from(start)..usize::from(end)).map(|i| {
            let from = usize::from(view.schedule.links[i].from);
            let out = self.voice.outs[from];
            (from, view.gains[i], 0.5 * (out[0] + out[1]))
        })
    }

    /// Run the steps of the schedule for one frame. The sources must be in
    /// `outs` already. Give the output node.
    pub fn run(
        &mut self,
        view: &RouteView<'_>,
        ctl: &VoiceControl,
        filters: &mut [[FilterChannel; 2]; FILTERS],
        filter_lines: &mut [f32],
        more: &mut VoiceMore,
        sides: usize,
    ) -> [f32; 2] {
        let schedule = view.schedule;
        for step in &schedule.steps[..usize::from(schedule.step_count)] {
            let mut input = [0.0; 2];
            for i in usize::from(step.start)..usize::from(step.end) {
                let link = &schedule.links[i];
                let gain = view.gains[i]
                    * match link.balance {
                        Balance::None => 1.0,
                        Balance::First => 1.0 - ctl.balance,
                        Balance::Second => ctl.balance,
                    };
                let source = self.voice.outs[usize::from(link.from)];
                for (sum, x) in input.iter_mut().zip(source).take(sides) {
                    let x = if link.feedback { approx::tanh(x) } else { x };
                    *sum += x * gain;
                }
            }
            let node = usize::from(step.node);
            let mut out = input;
            match Node::ALL[node] {
                Node::Filter(f) => {
                    let f = usize::from(f);
                    if let Some(frame) = &ctl.filters[f] {
                        let more = &mut More {
                            voice: &mut *more,
                            lines: &mut *filter_lines,
                        };
                        for (side, sample) in out.iter_mut().enumerate().take(sides) {
                            *sample =
                                filters[f][side].process(input[side], frame, more, f * 2 + side);
                        }
                    }
                }
                Node::Insert(n) => {
                    let n = usize::from(n);
                    let frame = &more.inserts[n];
                    if frame.is_on() {
                        for (side, sample) in out.iter_mut().enumerate().take(sides) {
                            let line = match self.insert_lines[n] {
                                Some(place) => {
                                    let start = place + side * self.line;
                                    &mut self.lines[start..start + self.line]
                                }
                                None => &mut [],
                            };
                            *sample = self.voice.inserts[n][side].process(input[side], line, frame);
                        }
                    }
                }
                _ => {}
            }
            if sides == 1 {
                out[1] = out[0];
            }
            self.voice.outs[node] = out;
        }
        self.voice.outs[Node::Out.index()]
    }
}

/// The voice route of a running synth: the route that plays and the route
/// that waits for the fade (or the last route, kept for the next swap).
pub struct VoiceRoute {
    current: Box<RouteData>,
    incoming: Box<RouteData>,
    /// Tells if `incoming` waits for the end of the fade out.
    waiting: bool,
    /// The gain of the voices: it falls to 0 before a new topology and rises after it.
    gain: f32,
    /// The gain change of one frame.
    step: f32,
    /// The glide coefficient of the link levels.
    glide: f32,
}

impl VoiceRoute {
    /// Make the route of `patch` for `voices` voices at `sample_rate` (outside the audio thread).
    pub fn new(patch: &RoutePatch, voices: usize, sample_rate: f32) -> Self {
        Self {
            current: Box::new(RouteData::new(patch, voices, sample_rate)),
            incoming: Box::new(RouteData::new(&RoutePatch::default(), 0, sample_rate)),
            waiting: false,
            gain: 1.0,
            step: 1.0 / (FADE_SECONDS * sample_rate).max(1.0),
            glide: 1.0 - (-1.0 / (GLIDE_SECONDS * sample_rate).max(1.0)).exp(),
        }
    }

    /// Take the route of `fresh`, the route of a new instance of the same
    /// synth for a graph swap. It runs in the audio thread and does not
    /// allocate: the boxes change places, and `fresh` gets a box that the
    /// window thread frees with the old graph.
    ///
    /// The same route changes nothing. New levels or responses on the same
    /// topology go into the route that plays. A new topology waits for the
    /// fade out of the voices (see [`VoiceRoute::next_gain`]).
    pub fn take_from(&mut self, fresh: &mut VoiceRoute) {
        let latest = if self.waiting {
            &mut self.incoming
        } else {
            &mut self.current
        };
        if latest.key == fresh.current.key {
            return;
        }
        if latest.schedule.topology == fresh.current.schedule.topology
            && latest.voices.len() == fresh.current.voices.len()
            && latest.line == fresh.current.line
        {
            latest.take_levels(&fresh.current);
            return;
        }
        std::mem::swap(&mut self.incoming, &mut fresh.current);
        self.waiting = true;
    }

    /// Give the route that plays.
    pub fn current(&self) -> &RouteData {
        &self.current
    }

    /// Give the route that plays to the voices of this frame.
    pub(super) fn current_mut(&mut self) -> &mut RouteData {
        &mut self.current
    }

    /// Move the fade and the level glide one frame and give the gain of the
    /// voices. With `idle` (no voice sounds) a waiting route comes in at once.
    #[inline]
    pub(super) fn next_gain(&mut self, idle: bool) -> f32 {
        if !self.current.gliding && !self.waiting && self.gain == 1.0 {
            return 1.0;
        }
        if self.current.gliding {
            self.current.glide(self.glide);
        }
        if self.waiting {
            self.gain = if idle { 0.0 } else { self.gain - self.step };
            if self.gain <= 0.0 {
                std::mem::swap(&mut self.current, &mut self.incoming);
                self.waiting = false;
                self.gain = 0.0;
            }
        } else if self.gain < 1.0 {
            self.gain = (self.gain + self.step).min(1.0);
        }
        self.gain
    }
}

#[cfg(test)]
mod tests;

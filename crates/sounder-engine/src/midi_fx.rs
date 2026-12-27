//! MIDI effects: devices that change the MIDI events of a track before its instrument.
//!
//! Each effect gets the events of one frame and gives new events. Controller
//! values go through without a change. An effect that changes the pitch of a
//! note keeps the new pitch for each input note, so the note end goes to the
//! same pitch also after a parameter change. A bypass change first ends all
//! notes that the effect started ([`MidiChain::set_bypass`]).
//!
//! All code here runs in the audio thread and does not allocate.

use sounder_core::midi::MidiEvent;
use sounder_dsp::ParamInfo;
use sounder_dsp::rack::{MACROS, SELECTOR};
use sounder_model::{
    DeviceId, DeviceKind, DeviceModel, MacroMap, MacroTarget, RackModel, Random, Zone,
};

use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;
use crate::trace::TracedDevices;
use arp::Arpeggiator;
use chord::Chord;
use length::NoteLength;
use pitches::PitchMemory;
use random::RandomPitch;
use trace::{ArpNow, MidiPoint, NoteTrace};

pub mod arp;
pub mod chord;
pub mod length;
mod pitches;
pub mod random;
pub mod scale;
pub mod trace;
mod values;
pub mod velocity;
mod waiting;

/// The number of MIDI keys.
const KEYS: usize = 128;

/// Give the parameter list of a MIDI effect kind, or `None` for an audio effect.
pub fn midi_effect_params(kind: DeviceKind) -> Option<&'static [ParamInfo]> {
    Some(match kind {
        DeviceKind::Arpeggiator => &arp::PARAMS,
        DeviceKind::Chord => &chord::PARAMS,
        DeviceKind::Scale => &scale::PARAMS,
        DeviceKind::NoteLength => &length::PARAMS,
        DeviceKind::Velocity => &velocity::PARAMS,
        DeviceKind::Random => &random::PARAMS,
        _ => return None,
    })
}

/// One MIDI effect with its state.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::large_enum_variant,
    reason = "a chain has few effects, and a copy moves the state on a graph swap without allocation"
)]
enum MidiEffect {
    Arpeggiator(Arpeggiator),
    Chord(Chord),
    Scale(PitchMemory),
    NoteLength(NoteLength),
    Velocity(Random),
    Random(RandomPitch),
}

impl MidiEffect {
    /// Make the effect of a kind, or `None` for an audio effect.
    fn new(kind: DeviceKind, id: DeviceId) -> Option<Self> {
        // Each device gets its own random numbers.
        let random = Random::new(0x9e37_79b9_7f4a_7c15 ^ u64::from(id.0));
        Some(match kind {
            DeviceKind::Arpeggiator => Self::Arpeggiator(Arpeggiator::new(random)),
            DeviceKind::Chord => Self::Chord(Chord::default()),
            DeviceKind::Scale => Self::Scale(PitchMemory::default()),
            DeviceKind::NoteLength => Self::NoteLength(NoteLength::default()),
            DeviceKind::Velocity => Self::Velocity(random),
            DeviceKind::Random => Self::Random(RandomPitch::new(random)),
            _ => return None,
        })
    }

    /// Tell if the effect acts in this frame also without input events.
    fn is_timed(&self) -> bool {
        match self {
            Self::Arpeggiator(_) => true,
            Self::Chord(chord) => chord.is_timed(),
            Self::NoteLength(length) => length.is_timed(),
            Self::Random(random) => random.is_timed(),
            Self::Scale(_) | Self::Velocity(_) => false,
        }
    }

    /// Tell if a start or an end of a note comes without another input event.
    fn is_busy(&self) -> bool {
        match self {
            Self::Arpeggiator(arp) => arp.is_playing(),
            other => other.is_timed(),
        }
    }

    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        (frame, rate): (&TransportFrame, f64),
    ) {
        match self {
            Self::Arpeggiator(arp) => arp.process(input, out, params, frame),
            Self::Chord(chord) => chord.process(input, out, params, rate),
            Self::NoteLength(length) => length.process(input, out, params, (frame, rate)),
            Self::Scale(memory) => scale::process(memory, input, out, params),
            Self::Velocity(random) => velocity::process(random, input, out, params),
            Self::Random(random) => random.process(input, out, params, rate),
        }
    }

    /// End all notes that the effect started.
    fn flush(&mut self, out: &mut NoteBuffer) {
        match self {
            Self::Arpeggiator(arp) => arp.flush(out),
            Self::Chord(chord) => chord.flush(out),
            Self::NoteLength(length) => length.flush(out),
            Self::Scale(memory) => memory.flush(out),
            Self::Random(random) => random.flush(out),
            Self::Velocity(_) => {}
        }
    }

    /// Give what an arpeggiator plays now.
    fn arp(&self, params: &[f32]) -> Option<ArpNow> {
        match self {
            Self::Arpeggiator(arp) => arp.now(params),
            _ => None,
        }
    }
}

/// One MIDI effect device of a chain.
struct MidiNode {
    id: DeviceId,
    kind: DeviceKind,
    params: Vec<f32>,
    bypass: bool,
    /// Tells if the effect must end its notes before the next frame (after a bypass change).
    flush: bool,
    /// The notes whose ends had no room in the last frame: they end in the next one.
    late_ends: u128,
    /// The notes that come in now.
    input: u128,
    /// The notes of `input` that the effect did not get: they started while it was off, or before
    /// it came into the chain.
    passed: u128,
    /// The notes for the pictures of the window while the engine traces the effect.
    trace: Option<NoteTrace>,
    processor: MidiProcessor,
}

/// The processing state of a MIDI device: an effect or a MIDI rack.
#[expect(
    clippy::large_enum_variant,
    reason = "the effect state stays inline, as in `MidiEffect`: a graph swap copies it without allocation"
)]
enum MidiProcessor {
    Effect(MidiEffect),
    Rack(Box<MidiRack>),
}

impl MidiProcessor {
    fn is_timed(&self) -> bool {
        match self {
            Self::Effect(effect) => effect.is_timed(),
            // A chain of the rack can have an arpeggiator.
            Self::Rack(_) => true,
        }
    }

    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        (frame, rate): (&TransportFrame, f64),
    ) {
        match self {
            Self::Effect(effect) => effect.process(input, out, params, (frame, rate)),
            Self::Rack(rack) => rack.process(input, out, frame),
        }
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        match self {
            Self::Effect(effect) => effect.flush(out),
            Self::Rack(rack) => rack.flush(out),
        }
    }
}

/// One chain of a MIDI rack.
struct MidiRackChain {
    chain: MidiChain,
    keys: Zone,
    velocities: Zone,
    selector: Zone,
    mute: bool,
    solo: bool,
    /// The pitches that went into the chain and did not end yet, one bit for each pitch.
    held: u128,
    /// The events of one frame for the chain, kept between frames.
    events: NoteBuffer,
}

/// A MIDI rack: parallel chains of MIDI effects.
///
/// A note goes to the chains with the pitch in the key zone, the velocity in
/// the velocity zone and the chain selector in the selector zone. A note end
/// goes to the chains that got the note. The outputs of the chains add up.
pub(crate) struct MidiRack {
    chains: Vec<MidiRackChain>,
    params: [f32; MACROS + 2],
    maps: Vec<MacroMap>,
}

impl MidiNode {
    /// Tell if nothing can happen in a frame with these events: most frames have none.
    #[inline]
    fn rests(&self, events: &NoteBuffer) -> bool {
        events.is_empty()
            && self.late_ends == 0
            && !self.flush
            && self.trace.is_none()
            && (self.bypass || !self.processor.is_timed())
    }

    /// End the notes of `passed` whose keys start again in this frame, if the effect can give a key
    /// another pitch or another start: the end of the key only ends the new note.
    fn end_passed(&mut self, events: &NoteBuffer, out: &mut NoteBuffer) {
        for event in events.events() {
            match event {
                MidiEvent::NoteOn { pitch, .. } => {
                    let bit = values::bit(*pitch);
                    let moves = matches!(
                        self.kind,
                        DeviceKind::Chord | DeviceKind::Scale | DeviceKind::Random
                    );
                    if moves && self.passed & bit != 0 {
                        out.note_off(*pitch);
                    }
                    self.passed &= !bit;
                }
                MidiEvent::NoteOff { pitch, .. } => self.passed &= !values::bit(*pitch),
                MidiEvent::Control { .. } => {}
            }
        }
    }
}

impl MidiRack {
    /// Make the rack of a model. Call this in the UI thread: it allocates.
    fn new(model: &RackModel, params: &[f32], rate: f64) -> Self {
        let mut values = [0.0; MACROS + 2];
        for (index, value) in values.iter_mut().enumerate() {
            *value = params.get(index).copied().unwrap_or_default();
        }
        Self {
            chains: model
                .chains
                .iter()
                .map(|c| MidiRackChain {
                    chain: MidiChain::new(&c.devices, rate),
                    keys: c.keys,
                    velocities: c.velocities,
                    selector: c.selector,
                    mute: c.mute,
                    solo: c.solo,
                    held: 0,
                    events: NoteBuffer::default(),
                })
                .collect(),
            params: values,
            maps: model.maps.clone(),
        }
    }

    fn process(&mut self, input: &NoteBuffer, out: &mut NoteBuffer, frame: &TransportFrame) {
        let selector = self.params[SELECTOR].round().clamp(0.0, 127.0) as u8;
        let any_solo = self.chains.iter().any(|c| c.solo);
        for chain in &mut self.chains {
            let on = !chain.mute && (!any_solo || chain.solo) && chain.selector.contains(selector);
            let events = &mut chain.events;
            events.clear();
            for (event, tag) in input.with_tags() {
                events.set_tag(tag);
                match event {
                    MidiEvent::NoteOn { pitch, velocity } => {
                        if on && chain.keys.contains(pitch) && chain.velocities.contains(velocity) {
                            chain.held |= 1 << (pitch & 0x7f);
                            events.push(event);
                        }
                    }
                    MidiEvent::NoteOff { pitch, .. } => {
                        let bit = 1u128 << (pitch & 0x7f);
                        if chain.held & bit != 0 {
                            chain.held &= !bit;
                            events.push(event);
                        }
                    }
                    MidiEvent::Control { .. } => events.push(event),
                }
            }
            chain.chain.process(&mut chain.events, frame);
            for (event, tag) in chain.events.with_tags() {
                out.set_tag(tag);
                out.push(event);
            }
        }
    }

    /// Continue the state of the chains of `old`. Give `false` if notes can hang (see
    /// [`MidiChain::take_state_from`]).
    fn take_state_from(&mut self, old: &Self) -> bool {
        let mut kept = self.chains.len() >= old.chains.len();
        for (chain, old_chain) in self.chains.iter_mut().zip(&old.chains) {
            kept &= chain.chain.take_state_from(&old_chain.chain);
            chain.held = old_chain.held;
        }
        kept
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        for chain in &mut self.chains {
            for node in &mut chain.chain.nodes {
                node.processor.flush(out);
            }
            for pitch in 0..128u8 {
                if chain.held & (1 << pitch) != 0 {
                    out.note_off(pitch);
                }
            }
            chain.held = 0;
        }
    }

    /// Set a rack parameter: a macro sets its mapped parameters.
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(stored) = self.params.get_mut(index) {
            *stored = value;
        }
        if index < MACROS {
            for map in &self.maps {
                if map.index == index
                    && let MacroTarget::Device(id, param) = map.target
                {
                    let value = map.value(value);
                    for chain in &mut self.chains {
                        if chain.chain.set_param(id, param, value) {
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// The MIDI effects of a track, in signal order.
#[derive(Default)]
pub(crate) struct MidiChain {
    nodes: Vec<MidiNode>,
    /// The sample rate in Hz.
    rate: f64,
    /// The notes that come out now.
    output: u128,
    /// The output of one effect, kept between frames: a new buffer each frame
    /// would fill its whole event array.
    scratch: NoteBuffer,
}

impl MidiChain {
    /// Make the chain of the MIDI effects in `models` at a sample rate in Hz. Other devices are
    /// not in it. Call this in the UI thread: it allocates.
    pub(crate) fn new(models: &[DeviceModel], rate: f64) -> Self {
        let nodes = models
            .iter()
            .filter_map(|model| {
                let processor = match (&model.rack, model.kind) {
                    (Some(rack), DeviceKind::MidiRack) => {
                        MidiProcessor::Rack(Box::new(MidiRack::new(rack, &model.params, rate)))
                    }
                    _ => MidiProcessor::Effect(MidiEffect::new(model.kind, model.id)?),
                };
                // A device of an older file has fewer values. A change needs a place for each one.
                let mut params = model.params.clone();
                let infos = midi_effect_params(model.kind).unwrap_or_default();
                params.extend(infos.iter().skip(params.len()).map(|info| info.default));
                Some(MidiNode {
                    id: model.id,
                    kind: model.kind,
                    params,
                    bypass: model.bypass,
                    flush: false,
                    late_ends: 0,
                    input: 0,
                    passed: 0,
                    trace: None,
                    processor,
                })
            })
            .collect();
        Self {
            nodes,
            rate,
            output: 0,
            scratch: NoteBuffer::default(),
        }
    }

    /// Tell if the chain has no effects.
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Tell if an effect still has something to do without another input event: then the track
    /// must not sleep, also while it is silent.
    pub(crate) fn is_busy(&self) -> bool {
        self.nodes.iter().any(|node| {
            node.flush
                || node.late_ends != 0
                || match &node.processor {
                    MidiProcessor::Effect(effect) => !node.bypass && effect.is_busy(),
                    MidiProcessor::Rack(rack) => rack.chains.iter().any(|c| c.chain.is_busy()),
                }
        })
    }

    /// Process the events of one frame in place.
    pub(crate) fn process(&mut self, events: &mut NoteBuffer, frame: &TransportFrame) {
        let Self {
            nodes,
            rate,
            output,
            scratch,
        } = self;
        for node in nodes {
            if node.rests(events) {
                continue;
            }
            follow(&mut node.input, events);
            let out = &mut *scratch;
            out.clear();
            for pitch in Pitches(std::mem::take(&mut node.late_ends)) {
                out.note_off(pitch);
            }
            if node.flush {
                node.flush = false;
                node.processor.flush(out);
                if !node.bypass && swallows_ends(node.kind) {
                    for pitch in Pitches(std::mem::take(&mut node.passed)) {
                        out.note_off(pitch);
                    }
                }
            }
            let mut is_new = true;
            if node.bypass {
                for (event, tag) in events.with_tags() {
                    out.set_tag(tag);
                    out.push(event);
                }
                follow(&mut node.passed, events);
            } else if !events.is_empty() || node.processor.is_timed() {
                if node.passed != 0 {
                    node.end_passed(events, out);
                }
                (node.processor).process(events, out, &node.params, (frame, *rate));
            } else {
                is_new = !out.is_empty();
            }
            node.late_ends = out.take_lost_ends();
            if let Some(trace) = &mut node.trace {
                trace.add(events, out, frame);
            }
            if is_new {
                std::mem::swap(events, out);
            }
        }
        follow(output, events);
    }

    /// Trace the effects of `traced` and no other one, also in the racks. Does not allocate.
    pub(crate) fn set_traced(&mut self, traced: &TracedDevices) {
        for node in &mut self.nodes {
            match &mut node.processor {
                MidiProcessor::Rack(rack) => {
                    for chain in &mut rack.chains {
                        chain.chain.set_traced(traced);
                    }
                }
                MidiProcessor::Effect(_) => {
                    if !traced.contains(&Some(node.id)) {
                        node.trace = None;
                    } else if node.trace.is_none() {
                        node.trace = Some(NoteTrace::new(self.rate));
                    }
                }
            }
        }
    }

    /// Give the notes of the traced effects since the last call to `report`, the oldest first.
    pub(crate) fn take_traces(&mut self, report: &mut dyn FnMut(DeviceId, MidiPoint)) {
        for node in &mut self.nodes {
            match &mut node.processor {
                MidiProcessor::Rack(rack) => {
                    for chain in &mut rack.chains {
                        chain.chain.take_traces(report);
                    }
                }
                MidiProcessor::Effect(effect) => {
                    if let Some(trace) = &mut node.trace {
                        trace.take(effect.arp(&node.params), |point| report(node.id, point));
                    }
                }
            }
        }
    }

    /// Change a parameter. Give `false` if the chain does not have the device.
    ///
    /// Also finds the devices in the MIDI racks of the chain.
    pub(crate) fn set_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        for node in &mut self.nodes {
            if node.id == device {
                if let Some(stored) = node.params.get_mut(index) {
                    *stored = value;
                }
                if let MidiProcessor::Rack(rack) = &mut node.processor {
                    rack.set_param(index, value);
                }
                return true;
            }
            if let MidiProcessor::Rack(rack) = &mut node.processor
                && rack
                    .chains
                    .iter_mut()
                    .any(|c| c.chain.set_param(device, index, value))
            {
                return true;
            }
        }
        false
    }

    /// Turn the bypass of a device on or off. Give `false` if the chain does not have the device.
    pub(crate) fn set_bypass(&mut self, device: DeviceId, bypass: bool) -> bool {
        for node in &mut self.nodes {
            if node.id == device {
                if node.bypass != bypass {
                    node.bypass = bypass;
                    node.flush = true;
                }
                return true;
            }
            if let MidiProcessor::Rack(rack) = &mut node.processor
                && rack
                    .chains
                    .iter_mut()
                    .any(|c| c.chain.set_bypass(device, bypass))
            {
                return true;
            }
        }
        false
    }

    /// Tell if the chain has the device, also in a MIDI rack.
    pub(crate) fn has_device(&self, device: DeviceId) -> bool {
        self.nodes.iter().any(|n| {
            n.id == device
                || matches!(&n.processor, MidiProcessor::Rack(rack)
                    if rack.chains.iter().any(|c| c.chain.has_device(device)))
        })
    }

    /// Continue the state of the effects of `old` with the same ID and kind. Does not allocate.
    ///
    /// Give `false` if an effect is gone, or if a new one takes the notes that play now: then
    /// their ends do not come, and the caller ends all notes. The effects after such a place also
    /// end their notes and forget the keys.
    pub(crate) fn take_state_from(&mut self, old: &MidiChain) -> bool {
        let mut kept = true;
        self.output = old.output;
        let mut before = old.nodes.iter();
        for node in &mut self.nodes {
            let Some(place) = old.nodes.iter().position(|n| n.id == node.id) else {
                let next = before.clone().next();
                node.input = next.map_or(old.output, |next| next.input);
                node.passed = node.input;
                kept &= !swallows_ends(node.kind);
                node.flush = !kept;
                continue;
            };
            let previous = &old.nodes[place];
            // An effect before this one is gone, or the order is another one.
            kept &= before.next().is_some_and(|n| n.id == node.id) && previous.kind == node.kind;
            match (&mut node.processor, &previous.processor) {
                (MidiProcessor::Effect(effect), MidiProcessor::Effect(old))
                    if node.kind == previous.kind =>
                {
                    *effect = *old;
                }
                (MidiProcessor::Rack(rack), MidiProcessor::Rack(old)) => {
                    kept &= rack.take_state_from(old);
                }
                _ => kept = false,
            }
            node.trace = previous.trace;
            node.late_ends = previous.late_ends;
            node.input = previous.input;
            node.passed = previous.passed;
            node.flush = previous.flush || node.bypass != previous.bypass || !kept;
        }
        kept && before.next().is_none()
    }
}

/// Tell if an effect does not pass on the end of a note whose start it did not get.
fn swallows_ends(kind: DeviceKind) -> bool {
    matches!(
        kind,
        DeviceKind::Arpeggiator | DeviceKind::NoteLength | DeviceKind::MidiRack
    )
}

/// Keep the set of the notes that play after the events of a frame.
fn follow(notes: &mut u128, events: &NoteBuffer) {
    for event in events.events() {
        match event {
            MidiEvent::NoteOn { pitch, .. } => *notes |= values::bit(*pitch),
            MidiEvent::NoteOff { pitch, .. } => *notes &= !values::bit(*pitch),
            MidiEvent::Control { .. } => {}
        }
    }
}

/// The pitches of a set of notes.
struct Pitches(u128);

impl Iterator for Pitches {
    type Item = u8;

    fn next(&mut self) -> Option<u8> {
        let pitch = self.0.checked_ilog2()? as u8;
        self.0 &= !values::bit(pitch);
        Some(pitch)
    }
}

#[cfg(test)]
mod new_values;
#[cfg(test)]
mod no_hanging;
#[cfg(test)]
mod old_sound;

#[cfg(test)]
mod tests {
    use sounder_core::midi::{ControlKind, Scale};

    use super::*;

    /// At 48 kHz and 120 BPM, one tick is 25 frames.
    pub(super) fn frame(position: f64, playing: bool) -> TransportFrame {
        TransportFrame {
            playing,
            position,
            generation: 0,
            samples_per_tick: 25.0,
            loop_start: None,
            read_ahead: 0.0,
            tempo_generation: 0,
        }
    }

    pub(super) fn device(kind: DeviceKind, params: &[f32]) -> DeviceModel {
        DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(1),
            kind,
            params: params.to_vec(),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        }
    }

    pub(super) fn on(pitch: u8, velocity: u8) -> MidiEvent {
        MidiEvent::NoteOn { pitch, velocity }
    }

    pub(super) fn off(pitch: u8) -> MidiEvent {
        MidiEvent::note_off(pitch)
    }

    pub(super) fn buffer(events: &[MidiEvent]) -> NoteBuffer {
        let mut buffer = NoteBuffer::default();
        for event in events {
            buffer.push(*event);
        }
        buffer
    }

    /// Run the chain for `frames` frames from tick 0 with the transport playing.
    /// The input events go in at their frames. Give each output event with its frame.
    pub(super) fn run(
        chain: &mut MidiChain,
        input: &[(usize, MidiEvent)],
        frames: usize,
    ) -> Vec<(usize, MidiEvent)> {
        let mut result = Vec::new();
        for n in 0..frames {
            let events: Vec<MidiEvent> = input
                .iter()
                .filter(|(at, _)| *at == n)
                .map(|(_, e)| *e)
                .collect();
            let mut buffer = buffer(&events);
            chain.process(&mut buffer, &frame(n as f64 / 25.0, true));
            result.extend(buffer.events().iter().map(|e| (n, *e)));
        }
        result
    }

    #[test]
    fn scale_names_follow_scale_order() {
        let names = scale::PARAMS[scale::SCALE].steps;
        assert_eq!(names.len(), Scale::ALL.len());
        for (scale, name) in Scale::ALL.iter().zip(names) {
            assert_eq!(scale.name(), *name);
        }
        for kind in DeviceKind::MIDI_EFFECTS {
            assert!(midi_effect_params(kind).is_some());
        }
        assert!(midi_effect_params(DeviceKind::Eq).is_none());
    }

    #[test]
    fn chord_adds_notes_and_ends_them_after_a_change() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[4.0, 7.0, 0.0])], 48_000.0);
        let mut events = buffer(&[on(60, 90)]);
        chain.process(&mut events, &frame(0.0, true));
        assert_eq!(events.events(), [on(60, 90), on(64, 90), on(67, 90)]);
        // A new interval does not change the end of the notes that play.
        chain.set_param(DeviceId(1), 0, 3.0);
        let mut events = buffer(&[off(60)]);
        chain.process(&mut events, &frame(1.0, true));
        assert_eq!(events.events(), [off(60), off(64), off(67)]);
    }

    #[test]
    fn scale_snaps_notes_and_keeps_controls() {
        // D minor: F# goes down to F.
        let mut chain = MidiChain::new(&[device(DeviceKind::Scale, &[2.0, 1.0])], 48_000.0);
        let bend = MidiEvent::Control {
            kind: ControlKind::PitchBend,
            value: 100,
        };
        let mut events = buffer(&[on(66, 80), bend]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [on(65, 80), bend]);
        let mut events = buffer(&[off(66)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [off(65)]);
    }

    #[test]
    fn arpeggiator_plays_held_notes_on_the_grid() {
        // Up, 1/16 (240 ticks = 6000 frames), one octave, gate 50 %.
        let mut chain = MidiChain::new(
            &[device(DeviceKind::Arpeggiator, &[0.0, 1.0, 1.0, 0.5])],
            48_000.0,
        );
        let input = [
            (0, on(64, 100)),
            (0, on(60, 90)),
            (20_000, off(60)),
            (20_000, off(64)),
        ];
        let events = run(&mut chain, &input, 26_000);
        assert_eq!(
            events,
            [
                (0, on(60, 90)),
                (3_000, off(60)),
                (6_000, on(64, 100)),
                (9_000, off(64)),
                (12_000, on(60, 90)),
                (15_000, off(60)),
                (18_000, on(64, 100)),
                (20_000, off(64)),
            ]
        );
    }

    #[test]
    fn repeat_style_plays_all_held_notes_at_each_step() {
        // Repeat, 1/16 (6000 frames), gate 50 %: two pads repeat together.
        let mut chain = MidiChain::new(
            &[device(DeviceKind::Arpeggiator, &[5.0, 1.0, 1.0, 0.5])],
            48_000.0,
        );
        let input = [
            (0, on(36, 100)),
            (0, on(38, 90)),
            (8_000, off(36)),
            (8_000, off(38)),
        ];
        let events = run(&mut chain, &input, 10_000);
        assert_eq!(
            events,
            [
                (0, on(36, 100)),
                (0, on(38, 90)),
                (3_000, off(36)),
                (3_000, off(38)),
                (6_000, on(36, 100)),
                (6_000, on(38, 90)),
                (8_000, off(36)),
                (8_000, off(38)),
            ]
        );
    }

    #[test]
    fn note_length_ends_notes_after_fixed_time() {
        // 1/8 = 480 ticks = 12000 frames. The input end is ignored.
        let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0])], 48_000.0);
        let events = run(&mut chain, &[(0, on(60, 100)), (10, off(60))], 13_000);
        assert_eq!(events, [(0, on(60, 100)), (12_000, off(60))]);
    }

    #[test]
    fn note_length_gate_scales_the_length() {
        // 1/8 at gate 50 % = 6000 frames.
        let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0, 0.5])], 48_000.0);
        let events = run(&mut chain, &[(0, on(60, 100))], 13_000);
        assert_eq!(events, [(0, on(60, 100)), (6_000, off(60))]);
    }

    #[test]
    fn arpeggiator_swing_delays_each_second_step() {
        // 1/16 = 6000 frames, swing 50 %: the second step starts 3000 frames late.
        let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
        let events = run(&mut chain, &[(0, on(60, 90)), (0, on(64, 90))], 13_000);
        let starts: Vec<usize> = events
            .iter()
            .filter(|(_, e)| matches!(e, MidiEvent::NoteOn { .. }))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(starts, [0, 9_000, 12_000]);
    }

    #[test]
    fn arpeggiator_retrigger_on_note_starts_the_pattern_again() {
        // Up, 1/16, retrigger "Note": a new note at the third step plays the lowest note.
        let params = [0.0, 1.0, 1.0, 0.5, 0.0, 1.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
        let input = [(0, on(60, 90)), (0, on(64, 90)), (12_000, on(67, 90))];
        let events = run(&mut chain, &input, 13_000);
        let pitches: Vec<u8> = events
            .iter()
            .filter_map(|(_, e)| match e {
                MidiEvent::NoteOn { pitch, .. } => Some(*pitch),
                _ => None,
            })
            .collect();
        assert_eq!(pitches, [60, 64, 60]);
    }

    #[test]
    fn arpeggiator_swing_while_stopped_alternates_step_lengths() {
        let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
        let mut starts = Vec::new();
        for n in 0..19_000 {
            let mut buffer = if n == 0 {
                buffer(&[on(60, 90)])
            } else {
                NoteBuffer::default()
            };
            chain.process(&mut buffer, &frame(0.0, false));
            if buffer
                .events()
                .iter()
                .any(|e| matches!(e, MidiEvent::NoteOn { .. }))
            {
                starts.push(n);
            }
        }
        assert_eq!(starts, [0, 9_000, 12_000]);
    }

    #[test]
    fn velocity_maps_into_range() {
        let mut chain = MidiChain::new(
            &[device(DeviceKind::Velocity, &[64.0, 127.0, 0.0])],
            48_000.0,
        );
        let mut events = buffer(&[on(60, 1), on(61, 127)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [on(60, 64), on(61, 127)]);
    }

    #[test]
    fn random_keeps_note_ends_with_their_starts() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Random, &[1.0, 12.0, 0.0])], 48_000.0);
        for pitch in 40..80 {
            let mut events = buffer(&[on(pitch, 100)]);
            chain.process(&mut events, &frame(0.0, false));
            let MidiEvent::NoteOn { pitch: to, .. } = events.events()[0] else {
                panic!("a note start");
            };
            assert!(to > pitch && to <= pitch + 12, "up by 1 to 12");
            let mut events = buffer(&[off(pitch)]);
            chain.process(&mut events, &frame(0.0, false));
            assert_eq!(events.events(), [off(to)]);
        }
    }

    #[test]
    fn bypass_change_ends_effect_notes() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[12.0, 0.0, 0.0])], 48_000.0);
        let mut events = buffer(&[on(60, 100)]);
        chain.process(&mut events, &frame(0.0, false));
        chain.set_bypass(DeviceId(1), true);
        let mut events = NoteBuffer::default();
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [off(72)]);
        let mut events = buffer(&[off(60)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(
            events.events(),
            [off(60)],
            "the bypassed effect passes the end"
        );
    }
}

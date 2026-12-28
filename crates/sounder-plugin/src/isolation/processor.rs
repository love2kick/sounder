//! The audio thread side of an isolated plugin: it exchanges blocks with the plugin process.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sounder_core::midi::ControlKind;
use sounder_dsp::{Device, Instrument, TransportInfo};

use super::shared_block::{
    DONE, EVENT_CONTROL, EVENT_NOTE_OFF, EVENT_NOTE_ON, EVENT_PARAM, EVENT_RESET, IDLE, MAX_EVENTS,
    REQUEST, SLOTS, SharedBlock, control_code,
};
use crate::processor::{BLOCK_FRAMES, PendingValues, Role};

/// One event that waits for the next block.
#[derive(Clone, Copy)]
struct PendingEvent {
    kind: u32,
    frame: u32,
    a: u32,
    b: u32,
}

/// The audio thread side of an isolated plugin: a [`Device`] and an [`Instrument`].
///
/// All buffers are made before the processor goes to the audio thread. The
/// process path does not allocate and does not wait.
pub struct RemoteProcessor {
    key: u64,
    role: Role,
    latency: u32,
    /// The number of blocks between the send of a block and the read of its result.
    lag: u64,
    position: usize,
    shared: Arc<SharedBlock>,
    input: [[f32; BLOCK_FRAMES]; 2],
    output: [[f32; BLOCK_FRAMES]; 2],
    events: Vec<PendingEvent>,
    held: [bool; 128],
    /// Tells if the instrument takes the audio input of its track.
    pub(super) takes_input: bool,
    /// The last transport from the engine and the number of frames since then.
    transport: Option<(TransportInfo, u32)>,
    /// The transport at the first frame of the block.
    block_transport: Option<TransportInfo>,
    alive: Option<Arc<AtomicBool>>,
    /// The parameter values that the next blocks send after a graph swap.
    pending: PendingValues,
}

impl RemoteProcessor {
    /// Make the processor. `params` is the number of plugin parameters.
    pub(super) fn new(
        key: u64,
        role: Role,
        shared: Arc<SharedBlock>,
        latency: u32,
        lag: u64,
        params: usize,
    ) -> Self {
        Self {
            key,
            role,
            latency,
            lag,
            position: 0,
            shared,
            input: [[0.0; BLOCK_FRAMES]; 2],
            output: [[0.0; BLOCK_FRAMES]; 2],
            events: Vec::with_capacity(MAX_EVENTS),
            held: [false; 128],
            takes_input: false,
            transport: None,
            block_transport: None,
            alive: None,
            pending: PendingValues::idle(params),
        }
    }

    /// Set the flag that tells the host when the processor is dropped.
    pub(crate) fn set_alive(&mut self, alive: Arc<AtomicBool>) {
        self.alive = Some(alive);
    }

    fn push(&mut self, kind: u32, a: u32, b: u32) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(PendingEvent {
                kind,
                frame: self.position as u32,
                a,
                b,
            });
        }
    }

    fn step(&mut self, left: f32, right: f32) -> (f32, f32) {
        let position = self.position;
        if position == 0 {
            // The pending values first: the events of the block are newer.
            for (index, value) in self.pending.next_part() {
                if self.events.len() < MAX_EVENTS {
                    self.events.push(PendingEvent {
                        kind: EVENT_PARAM,
                        frame: 0,
                        a: index as u32,
                        b: value.to_bits(),
                    });
                }
            }
            self.block_transport = self
                .transport
                .as_ref()
                .map(|(info, since)| info.advanced(*since));
        }
        if let Some((_, since)) = &mut self.transport {
            *since += 1;
        }
        self.input[0][position] = left;
        self.input[1][position] = right;
        let out = (self.output[0][position], self.output[1][position]);
        self.position += 1;
        if self.position == BLOCK_FRAMES {
            self.position = 0;
            self.exchange();
        }
        out
    }

    /// Send this block to the child and read the result of the block `lag` blocks ago.
    fn exchange(&mut self) {
        let block = self.shared.get();
        let sent = block.sent.load(Ordering::Relaxed);
        if sent >= self.lag {
            let slot = &block.slots[((sent - self.lag) % SLOTS as u64) as usize];
            if slot.state.load(Ordering::Acquire) == DONE {
                for (side, output) in self.output.iter_mut().enumerate() {
                    for (sample, shared) in output.iter_mut().zip(&slot.output[side]) {
                        *sample = f32::from_bits(shared.load(Ordering::Relaxed));
                    }
                }
                slot.state.store(IDLE, Ordering::Release);
            } else {
                // A dropout: an effect plays its dry input of this block, an instrument silence.
                block.dropouts.fetch_add(1, Ordering::Relaxed);
                self.output = match self.role {
                    Role::Effect => self.input,
                    Role::Instrument => [[0.0; BLOCK_FRAMES]; 2],
                };
            }
        } else {
            self.output = [[0.0; BLOCK_FRAMES]; 2];
        }
        let slot = &block.slots[(sent % SLOTS as u64) as usize];
        if slot.state.load(Ordering::Acquire) == REQUEST {
            // The child is a whole ring late or gone: the events wait for the next block.
            return;
        }
        for (side, input) in self.input.iter().enumerate() {
            for (sample, shared) in input.iter().zip(&slot.input[side]) {
                shared.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
        for (event, shared) in self.events.iter().zip(&slot.events) {
            shared.kind.store(event.kind, Ordering::Relaxed);
            shared.frame.store(event.frame, Ordering::Relaxed);
            shared.a.store(event.a, Ordering::Relaxed);
            shared.b.store(event.b, Ordering::Relaxed);
        }
        slot.event_count
            .store(self.events.len() as u32, Ordering::Relaxed);
        self.events.clear();
        match &self.block_transport {
            Some(info) => {
                let values = [
                    u64::from(info.playing),
                    info.tempo.to_bits(),
                    info.beats.to_bits(),
                    info.beats_per_frame.to_bits(),
                    u64::from(info.numerator),
                    u64::from(info.denominator),
                ];
                for (shared, value) in slot.transport.iter().zip(values) {
                    shared.store(value, Ordering::Relaxed);
                }
                slot.has_transport.store(1, Ordering::Relaxed);
            }
            None => slot.has_transport.store(0, Ordering::Relaxed),
        }
        slot.state.store(REQUEST, Ordering::Release);
        block.sent.store(sent + 1, Ordering::Release);
    }
}

impl Device for RemoteProcessor {
    fn set_param(&mut self, index: usize, value: f32) {
        self.pending.update(index, value);
        self.push(EVENT_PARAM, index as u32, value.to_bits());
    }

    fn set_params(&mut self, params: &[f32]) {
        if !self.pending.refill(params) {
            for (index, value) in params.iter().enumerate() {
                self.set_param(index, *value);
            }
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        match self.role {
            Role::Effect => self.step(left, right),
            Role::Instrument => {
                let (l, r) = self.step(0.0, 0.0);
                (left + l, right + r)
            }
        }
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = Some((*transport, 0));
    }

    fn reset(&mut self) {
        self.push(EVENT_RESET, 0, 0);
    }

    fn is_plugin(&self) -> bool {
        true
    }

    fn instance_key(&self) -> u64 {
        self.key
    }
}

impl Instrument for RemoteProcessor {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.held[usize::from(pitch.min(127))] = true;
        self.push(EVENT_NOTE_ON, u32::from(pitch), u32::from(velocity));
    }

    fn note_off(&mut self, pitch: u8) {
        self.note_off_velocity(pitch, 0);
    }

    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        self.held[usize::from(pitch.min(127))] = false;
        self.push(EVENT_NOTE_OFF, u32::from(pitch), u32::from(velocity));
    }

    fn release_all(&mut self) {
        for key in 0..128u8 {
            if self.held[usize::from(key)] {
                self.note_off(key);
            }
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.step(0.0, 0.0)
    }

    fn takes_audio_input(&self) -> bool {
        self.takes_input
    }

    fn next_frame_input(&mut self, input: (f32, f32)) -> (f32, f32) {
        self.step(input.0, input.1)
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        self.push(EVENT_CONTROL, control_code(kind), u32::from(value));
    }
}

impl Drop for RemoteProcessor {
    fn drop(&mut self) {
        if let Some(alive) = &self.alive {
            alive.store(false, Ordering::Release);
        }
    }
}

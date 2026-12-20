//! The "Sounder Patch" instrument and effect devices.
//!
//! Both keep their engine in a [`Slot`]. A graph swap of the render graph
//! moves the slot of the new device into the running one (see
//! [`PatchSynth::take_from`]): the same structure only takes the new
//! parameter values, a new structure plays next to the old one and takes
//! over in a crossfade of 10 ms, so a change has no click. The held notes
//! start again in the new engine. The old engine goes back to the new
//! device, which the UI thread frees with the old graph.
//!
//! The instrument gets its notes between frames, but runs in blocks: its
//! [`Instrument::next_frame`] keeps the note events with their frame, and
//! [`Instrument::render_block`] processes the frames up to each event. Thus
//! a note starts at its exact frame.

use sounder_core::midi::ControlKind;
use sounder_core::transport::TransportInfo;
use sounder_dsp::{Device, Instrument};

use std::sync::Arc;

use super::{Engine, Samples};
use crate::BLOCK;
use crate::compile::{Program, compile};
use crate::library::KNOBS;
use crate::model::{Patch, PatchKind};
use crate::probe::Probes;

/// The length of the crossfade of a new structure in seconds.
const SWAP_SECONDS: f32 = 0.01;

/// The largest number of note events in one part of a block. More events
/// play at the frame of the last one.
const MAX_EVENTS: usize = 512;

/// The engine of a device, with the engine that comes in after a change.
pub(super) struct Slot {
    pub(super) current: Option<Box<Engine>>,
    /// The engine that fades in, or after the fade the engine that went out.
    next: Option<Box<Engine>>,
    /// Tells if [`Self::next`] fades in.
    pub(super) fading: bool,
    /// The gain of the next engine, from 0 to 1.
    fade: f32,
    step: f32,
    output: Box<[[f32; BLOCK]; 2]>,
}

/// The parts of a patch device that do not come from the patch.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    /// The samples of the granular modules of an instrument.
    pub samples: Samples,
    /// The probes of the panel displays, or `None`.
    pub probes: Option<Arc<Probes>>,
}

impl Slot {
    fn new(patch: &Patch, program: &Program, rate: f32, knobs: &[f32], extras: &Extras) -> Self {
        let mut engine = Engine::new(program, rate, &extras.samples);
        for (index, value) in knobs.iter().enumerate() {
            engine.set_knob(index, *value);
        }
        if let Some(probes) = &extras.probes {
            engine.set_probes(program, Arc::clone(probes), &patch.display_sources());
        }
        Self {
            current: Some(Box::new(engine)),
            next: None,
            fading: false,
            fade: 0.0,
            step: 1.0 / (SWAP_SECONDS * rate).max(1.0),
            output: Box::new([[0.0; BLOCK]; 2]),
        }
    }

    /// Take the engine of `fresh` (see the module documentation). Does not allocate.
    fn take_from(&mut self, fresh: &mut Slot) {
        let Some(new) = fresh.current.as_deref_mut() else {
            return;
        };
        let latest = if self.fading {
            self.next.as_deref_mut()
        } else {
            self.current.as_deref_mut()
        };
        if let Some(latest) = latest
            && latest.key() == new.key()
        {
            latest.take_values(new);
            return;
        }
        // The engine that waits (or went out) goes back to the fresh slot.
        std::mem::swap(&mut self.next, &mut fresh.current);
        if let (Some(next), Some(current)) = (self.next.as_deref_mut(), self.current.as_deref()) {
            next.take_notes(current);
        }
        self.fading = true;
        self.fade = 0.0;
    }

    /// Call `change` for each engine that plays.
    fn each(&mut self, mut change: impl FnMut(&mut Engine)) {
        if let Some(engine) = self.current.as_deref_mut() {
            change(engine);
        }
        if self.fading
            && let Some(engine) = self.next.as_deref_mut()
        {
            change(engine);
        }
    }

    /// Process `frames` frames (at most [`BLOCK`]) into [`Self::output`]. An
    /// effect gives its input first with [`Self::set_input`].
    fn process(&mut self, frames: usize) {
        let frames = frames.min(BLOCK);
        let [left, right] = &mut *self.output;
        let Some(current) = self.current.as_deref_mut() else {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        };
        current.process(frames);
        let [cl, cr] = current.output();
        left[..frames].copy_from_slice(&cl[..frames]);
        right[..frames].copy_from_slice(&cr[..frames]);
        if !self.fading {
            return;
        }
        let Some(next) = self.next.as_deref_mut() else {
            self.fading = false;
            return;
        };
        next.process(frames);
        let [nl, nr] = next.output();
        for i in 0..frames {
            self.fade = (self.fade + self.step).min(1.0);
            left[i] += (nl[i] - left[i]) * self.fade;
            right[i] += (nr[i] - right[i]) * self.fade;
        }
        if self.fade >= 1.0 {
            // The old engine stays in `next` until the next change gives it to the UI thread.
            std::mem::swap(&mut self.current, &mut self.next);
            self.fading = false;
        }
    }

    /// Give the input of an effect for the next [`Self::process`].
    fn set_input(&mut self, frames: &[(f32, f32)]) {
        self.each(|engine| {
            let [left, right] = engine.input_mut();
            for (i, frame) in frames.iter().enumerate().take(BLOCK) {
                left[i] = frame.0;
                right[i] = frame.1;
            }
        });
    }

    fn free_running(&self) -> bool {
        self.current.as_deref().is_some_and(Engine::free_running)
    }

    fn active_voices(&self) -> usize {
        self.current.as_deref().map_or(0, Engine::active_voices)
    }
}

/// Make the program of `patch`, or silence if it does not compile. The
/// window and the console compile again to show the errors.
fn program_of(patch: &Patch, kind: PatchKind) -> Program {
    if patch.kind != kind {
        return Program::silent(kind);
    }
    compile(patch).unwrap_or_else(|_| Program::silent(kind))
}

/// A note event with its frame in the part of the block.
#[derive(Debug, Clone, Copy)]
enum Event {
    NoteOn(u8, u8),
    NoteOff(u8),
    Control(ControlKind, u16),
    ReleaseAll,
}

/// The "Sounder Patch" instrument.
pub struct PatchSynth {
    pub(super) slot: Slot,
    events: Box<[(usize, Event); MAX_EVENTS]>,
    event_count: usize,
    /// The frames since the last [`Instrument::render_block`].
    pending: usize,
}

impl PatchSynth {
    /// Make the instrument of `patch` at `rate` Hz with the knob values
    /// `params` (the device parameters). An effect patch or a patch with
    /// errors is silent. Call this on the UI thread.
    pub fn new(patch: &Patch, rate: f32, params: &[f32]) -> Self {
        Self::with_extras(patch, rate, params, &Extras::default())
    }

    /// Make the instrument like [`Self::new`], with the samples and the probes of `extras`.
    pub fn with_extras(patch: &Patch, rate: f32, params: &[f32], extras: &Extras) -> Self {
        let program = program_of(patch, PatchKind::Instrument);
        Self {
            slot: Slot::new(patch, &program, rate, params, extras),
            events: Box::new([(0, Event::ReleaseAll); MAX_EVENTS]),
            event_count: 0,
            pending: 0,
        }
    }

    /// Take the program of `fresh`, a new instance of the same device after
    /// a change (see the module documentation). Does not allocate.
    pub fn take_from(&mut self, fresh: &mut PatchSynth) {
        self.slot.take_from(&mut fresh.slot);
    }

    /// Keep an event for its frame, or apply it now if the list is full.
    fn push(&mut self, event: Event) {
        if let Some(place) = self.events.get_mut(self.event_count) {
            *place = (self.pending, event);
            self.event_count += 1;
        } else {
            self.apply(event);
        }
    }

    fn apply(&mut self, event: Event) {
        self.slot.each(|engine| match event {
            Event::NoteOn(pitch, velocity) => engine.note_on(pitch, velocity),
            Event::NoteOff(pitch) => engine.note_off(pitch),
            Event::Control(kind, value) => engine.control(kind, value),
            Event::ReleaseAll => engine.release_all(),
        });
    }

    /// Render `count` frames with the events at their frames, and add them to `out`.
    fn render(&mut self, out: &mut [(f32, f32)]) {
        let count = out.len();
        let mut position = 0;
        let mut next_event = 0;
        while position < count {
            while next_event < self.event_count && self.events[next_event].0 <= position {
                let event = self.events[next_event].1;
                self.apply(event);
                next_event += 1;
            }
            let until = if next_event < self.event_count {
                self.events[next_event].0.min(count)
            } else {
                count
            };
            let end = until.min(position + BLOCK).max(position + 1);
            self.slot.process(end - position);
            let [left, right] = &*self.slot.output;
            for (i, frame) in out[position..end].iter_mut().enumerate() {
                frame.0 += left[i];
                frame.1 += right[i];
            }
            position = end;
        }
        while next_event < self.event_count {
            let event = self.events[next_event].1;
            self.apply(event);
            next_event += 1;
        }
        self.event_count = 0;
    }
}

impl Device for PatchSynth {
    fn set_param(&mut self, index: usize, value: f32) {
        if index < KNOBS {
            self.slot.each(|engine| engine.set_knob(index, value));
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.pending = 0;
        self.render(&mut frame);
        frame[0]
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.slot.each(|engine| engine.set_transport(transport));
    }

    fn reset(&mut self) {
        self.push(Event::ReleaseAll);
    }

    fn device_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

impl Instrument for PatchSynth {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.push(Event::NoteOn(pitch, velocity));
    }

    fn note_off(&mut self, pitch: u8) {
        self.push(Event::NoteOff(pitch));
    }

    fn release_all(&mut self) {
        self.push(Event::ReleaseAll);
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.pending += 1;
        (0.0, 0.0)
    }

    fn render_block(&mut self, out: &mut [(f32, f32)]) {
        let count = self.pending.min(out.len());
        self.pending = 0;
        self.render(&mut out[..count]);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        self.push(Event::Control(kind, value));
    }

    fn can_sleep(&self) -> bool {
        !self.slot.free_running()
    }

    fn active_voices(&self) -> usize {
        self.slot.active_voices()
    }
}

/// The "Sounder Patch" effect.
pub struct PatchEffect {
    slot: Slot,
}

impl PatchEffect {
    /// Make the effect of `patch` at `rate` Hz with the knob values `params`
    /// (the device parameters). An instrument patch or a patch with errors
    /// gives silence. Call this on the UI thread.
    pub fn new(patch: &Patch, rate: f32, params: &[f32]) -> Self {
        Self::with_extras(patch, rate, params, &Extras::default())
    }

    /// Make the effect like [`Self::new`], with the probes of `extras`.
    pub fn with_extras(patch: &Patch, rate: f32, params: &[f32], extras: &Extras) -> Self {
        let program = program_of(patch, PatchKind::Effect);
        Self {
            slot: Slot::new(patch, &program, rate, params, extras),
        }
    }

    /// Take the program of `fresh`, a new instance of the same device after
    /// a change (see the module documentation). Does not allocate.
    pub fn take_from(&mut self, fresh: &mut PatchEffect) {
        self.slot.take_from(&mut fresh.slot);
    }
}

impl Device for PatchEffect {
    fn set_param(&mut self, index: usize, value: f32) {
        if index < KNOBS {
            self.slot.each(|engine| engine.set_knob(index, value));
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_frames(&mut frame);
        frame[0]
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        for part in frames.chunks_mut(BLOCK) {
            self.slot.set_input(part);
            self.slot.process(part.len());
            let [left, right] = &*self.slot.output;
            for (i, frame) in part.iter_mut().enumerate() {
                *frame = (left[i], right[i]);
            }
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.slot.each(|engine| engine.set_transport(transport));
    }

    fn device_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

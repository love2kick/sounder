//! The side of the engine for the UI thread.

use std::sync::Arc;

use rtrb::{Consumer, Producer};
use sounder_core::input::InputLink;

use super::messages::{Command, Status};
use crate::graph::RenderGraph;
use crate::midi::TimedMidi;

/// The UI thread side of the engine queues.
pub struct EngineHandle {
    pub(super) commands: Producer<Command>,
    pub(super) status: Consumer<Status>,
    pub(super) scope: Consumer<[f32; 2]>,
    pub(super) instrument_scope: Consumer<f32>,
    pub(super) returned: Consumer<Box<RenderGraph>>,
    pub(super) midi_input: Option<Producer<TimedMidi>>,
    pub(super) midi_output: Option<Consumer<TimedMidi>>,
    pub(super) input_link: Arc<InputLink>,
    pub(super) resample: Option<Consumer<f32>>,
}

impl EngineHandle {
    /// Take the reader side of the resample queue for a writer. The second
    /// call gives `None` until [`EngineHandle::put_resample`] gives it back.
    ///
    /// The queue has one stereo pair for each source of [`Command::Resample`],
    /// frame-major, at the engine sample rate.
    pub fn take_resample(&mut self) -> Option<Consumer<f32>> {
        self.resample.take()
    }

    /// Give back the reader side of the resample queue after a recording.
    pub fn put_resample(&mut self, consumer: Consumer<f32>) {
        self.resample = Some(consumer);
    }

    /// The link for the audio input stream: the input callback writes into
    /// it, and the engine monitors the input of the tracks from it.
    pub fn input_link(&self) -> Arc<InputLink> {
        Arc::clone(&self.input_link)
    }

    /// Send a command to the engine.
    ///
    /// # Errors
    ///
    /// Gives the command back if the command queue is full.
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| c)
    }

    /// The number of commands that the command queue can take now.
    pub fn free_commands(&self) -> usize {
        self.commands.slots()
    }

    /// Give the next status message, or `None` if the status queue is empty.
    pub fn pop_status(&mut self) -> Option<Status> {
        self.status.pop().ok()
    }

    /// Move all frames of the spectrum queue to the end of `out`.
    ///
    /// The frames are the left and the right output of the device of [`Command::SetScope`]. A
    /// tuner gives its input.
    pub fn read_scope(&mut self, out: &mut Vec<[f32; 2]>) {
        let count = self.scope.slots();
        if let Ok(chunk) = self.scope.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            out.extend_from_slice(first);
            out.extend_from_slice(second);
            chunk.commit_all();
        }
    }

    /// Move all samples of the instrument scope queue to the end of `out`.
    ///
    /// The samples are the mono output of the instrument of [`Command::SetInstrumentScope`].
    pub fn read_instrument_scope(&mut self, out: &mut Vec<f32>) {
        let count = self.instrument_scope.slots();
        if let Ok(chunk) = self.instrument_scope.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            out.extend_from_slice(first);
            out.extend_from_slice(second);
            chunk.commit_all();
        }
    }

    /// Give the next old render graph that the engine replaced.
    ///
    /// Drop the returned graphs in the UI thread: thus the audio thread never frees memory.
    pub fn pop_returned(&mut self) -> Option<Box<RenderGraph>> {
        self.returned.pop().ok()
    }

    /// Take the producer of the MIDI input queue. The second call gives `None`.
    ///
    /// The timestamps must come from the clock of the engine (see [`Engine::set_midi_clock`](super::Engine::set_midi_clock)).
    pub fn take_midi_input(&mut self) -> Option<Producer<TimedMidi>> {
        self.midi_input.take()
    }

    /// Take the consumer of the MIDI output queue. The second call gives `None`.
    ///
    /// Each message has the time to send it, in nanoseconds of the MIDI clock.
    pub fn take_midi_output(&mut self) -> Option<Consumer<TimedMidi>> {
        self.midi_output.take()
    }
}

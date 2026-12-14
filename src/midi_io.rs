//! MIDI input and output for the controller.
//!
//! - Notes from a MIDI device, the computer keyboard and the console go into
//!   the MIDI input queue of the engine, with a timestamp from the MIDI clock.
//!   Several threads share the queue producer behind a mutex. The audio
//!   thread only reads the consumer, without a lock.
//! - Controller messages (CC) from a MIDI device go to the controller, for MIDI learn.
//! - The output thread sends the note messages of the engine to the MIDI output
//!   device at their times.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rtrb::{Consumer, Producer};
use sounder_engine::{EngineHandle, MidiClock, MidiMessage, TimedMidi};
use sounder_io::midi::{MidiInputDevice, MidiOutputDevice, MidiPort};

/// The sleep time of the output thread between two checks of the queue.
const OUTPUT_POLL: Duration = Duration::from_millis(1);

/// A controller message from a MIDI device: channel, controller number, value.
pub type ControlChange = (u8, u8, u8);

/// The MIDI connections of the controller. Drop it to close the ports and stop the output thread.
pub struct MidiIo {
    clock: MidiClock,
    input_queue: Arc<Mutex<Option<Producer<TimedMidi>>>>,
    output_queue: Arc<Mutex<Option<Consumer<TimedMidi>>>>,
    output: Arc<Mutex<Option<MidiOutputDevice>>>,
    input: Option<MidiInputDevice>,
    controls_tx: Sender<ControlChange>,
    controls_rx: Receiver<ControlChange>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MidiIo {
    /// Start the output thread. No port is open yet.
    pub fn new() -> Self {
        let clock = MidiClock::new();
        let output_queue: Arc<Mutex<Option<Consumer<TimedMidi>>>> = Arc::default();
        let output: Arc<Mutex<Option<MidiOutputDevice>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (queue, output, stop) = (output_queue.clone(), output.clone(), stop.clone());
            thread::Builder::new()
                .name("sounder-midi-out".into())
                .spawn(move || run_output(&clock, &queue, &output, &stop))
                .map_err(|error| tracing::warn!(%error, "Cannot start the MIDI output thread"))
                .ok()
        };
        let (controls_tx, controls_rx) = mpsc::channel();
        Self {
            clock,
            input_queue: Arc::default(),
            output_queue,
            output,
            input: None,
            controls_tx,
            controls_rx,
            stop,
            thread,
        }
    }

    /// The clock of all MIDI timestamps. The engine must use it.
    pub fn clock(&self) -> MidiClock {
        self.clock
    }

    /// Connect the MIDI queues of a new engine.
    pub fn connect_engine(&self, engine: &mut EngineHandle) {
        if let Ok(mut queue) = self.input_queue.lock() {
            *queue = engine.take_midi_input();
        }
        if let Ok(mut queue) = self.output_queue.lock() {
            *queue = engine.take_midi_output();
        }
    }

    /// Send a message to the engine now, as if it came from a MIDI device.
    pub fn send_input(&self, message: MidiMessage) {
        push_input(&self.input_queue, self.clock.now(), message);
    }

    /// Open a MIDI input port, or close the input (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_input(&mut self, id: Option<&str>) -> Result<(), String> {
        self.input = None;
        let Some(id) = id else {
            return Ok(());
        };
        let (queue, controls, clock) = (
            self.input_queue.clone(),
            self.controls_tx.clone(),
            self.clock,
        );
        let device = MidiInputDevice::open(id, move |bytes| {
            let time = clock.now();
            match MidiMessage::parse(bytes) {
                Some(MidiMessage::ControlChange {
                    channel,
                    controller,
                    value,
                }) => {
                    // The receiver is gone only when Sounder stops.
                    let _ = controls.send((channel, controller, value));
                }
                Some(message) => push_input(&queue, time, message),
                None => {}
            }
        })
        .map_err(|error| error.to_string())?;
        self.input = Some(device);
        Ok(())
    }

    /// Open a MIDI output port, or close the output (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened.
    pub fn open_output(&mut self, id: Option<&str>) -> Result<(), String> {
        let device = id
            .map(MidiOutputDevice::open)
            .transpose()
            .map_err(|error| error.to_string())?;
        if let Ok(mut output) = self.output.lock() {
            *output = device;
        }
        Ok(())
    }

    /// The open input port, or `None`.
    pub fn input_port(&self) -> Option<&MidiPort> {
        self.input.as_ref().map(MidiInputDevice::port)
    }

    /// The open output port, or `None`.
    pub fn output_port(&self) -> Option<MidiPort> {
        self.output
            .lock()
            .ok()
            .and_then(|output| output.as_ref().map(|device| device.port().clone()))
    }

    /// Give the controller messages from the MIDI input since the last call.
    pub fn take_controls(&self) -> Vec<ControlChange> {
        self.controls_rx.try_iter().collect()
    }
}

impl Default for MidiIo {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MidiIo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn push_input(queue: &Mutex<Option<Producer<TimedMidi>>>, time: u64, message: MidiMessage) {
    if let Ok(mut queue) = queue.lock()
        && let Some(producer) = queue.as_mut()
    {
        // A full queue drops the message: the engine does not run.
        let _ = producer.push(TimedMidi { time, message });
    }
}

/// The loop of the output thread: send each message when its time comes.
fn run_output(
    clock: &MidiClock,
    queue: &Mutex<Option<Consumer<TimedMidi>>>,
    output: &Mutex<Option<MidiOutputDevice>>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        let now = clock.now();
        if let Ok(mut queue) = queue.lock()
            && let Some(consumer) = queue.as_mut()
        {
            while let Ok(message) = consumer.peek().copied() {
                if message.time > now {
                    break;
                }
                let _ = consumer.pop();
                if let Ok(mut output) = output.lock()
                    && let Some(device) = output.as_mut()
                    && let Err(error) = device.send(&message.message.to_bytes())
                {
                    tracing::debug!(%error, "MIDI output message dropped");
                }
            }
        }
        thread::sleep(OUTPUT_POLL);
    }
}

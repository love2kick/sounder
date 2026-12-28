//! MIDI input and output for the controller.
//!
//! - Sounder can open more than one input port and more than one output
//!   port. Each open port has a fixed index while it is open: the engine
//!   routes the messages of the tracks by this index. A closed port leaves an
//!   empty place, so the indices of the other ports do not change.
//! - Notes, controller data and pressure from a MIDI device, the computer
//!   keyboard and the console go into the MIDI input queue of the engine,
//!   with a timestamp from the MIDI clock and the index of the input port.
//!   Several threads share the queue producer behind a mutex. The audio
//!   thread only reads the consumer, without a lock.
//! - Controller messages (CC) also go to the controller, for MIDI learn. A
//!   controller or a note with a MIDI learn connection does not go to the
//!   engine, and while MIDI learn waits, no controller goes to the engine,
//!   and for a button also no new note (see `learned.rs`). MIDI Machine
//!   Control messages go only to the controller.
//! - Clock, start, stop, continue and song position messages go to the
//!   controller, which can follow an external clock.
//! - `watch.rs` looks for new ports on its own thread, `choices.rs` tells which ports open by
//!   themselves, `inputs.rs` opens them on their own threads.
//! - The output thread sends the messages of the engine to the output ports at their times.

mod activity;
mod choices;
mod inputs;
mod learned;
mod system;
#[cfg(test)]
pub mod test_system;
mod watch;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rtrb::{Consumer, Producer};
use sounder_engine::{ALL_PORTS, EngineHandle, MidiClock, MidiMessage, TimedMidi};
use sounder_io::midi::{MidiOutputDevice, MidiPort};
use sounder_model::MidiSource;

use activity::{Activity, Held};
pub use choices::{MidiChoices, PortState};
use inputs::{Inputs, Opened};
pub use learned::{ControlEvent, LearnWait, clock_button};
use learned::{Learned, TakenNotes, machine_button};
use system::{ComputerMidi, InputCallback};
pub use system::{MidiSystem, PortLists};
pub use watch::PortWatch;

/// The sleep time of the output thread between two checks of the queue.
const OUTPUT_POLL: Duration = Duration::from_millis(1);

/// The sleep time of the output thread while no output port is open.
const IDLE_OUTPUT_POLL: Duration = Duration::from_millis(20);

/// The largest number of open input ports and of open output ports.
pub const MAX_PORTS: usize = 32;

/// The input port index of the notes from the computer keyboard and the console: after the device ports.
pub const KEYBOARD_PORT: u8 = MAX_PORTS as u8;

/// A clock message from a MIDI device: the time on the MIDI clock in
/// nanoseconds, the input port index and the message.
pub type SyncMessage = (u64, u8, MidiMessage);

/// The open output ports, by index.
type Outputs = Arc<Mutex<Vec<Option<MidiOutputDevice>>>>;

/// The MIDI connections of the controller. Drop it to close the ports and stop the output thread.
pub struct MidiIo {
    clock: MidiClock,
    input_queue: Arc<Mutex<Option<Producer<TimedMidi>>>>,
    output_queue: Arc<Mutex<Option<Consumer<TimedMidi>>>>,
    outputs: Outputs,
    /// Lists and opens the input ports.
    system: Arc<dyn MidiSystem>,
    inputs: Inputs,
    activity: Arc<Activity>,
    learned: Arc<Learned>,
    controls_tx: Sender<ControlEvent>,
    controls_rx: Receiver<ControlEvent>,
    sync_tx: Sender<SyncMessage>,
    sync_rx: Receiver<SyncMessage>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Wakes the window for a control change or a clock message.
    wake: sounder_core::wake::Wake,
}

impl MidiIo {
    /// Start the output thread. No port is open yet.
    pub fn new() -> Self {
        let clock = MidiClock::new();
        let output_queue: Arc<Mutex<Option<Consumer<TimedMidi>>>> = Arc::default();
        let outputs: Outputs = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (queue, outputs, stop) = (output_queue.clone(), outputs.clone(), stop.clone());
            thread::Builder::new()
                .name("sounder-midi-out".into())
                .spawn(move || run_output(&clock, &queue, &outputs, &stop))
                .map_err(|error| tracing::warn!(%error, "Cannot start the MIDI output thread"))
                .ok()
        };
        let (controls_tx, controls_rx) = mpsc::channel();
        let (sync_tx, sync_rx) = mpsc::channel();
        Self {
            clock,
            input_queue: Arc::default(),
            output_queue,
            outputs,
            system: Arc::new(ComputerMidi),
            inputs: Inputs::default(),
            activity: Arc::default(),
            wake: sounder_core::wake::Wake::default(),
            learned: Arc::default(),
            controls_tx,
            controls_rx,
            sync_tx,
            sync_rx,
            stop,
            thread,
        }
    }

    /// Set the signal that wakes the window. The input ports opened after
    /// this call wake the window for each control change and clock message.
    pub fn set_wake(&mut self, wake: sounder_core::wake::Wake) {
        self.wake = wake;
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

    /// Send a message to the engine now, from the computer keyboard port ([`KEYBOARD_PORT`]).
    pub fn send_input(&self, message: MidiMessage) {
        push_input(&self.input_queue, self.clock.now(), KEYBOARD_PORT, message);
    }

    /// Open a MIDI input port by its ID and wait for the driver. A port that is already open or
    /// opens now stays as it is.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened or all places are used.
    pub fn open_input(&mut self, id: &str) -> Result<(), String> {
        if self.inputs.want(id) {
            return Ok(());
        }
        let index = self.inputs.free_place()?;
        let held = Held::default();
        let input = (self.system).open_input(id, self.input_callback(index as u8, held.clone()))?;
        self.inputs.put(index, input, held);
        Ok(())
    }

    /// Open a MIDI input port on its own thread. [`MidiIo::finish_inputs`] gives the result.
    ///
    /// # Errors
    ///
    /// Gives a message if all places are used or no thread starts.
    pub fn start_input(&mut self, port: &MidiPort) -> Result<(), String> {
        if self.inputs.want(&port.id) {
            return Ok(());
        }
        let index = self.inputs.free_place()?;
        let held = Held::default();
        let callback = self.input_callback(index as u8, held.clone());
        let (system, wake) = (Arc::clone(&self.system), self.wake.clone());
        self.inputs
            .start(index, port, system, (callback, held), wake)
    }

    /// Give the input ports that opened on their threads since the last call, and the errors.
    pub fn finish_inputs(&mut self) -> Vec<Opened> {
        self.inputs.finish()
    }

    /// Make the function that gets the messages of the input port with the index `port`.
    fn input_callback(&self, port: u8, held: Held) -> InputCallback {
        let (queue, controls, sync, learned, clock, wake) = (
            self.input_queue.clone(),
            self.controls_tx.clone(),
            self.sync_tx.clone(),
            self.learned.clone(),
            self.clock,
            self.wake.clone(),
        );
        let activity = Arc::clone(&self.activity);
        let mut taken = TakenNotes::default();
        Box::new(move |bytes| {
            let time = clock.now();
            if activity.message(port, bytes, time) {
                wake.wake();
            }
            let to_tracks = |message| {
                held.follow(message);
                if activity.to_tracks(port, message) {
                    wake.wake();
                }
                push_input(&queue, time, port, message);
            };
            // The receivers are gone only when Sounder stops.
            let send_control = |(source, value)| {
                let _ = controls.send(ControlEvent {
                    time,
                    port,
                    source,
                    value,
                });
                wake.wake();
            };
            if let Some(button) = machine_button(bytes) {
                return send_control(button);
            }
            let Some(message) = MidiMessage::parse(bytes) else {
                return;
            };
            if let Some(note) = taken.take(&learned, message) {
                return send_control(note);
            }
            match message {
                MidiMessage::ControlChange {
                    channel,
                    controller,
                    value,
                } => {
                    send_control((MidiSource::Control(channel, controller), value));
                    if !learned.takes_control(channel, controller) {
                        to_tracks(message);
                    }
                }
                MidiMessage::Clock
                | MidiMessage::Start
                | MidiMessage::Continue
                | MidiMessage::Stop
                | MidiMessage::SongPosition(_) => {
                    let _ = sync.send((time, port, message));
                    wake.wake();
                }
                _ => to_tracks(message),
            }
        })
    }

    /// Close a MIDI input port by its ID and end its notes. A port that is not open does nothing.
    pub fn close_input(&mut self, id: &str) {
        self.end_input(id, false);
    }

    /// Close an input port whose device is gone, and end its notes.
    pub fn lose_input(&mut self, id: &str) {
        self.end_input(id, true);
    }

    fn end_input(&mut self, id: &str, gone: bool) {
        for (index, ends) in self.inputs.close(id, gone) {
            for message in ends {
                push_input(&self.input_queue, self.clock.now(), index as u8, message);
            }
            self.activity.forget(index);
        }
    }

    /// Start the thread that looks for new ports.
    pub fn watch_ports(&self) -> Option<PortWatch> {
        PortWatch::start(Arc::clone(&self.system), self.wake.clone())
    }

    /// Read the lists of ports now.
    ///
    /// # Errors
    ///
    /// Gives a message if the system has no MIDI support.
    pub fn read_ports(&self) -> Result<PortLists, String> {
        self.system.scanner()()
    }

    /// The IDs of the input ports that are open or open now.
    pub fn busy_inputs(&self) -> Vec<String> {
        self.inputs.busy()
    }

    /// Tell if an input port opens on its thread now.
    pub fn is_opening(&self) -> bool {
        self.inputs.is_opening()
    }

    /// Tell the input threads if the window shows the lights of the ports.
    pub fn show_lights(&self, shown: bool) {
        self.activity.shown.store(shown, Ordering::Relaxed);
    }

    /// Give the rest of the light time of an input port, or `None` for a dark light.
    pub fn light(&self, id: &str) -> Option<Duration> {
        let (index, _) = self.inputs.open().find(|(_, port)| port.id == id)?;
        self.activity
            .light(index, self.clock.now())
            .map(Duration::from_nanos)
    }

    /// Tell the input threads if a note is news because no track plays it.
    pub fn want_note(&self, wanted: bool) {
        self.activity.wants_note.store(wanted, Ordering::Relaxed);
    }

    /// Give the port of a wanted note since the last call.
    pub fn take_note(&self) -> Option<MidiPort> {
        let index = usize::from(self.activity.take_note()?);
        let mut open = self.inputs.open();
        open.find(|(other, _)| *other == index)
            .map(|(_, port)| port.clone())
    }

    /// Give the messages of the input ports to the queue of a test.
    #[cfg(test)]
    pub fn set_input_queue(&self, queue: Producer<TimedMidi>) {
        *self
            .input_queue
            .lock()
            .expect("no test stops with the lock") = Some(queue);
    }

    /// Use the ports of a test in place of the ports of the computer.
    #[cfg(test)]
    pub fn set_system(&mut self, system: Arc<dyn MidiSystem>) {
        self.system = system;
    }

    /// Open a MIDI output port by its ID. A port that is already open stays open.
    ///
    /// # Errors
    ///
    /// Gives a message if the port cannot be opened or all places are used.
    pub fn open_output(&mut self, id: &str) -> Result<(), String> {
        if self.output_ports().iter().any(|p| p.id == id) {
            return Ok(());
        }
        let device = MidiOutputDevice::open(id).map_err(|error| error.to_string())?;
        let mut outputs = self
            .outputs
            .lock()
            .map_err(|_| "The MIDI output thread stopped.".to_owned())?;
        let index = free_place(&outputs)?;
        place(&mut outputs, index, device);
        Ok(())
    }

    /// Close a MIDI output port by its ID. A port that is not open does nothing.
    pub fn close_output(&mut self, id: &str) {
        if let Ok(mut outputs) = self.outputs.lock() {
            for place in outputs.iter_mut() {
                if place.as_ref().is_some_and(|d| d.port().id == id) {
                    *place = None;
                }
            }
        }
    }

    /// The open input ports.
    pub fn input_ports(&self) -> Vec<MidiPort> {
        self.inputs.open().map(|(_, port)| port.clone()).collect()
    }

    /// The open output ports.
    pub fn output_ports(&self) -> Vec<MidiPort> {
        self.outputs
            .lock()
            .map(|outputs| outputs.iter().flatten().map(|d| d.port().clone()).collect())
            .unwrap_or_default()
    }

    /// The names of the input ports by index: an empty name for an empty place.
    pub fn input_names(&self) -> Vec<String> {
        self.inputs.names()
    }

    /// The names of the output ports by index: an empty name for an empty place.
    pub fn output_names(&self) -> Vec<String> {
        self.outputs
            .lock()
            .map(|outputs| {
                names(
                    outputs
                        .iter()
                        .map(|d| d.as_ref().map(MidiOutputDevice::port)),
                )
            })
            .unwrap_or_default()
    }

    /// Give the messages for MIDI learn from the MIDI inputs since the last call.
    pub fn take_controls(&self) -> Vec<ControlEvent> {
        self.controls_rx.try_iter().collect()
    }

    /// Give the clock messages from the MIDI inputs since the last call.
    pub fn take_sync(&self) -> Vec<SyncMessage> {
        self.sync_rx.try_iter().collect()
    }

    /// Put a message of a MIDI device into the queue of MIDI learn, as an input port does.
    #[cfg(test)]
    pub fn receive_for_tests(&self, source: MidiSource, value: u8) {
        let event = ControlEvent {
            time: self.clock.now(),
            port: 0,
            source,
            value,
        };
        self.controls_tx
            .send(event)
            .expect("the receiver is in `self`");
    }

    /// Tell the input threads which sources MIDI learn uses, and what it waits for.
    pub fn set_learned(&self, sources: impl Iterator<Item = MidiSource>, wait: LearnWait) {
        self.learned.set(sources, wait);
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

/// Give the index of the first empty place, or of a new place at the end.
fn free_place<T>(places: &[Option<T>]) -> Result<usize, String> {
    match places.iter().position(Option::is_none) {
        Some(index) => Ok(index),
        None if places.len() < MAX_PORTS => Ok(places.len()),
        None => Err(format!("Sounder opens at most {MAX_PORTS} ports.")),
    }
}

/// Put a device at an index from [`free_place`].
fn place<T>(places: &mut Vec<Option<T>>, index: usize, device: T) {
    if index == places.len() {
        places.push(Some(device));
    } else {
        places[index] = Some(device);
    }
}

fn names<'a>(ports: impl Iterator<Item = Option<&'a MidiPort>>) -> Vec<String> {
    ports
        .map(|port| port.map_or_else(String::new, |p| p.name.clone()))
        .collect()
}

fn push_input(
    queue: &Mutex<Option<Producer<TimedMidi>>>,
    time: u64,
    port: u8,
    message: MidiMessage,
) {
    if let Ok(mut queue) = queue.lock()
        && let Some(producer) = queue.as_mut()
    {
        // A full queue drops the message: the engine does not run.
        let _ = producer.push(TimedMidi {
            time,
            message,
            port,
        });
    }
}

/// The loop of the output thread: send each message when its time comes.
fn run_output(
    clock: &MidiClock,
    queue: &Mutex<Option<Consumer<TimedMidi>>>,
    outputs: &Mutex<Vec<Option<MidiOutputDevice>>>,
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
                let Ok(mut outputs) = outputs.lock() else {
                    continue;
                };
                let bytes = message.message.to_bytes();
                for (index, device) in outputs.iter_mut().enumerate() {
                    let Some(device) = device else {
                        continue;
                    };
                    if (message.port == ALL_PORTS || usize::from(message.port) == index)
                        && let Err(error) = device.send(bytes.as_slice())
                    {
                        tracing::debug!(%error, "MIDI output message dropped");
                    }
                }
            }
        }
        thread::sleep(output_poll(outputs));
    }
}

/// Give the sleep time of the output thread: short while a port is open,
/// long while no port is open (the messages go nowhere then).
fn output_poll(outputs: &Mutex<Vec<Option<MidiOutputDevice>>>) -> Duration {
    let open = outputs
        .lock()
        .map(|outputs| outputs.iter().any(Option::is_some))
        .unwrap_or(false);
    if open { OUTPUT_POLL } else { IDLE_OUTPUT_POLL }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_places_are_used_again() {
        let mut places: Vec<Option<u8>> = Vec::new();
        for value in 0..3 {
            let index = free_place(&places).unwrap();
            place(&mut places, index, value);
        }
        places[1] = None;
        assert_eq!(free_place(&places), Ok(1));
        let full: Vec<Option<u8>> = vec![Some(0); MAX_PORTS];
        assert!(free_place(&full).is_err());
    }
}

//! The places of the MIDI input ports: open ports, and ports that open on their own thread.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use sounder_core::wake::Wake;
use sounder_engine::MidiMessage;
use sounder_io::midi::MidiPort;

use super::MAX_PORTS;
use super::activity::Held;
use super::system::{InputCallback, MidiSystem, OpenInput};

/// What is at the place of a port index.
#[derive(Default)]
enum Place {
    #[default]
    Empty,
    /// The port opens on its own thread. `wanted` is `false` if nobody wants it any more: the
    /// place stays taken until the driver answers.
    Opening {
        port: MidiPort,
        wanted: bool,
    },
    Open {
        input: OpenInput,
        held: Held,
    },
}

/// The answer of a thread that opens a port: the index, the port and what holds its notes.
type Answer = (usize, Result<OpenInput, String>, Held);

/// The end of an open on its own thread: the port, or the port and the message of the error.
pub type Opened = Result<MidiPort, (MidiPort, String)>;

/// The input ports by index. An index stays the same while its port is open.
pub struct Inputs {
    places: Vec<Place>,
    sender: Sender<Answer>,
    answers: Receiver<Answer>,
}

impl Default for Inputs {
    fn default() -> Self {
        let (sender, answers) = mpsc::channel();
        Self {
            places: Vec::new(),
            sender,
            answers,
        }
    }
}

impl Inputs {
    /// Tell if a port is open or opens now. A port that still opens and that nobody wanted any
    /// more is wanted again.
    pub fn want(&mut self, id: &str) -> bool {
        for place in &mut self.places {
            if let Place::Opening { port, wanted } = place
                && port.id == id
            {
                *wanted = true;
            }
        }
        self.busy().iter().any(|busy| busy == id)
    }

    /// The IDs of the ports that are open or open now.
    pub fn busy(&self) -> Vec<String> {
        let id = |place: &Place| match place {
            Place::Opening { port, wanted: true } => Some(port.id.clone()),
            Place::Open { input, .. } => Some(input.port.id.clone()),
            _ => None,
        };
        self.places.iter().filter_map(id).collect()
    }

    /// Tell if a port opens now.
    pub fn is_opening(&self) -> bool {
        let opens = |place: &Place| matches!(place, Place::Opening { wanted: true, .. });
        self.places.iter().any(opens)
    }

    /// The open ports with their index.
    pub fn open(&self) -> impl Iterator<Item = (usize, &MidiPort)> {
        let places = self.places.iter().enumerate();
        places.filter_map(|(index, place)| match place {
            Place::Open { input, .. } => Some((index, &input.port)),
            _ => None,
        })
    }

    /// The names of the open ports by index: an empty name for another place.
    pub fn names(&self) -> Vec<String> {
        let mut names = vec![String::new(); self.places.len()];
        for (index, port) in self.open() {
            names[index].clone_from(&port.name);
        }
        names
    }

    /// Give the index for a new port.
    ///
    /// # Errors
    ///
    /// Gives a message if all places are used.
    pub fn free_place(&mut self) -> Result<usize, String> {
        let free = |place: &Place| matches!(place, Place::Empty);
        if let Some(index) = self.places.iter().position(free) {
            return Ok(index);
        }
        if self.places.len() == MAX_PORTS {
            return Err(format!("Sounder opens at most {MAX_PORTS} ports."));
        }
        self.places.push(Place::Empty);
        Ok(self.places.len() - 1)
    }

    /// Put an open port at the place `index`.
    pub fn put(&mut self, index: usize, input: OpenInput, held: Held) {
        self.places[index] = Place::Open { input, held };
    }

    /// Open `port` for the place `index` on its own thread: a driver that hangs stops only this
    /// thread. `wake` tells the end.
    ///
    /// # Errors
    ///
    /// Gives a message if the system cannot start a thread.
    pub fn start(
        &mut self,
        index: usize,
        port: &MidiPort,
        system: Arc<dyn MidiSystem>,
        (callback, held): (InputCallback, Held),
        wake: Wake,
    ) -> Result<(), String> {
        let (sender, id) = (self.sender.clone(), port.id.clone());
        std::thread::Builder::new()
            .name("sounder-midi-open".into())
            .spawn(move || {
                let input = system.open_input(&id, callback);
                // The receiver is gone only when Sounder stops.
                let _ = sender.send((index, input, held));
                wake.wake();
            })
            .map_err(|error| error.to_string())?;
        self.places[index] = Place::Opening {
            port: port.clone(),
            wanted: true,
        };
        Ok(())
    }

    /// Take the answers of the threads. Give the ports that are open now and the errors.
    pub fn finish(&mut self) -> Vec<Opened> {
        let mut ends = Vec::new();
        while let Ok((index, answer, held)) = self.answers.try_recv() {
            let Place::Opening { port, wanted } = std::mem::take(&mut self.places[index]) else {
                continue;
            };
            match answer {
                Ok(input) if wanted => {
                    self.put(index, input, held);
                    ends.push(Ok(port));
                }
                Ok(input) => drop_aside(input),
                Err(text) if wanted => ends.push(Err((port, text))),
                Err(_) => {}
            }
        }
        ends
    }

    /// Close the port `id`. Give the index and the messages that end its notes for each open port.
    /// `gone` tells that the device is not there: then the close runs on its own thread.
    pub fn close(&mut self, id: &str, gone: bool) -> Vec<(usize, Vec<MidiMessage>)> {
        let mut ends = Vec::new();
        for (index, place) in self.places.iter_mut().enumerate() {
            match place {
                Place::Opening { port, wanted } if port.id == id => *wanted = false,
                Place::Open { input, .. } if input.port.id == id => {
                    if let Place::Open { input, held } = std::mem::take(place) {
                        if gone {
                            drop_aside(input);
                        } else {
                            drop(input);
                        }
                        ends.push((index, held.take_ends()));
                    }
                }
                _ => {}
            }
        }
        ends
    }
}

/// Close a port on its own thread: the driver of a device that is gone can take a long time.
fn drop_aside(input: OpenInput) {
    let thread = std::thread::Builder::new().name("sounder-midi-close".into());
    if let Err(error) = thread.spawn(move || drop(input)) {
        // The closure is gone, and the port with it.
        tracing::warn!(%error, "Cannot start a thread to close a MIDI port");
    }
}

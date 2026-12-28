//! What the input threads know about MIDI learn: which messages go only to the controller.
//!
//! A message that MIDI learn uses does not go to the engine: a mapped note plays no instrument.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use sounder_engine::MidiMessage;
use sounder_model::MidiSource;

/// The value of a message that has none: a pressed button.
const PRESSED: u8 = 127;

/// A message from a MIDI device for MIDI learn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlEvent {
    /// The time on the MIDI clock in nanoseconds.
    pub time: u64,
    /// The index of the input port.
    pub port: u8,
    /// The controller, the note or the transport message.
    pub source: MidiSource,
    /// The value of the controller, the velocity of the note (0 at its end), or 127.
    pub value: u8,
}

/// What MIDI learn waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LearnWait {
    /// Nothing.
    #[default]
    Nothing,
    /// A controller for a value.
    Value,
    /// A controller, a note or a transport message for a button.
    Button,
}

/// One bit for each channel and number.
type Bits = [AtomicU64; 32];

fn index(channel: u8, number: u8) -> usize {
    usize::from(channel & 0x0f) * 128 + usize::from(number & 0x7f)
}

fn has(bits: &Bits, channel: u8, number: u8) -> bool {
    let index = index(channel, number);
    bits[index / 64].load(Ordering::Relaxed) & (1 << (index % 64)) != 0
}

/// The controllers and the notes that MIDI learn uses.
#[derive(Debug, Default)]
pub(super) struct Learned {
    controls: Bits,
    notes: Bits,
    /// The [`LearnWait`] as a number.
    waiting: AtomicU8,
}

impl Learned {
    /// Set the sources that MIDI learn uses, and what it waits for.
    pub(super) fn set(&self, sources: impl Iterator<Item = MidiSource>, wait: LearnWait) {
        let (mut controls, mut notes) = ([0u64; 32], [0u64; 32]);
        for source in sources {
            let (bits, index) = match source {
                MidiSource::Control(channel, number) => (&mut controls, index(channel, number)),
                MidiSource::Note(channel, pitch) => (&mut notes, index(channel, pitch)),
                _ => continue,
            };
            bits[index / 64] |= 1 << (index % 64);
        }
        for (stored, new) in [(&self.controls, controls), (&self.notes, notes)] {
            for (stored, value) in stored.iter().zip(new) {
                stored.store(value, Ordering::Relaxed);
            }
        }
        self.waiting.store(wait as u8, Ordering::Relaxed);
    }

    /// Tell if a controller message goes only to MIDI learn.
    pub(super) fn takes_control(&self, channel: u8, controller: u8) -> bool {
        self.waiting.load(Ordering::Relaxed) != LearnWait::Nothing as u8
            || has(&self.controls, channel, controller)
    }

    /// Tell if a new note goes only to MIDI learn.
    fn takes_note(&self, channel: u8, pitch: u8) -> bool {
        self.waiting.load(Ordering::Relaxed) == LearnWait::Button as u8
            || has(&self.notes, channel, pitch)
    }
}

/// The notes of one input port that MIDI learn took. The end of a note goes where its start went,
/// also if the connections changed between them: no note hangs.
#[derive(Debug, Default)]
pub(super) struct TakenNotes([u64; 32]);

impl TakenNotes {
    /// Give the event of a note that goes only to MIDI learn, as (source, velocity), or `None`.
    pub(super) fn take(
        &mut self,
        learned: &Learned,
        message: MidiMessage,
    ) -> Option<(MidiSource, u8)> {
        let (channel, pitch, velocity) = match message {
            MidiMessage::NoteOn {
                channel,
                pitch,
                velocity,
            } => (channel, pitch, velocity),
            MidiMessage::NoteOff { channel, pitch, .. } => (channel, pitch, 0),
            _ => return None,
        };
        let index = index(channel, pitch);
        let (word, bit) = (&mut self.0[index / 64], 1 << (index % 64));
        let taken = if velocity > 0 {
            learned.takes_note(channel, pitch)
        } else {
            *word & bit != 0
        };
        if taken && velocity > 0 {
            *word |= bit;
        } else {
            *word &= !bit;
        }
        taken.then_some((MidiSource::Note(channel, pitch), velocity))
    }
}

/// Give the source and the value of a message with no channel that MIDI learn can connect: a
/// transport message of the MIDI clock.
pub fn clock_button(message: MidiMessage) -> Option<(MidiSource, u8)> {
    let source = match message {
        MidiMessage::Start => MidiSource::Start,
        MidiMessage::Stop => MidiSource::Stop,
        MidiMessage::Continue => MidiSource::Continue,
        _ => return None,
    };
    Some((source, PRESSED))
}

/// Give the source and the value of a MIDI Machine Control message.
pub(super) fn machine_button(bytes: &[u8]) -> Option<(MidiSource, u8)> {
    MidiSource::from_machine_control(bytes).map(|source| (source, PRESSED))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(pitch: u8) -> MidiMessage {
        MidiMessage::NoteOn {
            channel: 0,
            pitch,
            velocity: 90,
        }
    }

    fn off(pitch: u8) -> MidiMessage {
        MidiMessage::NoteOff {
            channel: 0,
            pitch,
            velocity: 64,
        }
    }

    #[test]
    fn learned_controls_and_waiting_take_messages() {
        let learned = Learned::default();
        assert!(!learned.takes_control(0, 7));
        let sources = [MidiSource::Control(0, 7), MidiSource::Control(15, 127)];
        learned.set(sources.into_iter(), LearnWait::Nothing);
        assert!(learned.takes_control(0, 7));
        assert!(learned.takes_control(15, 127));
        assert!(!learned.takes_control(1, 7));
        assert!(!learned.takes_note(0, 7));
        learned.set(std::iter::empty(), LearnWait::Value);
        assert!(learned.takes_control(3, 3));
        assert!(!learned.takes_note(3, 3), "the notes play on for a knob");
        learned.set(std::iter::empty(), LearnWait::Nothing);
        assert!(!learned.takes_control(0, 7));
    }

    #[test]
    fn a_note_ends_where_it_started() {
        let (learned, mut taken) = (Learned::default(), TakenNotes::default());
        // The note 60 plays, then MIDI learn waits: its end still goes to the instrument.
        assert_eq!(taken.take(&learned, on(60)), None);
        learned.set(std::iter::empty(), LearnWait::Button);
        assert_eq!(taken.take(&learned, off(60)), None);
        let source = MidiSource::Note(0, 61);
        assert_eq!(taken.take(&learned, on(61)), Some((source, 90)));
        learned.set(std::iter::empty(), LearnWait::Nothing);
        assert_eq!(taken.take(&learned, off(61)), Some((source, 0)));
        assert_eq!(taken.take(&learned, off(61)), None);
        // Only the connected note is a button.
        learned.set([source].into_iter(), LearnWait::Nothing);
        assert_eq!(taken.take(&learned, on(60)), None);
        assert_eq!(taken.take(&learned, on(61)), Some((source, 90)));
    }

    #[test]
    fn transport_messages_are_buttons() {
        let start = clock_button(MidiMessage::Start);
        assert_eq!(start, Some((MidiSource::Start, 127)));
        assert_eq!(clock_button(MidiMessage::Clock), None);
        let play = machine_button(&[0xF0, 0x7F, 0x7F, 0x06, 0x02, 0xF7]);
        assert_eq!(play, Some((MidiSource::Machine(2), 127)));
    }
}

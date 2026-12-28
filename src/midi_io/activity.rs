//! What comes in at each MIDI input port: the lights of the port lists, and the notes that are
//! down when a port goes away.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sounder_engine::MidiMessage;

use super::MAX_PORTS;

/// The time that a light stays on after a message, in nanoseconds.
const LIGHT_TIME: u64 = 200_000_000;

/// No port: no note waits.
const NO_PORT: u8 = u8::MAX;

/// The number of the sustain pedal controller.
const SUSTAIN: u8 = 64;

/// The state that the driver threads write and the window reads.
pub struct Activity {
    /// The time of the last message of each port on the MIDI clock. 0: no message.
    last: [AtomicU64; MAX_PORTS],
    /// Tells if the window shows the lights: only then a message wakes it.
    pub shown: AtomicBool,
    /// Tells if the next note is news: no track plays it.
    pub wants_note: AtomicBool,
    /// The port of a note that came while `wants_note` was on.
    note_port: AtomicU8,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            last: std::array::from_fn(|_| AtomicU64::new(0)),
            shown: AtomicBool::new(false),
            wants_note: AtomicBool::new(false),
            note_port: AtomicU8::new(NO_PORT),
        }
    }
}

impl Activity {
    /// Note the message `bytes` of `port` at `time`. Tell if the window needs a frame.
    ///
    /// The clock and the messages that a device sends without a hand on it light nothing.
    pub fn message(&self, port: u8, bytes: &[u8], time: u64) -> bool {
        if !matches!(bytes.first(), Some(0x80..=0xF0)) {
            return false;
        }
        if let Some(last) = self.last.get(usize::from(port)) {
            last.store(time.max(1), Ordering::Relaxed);
        }
        self.shown.load(Ordering::Relaxed)
    }

    /// Note a message that goes to the tracks. Tell if the window needs a frame.
    pub fn to_tracks(&self, port: u8, message: MidiMessage) -> bool {
        let news = matches!(message, MidiMessage::NoteOn { velocity, .. } if velocity > 0)
            && self.wants_note.load(Ordering::Relaxed);
        if news {
            self.note_port.store(port, Ordering::Relaxed);
        }
        news
    }

    /// Give the port of a note that no track played, one time.
    pub fn take_note(&self) -> Option<u8> {
        let port = self.note_port.swap(NO_PORT, Ordering::Relaxed);
        (port != NO_PORT).then_some(port)
    }

    /// The rest of the light time of a port at `now` in nanoseconds, or `None` for a dark light.
    pub fn light(&self, port: usize, now: u64) -> Option<u64> {
        let last = self.last.get(port)?.load(Ordering::Relaxed);
        if last == 0 {
            return None;
        }
        LIGHT_TIME
            .checked_sub(now.saturating_sub(last))
            .filter(|rest| *rest > 0)
    }

    /// Turn the light of a port off: another device can get its place.
    pub fn forget(&self, port: usize) {
        if let Some(last) = self.last.get(port) {
            last.store(0, Ordering::Relaxed);
        }
    }
}

/// The notes and the pedals that are down on one port.
#[derive(Clone, Default)]
pub struct Held(Arc<Mutex<Vec<MidiMessage>>>);

impl Held {
    /// Follow a message that went to the tracks.
    pub fn follow(&self, message: MidiMessage) {
        let Ok(mut ends) = self.0.lock() else {
            return;
        };
        let (end, down) = match message {
            MidiMessage::NoteOn {
                channel,
                pitch,
                velocity,
            } => (note_end(channel, pitch), velocity > 0),
            MidiMessage::NoteOff { channel, pitch, .. } => (note_end(channel, pitch), false),
            MidiMessage::ControlChange {
                channel,
                controller: SUSTAIN,
                value,
            } => (
                MidiMessage::ControlChange {
                    channel,
                    controller: SUSTAIN,
                    value: 0,
                },
                value >= 64,
            ),
            _ => return,
        };
        ends.retain(|other| *other != end);
        if down {
            ends.push(end);
        }
    }

    /// Take the messages that end what is down.
    pub fn take_ends(&self) -> Vec<MidiMessage> {
        self.0
            .lock()
            .map(|mut ends| std::mem::take(&mut *ends))
            .unwrap_or_default()
    }
}

/// The end of a note.
fn note_end(channel: u8, pitch: u8) -> MidiMessage {
    MidiMessage::NoteOff {
        channel,
        pitch,
        velocity: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_goes_out_and_the_clock_lights_nothing() {
        let activity = Activity::default();
        assert!(!activity.message(1, &[0xF8], 10));
        assert_eq!(activity.light(1, 10), None);
        assert!(!activity.message(1, &[0x90, 60, 100], 10), "nobody looks");
        assert!(activity.light(1, 20).is_some());
        assert_eq!(activity.light(0, 20), None);
        assert_eq!(activity.light(1, 10 + LIGHT_TIME), None);
        activity.shown.store(true, Ordering::Relaxed);
        assert!(activity.message(1, &[0xB0, 1, 2], 30));
        activity.forget(1);
        assert_eq!(activity.light(1, 30), None);
        assert_eq!(activity.light(MAX_PORTS, 30), None);
    }

    #[test]
    fn only_a_wanted_note_start_is_news() {
        let activity = Activity::default();
        let note = |velocity| MidiMessage::NoteOn {
            channel: 0,
            pitch: 60,
            velocity,
        };
        assert!(!activity.to_tracks(2, note(100)));
        assert_eq!(activity.take_note(), None);
        activity.wants_note.store(true, Ordering::Relaxed);
        assert!(!activity.to_tracks(2, note(0)));
        assert!(activity.to_tracks(2, note(1)));
        assert_eq!(activity.take_note(), Some(2));
        assert_eq!(activity.take_note(), None);
    }

    #[test]
    fn held_notes_and_pedals_get_their_end() {
        let held = Held::default();
        let on = |pitch, velocity| MidiMessage::NoteOn {
            channel: 3,
            pitch,
            velocity,
        };
        let pedal = |value| MidiMessage::ControlChange {
            channel: 3,
            controller: SUSTAIN,
            value,
        };
        for message in [on(60, 90), on(62, 90), on(60, 0), pedal(127)] {
            held.follow(message);
        }
        assert_eq!(held.take_ends(), [note_end(3, 62), pedal(0)]);
        assert!(held.take_ends().is_empty());
    }
}

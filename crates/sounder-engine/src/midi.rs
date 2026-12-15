//! MIDI in the engine: messages, the clock for timestamps, and the input schedule.
//!
//! MIDI input comes from other threads (a MIDI device, the computer keyboard)
//! through a lock-free queue. Each message has a timestamp from the
//! [`MidiClock`]. The engine plays the messages of a block one block later, at
//! the same distances in time. Thus the timing inside a block is exact to the
//! sample and has no jitter. The cost is a fixed latency of one block.

use std::time::Instant;

/// The largest number of note events for one track in one frame.
const NOTE_BUFFER_CAPACITY: usize = 64;

/// The largest number of input messages in one block. More messages wait for the next block.
pub(crate) const INPUT_CAPACITY: usize = 256;

/// The number of nanoseconds in one second.
const NANOS: f64 = 1.0e9;

/// A MIDI channel message that Sounder uses. Channels are 0 to 15.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMessage {
    /// A note starts. A velocity of 0 is a note end.
    NoteOn {
        /// The channel.
        channel: u8,
        /// The note number.
        pitch: u8,
        /// The velocity from 1 to 127.
        velocity: u8,
    },
    /// A note ends.
    NoteOff {
        /// The channel.
        channel: u8,
        /// The note number.
        pitch: u8,
    },
    /// A controller value changes.
    ControlChange {
        /// The channel.
        channel: u8,
        /// The controller number.
        controller: u8,
        /// The value from 0 to 127.
        value: u8,
    },
}

impl MidiMessage {
    /// Read a message from raw MIDI bytes. Other messages give `None`.
    ///
    /// A note start with velocity 0 gives a note end.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (&status, data) = bytes.split_first()?;
        let channel = status & 0x0f;
        let data1 = *data.first()? & 0x7f;
        let data2 = data.get(1).map(|d| d & 0x7f);
        match status & 0xf0 {
            0x80 => Some(Self::NoteOff {
                channel,
                pitch: data1,
            }),
            0x90 if data2? == 0 => Some(Self::NoteOff {
                channel,
                pitch: data1,
            }),
            0x90 => Some(Self::NoteOn {
                channel,
                pitch: data1,
                velocity: data2?,
            }),
            0xb0 => Some(Self::ControlChange {
                channel,
                controller: data1,
                value: data2?,
            }),
            _ => None,
        }
    }

    /// Give the raw MIDI bytes of the message.
    pub fn to_bytes(self) -> [u8; 3] {
        match self {
            Self::NoteOn {
                channel,
                pitch,
                velocity,
            } => [0x90 | (channel & 0x0f), pitch & 0x7f, velocity & 0x7f],
            Self::NoteOff { channel, pitch } => [0x80 | (channel & 0x0f), pitch & 0x7f, 0],
            Self::ControlChange {
                channel,
                controller,
                value,
            } => [0xb0 | (channel & 0x0f), controller & 0x7f, value & 0x7f],
        }
    }
}

/// A MIDI message with its time in nanoseconds of a [`MidiClock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedMidi {
    /// The time in nanoseconds from the clock start.
    pub time: u64,
    /// The message.
    pub message: MidiMessage,
}

/// The clock for MIDI timestamps. All threads must use copies of the same clock.
#[derive(Debug, Clone, Copy)]
pub struct MidiClock {
    start: Instant,
}

impl Default for MidiClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiClock {
    /// Make a clock that starts now.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    /// The time in nanoseconds from the clock start. Real-time safe.
    pub fn now(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    /// The clock start. Other threads use it to give times on this clock.
    pub fn origin(&self) -> Instant {
        self.start
    }
}

/// A note event inside the engine. A velocity of 0 is a note end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct NoteEvent {
    pub pitch: u8,
    pub velocity: u8,
}

/// The note events of one track for one frame, with a fixed capacity.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoteBuffer {
    events: [NoteEvent; NOTE_BUFFER_CAPACITY],
    len: usize,
}

impl Default for NoteBuffer {
    fn default() -> Self {
        Self {
            events: [NoteEvent::default(); NOTE_BUFFER_CAPACITY],
            len: 0,
        }
    }
}

impl NoteBuffer {
    /// Add a note start. A full buffer drops the event: this only happens with
    /// more than 64 events in one frame.
    pub(crate) fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.push(NoteEvent {
            pitch,
            velocity: velocity.max(1),
        });
    }

    /// Add a note end.
    pub(crate) fn note_off(&mut self, pitch: u8) {
        self.push(NoteEvent { pitch, velocity: 0 });
    }

    fn push(&mut self, event: NoteEvent) {
        if self.len < NOTE_BUFFER_CAPACITY {
            self.events[self.len] = event;
            self.len += 1;
        }
    }

    /// The events in the order of arrival.
    pub(crate) fn events(&self) -> &[NoteEvent] {
        &self.events[..self.len]
    }

    /// Multiply the velocities of the note starts from event `first` by `gain`.
    /// A note start keeps at least velocity 1.
    pub(crate) fn scale_velocities(&mut self, first: usize, gain: f32) {
        for event in self.events[first.min(self.len)..self.len].iter_mut() {
            if event.velocity > 0 {
                event.velocity = ((f32::from(event.velocity) * gain).round() as u8).max(1);
            }
        }
    }

    /// Remove all events.
    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }
}

/// An input message and its frame in the block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScheduledMidi {
    pub frame: usize,
    pub message: MidiMessage,
}

/// Give the frame in a block of `frames` frames for a message at `time`.
///
/// The block plays the period that ends at `now` and has the length of the
/// block. A message from before that period plays at frame 0.
pub(crate) fn input_frame(time: u64, now: u64, frames: usize, sample_rate: f64) -> usize {
    let block = (frames as f64 * NANOS / sample_rate) as u64;
    let period_start = now.saturating_sub(block);
    let offset = time.saturating_sub(period_start) as f64 * sample_rate / NANOS;
    (offset as usize).min(frames.saturating_sub(1))
}

/// Give the time in nanoseconds of frame `frame` of a block that starts to
/// play one block after `now`.
pub(crate) fn output_time(now: u64, frame: usize, frames: usize, sample_rate: f64) -> u64 {
    now + ((frames + frame) as f64 * NANOS / sample_rate) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_channel_messages() {
        assert_eq!(
            MidiMessage::parse(&[0x91, 60, 100]),
            Some(MidiMessage::NoteOn {
                channel: 1,
                pitch: 60,
                velocity: 100
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0x90, 60, 0]),
            Some(MidiMessage::NoteOff {
                channel: 0,
                pitch: 60
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0x82, 61, 64]),
            Some(MidiMessage::NoteOff {
                channel: 2,
                pitch: 61
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0xb0, 7, 90]),
            Some(MidiMessage::ControlChange {
                channel: 0,
                controller: 7,
                value: 90
            })
        );
        assert_eq!(MidiMessage::parse(&[0xf8]), None);
        assert_eq!(MidiMessage::parse(&[0x90, 60]), None);
        assert_eq!(MidiMessage::parse(&[]), None);
    }

    #[test]
    fn bytes_round_trip() {
        for message in [
            MidiMessage::NoteOn {
                channel: 3,
                pitch: 64,
                velocity: 1,
            },
            MidiMessage::NoteOff {
                channel: 15,
                pitch: 0,
            },
            MidiMessage::ControlChange {
                channel: 0,
                controller: 74,
                value: 127,
            },
        ] {
            assert_eq!(MidiMessage::parse(&message.to_bytes()), Some(message));
        }
    }

    #[test]
    fn input_frames_keep_time_distances() {
        // A block of 480 frames at 48 kHz is 10 ms.
        let now = 1_000_000_000;
        let at = |ms: f64| (now as f64 - 10.0e6 + ms * 1.0e6) as u64;
        assert_eq!(input_frame(at(0.0), now, 480, 48_000.0), 0);
        assert_eq!(input_frame(at(5.0), now, 480, 48_000.0), 240);
        assert_eq!(input_frame(at(9.99), now, 480, 48_000.0), 479);
        // Late and early messages stay in the block.
        assert_eq!(input_frame(0, now, 480, 48_000.0), 0);
        assert_eq!(input_frame(now + 5_000_000, now, 480, 48_000.0), 479);
    }

    #[test]
    fn note_buffer_drops_events_when_full() {
        let mut buffer = NoteBuffer::default();
        for pitch in 0..100 {
            buffer.note_on(pitch, 0);
        }
        assert_eq!(buffer.events().len(), NOTE_BUFFER_CAPACITY);
        assert_eq!(buffer.events()[0].velocity, 1);
        buffer.clear();
        assert!(buffer.events().is_empty());
    }
}

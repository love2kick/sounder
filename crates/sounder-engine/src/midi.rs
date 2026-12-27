//! MIDI in the engine: messages, ports, the clock for timestamps, and the input schedule.
//!
//! MIDI input comes from other threads (a MIDI device, the computer keyboard)
//! through a lock-free queue. Each message has a timestamp from the
//! [`MidiClock`]. The engine plays the messages of a block one block later, at
//! the same distances in time. Thus the timing inside a block is exact to the
//! sample and has no jitter. The cost is a fixed latency of one block.

use std::time::Instant;

use sounder_core::midi::{BEND_MAX, ControlKind, DEFAULT_RELEASE_VELOCITY, MidiEvent, NoteOffsets};

/// The largest number of note events for one track in one frame.
const NOTE_BUFFER_CAPACITY: usize = 64;

/// The largest number of input messages in one block. More messages wait for the next block.
pub(crate) const INPUT_CAPACITY: usize = 256;

/// The number of nanoseconds in one second.
const NANOS: f64 = 1.0e9;

/// A MIDI message that Sounder uses. Channels are 0 to 15.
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
        /// The release velocity.
        velocity: u8,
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
    /// The pitch bend changes.
    PitchBend {
        /// The channel.
        channel: u8,
        /// The value from 0 to 16383. 8192 is the center.
        value: u16,
    },
    /// The pressure of all keys of a channel changes (channel aftertouch).
    ChannelPressure {
        /// The channel.
        channel: u8,
        /// The value from 0 to 127.
        value: u8,
    },
    /// The pressure of one key changes (polyphonic aftertouch).
    PolyPressure {
        /// The channel.
        channel: u8,
        /// The note number.
        pitch: u8,
        /// The value from 0 to 127.
        value: u8,
    },
    /// A MIDI clock pulse: 24 pulses for each quarter note.
    Clock,
    /// The transport starts from the song start.
    Start,
    /// The transport continues from the song position.
    Continue,
    /// The transport stops.
    Stop,
    /// The song position in sixteenth notes from the song start.
    SongPosition(u16),
}

/// The raw bytes of one MIDI message: one to three bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiBytes {
    data: [u8; 3],
    len: usize,
}

impl MidiBytes {
    /// The bytes.
    pub fn as_slice(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

impl MidiMessage {
    /// Read a message from raw MIDI bytes. Other messages give `None`.
    ///
    /// A note start with velocity 0 gives a note end.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (&status, data) = bytes.split_first()?;
        match status {
            0xf8 => return Some(Self::Clock),
            0xfa => return Some(Self::Start),
            0xfb => return Some(Self::Continue),
            0xfc => return Some(Self::Stop),
            0xf2 => {
                let low = u16::from(*data.first()? & 0x7f);
                let high = u16::from(*data.get(1)? & 0x7f);
                return Some(Self::SongPosition(high << 7 | low));
            }
            _ => {}
        }
        let channel = status & 0x0f;
        let data1 = *data.first()? & 0x7f;
        let data2 = data.get(1).map(|d| d & 0x7f);
        match status & 0xf0 {
            0x80 => Some(Self::NoteOff {
                channel,
                pitch: data1,
                velocity: data2.unwrap_or(DEFAULT_RELEASE_VELOCITY),
            }),
            0x90 if data2? == 0 => Some(Self::NoteOff {
                channel,
                pitch: data1,
                velocity: DEFAULT_RELEASE_VELOCITY,
            }),
            0x90 => Some(Self::NoteOn {
                channel,
                pitch: data1,
                velocity: data2?,
            }),
            0xa0 => Some(Self::PolyPressure {
                channel,
                pitch: data1,
                value: data2?,
            }),
            0xb0 => Some(Self::ControlChange {
                channel,
                controller: data1,
                value: data2?,
            }),
            0xd0 => Some(Self::ChannelPressure {
                channel,
                value: data1,
            }),
            0xe0 => Some(Self::PitchBend {
                channel,
                value: u16::from(data2?) << 7 | u16::from(data1),
            }),
            _ => None,
        }
    }

    /// Give the raw MIDI bytes of the message.
    pub fn to_bytes(self) -> MidiBytes {
        let three = |status: u8, channel: u8, a: u8, b: u8| MidiBytes {
            data: [status | (channel & 0x0f), a & 0x7f, b & 0x7f],
            len: 3,
        };
        let one = |status: u8| MidiBytes {
            data: [status, 0, 0],
            len: 1,
        };
        match self {
            Self::NoteOn {
                channel,
                pitch,
                velocity,
            } => three(0x90, channel, pitch, velocity),
            Self::NoteOff {
                channel,
                pitch,
                velocity,
            } => three(0x80, channel, pitch, velocity),
            Self::ControlChange {
                channel,
                controller,
                value,
            } => three(0xb0, channel, controller, value),
            Self::PitchBend { channel, value } => {
                three(0xe0, channel, (value & 0x7f) as u8, (value >> 7) as u8)
            }
            Self::ChannelPressure { channel, value } => MidiBytes {
                data: [0xd0 | (channel & 0x0f), value & 0x7f, 0],
                len: 2,
            },
            Self::PolyPressure {
                channel,
                pitch,
                value,
            } => three(0xa0, channel, pitch, value),
            Self::Clock => one(0xf8),
            Self::Start => one(0xfa),
            Self::Continue => one(0xfb),
            Self::Stop => one(0xfc),
            Self::SongPosition(position) => MidiBytes {
                data: [0xf2, (position & 0x7f) as u8, (position >> 7 & 0x7f) as u8],
                len: 3,
            },
        }
    }

    /// The channel of a channel message, or `None` for a system message.
    pub fn channel(self) -> Option<u8> {
        match self {
            Self::NoteOn { channel, .. }
            | Self::NoteOff { channel, .. }
            | Self::ControlChange { channel, .. }
            | Self::PitchBend { channel, .. }
            | Self::ChannelPressure { channel, .. }
            | Self::PolyPressure { channel, .. } => Some(channel),
            Self::Clock | Self::Start | Self::Continue | Self::Stop | Self::SongPosition(_) => None,
        }
    }

    /// The track event of a channel message, or `None` for a system message.
    pub fn event(self) -> Option<MidiEvent> {
        Some(match self {
            Self::NoteOn {
                pitch, velocity, ..
            } => MidiEvent::NoteOn { pitch, velocity },
            Self::NoteOff {
                pitch, velocity, ..
            } => MidiEvent::NoteOff { pitch, velocity },
            Self::ControlChange {
                controller, value, ..
            } => MidiEvent::Control {
                kind: ControlKind::Cc(controller),
                value: u16::from(value),
            },
            Self::PitchBend { value, .. } => MidiEvent::Control {
                kind: ControlKind::PitchBend,
                value,
            },
            Self::ChannelPressure { value, .. } => MidiEvent::Control {
                kind: ControlKind::ChannelPressure,
                value: u16::from(value),
            },
            Self::PolyPressure { pitch, value, .. } => MidiEvent::Control {
                kind: ControlKind::PolyPressure(pitch),
                value: u16::from(value),
            },
            Self::Clock | Self::Start | Self::Continue | Self::Stop | Self::SongPosition(_) => {
                return None;
            }
        })
    }

    /// Make the channel message of a track event.
    pub fn from_event(channel: u8, event: MidiEvent) -> Self {
        let channel = channel & 0x0f;
        // The values are in range: the clip model and the parser limit them.
        let byte = |value: u16| value.min(127) as u8;
        match event {
            MidiEvent::NoteOn { pitch, velocity } => Self::NoteOn {
                channel,
                pitch,
                velocity,
            },
            MidiEvent::NoteOff { pitch, velocity } => Self::NoteOff {
                channel,
                pitch,
                velocity,
            },
            MidiEvent::Control { kind, value } => match kind {
                ControlKind::PitchBend => Self::PitchBend {
                    channel,
                    value: value.min(BEND_MAX),
                },
                ControlKind::Cc(controller) => Self::ControlChange {
                    channel,
                    controller,
                    value: byte(value),
                },
                ControlKind::ChannelPressure => Self::ChannelPressure {
                    channel,
                    value: byte(value),
                },
                ControlKind::PolyPressure(pitch) => Self::PolyPressure {
                    channel,
                    pitch,
                    value: byte(value),
                },
                // The output has one channel: the note expressions go out as
                // the channel values. An MPE output with a channel for each
                // note is not made.
                ControlKind::NoteBend(_) => Self::PitchBend {
                    channel,
                    value: value.min(BEND_MAX),
                },
                ControlKind::NoteSlide(_) => Self::ControlChange {
                    channel,
                    controller: sounder_core::midi::CC_SLIDE,
                    value: byte(value),
                },
            },
        }
    }
}

/// The state of an MPE input (lower zone): the note of each channel.
///
/// Channel 1 is the master channel: its messages are for all notes. Each
/// other channel plays one note at a time. Its pitch bend, CC 74 and
/// channel pressure become the bend, the slide and the pressure of that
/// note. A channel keeps its note after the note end, so the values of
/// the release still go to the note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MpeInput {
    notes: [Option<u8>; 16],
}

impl MpeInput {
    /// Give the track event of an input message, or `None` for a system message.
    pub fn event(&mut self, message: MidiMessage) -> Option<MidiEvent> {
        let event = message.event()?;
        let channel = usize::from(message.channel()? & 0x0f);
        if channel == 0 {
            return Some(event);
        }
        match event {
            MidiEvent::NoteOn { pitch, .. } => {
                self.notes[channel] = Some(pitch);
                Some(event)
            }
            MidiEvent::NoteOff { .. } => Some(event),
            MidiEvent::Control { kind, value } => {
                // A value before the first note of a channel has no note: it is ignored.
                let pitch = self.notes[channel]?;
                let kind = match kind {
                    ControlKind::PitchBend => ControlKind::NoteBend(pitch),
                    ControlKind::Cc(sounder_core::midi::CC_SLIDE) => ControlKind::NoteSlide(pitch),
                    ControlKind::ChannelPressure => ControlKind::PolyPressure(pitch),
                    other => other,
                };
                Some(MidiEvent::Control { kind, value })
            }
        }
    }
}

/// The state of an MPE output (lower zone): a member channel for each note.
///
/// Channel 1 (index 0) is the master channel: the controller values of the
/// whole track go there. Each note gets one of the member channels 2 to 16,
/// the free channel that was used longest ago, else the oldest channel. Its
/// bend, slide and pressure go to that channel as the channel pitch bend,
/// CC 74 and channel pressure. Does not allocate.
#[derive(Debug, Clone, Copy)]
pub struct MpeOutput {
    /// The member channel of each note, 0 for none.
    channel_of: [u8; 128],
    /// The note of each channel, or `None` for a free channel.
    note_on: [Option<u8>; 16],
    /// The order of use of each channel: a larger number is a later use.
    used: [u32; 16],
    count: u32,
}

impl Default for MpeOutput {
    fn default() -> Self {
        Self {
            channel_of: [0; 128],
            note_on: [None; 16],
            used: [0; 16],
            count: 0,
        }
    }
}

impl MpeOutput {
    /// Give the messages of a track event: at most two (a note start first
    /// sets the bend of its channel to the center).
    pub fn messages(&mut self, event: MidiEvent) -> [Option<MidiMessage>; 2] {
        let note_control = |kind| match kind {
            ControlKind::NoteBend(pitch)
            | ControlKind::NoteSlide(pitch)
            | ControlKind::PolyPressure(pitch) => Some(pitch),
            _ => None,
        };
        match event {
            MidiEvent::NoteOn { pitch, velocity } => {
                let channel = self.allocate(pitch);
                let center = MidiMessage::PitchBend {
                    channel,
                    value: sounder_core::midi::BEND_CENTER,
                };
                let on = MidiMessage::NoteOn {
                    channel,
                    pitch,
                    velocity,
                };
                [Some(center), Some(on)]
            }
            MidiEvent::NoteOff { pitch, velocity } => {
                let channel = self.channel_of[usize::from(pitch & 0x7f)];
                if channel != 0 && self.note_on[usize::from(channel)] == Some(pitch) {
                    self.note_on[usize::from(channel)] = None;
                }
                self.channel_of[usize::from(pitch & 0x7f)] = 0;
                [
                    Some(MidiMessage::NoteOff {
                        channel,
                        pitch,
                        velocity,
                    }),
                    None,
                ]
            }
            MidiEvent::Control { kind, value } => match note_control(kind) {
                Some(pitch) => {
                    let channel = self.channel_of[usize::from(pitch & 0x7f)];
                    if channel == 0 {
                        return [None, None];
                    }
                    let byte = value.min(127) as u8;
                    let message = match kind {
                        ControlKind::NoteBend(_) => MidiMessage::PitchBend {
                            channel,
                            value: value.min(BEND_MAX),
                        },
                        ControlKind::NoteSlide(_) => MidiMessage::ControlChange {
                            channel,
                            controller: sounder_core::midi::CC_SLIDE,
                            value: byte,
                        },
                        _ => MidiMessage::ChannelPressure {
                            channel,
                            value: byte,
                        },
                    };
                    [Some(message), None]
                }
                None => [Some(MidiMessage::from_event(0, event)), None],
            },
        }
    }

    /// Give a member channel to a new note.
    fn allocate(&mut self, pitch: u8) -> u8 {
        let channel = (1..16u8)
            .min_by_key(|&c| {
                (
                    self.note_on[usize::from(c)].is_some(),
                    self.used[usize::from(c)],
                )
            })
            .unwrap_or(1);
        if let Some(old) = self.note_on[usize::from(channel)] {
            self.channel_of[usize::from(old & 0x7f)] = 0;
        }
        self.count += 1;
        self.used[usize::from(channel)] = self.count;
        self.note_on[usize::from(channel)] = Some(pitch);
        self.channel_of[usize::from(pitch & 0x7f)] = channel;
        channel
    }
}

/// The port index of a message for all open output ports.
pub const ALL_PORTS: u8 = u8::MAX;

/// The port index of a route to a port that is not open: no message goes there.
pub const NO_PORT: u8 = u8::MAX - 1;

/// A MIDI message with its time in nanoseconds of a [`MidiClock`] and its port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedMidi {
    /// The time in nanoseconds from the clock start.
    pub time: u64,
    /// The message.
    pub message: MidiMessage,
    /// The port: for an input message the index of the input port that
    /// received it, for an output message the index of the output port, or
    /// [`ALL_PORTS`].
    pub port: u8,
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

/// What an event of a [`NoteBuffer`] has besides the MIDI data.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NoteTag {
    /// The pitch, pan and decay changes of a note start.
    pub offsets: NoteOffsets,
    /// Tells if a person plays the note to test its sound (a click on a drum
    /// pad): then a mute or a solo of a pad does not stop it.
    pub test: bool,
}

impl From<NoteOffsets> for NoteTag {
    fn from(offsets: NoteOffsets) -> Self {
        Self {
            offsets,
            test: false,
        }
    }
}

/// The MIDI events of one track for one frame, with a fixed capacity.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoteBuffer {
    events: [MidiEvent; NOTE_BUFFER_CAPACITY],
    /// The tags of the events, by event index.
    tags: [NoteTag; NOTE_BUFFER_CAPACITY],
    len: usize,
    /// The note ends that had no room (see [`NoteBuffer::take_lost_ends`]).
    lost_ends: u128,
    /// The tag that the next events get (see [`NoteBuffer::set_tag`]).
    current: NoteTag,
}

impl Default for NoteBuffer {
    fn default() -> Self {
        Self {
            events: [MidiEvent::default(); NOTE_BUFFER_CAPACITY],
            tags: [NoteTag::default(); NOTE_BUFFER_CAPACITY],
            len: 0,
            lost_ends: 0,
            current: NoteTag::default(),
        }
    }
}

impl NoteBuffer {
    /// Add a note start. A full buffer drops the event: this only happens with
    /// more than 64 events in one frame.
    pub(crate) fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.push(MidiEvent::NoteOn {
            pitch,
            velocity: velocity.max(1),
        });
    }

    /// Add a note end.
    pub(crate) fn note_off(&mut self, pitch: u8) {
        self.push(MidiEvent::note_off(pitch));
    }

    /// Add an event. A note start with velocity 0 becomes a note end.
    pub(crate) fn push(&mut self, event: MidiEvent) {
        let event = match event {
            MidiEvent::NoteOn { pitch, velocity: 0 } => MidiEvent::note_off(pitch),
            other => other,
        };
        if self.len < NOTE_BUFFER_CAPACITY {
            self.events[self.len] = event;
            self.tags[self.len] = self.current;
            self.len += 1;
        } else if let MidiEvent::NoteOff { pitch, .. } = event {
            self.lost_ends |= 1 << (pitch & 0x7f);
        }
    }

    /// Give the pitches of the note ends that had no room, one bit for each, and forget them. The
    /// MIDI effects give them in the next frame: without its end a note hangs.
    pub(crate) fn take_lost_ends(&mut self) -> u128 {
        std::mem::take(&mut self.lost_ends)
    }

    /// Set the tag that the next events get, until the next call or
    /// [`NoteBuffer::clear`].
    pub(crate) fn set_tag(&mut self, tag: NoteTag) {
        self.current = tag;
    }

    /// The tag that the next events get.
    pub(crate) fn tag(&self) -> NoteTag {
        self.current
    }

    /// The events and their tags.
    pub(crate) fn with_tags(&self) -> impl Iterator<Item = (MidiEvent, NoteTag)> + '_ {
        self.events().iter().copied().zip(self.tags.iter().copied())
    }

    /// The events in the order of arrival.
    pub(crate) fn events(&self) -> &[MidiEvent] {
        &self.events[..self.len]
    }

    /// Tell if the buffer has no events.
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Multiply the velocities of the note starts from event `first` by `gain`.
    /// A note start keeps at least velocity 1.
    pub(crate) fn scale_velocities(&mut self, first: usize, gain: f32) {
        for event in self.events[first.min(self.len)..self.len].iter_mut() {
            if let MidiEvent::NoteOn { velocity, .. } = event {
                *velocity = ((f32::from(*velocity) * gain).round() as u8).max(1);
            }
        }
    }

    /// Remove all events.
    pub(crate) fn clear(&mut self) {
        self.len = 0;
        self.current = NoteTag::default();
    }
}

/// An input message and its frame in the block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScheduledMidi {
    pub frame: usize,
    pub message: MidiMessage,
    /// The index of the input port.
    pub port: u8,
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
    fn mpe_output_gives_each_note_a_channel() {
        let mut mpe = MpeOutput::default();
        let on = |pitch| MidiEvent::NoteOn {
            pitch,
            velocity: 100,
        };
        let [bend, start] = mpe.messages(on(60));
        assert_eq!(
            bend,
            Some(MidiMessage::PitchBend {
                channel: 1,
                value: sounder_core::midi::BEND_CENTER
            })
        );
        assert_eq!(
            start,
            Some(MidiMessage::NoteOn {
                channel: 1,
                pitch: 60,
                velocity: 100
            })
        );
        let [_, second] = mpe.messages(on(64));
        assert!(matches!(
            second,
            Some(MidiMessage::NoteOn { channel: 2, .. })
        ));
        // The bend of a note goes to its channel, a channel value to the master channel.
        let bend = MidiEvent::Control {
            kind: ControlKind::NoteBend(64),
            value: 9_000,
        };
        assert_eq!(
            mpe.messages(bend)[0],
            Some(MidiMessage::PitchBend {
                channel: 2,
                value: 9_000
            })
        );
        let wheel = MidiEvent::Control {
            kind: ControlKind::Cc(1),
            value: 5,
        };
        assert!(matches!(
            mpe.messages(wheel)[0],
            Some(MidiMessage::ControlChange { channel: 0, .. })
        ));
        assert_eq!(
            mpe.messages(MidiEvent::note_off(60))[0],
            Some(MidiMessage::NoteOff {
                channel: 1,
                pitch: 60,
                velocity: DEFAULT_RELEASE_VELOCITY,
            })
        );
        // The freed channel 1 was used longest ago, but channel 3 was never used.
        let [_, third] = mpe.messages(on(67));
        assert!(matches!(
            third,
            Some(MidiMessage::NoteOn { channel: 3, .. })
        ));
        // A value of a note that ended goes nowhere.
        let late = MidiEvent::Control {
            kind: ControlKind::NoteSlide(60),
            value: 1,
        };
        assert_eq!(mpe.messages(late), [None, None]);
    }

    #[test]
    fn mpe_input_gives_note_expressions() {
        let mut mpe = MpeInput::default();
        let control = |kind, value| Some(MidiEvent::Control { kind, value });
        // A value on a note channel before its first note is ignored.
        assert_eq!(
            mpe.event(MidiMessage::PitchBend {
                channel: 1,
                value: 9000
            }),
            None
        );
        let on = MidiMessage::NoteOn {
            channel: 1,
            pitch: 60,
            velocity: 90,
        };
        assert_eq!(mpe.event(on), on.event());
        mpe.event(MidiMessage::NoteOn {
            channel: 2,
            pitch: 64,
            velocity: 90,
        });
        assert_eq!(
            mpe.event(MidiMessage::PitchBend {
                channel: 1,
                value: 9000
            }),
            control(ControlKind::NoteBend(60), 9000)
        );
        assert_eq!(
            mpe.event(MidiMessage::ControlChange {
                channel: 2,
                controller: 74,
                value: 33
            }),
            control(ControlKind::NoteSlide(64), 33)
        );
        assert_eq!(
            mpe.event(MidiMessage::ChannelPressure {
                channel: 2,
                value: 70
            }),
            control(ControlKind::PolyPressure(64), 70)
        );
        // The master channel is for all notes.
        assert_eq!(
            mpe.event(MidiMessage::PitchBend {
                channel: 0,
                value: 100
            }),
            control(ControlKind::PitchBend, 100)
        );
        // Another controller on a note channel stays a controller.
        assert_eq!(
            mpe.event(MidiMessage::ControlChange {
                channel: 2,
                controller: 1,
                value: 5
            }),
            control(ControlKind::Cc(1), 5)
        );
    }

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
                pitch: 60,
                velocity: DEFAULT_RELEASE_VELOCITY,
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0x82, 61, 20]),
            Some(MidiMessage::NoteOff {
                channel: 2,
                pitch: 61,
                velocity: 20,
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
        assert_eq!(MidiMessage::parse(&[0xf8]), Some(MidiMessage::Clock));
        assert_eq!(
            MidiMessage::parse(&[0xe0, 0x00, 0x40]),
            Some(MidiMessage::PitchBend {
                channel: 0,
                value: 8192
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0xd3, 77]),
            Some(MidiMessage::ChannelPressure {
                channel: 3,
                value: 77
            })
        );
        assert_eq!(MidiMessage::parse(&[0xf0, 1, 2]), None);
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
                velocity: 30,
            },
            MidiMessage::ControlChange {
                channel: 0,
                controller: 74,
                value: 127,
            },
            MidiMessage::PitchBend {
                channel: 2,
                value: 16_383,
            },
            MidiMessage::PitchBend {
                channel: 2,
                value: 1,
            },
            MidiMessage::ChannelPressure {
                channel: 9,
                value: 5,
            },
            MidiMessage::PolyPressure {
                channel: 1,
                pitch: 60,
                value: 99,
            },
            MidiMessage::Clock,
            MidiMessage::Start,
            MidiMessage::Continue,
            MidiMessage::Stop,
            MidiMessage::SongPosition(1_000),
        ] {
            assert_eq!(
                MidiMessage::parse(message.to_bytes().as_slice()),
                Some(message)
            );
            if let Some(event) = message.event() {
                let channel = message.channel().unwrap();
                assert_eq!(MidiMessage::from_event(channel, event), message);
            }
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
        assert_eq!(
            buffer.events()[0],
            MidiEvent::NoteOn {
                pitch: 0,
                velocity: 1
            }
        );
        buffer.clear();
        assert!(buffer.events().is_empty());
    }
}

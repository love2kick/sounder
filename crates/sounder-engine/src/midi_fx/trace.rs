//! The notes of a MIDI effect for the pictures of the window.
//!
//! While the engine traces an effect ([`crate::Command::SetTraced`]), its node keeps the notes that
//! go in and come out since the last meter report. The engine sends them as
//! [`crate::Status::MidiTrace`]. An effect that is not traced has no cost.

use sounder_core::midi::MidiEvent;
use sounder_core::time::TICKS_PER_QUARTER;

use super::values::bit;
use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The most events between two reports. The rest is lost, but [`MidiNow::held`] still tells
/// which notes play.
const EVENTS: usize = 256;

/// The most notes of [`HeldNotes`].
const HELD: usize = 16;

/// A start or an end of a note at a MIDI effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MidiNote {
    /// The time in seconds since the start of the trace.
    pub seconds: f64,
    /// Tells if the note comes out. Else it goes in.
    pub is_output: bool,
    /// The pitch.
    pub pitch: u8,
    /// The velocity of a start, or 0 for an end.
    pub velocity: u8,
}

/// Some notes with their velocities, at most 16. More notes are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeldNotes {
    notes: [(u8, u8); HELD],
    len: u8,
}

impl HeldNotes {
    /// Add a note: its pitch and its velocity.
    pub fn push(&mut self, note: (u8, u8)) {
        if let Some(place) = self.notes.get_mut(usize::from(self.len)) {
            *place = note;
            self.len += 1;
        }
    }

    /// The notes: pitch and velocity.
    pub fn as_slice(&self) -> &[(u8, u8)] {
        &self.notes[..usize::from(self.len)]
    }
}

/// The state of a MIDI effect at a report.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MidiNow {
    /// The time in seconds since the start of the trace.
    pub seconds: f64,
    /// The notes that play: the ones that went in and the ones that came out, one bit for
    /// each pitch.
    pub held: [u128; 2],
    /// The song position in quarter notes while the transport plays.
    pub beat: Option<f64>,
    /// The tempo in quarter notes for each second.
    pub quarters_per_second: f64,
    /// What an arpeggiator plays. `None` for another effect, and without a note.
    pub arp: Option<ArpNow>,
}

/// What an arpeggiator plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArpNow {
    /// The step of the pattern, from 0.
    pub step: usize,
    /// How many notes of the order came before the first step of this pass.
    pub order: usize,
    /// The held notes in the order of the key presses.
    pub notes: HeldNotes,
}

/// A part of the trace of a MIDI effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MidiPoint {
    /// A note.
    Note(MidiNote),
    /// The state after the notes before it.
    Now(MidiNow),
}

/// The trace of one effect.
#[derive(Debug, Clone, Copy)]
pub(super) struct NoteTrace {
    /// The number of frames since the start.
    frame: u64,
    rate: f64,
    /// The notes since the last report with their frames, and whether they come out.
    events: [(u64, bool, u8, u8); EVENTS],
    len: usize,
    held: [u128; 2],
    beat: Option<f64>,
    quarters_per_second: f64,
}

impl NoteTrace {
    /// Start a trace at a sample rate in Hz.
    pub(super) fn new(rate: f64) -> Self {
        Self {
            frame: 0,
            rate,
            events: [(0, false, 0, 0); EVENTS],
            len: 0,
            held: [0; 2],
            beat: None,
            quarters_per_second: 2.0,
        }
    }

    /// Keep the notes of one frame.
    #[inline]
    pub(super) fn add(&mut self, input: &NoteBuffer, out: &NoteBuffer, frame: &TransportFrame) {
        self.frame += 1;
        let quarter = f64::from(TICKS_PER_QUARTER);
        self.beat = frame.playing.then_some(frame.position / quarter);
        self.quarters_per_second = self.rate / (frame.samples_per_tick * quarter).max(1.0);
        self.keep(input, false);
        self.keep(out, true);
    }

    fn keep(&mut self, buffer: &NoteBuffer, is_output: bool) {
        for event in buffer.events() {
            let held = &mut self.held[usize::from(is_output)];
            let (pitch, velocity) = match *event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    *held |= bit(pitch);
                    (pitch, velocity)
                }
                MidiEvent::NoteOff { pitch, .. } => {
                    *held &= !bit(pitch);
                    (pitch, 0)
                }
                MidiEvent::Control { .. } => continue,
            };
            if let Some(place) = self.events.get_mut(self.len) {
                *place = (self.frame, is_output, pitch, velocity);
                self.len += 1;
            }
        }
    }

    /// Give the notes since the last call and the state to `report`. `arp` comes from
    /// an arpeggiator.
    pub(super) fn take(&mut self, arp: Option<ArpNow>, mut report: impl FnMut(MidiPoint)) {
        let seconds = |frame: u64| frame as f64 / self.rate;
        for &(frame, is_output, pitch, velocity) in &self.events[..self.len] {
            report(MidiPoint::Note(MidiNote {
                seconds: seconds(frame),
                is_output,
                pitch,
                velocity,
            }));
        }
        self.len = 0;
        report(MidiPoint::Now(MidiNow {
            seconds: seconds(self.frame),
            held: self.held,
            beat: self.beat,
            quarters_per_second: self.quarters_per_second,
            arp,
        }));
    }
}

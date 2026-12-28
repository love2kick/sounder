//! From the recorded MIDI events to notes and controller values.

use sounder_core::midi::{ControlPoint, MidiEvent};

use super::note::{FULL_CHANCE, Note};

/// A MIDI event that the engine recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedEvent {
    /// The transport position of the event in ticks.
    pub tick: f64,
    /// The event.
    pub event: MidiEvent,
    /// The slot (scene index) and the content position in ticks of the
    /// session clip that played during an overdub, or `None`.
    pub overdub: Option<(usize, f64)>,
    /// Tells if the track played the event with no recording on. "Capture
    /// MIDI" makes a clip of such events.
    pub captured: bool,
    /// Tells if the transport stopped: the step input of the clip editor
    /// uses such events.
    pub step: bool,
    /// Tells if the track records into a slot or waits for it. An event of
    /// the count-in has a tick before the start of the play.
    pub slot: bool,
}

/// Move the notes that a person played a little too early to the recording
/// start: at most `lead` ticks before `start`. A note keeps its length, or
/// its end if that is after the start. The last controller values before the
/// start count from the start. Events before the lead go away.
pub fn early_notes_at_start(events: &[RecordedEvent], start: f64, lead: f64) -> Vec<RecordedEvent> {
    let mut early: Vec<(f64, RecordedEvent)> = Vec::new();
    let mut result = Vec::new();
    for event in events.iter().filter(|e| e.tick >= start - lead) {
        if event.tick >= start {
            result.push(*event);
            continue;
        }
        let same = |other: &RecordedEvent| match (other.event, event.event) {
            (MidiEvent::Control { kind: a, .. }, MidiEvent::Control { kind: b, .. }) => a == b,
            (
                MidiEvent::NoteOn { pitch: a, .. } | MidiEvent::NoteOff { pitch: a, .. },
                MidiEvent::NoteOn { pitch: b, .. } | MidiEvent::NoteOff { pitch: b, .. },
            ) => a == b,
            _ => false,
        };
        let starts = matches!(event.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0);
        if starts || matches!(event.event, MidiEvent::Control { .. }) {
            // The same key again: the last note counts.
            early.retain(|(_, old)| !same(old));
            early.push((
                event.tick,
                RecordedEvent {
                    tick: start,
                    ..*event
                },
            ));
        } else if let Some((on, _)) = early.iter().find(|(_, old)| same(old)) {
            let tick = start + (event.tick - on).max(1.0);
            early.push((event.tick, RecordedEvent { tick, ..*event }));
        }
    }
    result.extend(early.into_iter().map(|(_, event)| event));
    result.sort_by(|a, b| a.tick.total_cmp(&b.tick));
    result
}

/// Make the notes of a recording from its note events.
///
/// `start` and `end` are the transport positions of the recording in ticks.
/// The note starts are from `start`. A note without an end ends at `end`.
/// Events outside the range are ignored. A note end without a start is
/// ignored. A note end before its start (after a loop wrap) ends the note at `end`.
pub fn notes_from_recording(events: &[RecordedEvent], start: f64, end: f64) -> Vec<Note> {
    let mut open: Vec<(u8, f64, u8)> = Vec::new();
    let mut notes = Vec::new();
    let close = |pitch: u8, on: f64, off: f64, velocity: u8| Note {
        start: on - start,
        length: if off >= on { off - on } else { end - on },
        pitch,
        velocity,
        chance: FULL_CHANCE,
        ..Default::default()
    };
    for event in events.iter().filter(|e| e.tick >= start && e.tick < end) {
        let (pitch, velocity) = match event.event {
            MidiEvent::NoteOn { pitch, velocity } => (pitch, velocity),
            MidiEvent::NoteOff { pitch, .. } => (pitch, 0),
            MidiEvent::Control { .. } => continue,
        };
        if let Some(index) = open.iter().position(|(p, ..)| *p == pitch) {
            let (pitch, on, velocity) = open.remove(index);
            notes.push(close(pitch, on, event.tick, velocity));
        }
        if velocity > 0 {
            open.push((pitch, event.tick, velocity));
        }
    }
    for (pitch, on, velocity) in open {
        notes.push(close(pitch, on, end, velocity));
    }
    notes
}

/// Make the controller values of a recording from its events.
///
/// `start` and `end` are the transport positions of the recording in ticks.
/// The value positions are from `start`. Events outside the range are ignored.
pub fn controls_from_recording(
    events: &[RecordedEvent],
    start: f64,
    end: f64,
) -> Vec<ControlPoint> {
    events
        .iter()
        .filter(|e| e.tick >= start && e.tick < end)
        .filter_map(|e| match e.event {
            MidiEvent::Control { kind, value } => Some(ControlPoint {
                tick: e.tick - start,
                kind,
                value,
            }),
            _ => None,
        })
        .collect()
}

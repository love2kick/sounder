//! The notes that went into a MIDI effect and came out of it in the last seconds, for its pictures.
//!
//! The engine sends them only for the devices whose pictures the window shows
//! ([`Controller::trace_devices`]).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sounder_engine::{DeviceId, MidiNote, MidiNow, MidiPoint};

use super::Controller;

/// The time that a history keeps in seconds.
const KEPT_SECONDS: f64 = 8.0;

/// The most notes that a history keeps.
const KEPT_NOTES: usize = 2_000;

/// The time after the last report in which a history counts as running.
const RUNNING: Duration = Duration::from_millis(250);

/// The longest time between a note that goes in and the one that comes out for it, in seconds.
const LATEST: f64 = 0.11;

/// A note of the last seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayedNote {
    /// Tells if the note came out of the effect. Else it went in.
    pub is_output: bool,
    /// The pitch.
    pub pitch: u8,
    /// The velocity from 1 to 127.
    pub velocity: u8,
    /// The start on the clock of the engine in seconds.
    pub start: f64,
    /// The end, or `None` while the note plays.
    pub end: Option<f64>,
}

/// The notes of a MIDI effect in the last seconds.
#[derive(Debug, Clone, Default)]
pub struct NoteHistory {
    notes: VecDeque<PlayedNote>,
    /// The last state from the engine and the time of its report.
    now: Option<(MidiNow, Instant)>,
}

impl NoteHistory {
    /// Add a report of the engine.
    pub(super) fn push(&mut self, point: MidiPoint) {
        match point {
            MidiPoint::Note(note) => self.add(note),
            MidiPoint::Now(now) => {
                // A new engine starts its clock again.
                if self.now.is_some_and(|(last, _)| now.seconds < last.seconds) {
                    self.notes.clear();
                }
                // The end of a note can be missing if the queue of the engine was full.
                for note in self.notes.iter_mut().filter(|note| note.end.is_none()) {
                    if now.held[usize::from(note.is_output)] & (1 << note.pitch) == 0 {
                        note.end = Some(now.seconds);
                    }
                }
                let oldest = now.seconds - KEPT_SECONDS;
                self.notes
                    .retain(|note| note.end.is_none_or(|end| end > oldest));
                self.now = Some((now, Instant::now()));
            }
        }
    }

    fn add(&mut self, note: MidiNote) {
        // A start of a key that plays ends its last note.
        let is_same = |old: &&mut PlayedNote| {
            old.end.is_none() && old.is_output == note.is_output && old.pitch == note.pitch
        };
        if let Some(old) = self.notes.iter_mut().rev().find(is_same) {
            old.end = Some(note.seconds);
        }
        if note.velocity == 0 {
            return;
        }
        if self.notes.len() == KEPT_NOTES {
            self.notes.pop_front();
        }
        self.notes.push_back(PlayedNote {
            is_output: note.is_output,
            pitch: note.pitch,
            velocity: note.velocity,
            start: note.seconds,
            end: None,
        });
    }

    /// The notes from the oldest start to the newest one.
    pub fn notes(&self) -> impl DoubleEndedIterator<Item = &PlayedNote> {
        self.notes.iter()
    }

    /// Give the last state while the engine sends reports.
    pub fn now(&self) -> Option<&MidiNow> {
        let (now, at) = self.now.as_ref()?;
        (at.elapsed() < RUNNING).then_some(now)
    }

    /// Give the time of now on the clock of the engine in seconds. It moves on between two reports.
    pub fn clock(&self) -> f64 {
        self.now.as_ref().map_or(0.0, |(now, at)| {
            now.seconds + at.elapsed().min(RUNNING).as_secs_f64()
        })
    }

    /// Tell if a note of the last `seconds` moves over the picture.
    pub fn moves(&self, seconds: f64) -> bool {
        let oldest = self.clock() - seconds;
        let is_shown = |note: &PlayedNote| note.end.is_none_or(|end| end > oldest);
        self.now().is_some() && self.notes.iter().any(is_shown)
    }

    /// Give each note that went in with the one that came out for it, the oldest first. This is
    /// for an effect that gives one note for each one.
    pub fn pairs(&self) -> Vec<(PlayedNote, PlayedNote)> {
        let mut outputs: Vec<&PlayedNote> = self.notes().filter(|n| n.is_output).collect();
        let inputs = self.notes().filter(|note| !note.is_output);
        inputs
            .filter_map(|input| {
                let is_answer = |output: &&PlayedNote| {
                    (input.start..=input.start + LATEST).contains(&output.start)
                };
                let place = outputs.iter().position(is_answer)?;
                Some((*input, *outputs.remove(place)))
            })
            .collect()
    }
}

impl Controller {
    /// The notes of a MIDI effect, or `None` if the engine does not send them.
    pub fn note_history(&self, id: DeviceId) -> Option<&NoteHistory> {
        self.histories.notes.get(&id)
    }

    /// Keep `points` as reports of the engine for the device `id`, for window tests without an
    /// audio device.
    #[cfg(test)]
    pub(crate) fn report_notes(&mut self, id: DeviceId, points: &[MidiPoint]) {
        for point in points {
            self.histories.push_notes(id, *point);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(seconds: f64, is_output: bool, pitch: u8, velocity: u8) -> MidiPoint {
        MidiPoint::Note(MidiNote {
            seconds,
            is_output,
            pitch,
            velocity,
        })
    }

    fn now(seconds: f64, held: [u128; 2]) -> MidiPoint {
        MidiPoint::Now(MidiNow {
            seconds,
            held,
            ..MidiNow::default()
        })
    }

    fn history(points: &[MidiPoint]) -> NoteHistory {
        let mut history = NoteHistory::default();
        points.iter().for_each(|point| history.push(*point));
        history
    }

    #[test]
    fn a_note_has_its_start_and_its_end() {
        let history = history(&[
            note(1.0, false, 60, 90),
            note(1.0, true, 64, 45),
            note(1.5, false, 60, 0),
            // A second start of a key that plays.
            note(2.0, true, 64, 50),
            now(2.1, [0, 1 << 64]),
        ]);
        let ends: Vec<_> = history.notes().map(|n| (n.pitch, n.end)).collect();
        assert_eq!(ends, [(60, Some(1.5)), (64, Some(2.0)), (64, None)]);
        assert!(history.moves(4.0) && history.clock() >= 2.1);
    }

    /// Without the report of an end no note stays on the picture.
    #[test]
    fn a_lost_end_ends_the_note_too() {
        let mut history = history(&[note(1.0, true, 60, 90), now(2.0, [0, 0])]);
        assert_eq!(history.notes().next().unwrap().end, Some(2.0));
        assert!(history.moves(4.0));
        history.push(now(11.0, [0, 0]));
        assert_eq!(history.notes().count(), 0);
        assert!(!history.moves(4.0));
    }

    #[test]
    fn a_new_engine_starts_a_new_history() {
        let mut history = history(&[note(100.0, true, 60, 90), now(100.0, [0, 1 << 60])]);
        history.push(now(0.1, [0, 0]));
        assert_eq!(history.notes().count(), 0);
    }

    #[test]
    fn each_input_finds_its_output() {
        let history = history(&[
            note(1.0, false, 60, 90),
            note(1.0, false, 64, 80),
            note(1.0, true, 61, 10),
            note(1.05, true, 65, 20),
            note(3.0, false, 70, 30),
        ]);
        let pairs = history.pairs();
        let pitches: Vec<_> = pairs.iter().map(|(a, b)| (a.pitch, b.pitch)).collect();
        assert_eq!(pitches, [(60, 61), (64, 65)]);
    }
}

//! The play before the range of an offline render.
//!
//! A play that starts at a position does not know what sounded before it: a
//! MIDI player gives no note that started earlier, and the reverbs and delays
//! are empty. Thus the render starts before its range and drops the audio up
//! to the range start. The range then sounds like the same part of the song.

use sounder_core::time::TempoTimeline;
use sounder_model::{MidiArrangementClip, Project, TimelineContent};

/// The shortest play before the range in seconds, for the tails of the notes
/// and effects that ended before the range.
const PRE_ROLL_SECONDS: f64 = 4.0;

/// The frames that the play starts before a held note.
const NOTE_MARGIN: f64 = 1_024.0;

/// The tolerance for float errors, in frames and in ticks.
const EPSILON: f64 = 1e-6;

/// The play before a range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PreRoll {
    /// The start of the play in ticks.
    pub(super) position: f64,
    /// The frames from the start of the play to the range start.
    pub(super) frames: u64,
}

impl PreRoll {
    /// Find the play before the range that starts at `start` ticks: at least
    /// [`PRE_ROLL_SECONDS`], and back to the start of each note that sounds at
    /// `start`, but not before the song start.
    pub(super) fn new(project: &Project, timeline: &TempoTimeline, start: f64) -> Self {
        let start = start.max(0.0);
        let at = timeline.ticks_to_samples(start);
        let mut from = at - PRE_ROLL_SECONDS * timeline.sample_rate();
        if let Some(note) = first_held_note(project, start) {
            from = from.min(timeline.ticks_to_samples(note) - NOTE_MARGIN);
        }
        // Whole frames: the range starts at the same place between two frames as without them.
        let frames = (at - from.max(0.0) + EPSILON).floor();
        if frames < 1.0 {
            return Self {
                position: start,
                frames: 0,
            };
        }
        Self {
            position: timeline.samples_to_ticks((at - frames).max(0.0)),
            frames: frames as u64,
        }
    }
}

/// Give the start of the earliest note of the arrangement that sounds at `tick`, in ticks.
fn first_held_note(project: &Project, tick: f64) -> Option<f64> {
    project
        .tracks()
        .iter()
        .flat_map(|track| &track.clips)
        .filter_map(|clip| match &clip.content {
            TimelineContent::Midi(midi) => held_note(midi, tick),
            TimelineContent::Audio(_) => None,
        })
        .min_by(f64::total_cmp)
}

/// Give the start on the timeline of the earliest note of `midi` that sounds at `tick`.
fn held_note(midi: &MidiArrangementClip, tick: f64) -> Option<f64> {
    let inside = tick - midi.start;
    if inside <= 0.0 || inside >= midi.length {
        return None;
    }
    let clip = midi.clip.played();
    let (_, position) = clip.loop_position(midi.offset + inside);
    clip.notes()
        .iter()
        .filter(|note| !note.muted && note.start < position && note.end() > position)
        .map(|note| tick - (position - note.start))
        // The clip does not play a note that starts before the clip or before this loop pass.
        .find(|&start| start >= midi.start - EPSILON)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::time::TimeSignature;
    use sounder_model::{MidiClip, Note};

    use super::*;

    const BAR: f64 = 3_840.0;

    /// Make a clip of 4 bars at bar 2 with `notes` as (start, length) in bars.
    fn clip(notes: &[(f64, f64)], looped: bool) -> MidiArrangementClip {
        let notes = notes
            .iter()
            .map(|&(start, length)| Note::new(start * BAR, length * BAR, 60, 100))
            .collect();
        MidiArrangementClip {
            clip: Arc::new(MidiClip::new(notes, 4.0 * BAR, looped)),
            start: BAR,
            length: 4.0 * BAR,
            offset: 0.0,
        }
    }

    #[test]
    fn a_note_is_held_only_between_its_start_and_its_end() {
        let midi = clip(&[(0.0, 1.0), (1.0, 2.0), (1.5, 2.0)], false);
        assert_eq!(held_note(&midi, 1.0 * BAR), None);
        assert_eq!(held_note(&midi, 1.5 * BAR), Some(BAR));
        assert_eq!(held_note(&midi, 2.0 * BAR), None);
        assert_eq!(held_note(&midi, 3.75 * BAR), Some(2.0 * BAR));
        assert_eq!(held_note(&midi, 4.25 * BAR), Some(2.5 * BAR));
        assert_eq!(held_note(&midi, 4.75 * BAR), None);
        assert_eq!(held_note(&midi, 9.0 * BAR), None);
    }

    #[test]
    fn a_muted_note_and_a_note_before_the_clip_start_do_not_count() {
        let mut midi = clip(&[(0.0, 2.0)], false);
        // The clip starts inside the note: the player does not play it.
        midi.offset = BAR;
        assert_eq!(held_note(&midi, 1.5 * BAR), None);
        midi.offset = 0.0;
        let mut note = midi.clip.notes()[0];
        note.muted = true;
        midi.clip = Arc::new(midi.clip.with_notes(vec![note]));
        assert_eq!(held_note(&midi, 1.5 * BAR), None);
    }

    #[test]
    fn a_looped_clip_holds_the_note_of_its_pass() {
        let mut midi = clip(&[(0.0, 1.0)], true);
        midi.clip = Arc::new(midi.clip.with_loop(0.0, BAR));
        assert_eq!(held_note(&midi, 3.5 * BAR), Some(3.0 * BAR));
    }

    #[test]
    fn the_play_starts_whole_frames_before_the_range_and_not_before_the_song() {
        let timeline = TempoTimeline::constant(48_000.0, 120.0, TimeSignature::default());
        let project = Project::new();
        let roll = |start| PreRoll::new(&project, &timeline, start);
        let at = |position, frames| PreRoll { position, frames };
        assert_eq!(roll(0.0), at(0.0, 0));
        // One bar is 2 seconds.
        assert_eq!(roll(BAR), at(0.0, 96_000));
        assert_eq!(roll(10.0 * BAR), at(8.0 * BAR, 192_000));
        // 1/3 of a tick is 8 1/3 frames.
        let part = roll(1.0 / 3.0);
        assert_eq!(part.frames, 8);
        assert!((part.position * 25.0 - 1.0 / 3.0).abs() < 1e-6, "{part:?}");
    }
}

//! The note values of the delay time.

use sounder_dsp::effects::echo;

/// A note value: the step of Sync and the switch Triplet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) step: usize,
    pub(super) is_triplet: bool,
}

impl Note {
    /// Give the 12 note values from the shortest to the longest one. A
    /// dotted triplet is as long as a straight note: it is not in the list.
    pub(super) fn all() -> Vec<Self> {
        let mut notes: Vec<Self> = (1..echo::SYNC_STEPS.len())
            .flat_map(|step| [false, true].map(|is_triplet| Self { step, is_triplet }))
            .filter(|note| !(note.is_triplet && echo::SYNC_STEPS[note.step].ends_with("dotted")))
            .collect();
        notes.sort_by(|a, b| a.beats().total_cmp(&b.beats()));
        notes
    }

    pub(super) fn beats(self) -> f64 {
        echo::note_beats(self.step, self.is_triplet)
    }

    pub(super) fn name(self) -> String {
        let name = echo::SYNC_STEPS[self.step];
        if self.is_triplet {
            format!("{name} triplet")
        } else {
            name.to_owned()
        }
    }

    /// Give the place in [`Self::all`] of the note value that is nearest to a
    /// length in quarter notes.
    pub(super) fn nearest(beats: f64) -> usize {
        let distance = |note: &Self| (note.beats() / beats.max(1e-6)).ln().abs();
        let notes = Self::all();
        let near =
            (0..notes.len()).min_by(|a, b| distance(&notes[*a]).total_cmp(&distance(&notes[*b])));
        near.unwrap_or(0)
    }

    /// Give the parameter changes that set the note value.
    pub(super) fn changes(self) -> Vec<(usize, f32)> {
        vec![
            (echo::SYNC, self.step as f32),
            (echo::TRIPLET, f32::from(u8::from(self.is_triplet))),
        ]
    }
}

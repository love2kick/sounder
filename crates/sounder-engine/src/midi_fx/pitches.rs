//! The memory of the effects that change the pitch of a note: the end of a note goes to the pitch
//! that its start got, also after a change of the values.

use super::KEYS;
use super::values::bit;
use crate::midi::NoteBuffer;

/// The pitch that each input note got: the input note number is the index.
#[derive(Debug, Clone, Copy)]
pub(super) struct PitchMemory {
    pitch: [Option<u8>; KEYS],
    /// The input notes that did not play.
    muted: u128,
}

impl Default for PitchMemory {
    fn default() -> Self {
        Self {
            pitch: [None; KEYS],
            muted: 0,
        }
    }
}

impl PitchMemory {
    /// Start a note with the new pitch `to` for the input note `from`.
    pub(super) fn note_on(&mut self, from: u8, to: u8, velocity: u8, out: &mut NoteBuffer) {
        self.muted &= !bit(from);
        let before = self.pitch[usize::from(from)].replace(to);
        // The same key two times without an end: nothing else ends the first note.
        if let Some(before) = before.filter(|before| *before != to && ends_repeats()) {
            out.note_off(before);
        }
        out.note_on(to, velocity);
    }

    /// Let the input note `from` not play. Its end gives nothing.
    pub(super) fn mute(&mut self, from: u8, out: &mut NoteBuffer) {
        self.muted |= bit(from);
        if let Some(before) = self.pitch[usize::from(from)].take() {
            out.note_off(before);
        }
    }

    /// End the note of the input note `from`. An unknown note ends without a change.
    pub(super) fn note_off(&mut self, from: u8, out: &mut NoteBuffer) {
        let to = self.pitch[usize::from(from)].take();
        let is_muted = self.muted & bit(from) != 0;
        self.muted &= !bit(from);
        if to.is_some() || !is_muted {
            out.note_off(to.unwrap_or(from));
        }
    }

    /// End all notes.
    pub(super) fn flush(&mut self, out: &mut NoteBuffer) {
        self.muted = 0;
        for pitch in self.pitch.iter_mut().filter_map(Option::take) {
            out.note_off(pitch);
        }
    }
}

/// Tell if a second start of a key ends its first note.
#[cfg(not(test))]
fn ends_repeats() -> bool {
    true
}

#[cfg(test)]
use old_repeats::ends_repeats;

/// The old code left the first note without an end. The test of the old events turns this on.
#[cfg(test)]
pub(super) mod old_repeats {
    use std::cell::Cell;

    thread_local! {
        pub static IS_OLD: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn ends_repeats() -> bool {
        !IS_OLD.get()
    }
}

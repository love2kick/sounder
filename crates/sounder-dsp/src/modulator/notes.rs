//! The notes of the track that start a modulator again.

/// What starts the cycle of a modulator again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retrigger {
    /// Nothing: the cycle runs on, and in sync it follows the song.
    Off,
    /// Each note.
    Notes,
    /// Each note, for one cycle. Then the output stays at the end of the cycle.
    Once,
}

impl Retrigger {
    /// The names for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Off", "Notes", "Once"];

    /// Give the mode for a parameter step.
    pub fn from_step(step: f32) -> Self {
        match step.round() as i32 {
            1 => Self::Notes,
            2 => Self::Once,
            _ => Self::Off,
        }
    }
}

/// The notes that start in the next frames.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct NoteStarts {
    /// Bit n is a note that starts after n frames.
    frames: u32,
}

impl NoteStarts {
    /// The last frame with a place of its own. While a modulator moves a target, the engine reads it
    /// at least each 32 frames, so a part has no more frames.
    const LAST: usize = 31;

    /// Add a note that starts after `frames` frames.
    pub(super) fn add(&mut self, frames: usize) {
        self.frames |= 1 << frames.min(Self::LAST);
    }

    /// Give the frames up to the next note and go there, if it starts in the next `count` frames.
    /// Else go over them.
    pub(super) fn next_in(&mut self, count: usize) -> Option<usize> {
        let before = self.frames.trailing_zeros();
        if (before as usize) < count.min(Self::LAST + 1) {
            // The notes after this one count from its frame.
            self.frames = (self.frames >> before) & !1;
            return Some(before as usize);
        }
        self.frames = self.frames.checked_shr(count as u32).unwrap_or(0);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The notes keep their frames for each split of the block.
    #[test]
    fn the_notes_start_at_their_frames_in_parts_of_each_size() {
        for size in [1, 5, 17, 32, 64] {
            let mut notes = NoteStarts::default();
            let mut found = Vec::new();
            for frame in [0, 3, 4, 31] {
                notes.add(frame);
            }
            let mut start = 0;
            while start < 64 {
                let (mut at, mut left) = (start, size);
                while let Some(before) = notes.next_in(left) {
                    (at, left) = (at + before, left - before);
                    found.push(at);
                }
                start += size;
            }
            assert_eq!(found, [0, 3, 4, 31], "{size}");
        }
    }
}

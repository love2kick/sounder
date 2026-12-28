//! The sound of an edit: a new step or a note of the piano roll plays one time when the person
//! makes it.
//!
//! This module has the one rule for it: while the transport runs, an edit makes no sound of its
//! own. The song plays the note at its place, and a hit out of the rhythm would disturb it. The
//! views tell each edit and do not ask for the transport. A pad, a key or the name of a row is
//! no edit: it plays at all times ([`Controller::preview_pad`], [`Controller::preview_note`]).

use sounder_engine::TrackId;

use super::Controller;

/// The note of an edit that sounds now.
#[derive(Debug, Default)]
pub(super) struct EditSound {
    held: Option<(TrackId, u8)>,
}

impl Controller {
    /// Tell if the transport runs: the song or a Session clip plays, a Play waits for the
    /// engine, or a count-in counts. A recording runs the transport too.
    fn transport_runs(&self) -> bool {
        self.wants_play() || self.count_in_beats() > 0
    }

    /// Play the pad of a new step one time. While the transport runs, do nothing.
    pub fn hear_step(&mut self, track: TrackId, pad: usize, velocity: u8) {
        if self.transport_runs() {
            return;
        }
        // The release follows at once, so a note repeat stops after its first hit (D85).
        self.preview_pad(track, pad, velocity);
        self.preview_pad(track, pad, 0);
    }

    /// Play the note that the person edits, or end it (velocity 0). While the transport runs,
    /// no note starts.
    ///
    /// Only a note that started here gets an end: another end would cut the note of the song.
    pub fn hear_edited_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        if velocity > 0 {
            if !self.transport_runs() {
                self.edit_sound.held = Some((track, pitch));
                self.preview_note(track, pitch, velocity);
            }
        } else if self.edit_sound.held == Some((track, pitch)) {
            self.edit_sound.held = None;
            self.preview_note(track, pitch, 0);
        }
    }
}

#[cfg(test)]
mod tests;

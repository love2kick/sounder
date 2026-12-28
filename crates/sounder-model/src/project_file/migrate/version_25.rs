//! Version 25: the arm of a MIDI track comes only from its button.

use crate::project_file::file_types::ProjectFile;

/// Turn the arm of the MIDI tracks off.
///
/// Before phase 130 the selection of a MIDI track armed it: the arm of
/// such a file is not a wish of the user. An audio track has its arm
/// only from its button.
pub(super) fn disarm_midi_tracks(file: &mut ProjectFile) {
    for track in file.tracks.iter_mut().filter(|t| t.midi) {
        track.armed = false;
    }
}

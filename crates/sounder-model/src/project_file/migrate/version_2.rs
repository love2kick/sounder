//! Version 2: a MIDI track can have no instrument.

use crate::project_file::file_types::ProjectFile;

/// Mark each track with an instrument as a MIDI track: version 1 had no mark.
pub(super) fn mark_midi_tracks(file: &mut ProjectFile) {
    for track in &mut file.tracks {
        track.midi = track.instrument.is_some();
    }
}

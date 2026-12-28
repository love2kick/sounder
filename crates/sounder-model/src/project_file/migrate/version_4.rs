//! Version 4: a track has a MIDI output route.

use crate::project::MidiOutputRoute;
use crate::project_file::file_types::ProjectFile;

/// Change the flag `midi_out` to a route to all ports.
pub(super) fn midi_out_to_route(file: &mut ProjectFile) {
    for track in &mut file.tracks {
        if std::mem::take(&mut track.midi_out) {
            track.midi_output = Some(MidiOutputRoute::default());
        }
    }
}

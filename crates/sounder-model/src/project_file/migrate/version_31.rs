//! Version 31: a pad of a drum machine has an end of its sample and a pitch envelope.

use super::drum_params::{DRUM_PARAMS_30, drum_machines};
use crate::midi::DRUM_PADS;
use crate::project_file::file_types::ProjectFile;

/// The defaults of the new pad parameters: the end of the sample,
/// the amount in semitones and the time in seconds of the pitch envelope.
const NEW_PAD_DEFAULTS: [f32; 3] = [1.0, 0.0, 0.1];

/// Add the new values of each pad. As in version 26: a lane needs the value of
/// its parameter.
pub(super) fn add_pad_envelopes(file: &mut ProjectFile) {
    for instrument in drum_machines(file, DRUM_PARAMS_30) {
        for _ in 0..DRUM_PADS {
            instrument.params.extend(NEW_PAD_DEFAULTS);
        }
    }
}

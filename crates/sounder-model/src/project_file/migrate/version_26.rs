//! Version 26: a pad of a drum machine has a mute and a solo.

use super::drum_params::{DRUM_PARAMS_25, DRUM_PARAMS_30, drum_machines};
use crate::project_file::file_types::ProjectFile;

/// Add the mutes and the solos, all off. An automation lane needs the value of
/// its parameter when it stops.
pub(super) fn add_pad_mutes(file: &mut ProjectFile) {
    for instrument in drum_machines(file, DRUM_PARAMS_25) {
        instrument.params.resize(DRUM_PARAMS_30, 0.0);
    }
}

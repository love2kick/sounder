//! Version 50: the vocoder fades between its carriers and its numbers of bands.

use super::old_jumps::{Jumps, keep_old_jumps};
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// The values that a vocoder before version 50 took in another way: the carrier and the number of
/// bands jumped, and the lowest and the highest frequency moved the filters in each frame.
const JUMPS: [Jumps; 1] = [(DeviceKind::Vocoder, &[0, 1, 2, 3])];

/// Mark each vocoder whose carrier, number of bands or range something moves.
pub(super) fn keep_vocoder_jumps(file: &mut ProjectFile) {
    keep_old_jumps(file, &JUMPS);
}

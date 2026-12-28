//! Version 45: the chorus, the phaser and the auto pan fade between their steps.

use super::old_jumps::{Jumps, keep_old_jumps};
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// The steps that jumped before version 45: the mode of the chorus, the mode and the stages of
/// the phaser, the shape of the auto pan.
const JUMPS: [Jumps; 3] = [
    (DeviceKind::Chorus, &[0]),
    (DeviceKind::Phaser, &[0, 6]),
    (DeviceKind::AutoPan, &[1]),
];

/// Mark each chorus, phaser and auto pan whose steps something moves.
pub(super) fn keep_effect_jumps(file: &mut ProjectFile) {
    keep_old_jumps(file, &JUMPS);
}

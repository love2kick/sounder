//! Version 43: the saturator has four more curves.

use super::old_ranges::keep_old_ranges;
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// The parameter of the curve of a saturator. Version 43 gives it more steps.
const CURVE: usize = 1;

/// Mark each saturator whose curve something moves.
pub(super) fn keep_saturator_curves(file: &mut ProjectFile) {
    keep_old_ranges(file, DeviceKind::Saturator, &[CURVE]);
}

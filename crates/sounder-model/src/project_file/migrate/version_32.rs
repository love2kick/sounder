//! Version 32: the EQ has 8 free points with a wider frequency range.

use super::old_ranges::keep_old_ranges;
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// The frequency parameters of an EQ before version 32: the four bands.
const FREQUENCIES: [usize; 4] = [0, 2, 5, 8];

/// Mark each EQ whose frequency something moves.
pub(super) fn keep_eq_ranges(file: &mut ProjectFile) {
    keep_old_ranges(file, DeviceKind::Eq, &FREQUENCIES);
}

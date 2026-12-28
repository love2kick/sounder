//! Version 44: the filter and the auto filter have three more types.

use super::old_ranges::keep_old_ranges;
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// The parameter of the type of a filter and of an auto filter. Version 44 gives it more steps.
const FILTER_TYPE: usize = 0;

/// Mark each filter and each auto filter whose type something moves.
pub(super) fn keep_filter_types(file: &mut ProjectFile) {
    keep_old_ranges(file, DeviceKind::Filter, &[FILTER_TYPE]);
    keep_old_ranges(file, DeviceKind::AutoFilter, &[FILTER_TYPE]);
}

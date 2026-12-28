//! Version 56: each peak over the closing level starts the hold time of a gate again.

use super::visit_file_devices;
use crate::device::DeviceKind;
use crate::project_file::file_types::ProjectFile;

/// Mark each gate: its old hold time adds up over the peaks.
pub(super) fn keep_gate_hold(file: &mut ProjectFile) {
    visit_file_devices(file, &mut |device| {
        device.old_ranges |= device.kind == DeviceKind::Gate;
    });
}

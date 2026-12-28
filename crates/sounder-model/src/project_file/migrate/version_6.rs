//! Version 6: a pad of a drum machine has a device chain.

use super::drum_params::{PAD_OUTPUT, PAD_PARAMS};
use crate::device::{DeviceId, DeviceModel};
use crate::midi::{DRUM_PADS, InstrumentKind};
use crate::project_file::file_types::{InstrumentFile, ProjectFile};
use crate::rack::{all_device_ids, visit_devices_mut};

/// Change the pad outputs to return tracks (version 5) to pad chains.
///
/// A pad that played to return track N gets a copy of the devices of that
/// return track as its pad chain, with new device IDs. Its output becomes
/// the pad chain (value 1).
pub(super) fn pad_outputs_to_chains(file: &mut ProjectFile) {
    let mut next = highest_device_id(file) + 1;
    let returns: Vec<Vec<DeviceModel>> = file.returns.iter().map(|r| r.devices.clone()).collect();
    for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
        if instrument.kind != InstrumentKind::Drums {
            continue;
        }
        for pad in 0..DRUM_PADS {
            let Some(output) = take_pad_output(instrument, pad) else {
                continue;
            };
            let mut chain = returns.get(output - 1).cloned().unwrap_or_default();
            visit_devices_mut(&mut chain, &mut |device| {
                device.id = DeviceId(next);
                next += 1;
            });
            if instrument.pad_chains.len() <= pad {
                instrument.pad_chains.resize_with(pad + 1, Vec::new);
            }
            instrument.pad_chains[pad] = chain;
        }
    }
}

/// Give the highest device ID of the channels, or 0. No instrument of version 5 has devices.
fn highest_device_id(file: &ProjectFile) -> u32 {
    let mut ids = Vec::new();
    let tracks = file.tracks.iter().map(|t| &t.devices);
    let returns = file.returns.iter().map(|r| &r.devices);
    for list in tracks.chain(returns).chain([&file.master_devices]) {
        all_device_ids(list, &mut ids);
    }
    ids.iter().map(|id| id.0).max().unwrap_or(0)
}

/// Give the number of the return track (from 1) that `pad` plays to, and set the output to the
/// pad chain. Gives `None` for a pad that plays to the drum machine.
fn take_pad_output(instrument: &mut InstrumentFile, pad: usize) -> Option<usize> {
    let value = instrument.params.get_mut(pad * PAD_PARAMS + PAD_OUTPUT)?;
    let output = value.round() as usize;
    if output == 0 {
        return None;
    }
    *value = 1.0;
    Some(output)
}

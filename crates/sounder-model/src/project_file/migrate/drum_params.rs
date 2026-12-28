//! The parameter lists of the drum machine in older versions (see `sounder_dsp::drums`).

use crate::midi::{DRUM_PADS, InstrumentKind};
use crate::project_file::file_types::{InstrumentFile, ProjectFile};

/// The drum machine pad parameter of the output in versions 1 to 5.
pub(in crate::project_file) const PAD_OUTPUT: usize = 17;

/// The number of parameters of one drum machine pad before version 31.
pub(in crate::project_file) const PAD_PARAMS: usize = 23;

/// The number of drum machine parameters before version 26: the pads and the
/// output volume. Then a mute and a solo for each pad follow.
pub(in crate::project_file) const DRUM_PARAMS_25: usize = DRUM_PADS * PAD_PARAMS + 1;

/// The number of drum machine parameters in the versions 26 to 30.
pub(in crate::project_file) const DRUM_PARAMS_30: usize = DRUM_PARAMS_25 + 2 * DRUM_PADS;

/// Give the drum machines with `count` parameters: the full list of an older version. The
/// frozen tracks keep their originals, so they are in it too.
pub(super) fn drum_machines(
    file: &mut ProjectFile,
    count: usize,
) -> impl Iterator<Item = &mut InstrumentFile> {
    file.tracks
        .iter_mut()
        .chain(&mut file.frozen)
        .filter_map(|t| t.instrument.as_mut())
        .filter(move |i| i.kind == InstrumentKind::Drums && i.params.len() == count)
}

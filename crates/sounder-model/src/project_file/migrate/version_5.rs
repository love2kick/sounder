//! Version 5: an instrument has a list of sample files.

use crate::project_file::file_types::ProjectFile;

/// Put the one sample of a sampler into the list.
pub(super) fn sample_to_list(file: &mut ProjectFile) {
    for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
        if let Some(sample) = instrument.sample.take() {
            instrument.samples = vec![Some(sample)];
        }
    }
}

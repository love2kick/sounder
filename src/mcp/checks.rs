//! The worker tools of the hearing aids that check the music: `masking`,
//! `sound_check`, `reference_compare` and `preset_preview`.
//!
//! Like [`super::ears`], each function reads the project on the controller
//! thread and gives a [`Task`] for a worker thread. The renders are offline
//! copies in the agent folder: the project of the person does not change.

pub(super) mod describe_sound;
pub(super) mod heard;
pub(super) mod masking;
pub(super) mod notes;
pub(super) mod preview;
pub(super) mod reference;
pub(super) mod sound_check;

pub(super) use describe_sound::{side_percent, spectrum_shape};
pub(super) use masking::MASK_BANDS;
pub use masking::masking;
pub use preview::preset_preview;
pub(super) use preview::{Preview, prepare_preview};
pub use reference::reference_compare;
pub(super) use reference::{broad_bands, curves_picture, tilt};
pub use sound_check::sound_check;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::TrackId;

use super::ears::{Export, cache_folder, cached_export, stem_groups};
use crate::controller::{Controller, Stem};
use crate::project_io::ExportRange;
use masking::db;

/// Give the mean of the channels of a buffer.
pub(super) fn mono(buffer: &AudioBuffer) -> Vec<f32> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    let n = channels.len().max(1) as f32;
    (0..buffer.frames())
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / n)
        .collect()
}

/// Give the renders of the parts of a mix: each track alone, also inside a group, so a group never counts
/// against its own tracks. The stem of a track has the sound of its sends
/// in the return tracks, so a return track is not a part of its own: its
/// sound counts for the tracks that send to it. A muted track is silent, as in
/// the mix (see [`Controller::part_project`]): only `open` plays with an open fader.
pub(super) fn part_exports(
    c: &Controller,
    range: ExportRange,
    open: Option<TrackId>,
) -> Result<Vec<PartExport>, String> {
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let groups = stem_groups(c, true);
    let mut parts = Vec::new();
    for ((name, stem), (_, group)) in c.stems_of(true).into_iter().zip(groups) {
        let Stem::Track(id) = stem else {
            continue;
        };
        let project = if open == Some(id) {
            c.stem_project(stem)
        } else {
            c.part_project(id)
        };
        let Some(project) = project else {
            continue;
        };
        parts.push(PartExport {
            id,
            name,
            group,
            closed: c.closed_reason(id),
            export: cached_export(c, &dir, project, settings, range, 0.0),
        });
    }
    Ok(parts)
}

/// The render of one part of a mix.
pub(super) struct PartExport {
    /// The track.
    pub(super) id: TrackId,
    /// The name of the track.
    pub(super) name: String,
    /// The name of the group around the track.
    pub(super) group: Option<String>,
    /// The reason why the master does not get the signal of the track after its fader, or `None`.
    pub(super) closed: Option<String>,
    /// The render.
    pub(super) export: Export,
}

/// Give the RMS level in dB of a part of a signal.
pub(super) fn level_at(signal: &[f32], rate: f64, from: f64, to: f64) -> f64 {
    let (a, b) = (
        (from.max(0.0) * rate) as usize,
        (to.max(0.0) * rate) as usize,
    );
    let part = &signal[a.min(signal.len())..b.min(signal.len())];
    let ms = part
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        / part.len().max(1) as f64;
    db(ms)
}

#[cfg(test)]
mod tests;

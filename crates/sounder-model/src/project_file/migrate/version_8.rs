//! Version 8: an audio clip has a seam fade and a warp mode.

use sounder_core::warp::WarpMode;

use crate::clip::ClipParams;
use crate::project_file::file_types::{ClipContentFile, ProjectFile, SlotContentFile};

/// Give the audio clips the default seam fade and the warp mode Tones, the
/// only warp mode before version 8.
pub(super) fn set_clip_defaults(file: &mut ProjectFile) {
    for track in &mut file.tracks {
        for clip in &mut track.clips {
            if let ClipContentFile::Audio {
                audio, warp_mode, ..
            } = &mut clip.content
            {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
                *warp_mode = WarpMode::Tones;
            }
        }
        for slot in track.slots.iter_mut().flatten() {
            if let SlotContentFile::Audio(audio) = &mut slot.content {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
            }
        }
    }
}

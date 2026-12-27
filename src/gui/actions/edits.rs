//! The edits of the audio clips, of the takes and of a time range.

use sounder_engine::TrackId;
use sounder_model::{ClipId, ExternalInput, WarpMode};

use crate::audio_edit::SliceMode;
use crate::controller::Controller;

/// An edit of a time range in the Arrangement view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeEdit {
    /// Copy the clips in the range.
    Copy,
    /// Copy the clips in the range and clear the range.
    Cut,
    /// Clear the range.
    Delete,
    /// Put a copy of the range directly after it.
    Duplicate,
    /// Insert silence of the range length at the range start.
    InsertTime,
    /// Delete the time of the range on all tracks and close the gap: the
    /// later clips, automation points, locators and tempo points move
    /// earlier. The tracks of the range do not matter.
    DeleteTime,
}

/// An audio clip edit, a take edit or a recording setting. See the
/// functions of the controller with the same names.
#[derive(Debug, Clone, PartialEq)]
pub enum EditAction {
    /// Clip gain in dB.
    Gain(ClipId, f32),
    /// Clip transpose in semitones.
    Transpose(ClipId, f32),
    /// Play the clip backwards or forwards.
    Reverse(ClipId, bool),
    /// Fade in and fade out in milliseconds.
    Fades(ClipId, f32, f32),
    /// Loop seam crossfade in milliseconds.
    SeamFade(ClipId, f32),
    /// Crossfade into the next clip, length in ticks.
    CrossfadeNext(ClipId, f64),
    /// Warp mode.
    WarpMode(ClipId, WarpMode),
    /// Find the tempo and turn warp on.
    DetectTempo(ClipId),
    /// Put the transients on the grid with warp markers: grid step in ticks, strength 0 to 1.
    QuantizeAudio(ClipId, f64, f32),
    /// Add a warp marker at a source frame.
    AddMarker(ClipId, u64),
    /// Move a warp marker to a tick from the first source frame.
    MoveMarker(ClipId, usize, f64),
    /// Remove a warp marker.
    RemoveMarker(ClipId, usize),
    /// Join the clips of a track in a range of ticks.
    Consolidate(TrackId, f64, f64),
    /// Cut a clip into slices on a new drum track.
    Slice(ClipId, SliceMode),
    /// Put the drum hits of a clip on a new drum track.
    DrumsToMidi(ClipId),
    /// Copy a range of ticks of a take lane to the timeline.
    Comp(TrackId, usize, f64, f64),
    /// Remove a take lane.
    RemoveTake(TrackId, usize),
    /// The count-in in bars.
    CountIn(u32),
    /// Punch in and punch out.
    Punch(bool, bool),
    /// The input channels of an audio track.
    ExternalInput(TrackId, ExternalInput),
}

impl EditAction {
    /// Do the edit in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Gain(id, db) => controller.set_clip_gain(id, db),
            Self::Transpose(id, st) => controller.set_clip_transpose(id, st),
            Self::Reverse(id, on) => controller.set_clip_reverse(id, on),
            Self::Fades(id, fade_in, fade_out) => controller.set_clip_fades(id, fade_in, fade_out),
            Self::SeamFade(id, ms) => controller.set_seam_fade(id, ms),
            Self::CrossfadeNext(id, ticks) => controller.crossfade_next(id, ticks),
            Self::WarpMode(id, mode) => controller.set_warp_mode(id, mode),
            Self::DetectTempo(id) => controller.detect_tempo(id).map(|_| ()),
            Self::QuantizeAudio(id, grid, strength) => {
                controller.quantize_audio(id, grid, strength).map(|_| ())
            }
            Self::AddMarker(id, frame) => controller.add_warp_marker(id, frame).map(|_| ()),
            Self::MoveMarker(id, index, tick) => controller.move_warp_marker(id, index, tick),
            Self::RemoveMarker(id, index) => controller.remove_warp_marker(id, index),
            Self::Consolidate(track, start, end) => controller.consolidate(track, start, end),
            Self::Slice(id, mode) => controller.slice_clip(id, mode).map(|_| ()),
            Self::DrumsToMidi(id) => controller.drums_to_midi(id).map(|_| ()),
            Self::Comp(track, lane, start, end) => controller.comp_take(track, lane, start, end),
            Self::RemoveTake(track, lane) => controller.remove_take(track, lane),
            Self::CountIn(bars) => {
                controller.set_count_in(bars);
                Ok(())
            }
            Self::Punch(punch_in, punch_out) => {
                controller.set_punch(punch_in, punch_out);
                Ok(())
            }
            Self::ExternalInput(track, input) => controller.set_external_input(track, input),
        }
    }
}

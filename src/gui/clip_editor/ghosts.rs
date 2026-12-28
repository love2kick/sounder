//! The notes of the other clips in grey.

use std::sync::Arc;

use eframe::egui::Color32;
use sounder_model::{MidiArrangementClip, MidiClip, Note, TimelineContent};

use super::open_clip::OpenClip;
use super::titles::clip_track;
use crate::controller::{ClipRef, Controller};

/// The color of the notes of the other clips of the track.
pub(super) const GHOST_COLOR: Color32 = Color32::from_gray(110);

/// The color of the notes of the clips of the other tracks.
pub(super) const OTHER_TRACK_COLOR: Color32 = Color32::from_rgb(170, 120, 200);

/// Add the notes of the timeline clip `other` that `this` overlaps to `out`,
/// at their places in the content of `this` (from 0 to `length` ticks).
fn place_ghosts(
    this: &MidiArrangementClip,
    other: &MidiArrangementClip,
    length: f64,
    out: &mut Vec<Note>,
) {
    let content = other.clip.length().max(1.0);
    let repeats = ((other.length + other.offset) / content).ceil().max(1.0) as usize;
    for repeat in 0..repeats {
        for note in other.clip.notes() {
            let in_other = note.start + repeat as f64 * content - other.offset;
            if in_other < 0.0 || in_other >= other.length {
                continue;
            }
            let start = other.start + in_other - this.start + this.offset;
            if (0.0..length).contains(&start) {
                out.push(Note { start, ..*note });
            }
        }
    }
}

/// A note of another clip in the piano roll: the note at its place in the
/// content of the edited clip, its clip, and `true` if the clip is on another track.
pub(super) type Ghost = (Note, ClipRef, bool);

/// The key of the cached ghost notes: the clip, the project revision and the two ghost switches.
type GhostKey = (ClipRef, u64, bool, bool);

/// The notes of the other clips behind the notes.
pub(super) struct Ghosts {
    /// Tells if the notes of the other clips of the track show.
    pub(super) on: bool,
    /// Tells if the notes of the clips of the other tracks show.
    pub(super) other_tracks: bool,
    /// The notes of the last frame and what they depend on.
    cache: Option<(GhostKey, Arc<Vec<Ghost>>)>,
}

impl Default for Ghosts {
    fn default() -> Self {
        Self {
            on: true,
            other_tracks: false,
            cache: None,
        }
    }
}

impl Ghosts {
    /// Give the notes of the clips that show with `clip`. They change only with the project.
    pub(super) fn notes(&mut self, controller: &Controller, clip: OpenClip<'_>) -> Arc<Vec<Ghost>> {
        let revision = controller.project().revision();
        let key = (clip.id, revision, self.on, self.other_tracks);
        if let Some((cached, ghosts)) = &self.cache
            && *cached == key
        {
            return Arc::clone(ghosts);
        }
        let ghosts = Arc::new(ghost_notes(
            controller,
            clip.id,
            clip.midi,
            self.on,
            self.other_tracks,
        ));
        self.cache = Some((key, Arc::clone(&ghosts)));
        ghosts
    }
}

/// Give the notes of the other MIDI clips, at their places in the content
/// of `clip`. With `same_track`, the clips of the track of `clip`: a
/// timeline clip gets the notes of the other timeline clips that it
/// overlaps, a slot clip the notes of the other slots of its track. With
/// `other_tracks`, the clips of the other MIDI tracks: the timeline clips
/// that overlap `clip`, or the slots of the same scene.
fn ghost_notes(
    controller: &Controller,
    clip: ClipRef,
    midi: &MidiClip,
    same_track: bool,
    other_tracks: bool,
) -> Vec<Ghost> {
    let project = controller.project();
    let mut ghosts = Vec::new();
    let Some(home) = clip_track(controller, clip) else {
        return ghosts;
    };
    let tracks = project.tracks().iter().filter(|t| {
        t.is_midi()
            && if t.id == home {
                same_track
            } else {
                other_tracks
            }
    });
    match clip {
        ClipRef::Timeline(id) => {
            let Some(TimelineContent::Midi(this)) = project.clip(id).map(|(_, c)| &c.content)
            else {
                return ghosts;
            };
            let mut placed = Vec::new();
            for model in tracks {
                for other in model.clips.iter().filter(|c| c.id != id) {
                    if let TimelineContent::Midi(midi_clip) = &other.content {
                        placed.clear();
                        place_ghosts(this, midi_clip, midi.length(), &mut placed);
                        let source = ClipRef::Timeline(other.id);
                        let foreign = model.id != home;
                        ghosts.extend(placed.iter().map(|note| (*note, source, foreign)));
                    }
                }
            }
        }
        ClipRef::Slot(_, scene) => {
            for model in tracks {
                for (index, slot) in model.slots.iter().enumerate() {
                    // The same track shows the other scenes, the other tracks the same scene.
                    let wanted = if model.id == home {
                        index != scene
                    } else {
                        index == scene
                    };
                    if !wanted {
                        continue;
                    }
                    if let Some(other) = slot.as_ref().and_then(|s| s.clip.midi()) {
                        let source = ClipRef::Slot(model.id, index);
                        let foreign = model.id != home;
                        ghosts.extend(
                            other
                                .notes()
                                .iter()
                                .filter(|n| n.start < midi.length())
                                .map(|note| (*note, source, foreign)),
                        );
                    }
                }
            }
        }
    }
    ghosts
}

#[cfg(test)]
mod tests;

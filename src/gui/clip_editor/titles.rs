//! The track, the place and the name of a clip as texts.

use eframe::egui::{self, Ui};
use sounder_core::time::MusicalPosition;
use sounder_engine::TrackId;
use sounder_model::Project;

use super::ClipEditorUi;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ShowAction};
use crate::gui::info::Hint;
use crate::gui::line_light;

/// Give the length of a timeline clip in ticks at the project tempo: the
/// time axis of its clip envelopes.
pub(super) fn timeline_clip_length(controller: &Controller, id: sounder_model::ClipId) -> f64 {
    controller
        .project()
        .clip(id)
        .map_or(0.0, |(_, clip)| clip.length(controller.settings().tempo))
}

/// Give the track of a clip, or `None` if the clip does not exist.
pub(super) fn clip_track(controller: &Controller, clip: ClipRef) -> Option<TrackId> {
    match clip {
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene).map(|_| track),
        ClipRef::Timeline(id) => controller.project().clip(id).map(|(track, _)| track),
    }
}

/// Give the clip that "Edit notes" opens for `track`: the `open` clip if it is
/// on the track, else the first timeline clip, else the first slot with a
/// clip. `None` if the track has no clip.
pub fn track_clip(project: &Project, track: TrackId, open: Option<ClipRef>) -> Option<ClipRef> {
    let on_track = |clip: ClipRef| match clip {
        ClipRef::Slot(t, scene) => t == track && project.slot(t, scene).is_some(),
        ClipRef::Timeline(id) => project.clip(id).is_some_and(|(t, _)| t == track),
    };
    if let Some(clip) = open.filter(|c| on_track(*c)) {
        return Some(clip);
    }
    let model = project.track(track)?;
    model
        .clips
        .first()
        .map(|c| ClipRef::Timeline(c.id))
        .or_else(|| {
            model
                .slots
                .iter()
                .position(Option::is_some)
                .map(|scene| ClipRef::Slot(track, scene))
        })
}

/// Give the track of the open clip and the clip name for the title row of the
/// detail area, or `None` if the editor shows no clip.
pub fn title(controller: &Controller, state: &ClipEditorUi) -> Option<(TrackId, String)> {
    let clip = state.clip?;
    Some((clip_track(controller, clip)?, clip_label(controller, clip)?))
}

/// Give the name of a clip, or the track and the place of a clip without a
/// name. `None` if the clip does not exist.
pub fn clip_label(controller: &Controller, clip: ClipRef) -> Option<String> {
    let track = clip_track(controller, clip)?;
    Some(
        controller
            .clip_name(clip)
            .filter(|n| !n.is_empty())
            .map_or_else(|| clip_title(controller, clip, track), str::to_owned),
    )
}

/// Give the title of a clip: the track name and the scene, or the track name
/// and the bar of the clip start, for example "Chords · scene 2".
pub(super) fn clip_title(controller: &Controller, clip: ClipRef, track: TrackId) -> String {
    let track = controller.project().track(track);
    let name = track.map_or("", |t| t.name.as_str());
    format!("{name} · {}", clip_place(controller, clip))
}

/// Give the place of a clip: "scene 2", or "bar 5" for the bar of its start.
fn clip_place(controller: &Controller, clip: ClipRef) -> String {
    match clip {
        ClipRef::Slot(_, scene) => format!("scene {}", scene + 1),
        ClipRef::Timeline(id) => {
            let clip = controller.project().clip(id);
            let start = clip.map_or(0.0, |(_, c)| c.start());
            let bar = MusicalPosition::from_ticks(start, controller.settings().time_signature).bar;
            format!("bar {bar}")
        }
    }
}

/// Tell which other clip of the track plays while the pads light for it. A
/// click opens this clip. It is the last part of its row: nothing moves.
pub(super) fn playing_clip(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    track: TrackId,
    actions: &mut Vec<Action>,
) {
    let playing = (controller.playing_midi_clip(track)).filter(|&playing| playing != clip);
    let Some(playing) = playing else {
        return;
    };
    // Many clips have the same name: the place tells them apart.
    let place = clip_place(controller, playing);
    let text = match controller.clip_name(playing).filter(|n| !n.is_empty()) {
        Some(name) => format!("Playing: {name} · {place}"),
        None => format!("Playing: {place}"),
    };
    line_light::separator(ui);
    let button = egui::Button::new(text).frame(false);
    if ui
        .add(button.truncate())
        .hint(
            "Another clip of this track plays: the pads light for it. The steps and the notes \
             here are of the open clip. Click to open the clip that plays.",
        )
        .clicked()
    {
        actions.push(ShowAction::Clip(playing).into());
    }
}

#[cfg(test)]
mod tests;

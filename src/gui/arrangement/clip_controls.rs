//! The controls of the selected clip in the toolbar.

use eframe::egui::{self, RichText, Ui};
use sounder_core::time::MusicalPosition;
use sounder_model::{AudioTimelineClip, ClipId, TimelineClip, TimelineContent};

use super::ArrangementUi;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, ShowAction};
use crate::gui::info::Hint;
use crate::gui::{audio_panel, line_light};

/// The longest clip name in the toolbar, in characters.
const NAME_CHARS: usize = 22;

/// Give at most `max` characters of `text`. A longer text ends with "…".
fn short_name(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max.saturating_sub(1)).collect();
    short.push('…');
    short
}

/// Give the first of `texts` (the longest first) that is not wider than
/// `width`, or the last one.
fn text_that_fits<const N: usize>(ui: &Ui, texts: [String; N], width: f32) -> String {
    let mut last = String::new();
    for text in texts {
        let wrap = Some(egui::TextWrapMode::Extend);
        let galley =
            egui::WidgetText::from(&text).into_galley(ui, wrap, width, egui::TextStyle::Body);
        last = text;
        if galley.size().x <= width {
            break;
        }
    }
    last
}

/// The controls for the selected clip: a menu with the name of the clip
/// (split, duplicate, delete, loop, zoom) and the warp line. They fit the
/// first row of the toolbar at 1130 points: the warp line is shorter there,
/// and its hint has the full text.
pub(super) fn selected_clip_controls(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let clip = (state.selection.clip).and_then(|id| controller.project().clip(id));
    let Some((_, clip)) = clip else {
        ui.weak("Click a clip to select it.");
        return;
    };
    let signature = controller.settings().time_signature;
    let start = MusicalPosition::from_ticks(clip.start(), signature);
    let title = format!("{} {}", clip.id, clip.name);
    let mut name = short_name(&title, NAME_CHARS);
    let more = state.selection.extra.len();
    if more > 0 {
        name.push_str(&format!(" + {more} more"));
    }
    let name = RichText::new(format!("{name} ▾")).strong();
    ui.menu_button(name, |ui| {
        clips_items(ui, controller, state, clip.id, actions);
        loop_item(ui, controller, clip, actions);
        line_light::separator(ui);
        if ui
            .button("Fit selection")
            .hint("Zoom to the selected clips (Ctrl+Shift+0)")
            .clicked()
        {
            state.zoom_to_selection(controller);
            ui.close();
        }
    })
    .response
    .hint_with(|| {
        format!(
            "{title}, start {start}. Click for Split, Duplicate, Delete, Loop and Fit selection."
        )
    });
    if let TimelineContent::Audio(audio) = &clip.content {
        warp_line(ui, controller, clip.id, audio, actions);
    }
}

/// The items "Split", "Duplicate" and "Delete". The last two act on all selected clips, as
/// their keys do (D16 in the plan).
fn clips_items(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    clip: ClipId,
    actions: &mut Vec<Action>,
) {
    let clips = state.selection.clips();
    if ui
        .button("Split")
        .hint("Split the clip at the play position (S or Ctrl+E)")
        .clicked()
    {
        actions.push(ClipAction::Split(clip, controller.settings().position).into());
        ui.close();
    }
    if ui
        .button("Duplicate")
        .hint("Duplicate the selected clips (Ctrl+D)")
        .clicked()
    {
        let duplicate = if clips.len() == 1 {
            ClipAction::Duplicate(clip)
        } else {
            ClipAction::DuplicateAll(clips.clone())
        };
        actions.push(duplicate.into());
        ui.close();
    }
    if ui
        .button("Delete")
        .hint("Delete the selected clips (Delete key)")
        .clicked()
    {
        let delete = if state.ripple {
            ClipAction::RippleDelete(clips)
        } else if clips.len() == 1 {
            ClipAction::Delete(clip)
        } else {
            ClipAction::DeleteAll(clips)
        };
        actions.push(delete.into());
        ui.close();
    }
}

/// The item "Loop": the content repeats in the full bars of the clip.
fn loop_item(ui: &mut Ui, controller: &Controller, clip: &TimelineClip, actions: &mut Vec<Action>) {
    let mut looped = clip.is_looped();
    if ui
        .checkbox(&mut looped, "Loop")
        .hint("Repeat the clip content in the clip length")
        .changed()
    {
        let settings = controller.settings();
        let bar = f64::from(settings.time_signature.ticks_per_bar());
        let length = (clip.length(settings.tempo) / bar).ceil().max(1.0) * bar;
        actions.push(ClipAction::Loop(clip.id, looped.then_some(length)).into());
    }
}

/// The line with the warp of an audio clip. All settings of the clip are in the panel of
/// the Clip tab: a click opens it.
fn warp_line(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipId,
    audio: &AudioTimelineClip,
    actions: &mut Vec<Action>,
) {
    let render = audio_panel::render_state(controller, ClipRef::Timeline(clip), audio);
    let rendering = render == audio_panel::RenderState::Rendering;
    let line = audio_panel::warp_line(audio, render);
    let mut spare = ui.available_size_before_wrap().x;
    if rendering {
        spare -= ui.spacing().interact_size.y + ui.spacing().item_spacing.x;
    }
    let short = match audio.warp {
        Some(bpm) => {
            let texts = [
                format!("W {bpm:.1} {}", audio.warp_mode.name()),
                format!("W {bpm:.1}"),
                "W".to_owned(),
            ];
            text_that_fits(ui, texts, spare)
        }
        None => "No warp".to_owned(),
    };
    if ui
        .link(short)
        .hint_with(|| {
            format!(
                "{line}. Click to open the clip settings in the Clip tab (Ctrl+Shift+W). \
                 W turns warp on or off."
            )
        })
        .clicked()
    {
        actions.push(ShowAction::Editor(ClipRef::Timeline(clip)).into());
    }
    if rendering {
        ui.spinner()
            .hint("The render for the tempo and the settings is in progress");
    }
}

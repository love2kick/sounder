//! The buttons above the timeline and the controls of the selected clip.

use eframe::egui::{self, Button, RichText, Ui};
use sounder_core::time::MusicalPosition;
use sounder_engine::EngineSettings;
use sounder_model::{ClipId, Quantization, TimelineContent};

use super::ArrangementUi;
use super::groove_menu::groove_menu;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, HistoryAction, ShowAction, TransportAction};
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};
use crate::gui::{audio_panel, line_light};

/// The longest clip name in the toolbar, in characters.
const TOOLBAR_NAME_CHARS: usize = 22;

/// The buttons above the timeline.
/// `shown` tells if the tempo lane and the mixer lanes show now. Give `true`
/// if the user clicked "↕ Fit" (fit the tracks).
pub(super) fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    shown: (bool, bool),
    actions: &mut Vec<Action>,
) -> bool {
    let settings = controller.settings();
    let mut fit_tracks = false;
    ui.horizontal_wrapped(|ui| {
        let recording = controller.is_arrangement_recording();
        let palette = Palette::of_ui(ui);
        let record = Button::new(RichText::new("● Rec").color(if recording {
            on_color(palette.cell_recording)
        } else {
            palette.record
        }))
        .fill(if recording {
            palette.cell_recording
        } else {
            ui.visuals().widgets.inactive.weak_bg_fill
        });
        if ui
            .add(record)
            .hint(
                "Arrangement recording: the audio input goes to the armed audio tracks, \
                 the notes to the armed MIDI tracks (with no armed track: to the keys track), \
                 and the session clips that play go to the timeline",
            )
            .clicked()
        {
            actions.push(TransportAction::ArrangementRecord(!recording).into());
        }
        line_light::separator(ui);
        let snap_label = ui.label("Snap");
        egui::ComboBox::from_id_salt("arrangement snap")
            .selected_text(if state.snap == Quantization::None {
                "Off".to_owned()
            } else {
                state.snap.to_string()
            })
            .width(70.0)
            .show_ui(ui, |ui| {
                for value in Quantization::ALL {
                    let text = if value == Quantization::None {
                        "Off".to_owned()
                    } else {
                        value.to_string()
                    };
                    ui.selectable_value(&mut state.snap, value, text);
                }
            })
            .response
            .labelled_by(snap_label.id);
        if ui.button("−").hint("Zoom out (Ctrl + wheel)").clicked() {
            state.zoom_out();
        }
        if ui.button("+").hint("Zoom in (Ctrl + wheel)").clicked() {
            state.zoom_in();
        }
        if ui
            .toggle_value(&mut state.follow, "Follow")
            .hint("Scroll with the play head")
            .changed()
        {
            state.follow_waits = false;
        }
        if ui
            .button("Fit")
            .hint("Zoom to the full arrangement (Ctrl+0). Ctrl+Shift+0 zooms to the selected clips.")
            .clicked()
        {
            state.zoom_to_fit(controller);
        }
        fit_tracks = ui
            .button("↕ Fit")
            .hint(
                "Fit tracks: give all tracks one height that fills the view. Drag the bottom \
                 edge of a track header for one track. Alt+wheel changes all heights.",
            )
            .clicked();
        line_light::separator(ui);
        let (mut tempo, mut channels) = shown;
        if ui
            .toggle_value(&mut tempo, "Tempo")
            .hint("Show the tempo map under the ruler")
            .changed()
        {
            state.tempo_lane = Some(tempo);
        }
        if ui
            .toggle_value(&mut channels, "Mixer lanes")
            .hint("Show the automation of the return tracks and the master")
            .changed()
        {
            state.channel_lanes = Some(channels);
        }
        ui.toggle_value(&mut state.lanes.draw, "✏ Draw")
            .hint("Draw mode: a drag on an automation lane draws points on the grid. A drag on an empty place of a MIDI track draws a new clip.");
        ui.toggle_value(&mut state.ripple, "Ripple").hint(
            "Ripple: a deleted clip closes its gap, and a moved clip moves the later clips \
             of its track. Ctrl+Delete deletes the time selection on all tracks.",
        );
        groove_menu(ui, controller, state, actions);
        line_light::separator(ui);
        let undo = controller.undo_label();
        if ui
            .add_enabled(undo.is_some(), Button::new("↶"))
            .why("Undo: nothing to undo")
            .hint(undo.map_or("Nothing to undo".to_owned(), |l| {
                format!("Undo: {l} (Ctrl+Z)")
            }))
            .clicked()
        {
            actions.push(HistoryAction::Undo.into());
        }
        let redo = controller.redo_label();
        if ui
            .add_enabled(redo.is_some(), Button::new("↷"))
            .why("Redo: nothing to redo")
            .hint(redo.map_or("Nothing to redo".to_owned(), |l| {
                format!("Redo: {l} (Ctrl+Shift+Z)")
            }))
            .clicked()
        {
            actions.push(HistoryAction::Redo.into());
        }
        line_light::separator(ui);
        selected_clip_controls(ui, controller, state, settings, actions);
    });
    fit_tracks
}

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
fn selected_clip_controls(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    settings: &EngineSettings,
    actions: &mut Vec<Action>,
) {
    let Some((_, clip)) = state.selected.and_then(|id| controller.project().clip(id)) else {
        ui.weak("Click a clip to select it.");
        return;
    };
    let signature = settings.time_signature;
    let tempo = settings.tempo;
    let start = MusicalPosition::from_ticks(clip.start(), signature);
    // Duplicate and Delete act on all selected clips, as their keys do (D16 in the plan).
    let selection = state.selection();
    let more = selection.len() - 1;
    let title = format!("{} {}", clip.id, clip.name);
    let mut name = short_name(&title, TOOLBAR_NAME_CHARS);
    if more > 0 {
        name.push_str(&format!(" + {more} more"));
    }
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    let name = RichText::new(format!("{name} ▾")).strong();
    ui.menu_button(name, |ui| {
        if ui
            .button("Split")
            .hint("Split the clip at the play position (S or Ctrl+E)")
            .clicked()
        {
            actions.push(ClipAction::Split(clip.id, settings.position).into());
            ui.close();
        }
        if ui
            .button("Duplicate")
            .hint("Duplicate the selected clips (Ctrl+D)")
            .clicked()
        {
            actions.push(if more == 0 {
                Action::Clip(ClipAction::Duplicate(clip.id))
            } else {
                Action::Clip(ClipAction::DuplicateAll(selection.clone()))
            });
            ui.close();
        }
        if ui
            .button("Delete")
            .hint("Delete the selected clips (Delete key)")
            .clicked()
        {
            actions.push(if state.ripple {
                Action::Clip(ClipAction::RippleDelete(selection.clone()))
            } else if more == 0 {
                Action::Clip(ClipAction::Delete(clip.id))
            } else {
                Action::Clip(ClipAction::DeleteAll(selection.clone()))
            });
            ui.close();
        }
        let mut looped = clip.is_looped();
        if ui
            .checkbox(&mut looped, "Loop")
            .hint("Repeat the clip content in the clip length")
            .changed()
        {
            let length = (clip.length(tempo) / ticks_per_bar).ceil().max(1.0) * ticks_per_bar;
            actions.push(ClipAction::Loop(clip.id, looped.then_some(length)).into());
        }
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
        // All settings of the audio clip are in the panel of the Clip tab.
        let render = audio_panel::render_state(controller, ClipRef::Timeline(clip.id), audio);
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
            actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
        }
        if rendering {
            ui.spinner()
                .hint("The render for the tempo and the settings is in progress");
        }
    }
}

/// Give the actions that turn warp of the audio clips in `ids` on or off:
/// on if the first audio clip has no warp, else off.
pub(super) fn warp_toggle(controller: &Controller, ids: &[ClipId]) -> Vec<Action> {
    let audio: Vec<(ClipId, bool)> = ids
        .iter()
        .filter_map(|id| match &controller.project().clip(*id)?.1.content {
            TimelineContent::Audio(audio) => Some((*id, audio.warp.is_some())),
            TimelineContent::Midi(_) => None,
        })
        .collect();
    let Some(&(_, warped)) = audio.first() else {
        return Vec::new();
    };
    if let [(id, _)] = audio[..] {
        return vec![audio_panel::warp_action(ClipRef::Timeline(id), !warped)];
    }
    // Several clips: one undo step and one notice.
    vec![Action::Clip(ClipAction::WarpAll(
        audio.into_iter().map(|(id, _)| id).collect(),
        !warped,
    ))]
}

/// Give the factor of the ÷2 and ×2 buttons of the original tempo, or `None`.
pub(in crate::gui) fn warp_factor(half: bool, double: bool) -> Option<f64> {
    if half {
        Some(0.5)
    } else if double {
        Some(2.0)
    } else {
        None
    }
}

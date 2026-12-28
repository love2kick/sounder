//! The header strip: title, name, color, length, loop, launch settings and "Follow".

use eframe::egui::{ComboBox, RichText, TextEdit, Ui};
use sounder_engine::{LaunchMode, TrackId};
use sounder_model::{ClipLaunch, MidiClip, Quantization, TimelineContent};

use super::ClipEditorUi;
use super::drags::Drags;
use super::length_fields::{length_field, loop_start_field};
use super::titles::clip_title;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, MidiClipAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::{line_light, menus};

/// The header strip: title, name, color, length, loop, launch settings and follow.
pub(super) fn header(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    (clip, track): (ClipRef, TrackId),
    follow: &mut bool,
    actions: &mut Vec<Action>,
) {
    // A narrow editor puts the last controls into a second row.
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(24.0);
        ui.label(RichText::new(clip_title(controller, clip, track)).strong());
        name_field(ui, controller, &mut state.name_edit, clip, actions);
        color_button(ui, controller, clip, actions);
        midi_fields(ui, controller, &state.drags, clip, actions);
        launch_and_envelope(ui, controller, &mut state.envelope.shows, clip, actions);
        line_light::separator(ui);
        ui.toggle_value(follow, "Follow")
            .hint("Scroll the notes with the play position");
    });
}

/// The clip name: type to rename.
fn name_field(
    ui: &mut Ui,
    controller: &Controller,
    name_edit: &mut Option<String>,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let current = controller.clip_name(clip).unwrap_or_default().to_owned();
    let mut name = name_edit.clone().unwrap_or_else(|| current.clone());
    let field = ui
        .add(TextEdit::singleline(&mut name).desired_width(120.0))
        .hint("The clip name. Type a new name and press Enter.");
    if field.has_focus() {
        *name_edit = Some(name.clone());
    }
    if field.lost_focus() {
        *name_edit = None;
        if name.trim() != current && !name.trim().is_empty() {
            actions.push(ClipAction::Rename(clip, name).into());
        }
    }
}

/// The clip color with its menu.
fn color_button(ui: &mut Ui, controller: &Controller, clip: ClipRef, actions: &mut Vec<Action>) {
    let color = controller.clip_color(clip);
    let swatch = color.map_or(
        sounder_ui::widgets::dim_color(ui.visuals()),
        menus::palette_color,
    );
    ui.menu_button(RichText::new("■").color(swatch), |ui| {
        let set = |color| Action::Clip(ClipAction::Color(clip, color));
        menus::color_items(ui, color, "Color of the track", set, actions);
    })
    .response
    .hint("The clip color");
}

/// The length, the loop and the groove of a MIDI clip.
fn midi_fields(
    ui: &mut Ui,
    controller: &Controller,
    drags: &Drags,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    if let Some((_, midi)) = controller.midi_clip(clip) {
        line_light::separator(ui);
        length_field(ui, drags, clip, &midi, signature, actions);
        let mut looped = midi.looped;
        if ui
            .toggle_value(&mut looped, "Loop")
            .hint("Repeat the clip content")
            .changed()
        {
            actions.push(loop_action(controller, clip, looped));
        }
        if midi.looped {
            loop_start_field(ui, drags, clip, &midi, signature, actions);
        }
        groove_menu(ui, controller, clip, &midi, actions);
    }
}

/// The launch settings of a slot clip, and the button of the clip envelopes.
fn launch_and_envelope(
    ui: &mut Ui,
    controller: &Controller,
    shows_envelope: &mut bool,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    match clip {
        ClipRef::Slot(track, scene) => {
            if let Some(slot) = controller.project().slot(track, scene) {
                launch_fields(ui, track, scene, slot.mode, slot.launch, actions);
                let points = slot.envelopes.iter().any(|l| !l.envelope.is_empty());
                if slot.clip.midi().is_some() {
                    let text = if points { "Envelope ●" } else { "Envelope" };
                    ui.toggle_value(shows_envelope, text)
                        .hint("Show the clip envelopes of the slot under the notes");
                }
            }
        }
        ClipRef::Timeline(id) => {
            if let Some((_, model)) = controller.project().clip(id) {
                let points = model.envelopes.iter().any(|l| !l.envelope.is_empty());
                let text = if points { "Envelope ●" } else { "Envelope" };
                ui.toggle_value(shows_envelope, text).hint(
                    "Show the clip envelopes: while the clip plays, they replace the \
                     automation of the track",
                );
            }
        }
    }
}

/// Show the live groove of a MIDI clip and a menu with the grooves of the pool.
fn groove_menu(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let text = midi.groove().map_or_else(
        || "Groove: none".to_owned(),
        |g| format!("Groove: {}", g.groove.name),
    );
    ui.menu_button(text, |ui| {
        let amounts = midi.groove().map(|g| g.amounts).unwrap_or_default();
        for (index, groove) in controller.project().song().grooves.iter().enumerate() {
            if ui.button(&groove.name).clicked() {
                actions.push(MidiClipAction::LiveGroove(clip, Some(index), amounts).into());
                ui.close();
            }
        }
        if controller.project().song().grooves.is_empty() {
            ui.weak("The groove pool is empty. Add a groove in the groove pool first.");
        }
        if midi.groove().is_some() && ui.button("No groove").clicked() {
            actions.push(MidiClipAction::LiveGroove(clip, None, amounts).into());
            ui.close();
        }
    })
    .response
    .hint("Play the clip with a groove of the pool. The notes do not change.");
}

/// The loop action of a MIDI clip: a slot clip, or a timeline clip that
/// repeats its content in its timeline length.
fn loop_action(controller: &Controller, clip: ClipRef, looped: bool) -> Action {
    match clip {
        ClipRef::Slot(track, scene) => Action::Slot(SlotAction::Loop(track, scene, looped)),
        ClipRef::Timeline(id) => {
            let length = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    TimelineContent::Midi(midi) => Some(midi.length),
                    TimelineContent::Audio(_) => None,
                });
            Action::Clip(ClipAction::Loop(id, length.filter(|_| looped)))
        }
    }
}

/// The launch mode and the launch grid of a slot clip.
fn launch_fields(
    ui: &mut Ui,
    track: TrackId,
    scene: usize,
    mode: LaunchMode,
    launch: ClipLaunch,
    actions: &mut Vec<Action>,
) {
    line_light::separator(ui);
    ComboBox::from_id_salt("clip launch mode")
        .selected_text(mode.label())
        .show_ui(ui, |ui| {
            for choice in LaunchMode::ALL {
                if ui
                    .selectable_label(mode == choice, choice.label())
                    .clicked()
                {
                    actions.push(SlotAction::Mode(track, scene, choice).into());
                }
            }
        })
        .response
        .hint("The launch mode: what a press and a release of the slot do");
    let text = launch
        .quantization
        .map_or_else(|| "Grid: global".to_owned(), |q| format!("Grid: {q}"));
    ComboBox::from_id_salt("clip launch grid")
        .selected_text(text)
        .show_ui(ui, |ui| {
            let choices = std::iter::once(None).chain(Quantization::ALL.into_iter().map(Some));
            for choice in choices {
                let label = choice.map_or_else(|| "Global".to_owned(), |q| q.to_string());
                if ui
                    .selectable_label(launch.quantization == choice, label)
                    .clicked()
                {
                    let launch = ClipLaunch {
                        quantization: choice,
                        ..launch
                    };
                    actions.push(SlotAction::Launch(track, scene, launch).into());
                }
            }
        })
        .response
        .hint("The launch grid of this clip. \"Global\" uses the launch grid of the Session view.");
}

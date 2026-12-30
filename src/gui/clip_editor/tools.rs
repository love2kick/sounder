//! The toolbar of the piano roll.

use eframe::egui::{self, Align, Button, Layout, RichText, Ui};

use super::note_lane::{lane_choices, lane_name};
use super::open_clip::OpenClip;
use super::quantize::{quantize_controls, quantize_selection};
use super::scale_view::{scale_items, scale_text};
use super::snap::grid_menu;
use super::{ClipEditorUi, midi_tools, note_menu};
use crate::gui::actions::{Action, DialogAction};
use crate::gui::info::Hint;
use crate::gui::line_light;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// The toolbar above the notes: one row, or two rows in a narrow editor.
pub(super) fn toolbar(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        view_tools(ui, state, clip, actions);
        line_light::separator(ui);
        quantize_tools(ui, state, clip, actions);
        note_tools(ui, state, clip, actions);
        more_menu(ui, state, clip, actions);
        selection_text(ui, state, clip);
    });
}

/// The grid, the draw mode, the scale and the lane.
fn view_tools(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    grid_menu(ui, state, "editor grid");
    ui.checkbox(&mut state.snap.on, "Snap")
        .hint("Positions and lengths snap to the grid. Ctrl+Alt and a click or a drag add a note without snap.");
    ui.toggle_value(&mut state.draw, "✏ Draw").hint(
        "On: a click adds a note, a drag paints a note on each grid step, Shift+drag draws one \
         long note, a click on a note removes it (B). Off: a drag draws one note. \
         Ctrl+drag selects notes in a box.",
    );
    ui.menu_button(scale_text(&state.scale), |ui| {
        scale_items(ui, &mut state.scale, actions)
    })
    .response
    .hint("The project scale, the snap to the scale and the fold of the rows");
    ui.menu_button(format!("Lane: {}", lane_name(state.lane.shown)), |ui| {
        lane_choices(ui, &mut state.lane, clip.midi);
    })
    .response
    .hint("The lane under the notes");
}

/// "Quantize" and the menu with its settings.
fn quantize_tools(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let can_quantize = state.step(clip.signature).is_some() && !clip.midi.notes().is_empty();
    if ui
        .add_enabled(can_quantize, Button::new("Quantize"))
        .why("Quantize: set a grid and add notes first")
        .hint("Move the selected notes (or all notes) toward the grid (Ctrl+U)")
        .clicked()
    {
        quantize_selection(state, clip, actions);
    }
    ui.menu_button("⏷", |ui| {
        quantize_controls(ui, &mut state.quantize);
        line_light::separator(ui);
        if ui
            .add(menu_button(
                "Quantize settings…",
                KeyCommand::QuantizeSettings,
            ))
            .clicked()
        {
            state.quantize.window = true;
            ui.close();
        }
    })
    .response
    .hint("The quantize strength, swing and note ends");
}

/// "Transform", "Generate…" and the step input.
fn note_tools(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    ui.menu_button("Transform", |ui| {
        note_menu::transform_items(ui, state, clip, actions)
    })
    .response
    .hint("Change the selected notes, or all notes without a selection");
    if ui
        .button("Generate…")
        .hint("Fill the loop (or the range of the selection) with a rhythm, chords, a melody or a bass line")
        .clicked()
    {
        state.generate.open = true;
    }
    if ui
        .toggle_value(&mut state.steps.on, "Step")
        .hint(
            "Step input (Ctrl+Shift+E): while the transport stops, the notes that you play \
             go in at the insert marker, one grid step at a time. Keys held together make a \
             chord. Right adds a rest, Left goes back, Backspace goes back and removes.",
        )
        .changed()
        && state.steps.on
        && state.insert >= clip.midi.length()
    {
        state.insert = 0.0;
    }
}

/// The menu "…": the notes of the other clips, the clip operations and the export.
fn more_menu(ui: &mut Ui, state: &mut ClipEditorUi, clip: OpenClip<'_>, actions: &mut Vec<Action>) {
    ui.menu_button("…", |ui| {
        ui.checkbox(&mut state.ghosts.on, "Other clips")
            .hint("Show the notes of the other clips of the track in grey. A click on a grey note opens its clip.");
        ui.checkbox(&mut state.ghosts.other_tracks, "Clips of other tracks")
            .hint("Show the notes of the other MIDI tracks in purple: the same scene, or the same time on the timeline. A click on such a note opens its clip.");
        line_light::separator(ui);
        midi_tools::clip_items(ui, state, clip, actions);
        line_light::separator(ui);
        if ui.button("Export MIDI…").clicked() {
            actions.push(DialogAction::MidiExport(clip.id).into());
            ui.close();
        }
    });
}

/// The counts of the notes and the chord of the selected notes at the right.
fn selection_text(ui: &mut Ui, state: &ClipEditorUi, clip: OpenClip<'_>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        note_counter(ui, clip.midi.notes().len(), state.selection.len());
        let pitches: Vec<u8> = state.selection.iter().map(|n| n.pitch).collect();
        if let Some(chord) = sounder_model::transform::chord_name(&pitches)
            && fits(ui, &chord)
        {
            ui.label(RichText::new(chord).strong())
                .hint("The chord of the selected notes");
        }
    });
}

/// Show the count of the notes and of the selected notes. In a narrow
/// toolbar the text is short, and without room it does not show: it never
/// covers a control.
fn note_counter(ui: &mut Ui, notes: usize, selected: usize) {
    let texts = [
        format!("{notes} notes, {selected} selected"),
        format!("{notes} / {selected}"),
    ];
    if let Some(text) = texts.into_iter().find(|text| fits(ui, text)) {
        ui.weak(text)
            .hint("The notes of the clip, and the selected notes");
    }
}

/// Tell if `text` in the body style has room in the rest of the row of `ui`.
fn fits(ui: &Ui, text: &str) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, ui.visuals().text_color());
    galley.size().x <= ui.available_width()
}

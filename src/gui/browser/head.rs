//! The parts over and under the list: the title, the search, the preview, the hot-swap and the info box.

use eframe::egui::{
    self, Align, Frame, Key, Label, Layout, Modifiers, RichText, Stroke, TextEdit, Ui, vec2,
};

use super::keys::PresetTarget;
use super::preview::{browser_try, try_line, where_line};
use super::{BrowserUi, FOLDED_FOOTER_HEIGHT, FOOTER_HEIGHT, Shown, candidates};
use crate::controller::Controller;
use crate::gui::actions::{Action, BrowserAction, SoundAction};
use crate::gui::info::Hint;

/// Show the title and the button that puts the browser into its own window or back.
/// `scans` tells if a scan of the folders runs.
pub(super) fn title(ui: &mut Ui, scans: bool, window: bool, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.heading("Browser");
        if scans {
            ui.spinner();
        }
        let (text, hint) = if window {
            (
                "Dock",
                "Put the browser back at the left of the main window",
            )
        } else {
            (
                "Window",
                "Show the browser in its own window, for example on a second screen",
            )
        };
        if ui.small_button(text).hint(hint).clicked() {
            actions.push(BrowserAction::OwnWindow(!window).into());
        }
    });
}

/// Show the search field with its buttons. Down or Enter in the field gives the keys to
/// the list.
pub(super) fn search(ui: &mut Ui, state: &mut BrowserUi) {
    // The buttons come first, from the right: the search field takes the room that they
    // leave. Their width depends on the symbol font of the system.
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        if ui
            .small_button("⟳")
            .hint("Read the folders and the presets again")
            .clicked()
        {
            state.rescan();
        }
        if ui.small_button("✕").hint("Clear the search").clicked() {
            state.set_search("");
        }
        let search = ui.add(
            TextEdit::singleline(&mut state.search)
                .hint_text("Search or tag (Ctrl+F)")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut state.focus_search) {
            search.request_focus();
        }
        // The field tells the lost focus also in the frame after Enter: the list keeps
        // the keys that Enter gave to it.
        let gave_keys = std::mem::take(&mut state.gave_keys);
        if search.has_focus() || (search.lost_focus() && !gave_keys) {
            // Esc in the search field leaves the field: it does not end a preview.
            state.keys = false;
        }
        // Down or Enter in the search field gives the keys to the result list.
        // The key ends here: the list must not use it for the row from before the search.
        let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let down = search.has_focus() && take(Key::ArrowDown);
        let enter = search.lost_focus() && take(Key::Enter);
        if down || enter || search.changed() {
            // The person looks for another sound.
            state.end_compare();
        }
        if down || enter {
            search.surrender_focus();
            state.select_first();
            state.first.hear = true;
            state.gave_keys = true;
        }
    });
}

/// Show the switch "Preview", and the file that plays with its stop button.
pub(super) fn preview(
    ui: &mut Ui,
    controller: &Controller,
    preview: &mut bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.checkbox(preview, "Preview").hint(
            "A click on a row, or Up and Down, plays it: a sample or a kit once, a preset \
             of an instrument in the song. Then keep the preset, or go back.",
        );
        if let Some(file) = controller.preview_file() {
            if ui.small_button("■").hint("Stop the preview").clicked() {
                actions.push(SoundAction::StopPreview.into());
            }
            // A long name ends with "…": it must not make the list wider.
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            ui.add(Label::new(RichText::new(name).weak()).truncate());
        }
    });
}

/// Show the box of a hot-swap with "Cancel". The end of the hot-swap also ends it in `target`.
pub(super) fn hot_swap(
    ui: &mut Ui,
    state: &mut BrowserUi,
    target: &mut PresetTarget,
    actions: &mut Vec<Action>,
) {
    let Some((_, name)) = &state.hot_swap else {
        return;
    };
    let sample_swap = target.sample_swap;
    let mut cancel = false;
    Frame::group(ui.style())
        .stroke(Stroke::new(1.0, ui.visuals().selection.stroke.color))
        .show(ui, |ui| {
            ui.label(RichText::new(format!("Hot-swap: {name}")).strong());
            let text = match (sample_swap, state.keys, state.preview) {
                (Some(_), true, _) if state.compare.is_some() => {
                    "Up, Down: try · Left: out · Enter: keep"
                }
                (None, ..) => "Double-click an item to replace it.",
                (_, false, true) => "Click a sample to hear it there.",
                (_, false, false) => "Click a sample, then press Space.",
                (_, true, true) => "Up, Down: try · Enter: keep · Esc: back",
                (_, true, false) => "Space: try · Enter: keep · Esc: back",
            };
            ui.add(Label::new(RichText::new(text).weak()).truncate());
            let hint = match sample_swap {
                Some(_) => "End the hot-swap: the old sample stays in its place",
                None => "End the hot-swap",
            };
            cancel = ui.small_button("Cancel").hint(hint).clicked();
        });
    if cancel {
        state.hot_swap = None;
        target.sample_swap = None;
        if sample_swap.is_some() {
            actions.push(SoundAction::DropTry.into());
        }
    }
}

/// Show the info box at the bottom: the sound that the person tries, or the place of the
/// selected row. `one_left` tells that a compare has one row.
pub(super) fn footer(
    ui: &mut Ui,
    state: &mut BrowserUi,
    shown: &Shown<'_>,
    one_left: bool,
    actions: &mut Vec<Action>,
) {
    let controller = shown.controller;
    let note = state.note.clone();
    let note = note.or_else(|| one_left.then(|| candidates::ONE_LEFT.to_owned()));
    // The info box folds to one line until a row is selected: the list takes the room.
    let footer = if state.selected.is_some() || browser_try(controller).is_some() {
        FOOTER_HEIGHT
    } else {
        FOLDED_FOOTER_HEIGHT
    };
    let panel = egui::Panel::bottom("browser where")
        .resizable(false)
        .exact_size(footer);
    crate::gui::line_light::show_panel(panel, ui, |ui| {
        if browser_try(controller).is_some() {
            try_line(ui, controller, state.keys, note.as_deref(), actions);
        } else {
            where_line(ui, state, shown, note.as_deref());
        }
    });
}

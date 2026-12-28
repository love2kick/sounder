//! The project scale, the fold of the rows and their menu.

use eframe::egui::{ComboBox, Ui};
use sounder_core::midi::{NOTE_NAMES, Scale};
use sounder_model::MidiClip;

use super::ClipEditorUi;
use super::note_grid::Rows;
use crate::gui::actions::{Action, SongAction};
use crate::gui::info::Hint;

/// Which rows the piano roll shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    /// All 128 pitches.
    All,
    /// The pitches that have notes in the clip.
    Notes,
    /// The pitches of the scale.
    Scale,
}

/// The text of the scale button.
pub(super) fn scale_text(state: &ClipEditorUi) -> String {
    if state.scale_on {
        format!(
            "Scale: {} {}",
            NOTE_NAMES[usize::from(state.root % 12)],
            state.scale.name()
        )
    } else {
        "Scale".to_owned()
    }
}

/// The items of the scale button: the project scale (on or off, root,
/// mode), the snap of new notes and the fold.
pub(super) fn scale_items(ui: &mut Ui, state: &mut ClipEditorUi, actions: &mut Vec<Action>) {
    let before = (state.scale_on, state.root, state.scale);
    ui.checkbox(&mut state.scale_on, "Project scale")
        .hint("The scale of the project. The rows of the scale are lighter, a note outside the scale gets an orange edge, and the MIDI tools use it.");
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("editor root")
            .width(44.0)
            .selected_text(NOTE_NAMES[usize::from(state.root % 12)])
            .show_ui(ui, |ui| {
                for (root, name) in NOTE_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut state.root, root as u8, *name);
                }
            });
        ComboBox::from_id_salt("editor scale")
            .selected_text(state.scale.name())
            .show_ui(ui, |ui| {
                for scale in Scale::ALL {
                    ui.selectable_value(&mut state.scale, scale, scale.name());
                }
            });
    });
    let after = (state.scale_on, state.root, state.scale);
    if after != before {
        // A root or scale choice turns the scale on.
        if (after.1, after.2) != (before.1, before.2) {
            state.scale_on = true;
        }
        let scale = state.scale_on.then_some(sounder_model::ProjectScale {
            root: state.root,
            scale: state.scale,
        });
        actions.push(SongAction::Scale(scale).into());
    }
    ui.checkbox(&mut state.scale_snap, "Snap new notes to the scale")
        .hint("A new note goes to the nearest note of the scale");
    ui.separator();
    ui.radio_value(&mut state.fold, Fold::All, "All rows");
    ui.radio_value(&mut state.fold, Fold::Notes, "Fold: rows with notes");
    ui.radio_value(&mut state.fold, Fold::Scale, "Fold: rows of the scale");
}

impl ClipEditorUi {
    /// The rows of the fold setting.
    pub(super) fn rows(&self, midi: &MidiClip) -> Rows {
        match self.fold {
            Fold::All => Rows::new(|_| true),
            Fold::Notes => Rows::new(|p| midi.notes().iter().any(|n| n.pitch == p)),
            Fold::Scale => Rows::new(|p| self.scale.contains(self.root, p)),
        }
    }

    /// The pitch of a new note: the nearest note of the scale when "Snap to
    /// the scale" is on.
    pub(super) fn entry_pitch(&self, pitch: u8) -> u8 {
        if self.scale_on && self.scale_snap {
            self.scale.snap(self.root, pitch)
        } else {
            pitch
        }
    }

    /// Tell if a pitch is in the scale, or `None` without the scale highlight.
    pub(super) fn in_scale(&self, pitch: u8) -> Option<bool> {
        self.scale_on.then(|| self.scale.contains(self.root, pitch))
    }
}

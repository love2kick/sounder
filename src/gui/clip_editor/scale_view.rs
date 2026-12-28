//! The project scale, the fold of the rows and their menu.

use eframe::egui::{ComboBox, Ui};
use sounder_core::midi::{NOTE_NAMES, Scale};
use sounder_model::{MidiClip, ProjectScale};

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

/// The scale of the project in the piano roll and the rows that show.
pub(super) struct ScaleView {
    /// Tells if the scale rows are lighter, and the root note and the scale.
    pub(super) on: bool,
    pub(super) root: u8,
    pub(super) scale: Scale,
    /// Tells if new notes snap to the scale.
    snap: bool,
    pub(super) fold: Fold,
    /// The fold of the last frame: a new fold shows the notes again.
    pub(super) shown_fold: Fold,
}

impl Default for ScaleView {
    fn default() -> Self {
        Self {
            on: false,
            root: 0,
            scale: Scale::Major,
            snap: false,
            fold: Fold::All,
            shown_fold: Fold::All,
        }
    }
}

impl ScaleView {
    /// Show the scale of the project.
    pub(super) fn follow_project(&mut self, scale: Option<ProjectScale>) {
        self.on = scale.is_some();
        if let Some(scale) = scale {
            self.root = scale.root;
            self.scale = scale.scale;
        }
    }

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
        if self.on && self.snap {
            self.scale.snap(self.root, pitch)
        } else {
            pitch
        }
    }

    /// Tell if a pitch is in the scale, or `None` without the scale highlight.
    pub(super) fn contains(&self, pitch: u8) -> Option<bool> {
        self.on.then(|| self.scale.contains(self.root, pitch))
    }
}

/// The text of the scale button.
pub(super) fn scale_text(view: &ScaleView) -> String {
    if view.on {
        format!(
            "Scale: {} {}",
            NOTE_NAMES[usize::from(view.root % 12)],
            view.scale.name()
        )
    } else {
        "Scale".to_owned()
    }
}

/// The items of the scale button: the project scale (on or off, root,
/// mode), the snap of new notes and the fold.
pub(super) fn scale_items(ui: &mut Ui, view: &mut ScaleView, actions: &mut Vec<Action>) {
    let before = (view.on, view.root, view.scale);
    ui.checkbox(&mut view.on, "Project scale")
        .hint("The scale of the project. The rows of the scale are lighter, a note outside the scale gets an orange edge, and the MIDI tools use it.");
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("editor root")
            .width(44.0)
            .selected_text(NOTE_NAMES[usize::from(view.root % 12)])
            .show_ui(ui, |ui| {
                for (root, name) in NOTE_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut view.root, root as u8, *name);
                }
            });
        ComboBox::from_id_salt("editor scale")
            .selected_text(view.scale.name())
            .show_ui(ui, |ui| {
                for scale in Scale::ALL {
                    ui.selectable_value(&mut view.scale, scale, scale.name());
                }
            });
    });
    let after = (view.on, view.root, view.scale);
    if after != before {
        // A root or scale choice turns the scale on.
        if (after.1, after.2) != (before.1, before.2) {
            view.on = true;
        }
        let scale = view.on.then_some(ProjectScale {
            root: view.root,
            scale: view.scale,
        });
        actions.push(SongAction::Scale(scale).into());
    }
    ui.checkbox(&mut view.snap, "Snap new notes to the scale")
        .hint("A new note goes to the nearest note of the scale");
    ui.separator();
    ui.radio_value(&mut view.fold, Fold::All, "All rows");
    ui.radio_value(&mut view.fold, Fold::Notes, "Fold: rows with notes");
    ui.radio_value(&mut view.fold, Fold::Scale, "Fold: rows of the scale");
}

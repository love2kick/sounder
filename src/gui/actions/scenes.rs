//! The actions of the scenes of the Session view.

use sounder_core::time::TimeSignature;
use sounder_model::{FollowAction, Project};

use crate::controller::{ArrangePlace, Controller, GridPart};

/// An action of the scenes, the lines of the Session view.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneAction {
    /// Launch a scene (scene index).
    Launch(usize),
    /// Launch the selected scene.
    LaunchSelected,
    /// Select a scene (scene index).
    Select(usize),
    /// Move the scene selection by a number of rows (negative: up).
    MoveSelection(isize),
    /// Add a scene.
    Add,
    /// Add scenes at the bottom until there are this many: a free row of the
    /// Session view becomes a scene.
    AddUntil(usize),
    /// Insert an empty scene at a position (scene index).
    Insert(usize),
    /// Insert an empty scene at a position (scene index) with a name of the list of lines.
    InsertNamed(usize, String),
    /// Put a copy of a scene with its clips below it.
    Duplicate(usize),
    /// Move a scene to a position (from, to).
    Move(usize, usize),
    /// Make a scene below the selected scene from the clips that play.
    Capture,
    /// Remove a scene (scene index).
    Remove(usize),
    /// Give a scene a new name.
    Rename(usize, String),
    /// Give a scene a name of the list of lines (scene index).
    NameFromList(usize, String),
    /// Set the color of a scene (palette index), or no color.
    Color(usize, Option<u8>),
    /// Set the tempo of a scene in BPM, or none.
    Tempo(usize, Option<f64>),
    /// Set the time signature of a scene, or none.
    Signature(usize, Option<TimeSignature>),
    /// Set the length of a line in bars, or `None` for its longest clip.
    Bars(usize, Option<u32>),
    /// Set how many times a line plays in order and in the song.
    Repeats(usize, u32),
    /// Set the follow action of a scene, or none.
    Follow(usize, Option<FollowAction>),
    /// Play the lines in order: from this line, or on from the line that plays.
    PlayLines(Option<usize>),
    /// End the order of the lines: the line that plays goes on in a loop.
    LeaveLineOrder,
    /// Copy cells or lines of the grid into the arrangement and show them there.
    ToArrangement(GridPart, ArrangePlace),
    /// Make a line of the grid from a section of the song (section index).
    FromSection(usize),
}

impl SceneAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Launch(scene) => controller.launch_scene(scene)?,
            Self::Add => {
                controller.add_scene("");
            }
            Self::AddUntil(count) => {
                controller.add_scenes_until(count);
            }
            Self::Remove(scene) => controller.remove_scene(scene)?,
            Self::Insert(scene) => {
                controller.insert_scene(scene)?;
            }
            Self::InsertNamed(scene, name) => {
                controller.insert_named_scene(scene, &name)?;
            }
            Self::NameFromList(scene, name) => controller.name_scene(scene, &name)?,
            Self::Repeats(scene, repeats) => controller.set_scene_repeats(scene, repeats)?,
            Self::PlayLines(scene) => controller.play_lines(scene)?,
            Self::LeaveLineOrder => controller.leave_line_order(),
            Self::ToArrangement(part, place) => {
                controller.copy_to_arrangement(&part, place)?;
            }
            Self::FromSection(section) => {
                controller.section_to_line(section)?;
            }
            Self::Duplicate(scene) => {
                controller.duplicate_scene(scene)?;
            }
            Self::Move(from, to) => controller.move_scene(from, to)?,
            Self::Capture => {
                controller.capture_scene()?;
            }
            Self::Select(scene) => controller.select_scene(scene),
            Self::MoveSelection(step) => controller.move_scene_selection(step),
            Self::LaunchSelected => controller.launch_selected_scene()?,
            Self::Rename(scene, name) => controller.rename_scene(scene, &name)?,
            Self::Color(scene, color) => controller.set_scene_color(scene, color)?,
            Self::Bars(scene, bars) => controller.set_scene_bars(scene, bars)?,
            Self::Tempo(scene, tempo) => controller.set_scene_tempo(scene, tempo)?,
            Self::Signature(scene, signature) => {
                controller.set_scene_signature(scene, signature)?;
            }
            Self::Follow(scene, follow) => controller.set_scene_follow(scene, follow)?,
        }
        Ok(())
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Remove(scene) => Some(format!(
                "Scene {} deleted.",
                project.scenes().get(*scene).map(|_| scene + 1)?
            )),
            _ => None,
        }
    }
}

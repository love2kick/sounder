//! One way to change the project: an edit with its undo step. Undo and redo.

use sounder_engine::TrackId;
use sounder_model::{Monitor, Project};

use super::Controller;
use super::scenes::{keys_scene_map, scene_keys};

/// The undo step of an edit, and what the engine gets after it.
pub(super) struct Step<'a> {
    label: &'a str,
    merge: Option<String>,
    graph: bool,
}

impl<'a> Step<'a> {
    /// A step without a new render graph: the edit does not change the sound, or the caller
    /// sends the new value to the engine.
    pub(super) fn quiet(label: &'a str) -> Self {
        Self {
            label,
            merge: None,
            graph: false,
        }
    }

    /// A step after that the engine gets a new render graph.
    pub(super) fn graph(label: &'a str) -> Self {
        Self {
            graph: true,
            ..Self::quiet(label)
        }
    }

    /// Fast edits with the same `key`, for example a drag, give one step. `None`: the edit is
    /// its own step.
    pub(super) fn merge(self, key: impl Into<Option<String>>) -> Self {
        Self {
            merge: key.into(),
            ..self
        }
    }
}

impl Controller {
    /// Change the project with `change` as one undo step.
    ///
    /// Do all checks before this call: the step is there also if `change` does nothing.
    pub(super) fn edit<T>(&mut self, step: Step, change: impl FnOnce(&mut Project) -> T) -> T {
        self.checkpoint(step.label, step.merge.as_deref());
        let result = change(&mut self.project);
        if step.graph {
            self.rebuild_graph();
        }
        result
    }

    /// Record an undo step before an edit. Fast edits with the same `merge` key give one step.
    /// A try that runs gets its own step before it.
    pub(super) fn checkpoint(&mut self, label: &str, merge: Option<&str>) {
        self.keep_try_for_edit();
        self.history.record(label, merge, &self.project);
        self.notes_after_step();
        self.person_edit();
        // The edit after the checkpoint is a change for the unsaved mark,
        // also through a method of the model that does not count it. The
        // undo step keeps the revision before the edit.
        self.project.touch();
    }

    /// End the undo step of fast edits: the next edit gets its own step.
    pub fn end_edit(&mut self) {
        self.history.end_merge();
    }

    /// Put back the project before the last edit. Give the label of the edit. During a
    /// try, only the try goes away.
    ///
    /// # Errors
    ///
    /// Gives a message if there is nothing to undo.
    pub fn undo(&mut self) -> Result<String, String> {
        if let Some(label) = self.undo_try() {
            return Ok(label);
        }
        let flags = self.track_flags();
        let scenes = scene_keys(&self.project);
        let transport = self.project.transport;
        let label = self
            .history
            .undo(&mut self.project)
            .ok_or("Nothing to undo.")?;
        self.restore_transport(transport);
        self.after_history_change(&flags, &scenes);
        Ok(label)
    }

    /// Do the last undone edit again. Give the label of the edit.
    ///
    /// # Errors
    ///
    /// Gives a message if there is nothing to redo.
    pub fn redo(&mut self) -> Result<String, String> {
        self.stop_try();
        let flags = self.track_flags();
        let scenes = scene_keys(&self.project);
        let transport = self.project.transport;
        let label = self
            .history
            .redo(&mut self.project)
            .ok_or("Nothing to redo.")?;
        self.restore_transport(transport);
        self.after_history_change(&flags, &scenes);
        Ok(label)
    }

    /// The number of the edit that undo puts back, or `None` (see [`sounder_model::History::last_edit`]).
    pub fn last_edit(&self) -> Option<u64> {
        self.history.last_edit()
    }

    /// The label of the edit that undo puts back, or `None`.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    /// The label of the edit that redo does again, or `None`.
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    /// The arm and monitor settings of each track. Undo does not change them.
    pub(super) fn track_flags(&self) -> Vec<(TrackId, bool, Monitor)> {
        self.project
            .tracks()
            .iter()
            .map(|t| (t.id, t.armed, t.monitor))
            .collect()
    }

    /// Bring the views and the engine to the project after an undo or a redo. `flags` are the
    /// arm and monitor settings of each track before the change (see [`Self::track_flags`]).
    ///
    /// `scenes` are the scene row keys before the change: the clips that play
    /// and the playing scene mark keep their rows when the rows moved.
    fn after_history_change(&mut self, flags: &[(TrackId, bool, Monitor)], scenes: &[String]) {
        // A drag in a plugin window that goes on now is a new edit.
        self.plugin_links.split_drags();
        for &(id, armed, monitor) in flags {
            if let Some(track) = self.project.track_mut(id) {
                track.armed = armed;
                track.monitor = monitor;
            }
        }
        self.limit_scene_selection();
        let map = keys_scene_map(scenes, &scene_keys(&self.project));
        // With the same row count, only a full new order moves the rows. An
        // edit of a slot or a track changes the keys, not the rows.
        let same_count = map.len() == self.project.scenes().len();
        let same_rows = same_count
            && (map.iter().any(Option::is_none)
                || map.iter().enumerate().all(|(old, new)| *new == Some(old)));
        if same_rows {
            self.rebuild_graph();
        } else {
            self.rebuild_after_scene_change(map);
        }
        self.refresh_warp();
        self.sync_plugin_kits();
        self.sync_plugin_zones();
        self.sync_plugin_frame_tables();
        // An undo can go back to the saved state: compare the text at once.
        self.forget_dirty_check();
    }

    /// Apply a change to the project and to all states of the undo history.
    ///
    /// Use this for changes that are not edits of the user: audio that an
    /// import gives for a new sample rate, or a warp render.
    pub(super) fn apply_everywhere(&mut self, mut change: impl FnMut(&mut Project)) {
        change(&mut self.project);
        for state in self.history.states_mut() {
            change(state);
        }
        if let Some(before) = self.project_before_try() {
            change(before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller;

    #[test]
    fn an_edit_is_one_step_and_gives_a_graph_only_if_the_step_says_it() {
        let mut c = offline_controller();
        let id = c.edit(Step::graph("Add track"), |p| p.add_track("A"));
        assert_eq!((c.rebuilds.len(), c.undo_label()), (1, Some("Add track")));
        for name in ["B", "C"] {
            let step = Step::quiet("Rename").merge(format!("rename {id}"));
            c.edit(step, |p| p.track_mut(id).unwrap().name = name.into());
        }
        assert_eq!((c.rebuilds.len(), c.history_depth()), (1, 2));
        c.undo().unwrap();
        assert_eq!(c.project.track(id).unwrap().name, "A");
    }
}

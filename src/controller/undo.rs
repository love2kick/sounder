//! One way to change the project: an edit with its undo step.

use sounder_model::Project;

use super::Controller;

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

    /// Fast edits with the same `key`, for example a drag, give one step.
    pub(super) fn merge(self, key: String) -> Self {
        Self {
            merge: Some(key),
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

//! Undo and redo: copies of the project before each edit.
//!
//! An edit records the project state before the change. Undo puts that state
//! back and keeps the current state for redo. A copy is cheap: the audio data
//! and the MIDI clips are shared through `Arc`.
//!
//! Edits with the same merge key that come fast one after the other (for
//! example the values of one fader drag) give one undo step.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::project::Project;

/// The largest number of undo steps.
pub const MAX_STEPS: usize = 200;

/// The longest pause between two edits that merge into one step.
const MERGE_WINDOW: Duration = Duration::from_millis(1_500);

/// The number of steps from that a helper thread frees them.
///
/// A project copy takes about 0.15 ms in a large song, and an edit runs on the window thread:
/// the undone steps of a long drag would stop the window for more than one frame.
const MANY_STEPS: usize = 8;

/// One undo or redo step.
#[derive(Debug, Clone)]
struct Step {
    /// The number of the edit: no other edit of the history has it.
    edit: u64,
    label: String,
    project: Project,
}

/// Free `steps`, many of them on a helper thread.
fn free(steps: Vec<Step>) {
    if steps.len() >= MANY_STEPS {
        let thread = std::thread::Builder::new().name("sounder-history".to_owned());
        // Without a thread the steps go away here, with the closure.
        let _ = thread.spawn(move || drop(steps));
    }
}

/// The undo and redo history.
#[derive(Debug, Default)]
pub struct History {
    /// The undo steps, the oldest first. A deque drops the oldest step at the
    /// limit without a move of the other steps.
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// The merge key and the time of the last edit.
    last: Option<(String, Instant)>,
    /// The number of steps that are gone from the start: the oldest steps
    /// after the limit, and all steps of a [`History::clear`]. It makes the
    /// positions of [`History::mark`] stay valid.
    dropped: usize,
    /// The number of the newest edit.
    edits: u64,
}

/// A place in the undo history: the project state after a number of steps.
/// It stays valid when the history drops its oldest steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryMark(usize);

impl History {
    /// Make an empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an edit. `before` is the project before the change.
    ///
    /// An edit with the same `merge` key as the last edit, less than 1.5 s
    /// later, adds no step. Each edit clears the redo steps.
    pub fn record(&mut self, label: &str, merge: Option<&str>, before: &Project) {
        self.record_at(label, merge, before, Instant::now());
    }

    /// End the merge: the next edit gets its own step, also with the same merge key.
    pub fn end_merge(&mut self) {
        self.last = None;
    }

    fn record_at(&mut self, label: &str, merge: Option<&str>, before: &Project, now: Instant) {
        self.clear_redo();
        if let (Some(key), Some((last, time))) = (merge, &mut self.last)
            && key == last
            && now.duration_since(*time) < MERGE_WINDOW
        {
            *time = now;
            return;
        }
        if self.undo.len() >= MAX_STEPS {
            self.undo.pop_front();
            self.dropped += 1;
        }
        self.edits += 1;
        self.undo.push_back(Step {
            edit: self.edits,
            label: label.to_owned(),
            project: before.clone(),
        });
        self.last = merge.map(|key| (key.to_owned(), now));
    }

    /// Put back the project before the last edit. Give the label of the edit.
    pub fn undo(&mut self, current: &mut Project) -> Option<String> {
        let step = self.undo.pop_back()?;
        self.last = None;
        let after = std::mem::replace(current, step.project);
        self.redo.push(Step {
            edit: step.edit,
            label: step.label.clone(),
            project: after,
        });
        Some(step.label)
    }

    /// Do the last undone edit again. Give the label of the edit.
    pub fn redo(&mut self, current: &mut Project) -> Option<String> {
        let step = self.redo.pop()?;
        self.last = None;
        let before = std::mem::replace(current, step.project);
        self.undo.push_back(Step {
            edit: step.edit,
            label: step.label.clone(),
            project: before,
        });
        Some(step.label)
    }

    /// Give the project `steps` undo steps back (1 is the state before the
    /// last edit) with the label of the oldest of these edits, or `None` if
    /// the history is shorter. The history does not change.
    pub fn state_back(&self, steps: usize) -> Option<(&Project, &str)> {
        let index = self.undo.len().checked_sub(steps.max(1))?;
        let step = &self.undo[index];
        Some((&step.project, step.label.as_str()))
    }

    /// The number of the edit that undo puts back, or `None`. An edit keeps its
    /// number through undo and redo, and no other edit gets it.
    pub fn last_edit(&self) -> Option<u64> {
        self.undo.back().map(|step| step.edit)
    }

    /// The label of the edit that undo puts back, or `None`.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|step| step.label.as_str())
    }

    /// The label of the edit that redo does again, or `None`.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|step| step.label.as_str())
    }

    /// The labels of the undo steps, the oldest first.
    pub fn undo_labels(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().map(|step| step.label.as_str())
    }

    /// The labels of the redo steps, the next redo first.
    pub fn redo_labels(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|step| step.label.as_str())
    }

    /// All stored project states. Use this for a change that must apply to
    /// each state, for example audio that a new import gives for a sample rate.
    pub fn states_mut(&mut self) -> impl Iterator<Item = &mut Project> {
        self.undo
            .iter_mut()
            .chain(self.redo.iter_mut())
            .map(|step| &mut step.project)
    }

    /// All stored project states, to read.
    pub fn states(&self) -> impl Iterator<Item = &Project> {
        let steps = self.undo.iter().chain(self.redo.iter());
        steps.map(|step| &step.project)
    }

    /// The number of undo steps.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// Tell if there is no undo step.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// Make one step with the name `label` from the undo steps after the
    /// first `from` steps. Undo of the new step puts back the project before
    /// all of them. Nothing changes if there are no such steps.
    pub fn squash(&mut self, from: usize, label: &str) {
        if from >= self.undo.len() {
            return;
        }
        free(self.undo.split_off(from + 1).into());
        self.undo[from].label = label.to_owned();
        self.last = None;
    }

    /// Remove the redo steps.
    pub fn clear_redo(&mut self) {
        free(std::mem::take(&mut self.redo));
    }

    /// Remove all steps.
    pub fn clear(&mut self) {
        // One more than the steps: a mark of the current state is gone too.
        self.dropped += self.undo.len() + 1;
        self.undo.clear();
        self.redo.clear();
        self.last = None;
    }

    /// Give a mark of the current project state.
    pub fn mark(&self) -> HistoryMark {
        HistoryMark(self.dropped + self.undo.len())
    }

    /// Give the number of undo steps back to the state of `mark`, or `None`
    /// if that state is gone (older than the step limit, or before a clear).
    pub fn steps_to(&self, mark: HistoryMark) -> Option<usize> {
        (mark.0 >= self.dropped).then(|| (self.dropped + self.undo.len()).saturating_sub(mark.0))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn names(project: &Project) -> Vec<String> {
        project.tracks().iter().map(|t| t.name.clone()).collect()
    }

    #[test]
    fn marks_stay_valid_when_old_steps_go() {
        let mut history = History::new();
        let project = Project::new();
        let first = history.mark();
        history.record("a", None, &project);
        let second = history.mark();
        assert_eq!(history.steps_to(first), Some(1));
        for _ in 0..MAX_STEPS {
            history.record("b", None, &project);
        }
        assert_eq!(history.len(), MAX_STEPS);
        // The state before "a" is gone. The state after it is the oldest one left.
        assert_eq!(history.steps_to(first), None);
        assert_eq!(history.steps_to(second), Some(MAX_STEPS));
        let now = history.mark();
        history.record("c", None, &project);
        assert_eq!(history.steps_to(now), Some(1));
        history.clear();
        assert_eq!(history.steps_to(now), None);
        assert_eq!(history.steps_to(history.mark()), Some(0));
    }

    #[test]
    fn an_edit_keeps_its_number_through_undo_and_redo() {
        let mut history = History::new();
        let mut project = Project::new();
        assert_eq!(history.last_edit(), None);
        history.record("a", None, &project);
        let first = history.last_edit();
        history.record("b", None, &project);
        let second = history.last_edit();
        assert!(first.is_some() && first != second);
        history.undo(&mut project);
        assert_eq!(history.last_edit(), first);
        history.redo(&mut project);
        assert_eq!(history.last_edit(), second);
        // Another edit at the same place has another number.
        history.undo(&mut project);
        history.record("b", None, &project);
        assert_ne!(history.last_edit(), second);
        history.clear();
        assert_eq!(history.last_edit(), None);
    }

    #[test]
    fn clear_redo_keeps_the_undo_steps() {
        let mut history = History::new();
        let mut project = Project::new();
        history.record("a", None, &project);
        history.record("b", None, &project);
        history.undo(&mut project);
        history.clear_redo();
        assert_eq!((history.len(), history.redo_label()), (1, None));
    }

    #[test]
    fn undo_and_redo_swap_states() {
        let mut history = History::new();
        let mut project = Project::new();
        history.record("Add a", None, &project);
        project.add_track("a");
        history.record("Add b", None, &project);
        project.add_track("b");

        assert_eq!(history.undo(&mut project).as_deref(), Some("Add b"));
        assert_eq!(names(&project), ["a"]);
        assert_eq!(history.undo(&mut project).as_deref(), Some("Add a"));
        assert!(project.tracks().is_empty());
        assert!(history.undo(&mut project).is_none());

        assert_eq!(history.redo(&mut project).as_deref(), Some("Add a"));
        assert_eq!(history.redo(&mut project).as_deref(), Some("Add b"));
        assert_eq!(names(&project), ["a", "b"]);
        assert!(history.redo(&mut project).is_none());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut history = History::new();
        let mut project = Project::new();
        history.record("Add a", None, &project);
        project.add_track("a");
        history.undo(&mut project);
        history.record("Add b", None, &project);
        project.add_track("b");
        assert!(history.redo_label().is_none());
        assert_eq!(history.undo_label(), Some("Add b"));
    }

    #[test]
    fn an_edit_after_the_end_of_a_merge_has_its_own_step() {
        let project = Project::new();
        let mut history = History::new();
        history.record("Knob", Some("knob"), &project);
        history.record("Knob", Some("knob"), &project);
        assert_eq!(history.len(), 1);
        history.end_merge();
        history.record("Knob", Some("knob"), &project);
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn fast_edits_with_same_key_merge() {
        let mut history = History::new();
        let project = Project::new();
        let start = Instant::now();
        history.record_at("Volume", Some("vol 1"), &project, start);
        history.record_at(
            "Volume",
            Some("vol 1"),
            &project,
            start + Duration::from_millis(500),
        );
        history.record_at(
            "Volume",
            Some("vol 1"),
            &project,
            start + Duration::from_millis(1_900),
        );
        assert_eq!(history.undo.len(), 1);
        history.record_at(
            "Volume",
            Some("vol 1"),
            &project,
            start + Duration::from_secs(4),
        );
        history.record_at(
            "Pan",
            Some("pan 1"),
            &project,
            start + Duration::from_millis(4_100),
        );
        assert_eq!(history.undo.len(), 3);
    }

    #[test]
    fn states_mut_reaches_all_states() {
        let mut history = History::new();
        let mut project = Project::new();
        history.record("one", None, &project);
        project.add_track("a");
        history.record("two", None, &project);
        history.undo(&mut project);
        for state in history.states_mut() {
            state.add_track("x");
        }
        assert_eq!(history.states_mut().count(), 2);
        history.redo(&mut project);
        assert!(names(&project).contains(&"x".to_owned()));
    }

    #[test]
    fn a_new_edit_after_many_undone_steps_frees_them_on_a_helper_thread() {
        for count in [MANY_STEPS - 1, 3 * MANY_STEPS] {
            let mut history = History::new();
            let mut project = Project::new();
            let shared = Arc::new(crate::MidiClip::new(Vec::new(), 960.0, false));
            for _ in 0..count {
                history.record("Knob", None, &project);
                project.add_track("a");
            }
            for _ in 0..count {
                history.undo(&mut project);
            }
            let content = crate::TimelineContent::Midi(crate::MidiArrangementClip {
                clip: Arc::clone(&shared),
                start: 0.0,
                length: 960.0,
                offset: 0.0,
            });
            for state in history.states_mut() {
                let track = state.tracks()[0].id;
                state.add_clip(track, "a", None, content.clone()).unwrap();
            }
            drop(content);
            assert_eq!(Arc::strong_count(&shared), 1 + count);
            history.record("Add", None, &project);
            assert_eq!((history.len(), history.redo_label()), (1, None));
            let start = Instant::now();
            while Arc::strong_count(&shared) > 1 {
                assert!(start.elapsed() < Duration::from_secs(20), "the steps stay");
                std::thread::yield_now();
            }
        }
    }

    #[test]
    fn squash_makes_one_step() {
        let mut history = History::new();
        let mut project = Project::default();
        history.record("A", None, &project);
        let after_a = project.clone();
        project.add_scene("x");
        history.record("B", None, &project);
        project.add_scene("x");
        history.record("C", None, &project);
        project.add_scene("x");
        history.squash(1, "Agent: notes_write");
        assert_eq!(history.len(), 2);
        assert_eq!(history.undo_label(), Some("Agent: notes_write"));
        assert_eq!(
            history.undo(&mut project).as_deref(),
            Some("Agent: notes_write")
        );
        assert_eq!(project.scenes().len(), after_a.scenes().len() + 1);
        history.squash(5, "nothing");
        assert_eq!(history.undo_label(), Some("A"));
    }
}

//! The changes of a step pattern, and the drag that sets the steps of a row.

use eframe::egui::{Id, Key, Modifiers, Ui};
use sounder_dsp::drums::PADS;
use sounder_model::{MidiClip, Note, Step, StepSettings, TrackId};

use super::step_grid::CellView;
use super::step_lane::StepLane;
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};

/// The horizontal move in points after which a drag reaches other steps: a
/// click near the edge of a cell must not set the next step.
const PAINT_DRAG: f32 = 6.0;

/// The pattern that the step view edits: the clip, its notes and its steps.
pub(super) struct Pattern<'a> {
    pub(super) clip: ClipRef,
    pub(super) track: TrackId,
    pub(super) midi: &'a MidiClip,
    pub(super) settings: StepSettings,
    /// The MIDI note of each pad.
    pub(super) pitches: [u8; PADS],
    /// The clip length in ticks.
    pub(super) length: f64,
    /// The number of steps.
    pub(super) count: usize,
}

impl Pattern<'_> {
    /// Make the action that sets new notes with the same length and settings.
    pub(super) fn set(&self, notes: Vec<Note>, label: &'static str) -> Action {
        self.replace(notes, self.length, self.settings.clone(), label)
    }

    /// Make the action that sets new notes, a new length and new settings.
    pub(super) fn replace(
        &self,
        notes: Vec<Note>,
        length: f64,
        settings: StepSettings,
        label: &'static str,
    ) -> Action {
        MidiClipAction::SetSteps(self.clip, notes, length, settings, label).into()
    }

    /// Make the action that gives the pattern `count` steps. The steps after
    /// the old end repeat the old steps.
    pub(super) fn resize(&self, count: usize, label: &'static str) -> Action {
        let new_length = count as f64 * self.settings.step;
        let notes = self.settings.convert(
            self.midi.notes(),
            &self.pitches,
            self.length,
            &self.settings,
            new_length,
        );
        self.replace(notes, new_length, self.settings.clone(), label)
    }

    /// Make the action that writes the row of `pitch`.
    pub(super) fn set_row(&self, pitch: u8, steps: &[Option<Step>], label: &'static str) -> Action {
        let notes = self
            .settings
            .write_row(self.midi.notes(), pitch, steps, self.length);
        self.set(notes, label)
    }

    /// Make the action that gives steps of the row `pitch` new values of `lane`.
    pub(super) fn set_lane(&self, pitch: u8, lane: StepLane, values: &[(usize, i8)]) -> Action {
        let mut notes = self.midi.notes().to_vec();
        for &(index, value) in values {
            notes = self
                .settings
                .change(&notes, pitch, index, self.length, |note| {
                    lane.set(note, value);
                });
        }
        self.set(notes, lane.label())
    }
}

/// A drag over the step cells: it sets the steps from the first cell to the
/// last cell that the pointer reached, or it clears them. The first cell tells
/// which: a drag that starts on a step clears.
///
/// The drag stays in its row. A row is only [`ROW_HEIGHT`](super::step_grid::ROW_HEIGHT) points high, and a
/// hand that moves to the right also moves a little up or down: a hit of the
/// next pad would be an accident.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StepPaint {
    pub(super) clip: ClipRef,
    pub(super) pad: usize,
    /// Tells if the drag sets steps (`true`) or clears them.
    pub(super) set: bool,
    /// The horizontal place of the press in points.
    pub(super) origin: f32,
    /// The first and the last step of the drag.
    pub(super) first: usize,
    pub(super) last: usize,
    /// The pass that drew the drag last: a drag of a closed view does not come back.
    pub(super) pass: u64,
}

impl StepPaint {
    /// The place of the drag in the egui memory.
    pub(super) fn id() -> Id {
        Id::unique("drum-step-paint")
    }

    /// Reach the step `index`. The steps between the pointer places get the
    /// drag too, so a fast pointer leaves no hole.
    pub(super) fn reach(&mut self, index: usize) {
        self.first = self.first.min(index);
        self.last = self.last.max(index);
    }

    /// Give step `index` of `pad` as the drag leaves it. A step that is set
    /// keeps its values, a new step gets `velocity`.
    pub(super) fn step(
        &self,
        (pad, index): (usize, usize),
        step: Option<Step>,
        velocity: u8,
    ) -> Option<Step> {
        if pad != self.pad || !(self.first..=self.last).contains(&index) {
            return step;
        }
        self.set.then(|| {
            step.unwrap_or(Step {
                velocity,
                ..Step::default()
            })
        })
    }

    /// Give the notes of the pattern after the drag.
    fn notes(&self, pattern: &Pattern<'_>, velocity: u8) -> Vec<Note> {
        let (settings, pitch) = (&pattern.settings, pattern.pitches[self.pad]);
        let mut notes = pattern.midi.notes().to_vec();
        for index in self.first..=self.last {
            let old = settings.read(&notes, pitch, index);
            let new = self.step((self.pad, index), old, velocity);
            if new != old {
                notes = settings.write(&notes, pitch, index, new, pattern.length);
            }
        }
        notes
    }
}

/// Move the drag over the step cells to the pointer and give it. The release
/// changes the clip: one undo step and one new render graph. Escape ends the
/// drag without a change. `left` is the left edge of the first step of the page.
pub(super) fn step_paint(
    ui: &Ui,
    cells: &CellView<'_>,
    left: f32,
    actions: &mut Vec<Action>,
) -> Option<StepPaint> {
    let pattern = cells.pattern;
    let pass = ui.ctx().cumulative_pass_nr();
    let mut paint = ui
        .data(|d| d.get_temp::<StepPaint>(StepPaint::id()))
        .filter(|p| p.clip == pattern.clip && pass <= p.pass + 2)?;
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        ui.data_mut(|d| d.remove::<StepPaint>(StepPaint::id()));
        return None;
    }
    let (down, pointer) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
    if let Some(pointer) = pointer.filter(|p| (p.x - paint.origin).abs() >= PAINT_DRAG) {
        let x = ui.clip_rect().x_range().clamp(pointer.x);
        let column = ((x - left) / cells.width).floor().max(0.0) as usize;
        let row = (pattern.settings).row_length(pattern.pitches[paint.pad], pattern.count);
        let end = cells.page.end.min(row);
        paint.reach((cells.page.start + column).min(end.saturating_sub(1)));
    }
    paint.pass = pass;
    if down {
        ui.data_mut(|d| d.insert_temp(StepPaint::id(), paint));
    } else {
        ui.data_mut(|d| d.remove::<StepPaint>(StepPaint::id()));
        let label = if paint.set {
            "Set steps"
        } else {
            "Clear steps"
        };
        actions.push(pattern.set(paint.notes(pattern, cells.velocity), label));
    }
    Some(paint)
}

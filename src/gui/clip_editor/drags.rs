//! The drags that can run on the editor.

use eframe::egui::{Id, Key, Modifiers, Pos2, Rect, Ui, Vec2b};
use sounder_model::Note;

use super::ClipEditorUi;
use super::keys::KeyPress;
use super::note_drag::{NoteDrag, NoteDragKind};
use super::note_grid::Place;
use super::pen::Pen;
use super::value_lane::ValueDrag;
use crate::gui::control_lane::ControlDrag;
use crate::gui::edge_scroll::in_view;

/// The state of each drag of the editor. The clip envelopes keep their own.
///
/// This is not one `enum`: the release of one drag and the start of the next one can come in
/// the same frame, and then the state of both is needed.
#[derive(Default)]
pub(super) struct Drags {
    /// A drag of the selected notes.
    pub(super) notes: Option<NoteDrag>,
    /// The widget of the note under the press of a drag of notes: it tells the release.
    pub(super) note_widget: Option<Id>,
    /// The start of a box selection.
    pub(super) select_box: Option<Place>,
    /// The note that a press on a free place draws.
    pub(super) pen: Option<Pen>,
    /// The notes of a paint drag in draw mode.
    pub(super) painted: Vec<Note>,
    /// Tells if the paint drag draws one long note (Shift and a drag).
    pub(super) long_note: bool,
    /// Tells if Escape ended the work of this press: the rest of it does nothing.
    pub(super) press_done: bool,
    /// A press on the keys.
    pub(super) key: Option<KeyPress>,
    /// The place of the pointer in the handle of the scroll bar during a drag.
    pub(super) scroll_bar: Option<f32>,
    /// A drag in the velocity or the chance lane.
    pub(super) value: Option<ValueDrag>,
    /// A drag in the lane of a controller.
    pub(super) control: Option<ControlDrag>,
    /// The lane height during a drag of its top edge.
    pub(super) lane_height: Option<f32>,
    /// The clip length during a drag of the loop brace end.
    pub(super) length: Option<f64>,
    /// The loop start during a drag of the loop brace.
    pub(super) loop_start: Option<f64>,
    /// The snapped tick of the press of a drag of the loop brace or of one of its ends.
    pub(super) brace: Option<f64>,
}

impl Drags {
    /// Drop the drags without a release: their widget went away, for example with the
    /// "Clip" tab. While no button is down, no drag runs.
    pub(super) fn end_lost(&mut self, ui: &Ui) {
        if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
            *self = Self {
                key: self.key.take(),
                ..Self::default()
            };
        }
    }

    /// Drop the drags on the content of the old clip when the editor shows another clip. The
    /// rest of the press does nothing.
    pub(super) fn leave_clip(&mut self) {
        *self = Self {
            press_done: self.press_done || self.works_on_notes(),
            key: self.key.take(),
            scroll_bar: self.scroll_bar,
            lane_height: self.lane_height,
            ..Self::default()
        };
    }

    /// Tell if a press on the notes does some work that Escape can end.
    fn works_on_notes(&self) -> bool {
        self.pen.is_some()
            || self.select_box.is_some()
            || self.notes.is_some()
            || !self.painted.is_empty()
    }

    /// End the work of a press on the notes with Escape. The rest of the press does nothing.
    pub(super) fn cancel_with_escape(&mut self, ui: &Ui) {
        if self.works_on_notes() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.pen = None;
            self.select_box = None;
            self.notes = None;
            self.painted.clear();
            self.press_done = true;
        }
    }

    /// Tell if a drag runs that scrolls the time, but not the rows.
    fn scrolls_time(&self) -> bool {
        self.pen.is_some_and(|pen| pen.sized)
            || !self.painted.is_empty()
            || matches!(self.value, Some(ValueDrag::Line { .. }))
            || self.control.is_some()
            || self.length.is_some()
            || self.loop_start.is_some()
    }
}

impl ClipEditorUi {
    /// Tell if a move of notes in the view `rect` goes more in time than in pitch: with
    /// Shift it keeps this axis.
    fn moves_in_time(&self, drag: NoteDrag, pointer: Pos2, rect: Rect) -> bool {
        let x = f64::from(pointer.x - rect.left())
            + (self.view.scroll - drag.origin.tick) * self.view.points_per_tick();
        let y = pointer.y - rect.top() + self.view.pitch_scroll - drag.origin.y;
        x.abs() >= f64::from(y.abs())
    }
}

/// Give the axes on which the drag of this frame scrolls the notes in `rect` at its edges.
/// A drag of a velocity, a chance or a curve has no axis.
pub(super) fn drag_axes(ui: &Ui, state: &ClipEditorUi, rect: Rect) -> Vec2b {
    let time = Vec2b::new(true, false);
    if let Some(drag) = state.drags.notes {
        return match drag.kind {
            NoteDragKind::Velocity => Vec2b::FALSE,
            NoteDragKind::Length | NoteDragKind::Start => time,
            // Shift keeps one axis.
            NoteDragKind::Move if ui.input(|i| i.modifiers.shift) => {
                let pointer = ui.ctx().pointer_latest_pos().unwrap_or(rect.center());
                let along = state.moves_in_time(drag, in_view(rect, pointer), rect);
                Vec2b::new(along, !along)
            }
            NoteDragKind::Move => Vec2b::TRUE,
        };
    }
    if state.drags.select_box.is_some() {
        return Vec2b::TRUE;
    }
    time.and(state.drags.scrolls_time() || state.envelope.lanes.drags_time())
}

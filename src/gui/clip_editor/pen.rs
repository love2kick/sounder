//! The pen of the piano roll: a press on a free place draws a note, and the
//! drag sets its length.
//!
//! A short click must not leave a note: it sets the insert position. The note
//! appears when the pointer moves (egui calls the press a drag after 6 points)
//! or when the button is down for [`HOLD_SECONDS`]. The clip changes at the
//! release: one undo step and one new render graph.

use eframe::egui::{Pos2, Response, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::{FULL_CHANCE, MidiClip, Note};

use super::ClipEditorUi;
use super::note_commands::add_note;
use super::note_grid::Grid;
use crate::controller::ClipRef;
use crate::gui::actions::Action;

/// The seconds after which a press without a move draws a note.
pub(super) const HOLD_SECONDS: f64 = 0.4;

/// The horizontal move in points after which the pointer sets the note length.
const LENGTH_DRAG: f32 = 4.0;

/// The shortest note of a drag without a grid in ticks (1/128).
const MIN_TICKS: f64 = 30.0;

/// The note that the user draws now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pen {
    /// The note as the release adds it.
    pub(super) note: Note,
    /// The horizontal place of the press in points.
    origin: f32,
    /// The first tick of the grid cell of the press. The grid steps count from here.
    cell: f64,
    /// The grid step in ticks, or `None` without a snap.
    step: Option<f64>,
    /// The first tick after the note that is not free.
    limit: f64,
    /// Tells if the pointer sets the length. Before, the note has the length of the last note.
    pub(super) sized: bool,
}

impl Pen {
    /// Set the note end from the pointer at `x` points and `tick`.
    fn drag_to(&mut self, x: f32, tick: f64) {
        self.sized |= (x - self.origin).abs() >= LENGTH_DRAG;
        if !self.sized {
            return;
        }
        let end = match self.step {
            Some(step) => {
                let steps = ((tick - self.cell) / step - 1e-6).ceil().max(1.0);
                self.cell + steps * step
            }
            None => tick.round().max(self.note.start + MIN_TICKS),
        };
        self.note.length = end.min(self.limit) - self.note.start;
    }
}

/// Give the free ticks around `tick` in the row of `pitch`: from the end of
/// the note before it to the start of the note after it or to the clip end.
fn free_range(midi: &MidiClip, pitch: u8, tick: f64) -> (f64, f64) {
    let row = || midi.notes().iter().filter(|n| n.pitch == pitch);
    let from = row()
        .map(|n| n.start + n.length)
        .filter(|end| *end <= tick)
        .fold(0.0, f64::max);
    let to = row()
        .map(|n| n.start)
        .filter(|start| *start > tick)
        .fold(midi.length(), f64::min);
    (from, to)
}

/// Start, move and end the note of the pen. Give `true` while the press on
/// `background` belongs to the pen: then its release is not a click.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn draw(
    ui: &Ui,
    background: &Response,
    grid: &Grid,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) -> bool {
    if state.pen.is_none() {
        state.pen = start(ui, background, grid, midi, signature, state);
    }
    let Some(mut pen) = state.pen else {
        return false;
    };
    if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
        pen.drag_to(pointer.x, grid.drag_tick(pointer));
    }
    state.pen = Some(pen);
    if background.clicked() || background.drag_stopped() {
        state.pen = None;
        if pen.sized {
            state.new_note_length = Some(pen.note.length);
        }
        add_note(state, clip, midi, pen.note, actions);
    } else if background.is_pointer_button_down_on() {
        *pressed = Some(pen.note.pitch);
    } else {
        // The press ended out of the sight of the editor.
        state.pen = None;
    }
    true
}

/// Give the pen of a press on a free place that is a drag or a long press.
fn start(
    ui: &Ui,
    background: &Response,
    grid: &Grid,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &ClipEditorUi,
) -> Option<Pen> {
    if state.press_done || state.area_select.is_some() || !background.is_pointer_button_down_on() {
        return None;
    }
    let (down, modifiers, origin, since, now) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.modifiers,
            i.pointer.press_origin(),
            i.pointer.press_start_time(),
            i.time,
        )
    });
    // Ctrl+Alt draws without a snap, as Ctrl+Alt+click adds a note without a snap.
    let free = modifiers.command && modifiers.alt;
    let origin: Pos2 = origin.filter(|_| down && (free || !modifiers.any()))?;
    let left = HOLD_SECONDS - (now - since?);
    if !background.drag_started() && left > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        return None;
    }
    let tick = grid.axis.tick_of(origin.x);
    if tick >= midi.length() {
        return None;
    }
    let pitch = state.entry_pitch(grid.pitch_at(origin.y));
    let step = state.snap_step(signature).filter(|_| !free);
    let cell = match step {
        Some(_) => state.cell_start(tick, signature),
        None => tick.round(),
    };
    let (from, limit) = free_range(midi, pitch, tick);
    let start = cell.max(from);
    Some(Pen {
        note: Note {
            start,
            length: state.new_length(signature).min(limit - start),
            pitch,
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        },
        origin: origin.x,
        cell,
        step,
        limit,
        sized: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, length: f64) -> Note {
        Note::new(start, length, 60, 100)
    }

    fn pen(step: Option<f64>) -> Pen {
        Pen {
            note: note(960.0, 960.0),
            origin: 100.0,
            cell: 960.0,
            step,
            limit: 3000.0,
            sized: false,
        }
    }

    #[test]
    fn the_pointer_sets_the_length_in_grid_steps() {
        let mut pen = pen(Some(240.0));
        pen.drag_to(102.0, 1000.0);
        assert_eq!(pen.note.length, 960.0, "no move: the last length");
        for (tick, length) in [
            (1000.0, 240.0),
            (1200.0, 240.0),
            (1210.0, 480.0),
            (100.0, 240.0),
            (9999.0, 2040.0),
        ] {
            pen.drag_to(150.0, tick);
            assert_eq!(pen.note.length, length, "{tick}");
        }
    }

    #[test]
    fn a_note_without_a_grid_has_a_smallest_length() {
        let mut pen = pen(None);
        pen.drag_to(200.0, 1333.4);
        assert_eq!(pen.note.length, 373.0);
        pen.drag_to(50.0, 10.0);
        assert_eq!(pen.note.length, MIN_TICKS);
    }

    #[test]
    fn a_new_note_stays_between_its_neighbours() {
        let notes = vec![note(0.0, 100.0), note(1920.0, 480.0)];
        let midi = MidiClip::new(notes, 3840.0, true);
        assert_eq!(free_range(&midi, 60, 120.0), (100.0, 1920.0));
        assert_eq!(free_range(&midi, 60, 3000.0), (2400.0, 3840.0));
        assert_eq!(free_range(&midi, 61, 3000.0), (0.0, 3840.0));
    }
}

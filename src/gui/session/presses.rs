//! The presses on the slots: which slot the mouse and Enter hold down, and the double click on an
//! empty slot.

use eframe::egui::Ui;

use super::Cell;

/// The primary button and the clock in a frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pointer {
    /// Tells if the primary button is down.
    pub(super) down: bool,
    /// The time of the frame in seconds.
    time: f64,
    /// The longest time between the two clicks of a double click in seconds.
    double_click: f64,
}

impl Pointer {
    /// Read the pointer of this frame.
    pub(super) fn of(ui: &Ui) -> Self {
        let double_click = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        ui.input(|input| Self {
            down: input.pointer.primary_down(),
            time: input.time,
            double_click,
        })
    }
}

/// The slots that the user holds down.
#[derive(Default)]
pub(super) struct Presses {
    /// The slot that the user holds down with the primary mouse button.
    held: Option<Cell>,
    /// The slot that the primary mouse button holds in this frame.
    down: Option<Cell>,
    /// The slot that Enter pressed: the release of Enter releases it.
    enter: Option<Cell>,
    /// The presses on an empty slot.
    empty: EmptyPress,
}

/// The last press and the last release on an empty slot, for the double click.
#[derive(Default)]
struct EmptyPress {
    /// The empty slot that the last press hit.
    slot: Option<Cell>,
    /// The empty slot and the time of the last release on it. A press on the
    /// same slot soon after is the second click of a double-click.
    release: Option<(Cell, f64)>,
}

impl Presses {
    /// Start a frame of the grid.
    pub(super) fn start_frame(&mut self) {
        self.down = None;
    }

    /// Tell if the mouse holds `cell` down since the last frame.
    pub(super) fn holds(&self, cell: Cell) -> bool {
        self.held == Some(cell)
    }

    /// Tell if the mouse holds a slot of the row `row` down since the last frame.
    pub(super) fn holds_row(&self, row: usize) -> bool {
        self.held.is_some_and(|(_, held)| held == row)
    }

    /// Take a press on `cell` that is down in this frame. Tell if it is a new press for the
    /// engine. The second press of a double-click on an empty slot (`empty`) is not one: the
    /// first one did its work.
    pub(super) fn press(&mut self, cell: Cell, empty: bool, pointer: Pointer) -> bool {
        self.down = Some(cell);
        if self.holds(cell) {
            return false;
        }
        let second = empty
            && (self.empty.release).is_some_and(|(last, at)| {
                last == cell && pointer.time - at <= pointer.double_click
            });
        self.empty.slot = empty.then_some(cell);
        !second
    }

    /// End a frame of the grid at `time`. Give the slot that the user released: the gate and
    /// repeat modes need it.
    pub(super) fn end_frame(&mut self, time: f64) -> Option<Cell> {
        let released = self.held.filter(|_| self.held != self.down);
        if let Some(cell) = released
            && self.empty.slot == Some(cell)
        {
            self.empty.release = Some((cell, time));
        }
        self.held = self.down;
        released
    }

    /// Keep the slot that Enter pressed.
    pub(super) fn press_enter(&mut self, cell: Cell) {
        self.enter = Some(cell);
    }

    /// Give the slot that Enter pressed, and forget it.
    pub(super) fn release_enter(&mut self) -> Option<Cell> {
        self.enter.take()
    }
}

#[cfg(test)]
mod tests;

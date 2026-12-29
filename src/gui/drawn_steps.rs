//! Values of steps that a person draws with one drag: the step modulator, the pattern of the
//! arpeggiator and the curve of the velocity use it.

use eframe::egui::{Id, PointerButton, Pos2, Rect, Response, Ui};

/// The way of the pointer in this frame of a drag that draws.
pub struct Drawn {
    /// The number of the drag: all changes with the same number are one undo step.
    pub stroke: u64,
    from: Pos2,
    to: Pos2,
    /// Tells if the drag starts in this frame.
    pub starts: bool,
}

/// Give the way of the pointer over a picture, or `None` if it does not draw. A drag starts in
/// `room`. `id` is for the state of the drag.
pub fn drawn(ui: &Ui, id: Id, room: Rect, response: &Response) -> Option<Drawn> {
    let is_down = response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.button_down(PointerButton::Primary));
    let at = response.interact_pointer_pos().filter(|_| is_down);
    let last = ui.data(|d| d.get_temp::<Option<(Pos2, u64)>>(id)).flatten();
    // The numbers next to the steps take no value.
    let at = at.filter(|at| last.is_some() || room.contains(*at));
    // The frame of the press is the number of the drag.
    let stroke = last.map_or_else(|| ui.ctx().cumulative_frame_nr(), |(_, stroke)| stroke);
    ui.data_mut(|d| d.insert_temp(id, at.map(|at| (at, stroke))));
    let to = at?;
    let last = last.map(|(at, _)| at);
    (last != Some(to)).then(|| Drawn {
        stroke,
        from: last.unwrap_or(to),
        to,
        starts: last.is_none(),
    })
}

impl Drawn {
    /// Give the place of the pointer now.
    pub fn at(&self) -> Pos2 {
        self.to
    }

    /// Give the steps between the last place of the pointer and the present one with the height of
    /// the pointer over them. A fast drag leaves no step out.
    pub fn steps(&self, step_at: impl Fn(f32) -> usize) -> Vec<(usize, f32)> {
        let (first, last) = (step_at(self.from.x), step_at(self.to.x));
        (first.min(last)..=first.max(last))
            // The first step has its value from the frame before.
            .filter(|step| self.starts || *step != first || first == last)
            .map(|step| {
                let part = if first == last {
                    1.0
                } else {
                    (step as f32 - first as f32) / (last as f32 - first as f32)
                };
                (step, self.from.y + (self.to.y - self.from.y) * part)
            })
            .collect()
    }
}

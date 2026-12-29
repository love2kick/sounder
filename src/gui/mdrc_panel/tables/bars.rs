//! The steps of the pitch, pulse and cutoff table: a bar for each step that a drag draws.

use eframe::egui::{Align2, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2};
use sounder_mdrc::{MAX_MOVES, PitchStep, RampChange, RampStep, TableStep};
use sounder_ui::widgets::dim_color;

use super::super::row_height;
use super::editor::{Editor, column, step_at};
use crate::gui::actions::Action;
use crate::gui::drawn_steps;
use crate::gui::info::Hint;
use crate::gui::text::{small_font, small_mono};

/// The height of the value text under a bar as a part of a row of buttons.
const VALUE: f32 = 0.8;

/// The height of the bars of the moves with their text as a part of a row of buttons.
const MOVES: f32 = 1.75;

/// The semitones between the middle and the edge of the pitch bars. The text field goes further.
const SEMITONES: f32 = 24.0;

/// The key in the middle of the bars of the fixed keys: C4.
const MIDDLE_KEY: f32 = 60.0;

/// The number of the held keys.
const HELD: f32 = 8.0;

/// A step that a bar shows. A step has one of some kinds, each with its own scale.
pub(super) trait BarStep: TableStep {
    /// The names of the kinds in the menu of a step.
    const KINDS: &'static [&'static str];
    /// The values at the top, in the middle and at the bottom of the bars, if all kinds have a use
    /// for them.
    const SCALE: Option<[&'static str; 3]> = None;
    /// Tells if a step has a number of moves.
    const HAS_MOVES: bool;

    /// Give a step of the kind with this place in [`Self::KINDS`].
    fn of_kind(self, kind: usize) -> Self;
    /// Give the height of the end of the bar, 0 to 1.
    fn part(self) -> f32;
    /// Give the height of the foot of the bar: 0, or the middle for a value with a sign.
    fn foot(self) -> f32;
    /// Give the step of the same kind with the value at the height `part`.
    fn at_part(self, part: f32) -> Self;
    /// Give the step of the same kind with the value `count` units higher. A `fine` unit is the
    /// smallest one.
    fn nudged(self, count: f32, fine: bool) -> Self;
    /// Give the place of the kind in [`Self::KINDS`].
    fn kind(self) -> usize;
    /// Give the text of the value.
    fn value_text(self) -> String {
        self.to_string()
    }
    /// Give the step with another number of moves.
    fn with_moves(self, _moves: u8) -> Self {
        self
    }
}

impl BarStep for PitchStep {
    const KINDS: &'static [&'static str] = &["Semitones", "Fixed key", "Held key"];
    const SCALE: Option<[&'static str; 3]> = Some(["+24", "0", "−24"]);
    const HAS_MOVES: bool = false;

    fn of_kind(self, kind: usize) -> Self {
        match kind {
            0 => Self::Offset(0),
            1 => Self::Key(MIDDLE_KEY as u8),
            _ => Self::Held(0),
        }
    }

    fn part(self) -> f32 {
        let around = |value: f32| (0.5 + 0.5 * value / SEMITONES).clamp(0.0, 1.0);
        match self {
            Self::Offset(semitones) => around(f32::from(semitones)),
            Self::Key(key) => around(f32::from(key) - MIDDLE_KEY),
            Self::Held(place) => (f32::from(place) + 1.0) / HELD,
        }
    }

    fn foot(self) -> f32 {
        if matches!(self, Self::Offset(_)) {
            0.5
        } else {
            0.0
        }
    }

    fn at_part(self, part: f32) -> Self {
        let semitones = ((2.0 * part - 1.0) * SEMITONES).round();
        match self {
            Self::Offset(_) => Self::Offset(semitones as i8),
            Self::Key(_) => Self::Key((MIDDLE_KEY + semitones) as u8),
            Self::Held(_) => Self::Held((part * HELD).ceil().clamp(1.0, HELD) as u8 - 1),
        }
    }

    fn nudged(self, count: f32, _fine: bool) -> Self {
        match self {
            Self::Offset(value) => Self::Offset((f32::from(value) + count) as i8),
            Self::Key(key) => Self::Key((f32::from(key) + count) as u8),
            Self::Held(place) => Self::Held((f32::from(place) + count) as u8),
        }
        .clamped()
    }

    fn kind(self) -> usize {
        match self {
            Self::Offset(_) => 0,
            Self::Key(_) => 1,
            Self::Held(_) => 2,
        }
    }
}

impl<const TOP: u16> BarStep for RampStep<TOP>
where
    Self: TableStep,
{
    const KINDS: &'static [&'static str] = &["Set the value", "Add to the value"];
    const HAS_MOVES: bool = true;

    fn of_kind(self, kind: usize) -> Self {
        let change = if kind == 0 {
            RampChange::Set(TOP / 2)
        } else {
            RampChange::Add(0)
        };
        Self { change, ..self }
    }

    fn part(self) -> f32 {
        match self.change {
            RampChange::Set(value) => f32::from(value) / f32::from(TOP),
            // Small steps are the usual ones: the scale gives them more room.
            RampChange::Add(add) => {
                let part = (f32::from(add) / f32::from(Self::HIGHEST_ADD)).clamp(-1.0, 1.0);
                0.5 + 0.5 * part.cbrt()
            }
        }
    }

    fn foot(self) -> f32 {
        if matches!(self.change, RampChange::Add(_)) {
            0.5
        } else {
            0.0
        }
    }

    fn at_part(self, part: f32) -> Self {
        let change = match self.change {
            RampChange::Set(_) => RampChange::Set((part * f32::from(TOP)).round() as u16),
            RampChange::Add(_) => {
                let part = (2.0 * part - 1.0).powi(3);
                RampChange::Add((part * f32::from(Self::HIGHEST_ADD)).round() as i16)
            }
        };
        Self { change, ..self }
    }

    fn nudged(self, count: f32, fine: bool) -> Self {
        let unit = |part: u16| if fine { 1.0 } else { f32::from(TOP / part) };
        let change = match self.change {
            RampChange::Set(value) => {
                RampChange::Set((f32::from(value) + count * unit(64)).max(0.0) as u16)
            }
            RampChange::Add(add) => RampChange::Add((f32::from(add) + count * unit(512)) as i16),
        };
        Self { change, ..self }.clamped()
    }

    fn kind(self) -> usize {
        usize::from(matches!(self.change, RampChange::Add(_)))
    }

    fn value_text(self) -> String {
        match self.change {
            RampChange::Set(value) => format!("={value}"),
            RampChange::Add(add) => format!("{add:+}"),
        }
    }

    fn with_moves(self, moves: u8) -> Self {
        Self { moves, ..self }
    }
}

/// Give the height of the bar of a number of moves: small numbers have more room.
fn moves_part(moves: u8) -> f32 {
    (f32::from(moves) / f32::from(MAX_MOVES)).sqrt()
}

/// Give the number of moves at the height `part`.
fn moves_at(part: f32) -> u8 {
    (part * part * f32::from(MAX_MOVES)).round().max(1.0) as u8
}

/// The parts of the steps: the bars, the texts of the values and the bars of the moves.
struct Parts {
    bars: Rect,
    values: Rect,
    moves: Option<Rect>,
}

impl Parts {
    fn of(ui: &Ui, rect: Rect, has_moves: bool) -> Self {
        let line = row_height(ui);
        let bottom = rect.bottom() - if has_moves { line * MOVES } else { 0.0 };
        let (upper, moves) = rect.split_top_bottom_at_y(bottom);
        let (bars, values) = upper.split_top_bottom_at_y(bottom - line * VALUE);
        Self {
            bars: bars.shrink2(eframe::egui::vec2(0.0, 2.0)),
            values,
            moves: has_moves.then(|| moves.with_min_y(moves.top() + 2.0)),
        }
    }
}

/// Give the height `part` of `rect` at `y`, 0 to 1.
fn part_at(rect: Rect, y: f32) -> f32 {
    ((rect.bottom() - y) / rect.height()).clamp(0.0, 1.0)
}

impl<T: BarStep> Editor<'_, T> {
    /// Show the steps.
    pub(super) fn bar_grid(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let names = |ui: &Ui, rect: Rect| {
            let parts = Parts::of(ui, rect, T::HAS_MOVES);
            let (font, color) = (small_font(ui.style()), ui.visuals().text_color());
            let text = |rect: Rect, text: &str| {
                let at = pos2(rect.left() + 2.0, rect.center().y);
                (ui.painter()).text(at, Align2::LEFT_CENTER, text, font.clone(), color);
            };
            text(parts.values, "Value");
            let line = parts.values.height();
            let half = (parts.bars.height() - line) / 2.0;
            for (n, value) in T::SCALE.into_iter().flatten().enumerate() {
                let top = parts.bars.top() + half * n as f32;
                text(
                    Rect::from_x_y_ranges(rect.x_range(), top..=top + line),
                    value,
                );
            }
            if let Some(moves) = parts.moves {
                text(moves, "Moves");
            }
        };
        let body = |ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>| {
            self.bar_keys(ui, rect, actions);
            let parts = Parts::of(ui, rect, T::HAS_MOVES);
            self.bars(ui, &parts, actions);
            if let Some(moves) = parts.moves {
                self.moves(ui, moves, actions);
            }
        };
        self.grid(ui, names, body, actions);
    }

    /// Show the bars of the values and take the drag that draws them.
    fn bars(&self, ui: &mut Ui, parts: &Parts, actions: &mut Vec<Action>) {
        let steps = self.table.steps();
        let id = self.id.with("bars");
        let room = parts.bars.union(parts.values);
        let response = ui.interact(room, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Table steps"));
        let accent = ui.visuals().selection.bg_fill;
        let text = ui.visuals().text_color();
        for (n, step) in steps.iter().enumerate() {
            let cell = column(parts.bars, steps.len(), n);
            self.paint_bar(ui, cell, (step.foot(), step.part()), accent);
            let at = column(parts.values, steps.len(), n).center();
            let font = small_mono(ui.style());
            let value = step.value_text();
            (ui.painter()).text(at, Align2::CENTER_CENTER, value, font, text);
        }
        if let Some(drawn) = drawn_steps::drawn(ui, id.with("draw"), parts.bars, &response) {
            let mut new = steps.to_vec();
            for (step, y) in drawn.steps(|x| step_at(parts.bars, steps.len(), x)) {
                new[step] = new[step].at_part(part_at(parts.bars, y));
            }
            self.select_drawn(ui, &drawn, |x| step_at(room, steps.len(), x));
            let settings = self.table.settings();
            self.set(&new, settings, Some(drawn.stroke), actions);
        }
        if let Some((step, kind)) = self.step_menu(&response, room, T::KINDS, actions) {
            let mut new = steps.to_vec();
            new[step] = new[step].of_kind(kind);
            self.set(&new, self.table.settings(), None, actions);
        }
        response.hint(
            "Drag over the steps: draw the values. Right-click: the kind of the step, a new step, the \
             loop and the release. Arrows: select a step and change its value.",
        );
    }

    /// Show the bars of the moves in `rect` and take the drag that draws them.
    fn moves(&self, ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>) {
        let steps = self.table.steps();
        let id = self.id.with("moves");
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Table moves"));
        let color = dim_color(ui.visuals()).gamma_multiply(0.7);
        for (n, step) in steps.iter().enumerate() {
            let cell = column(rect, steps.len(), n);
            self.paint_bar(ui, cell, (0.0, moves_part(step.moves())), color);
            let (font, text) = (small_mono(ui.style()), ui.visuals().strong_text_color());
            let moves = format!("×{}", step.moves());
            (ui.painter()).text(cell.center(), Align2::CENTER_CENTER, moves, font, text);
        }
        if let Some(drawn) = drawn_steps::drawn(ui, id.with("draw"), rect, &response) {
            let mut new = steps.to_vec();
            for (step, y) in drawn.steps(|x| step_at(rect, steps.len(), x)) {
                new[step] = new[step].with_moves(moves_at(part_at(rect, y)));
            }
            let settings = self.table.settings();
            self.set(&new, settings, Some(drawn.stroke), actions);
        }
        response.hint("The moves of the step until the next one. Drag over the steps: draw them.");
    }

    /// Paint a bar in `cell` from the height `foot` to the height `end`.
    fn paint_bar(
        &self,
        ui: &Ui,
        cell: Rect,
        (foot, end): (f32, f32),
        color: eframe::egui::Color32,
    ) {
        let visuals = ui.visuals();
        let painter = ui.painter();
        let inner = cell.shrink2(eframe::egui::vec2(1.0, 0.0));
        painter.rect_filled(inner, 2.0, visuals.extreme_bg_color);
        let y = |part: f32| cell.bottom() - cell.height() * part;
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.hline(inner.x_range(), y(foot), line);
        let bar = inner.shrink2(eframe::egui::vec2(4.0, 0.0));
        let ends = y(foot.max(end))..=y(foot.min(end));
        painter.rect_filled(Rect::from_x_y_ranges(bar.x_range(), ends), 1.0, color);
        // The end shows also for a value of 0.
        let top = Rect::from_center_size(pos2(bar.center().x, y(end)), (bar.width(), 2.0).into());
        painter.rect_filled(top.intersect(inner), 0.0, color);
    }
}

#[cfg(test)]
mod tests {
    use sounder_mdrc::{CutoffStep, PulseStep};

    use super::*;

    /// Each value of a bar comes back from its height.
    fn assert_heights<T: BarStep>(texts: &[&str]) {
        for text in texts {
            let step: T = text.parse().unwrap();
            assert_eq!(step.at_part(step.part()), step, "{text}");
            assert!((0.0..=1.0).contains(&step.part()));
        }
        for kind in 0..T::KINDS.len() {
            let step = T::default().of_kind(kind);
            assert_eq!(step.at_part(step.part()).foot(), step.foot(), "kind {kind}");
        }
    }

    #[test]
    fn a_bar_has_the_value_of_its_height() {
        assert_heights::<PitchStep>(&["+0", "-24", "+7", "=36", "=84", "k1", "k5", "k8"]);
        assert_heights::<PulseStep>(&["=0", "=4095", "=100*3", "+24*40", "-1", "+2047"]);
        assert_heights::<CutoffStep>(&["=0", "=2047", "-60*8", "+1023"]);
        // A value over the end of the picture stays in the picture.
        let high: PitchStep = "+48".parse().unwrap();
        assert_eq!(high.part(), 1.0);
        for moves in [1, 2, 8, 40, 255] {
            assert_eq!(moves_at(moves_part(moves)), moves);
        }
        assert_eq!(moves_at(0.0), 1);
    }
}

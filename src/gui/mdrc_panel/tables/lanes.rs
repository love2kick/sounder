//! The tables as small pictures over one time axis: what each table does after the start of a note.

use eframe::egui::{
    Align2, Color32, Pos2, Rect, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use sounder_mdrc::{FrameTables, RampStep, Table, TableStep, WaveStep, Waves, index};
use sounder_ui::widgets::dim_color;

use super::super::{GAP, MdrcPanel, row_height};
use super::bars::BarStep;
use super::{TABS, step_count};
use crate::controller::LearnTarget;
use crate::controller::table_edit::TableName;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::text::{small_font, small_mono};
use crate::gui::theme::Palette;

/// The lengths of the time axis in frames of the frame clock: the first one that has the first pass
/// of all tables.
const LENGTHS: [u32; 5] = [16, 32, 64, 128, 256];

/// The parts of the time axis with a number.
const PARTS: u32 = 4;

/// One move of a table: its step, its first frame, and if the step plays for the first time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Move<T> {
    step: usize,
    value: T,
    from: u32,
    is_first: bool,
}

/// Give the moves of `table` in the first `length` frames of a held note. The last one stays to the
/// end of the time.
fn moves<T: TableStep>(table: &Table<T>, length: u32) -> Vec<Move<T>> {
    let speed = u32::from(table.settings().speed);
    let mut all = Vec::new();
    let mut from = 0;
    let mut next = (!table.is_empty()).then_some((0_u8, true));
    while let Some((step, is_first)) = next {
        let index = usize::from(step);
        let value = table.steps()[index];
        for _ in 0..value.moves() {
            if from >= length {
                return all;
            }
            all.push(Move {
                step: index,
                value,
                from,
                is_first,
            });
            from += speed;
        }
        next = (table.after(step, false)).map(|after| (after, is_first && after > step));
    }
    all
}

/// Give the frames of the first pass of `table`.
fn first_pass<T: TableStep>(table: &Table<T>) -> u32 {
    let last = *LENGTHS.last().unwrap_or(&0);
    let first = moves(table, last)
        .iter()
        .rev()
        .find(|m| m.is_first)
        .copied();
    first.map_or(0, |m| m.from + u32::from(table.settings().speed))
}

/// Give the length of the time axis for `tables` in frames.
fn axis_length(tables: &FrameTables) -> u32 {
    let longest = first_pass(&tables.wave)
        .max(first_pass(&tables.pitch))
        .max(first_pass(&tables.pulse))
        .max(first_pass(&tables.cutoff));
    let fits = |length: &u32| *length >= longest;
    LENGTHS.into_iter().find(fits).unwrap_or(256)
}

/// The place of the picture of a table.
#[derive(Clone, Copy)]
struct Lane {
    rect: Rect,
    /// The frames from the left to the right edge.
    length: u32,
    first: Color32,
    /// The color of the passes of a loop.
    later: Color32,
}

impl Lane {
    fn x(&self, frame: u32) -> f32 {
        self.rect.left() + self.rect.width() * frame.min(self.length) as f32 / self.length as f32
    }

    /// Paint a line with the heights (0 to 1) of `parts`.
    fn line<T>(&self, ui: &Ui, moves: &[Move<T>], mut part: impl FnMut(&Move<T>) -> f32) {
        let area = self.rect.shrink2(vec2(0.0, 3.0));
        let mut points: [Vec<Pos2>; 2] = [Vec::new(), Vec::new()];
        for (n, m) in moves.iter().enumerate() {
            let y = area.bottom() - area.height() * part(m).clamp(0.0, 1.0);
            let to = moves.get(n + 1).map_or(self.length, |next| next.from);
            let line = &mut points[usize::from(!m.is_first)];
            line.extend([pos2(self.x(m.from), y), pos2(self.x(to), y)]);
        }
        for (points, color) in points.into_iter().zip([self.first, self.later]) {
            ui.painter()
                .add(Shape::line(points, Stroke::new(1.5, color)));
        }
    }

    /// Paint a row for each of the four waves.
    fn waves(&self, ui: &Ui, moves: &[Move<WaveStep>], knobs: Waves) {
        let height = self.rect.height() / 4.0;
        for (n, m) in moves.iter().enumerate() {
            let to = moves.get(n + 1).map_or(self.length, |next| next.from);
            let color = if m.is_first { self.first } else { self.later };
            let waves = m.value.waves.unwrap_or(knobs);
            for row in 0..4_u8 {
                if !waves.has(Waves::from_bits(1 << row)) {
                    continue;
                }
                let top = self.rect.top() + height * f32::from(row);
                let from = pos2(self.x(m.from), top + 1.0);
                let to = pos2(self.x(to).max(from.x + 1.0), top + height - 1.0);
                ui.painter()
                    .rect_filled(Rect::from_min_max(from, to), 0.0, color);
            }
        }
    }

    /// Paint a pulse or cutoff table. A table that adds starts at the knob with the value `part`.
    fn ramp<const TOP: u16>(&self, ui: &Ui, moves: &[Move<RampStep<TOP>>], part: f32) {
        let mut value = (part * f32::from(TOP)).round() as u16;
        self.line(ui, moves, |m| {
            value = m.value.moved(value);
            f32::from(value) / f32::from(TOP)
        });
    }

    /// Mark the first pass of the step that plays.
    fn mark<T>(&self, ui: &Ui, moves: &[Move<T>], playing: Option<usize>) {
        let is_shown = |m: &&Move<T>| m.is_first && Some(m.step) == playing;
        let Some(from) = moves.iter().find(is_shown).map(|m| m.from) else {
            return;
        };
        let next = moves
            .iter()
            .find(|m| m.from > from && Some(m.step) != playing);
        let to = next.map_or(self.length, |next| next.from);
        let strong = ui.visuals().strong_text_color();
        let bar = Rect::from_x_y_ranges(
            self.x(from)..=self.x(to).max(self.x(from) + 2.0),
            self.rect.bottom() - 2.0..=self.rect.bottom(),
        );
        ui.painter().rect_filled(bar, 0.0, strong);
    }
}

impl<L, A> MdrcPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the tables `names` in `size` over one time axis. A click selects a table: give it.
    pub(super) fn lanes(
        &self,
        ui: &mut Ui,
        size: Vec2,
        tables: &FrameTables,
        (names, selected): (&[TableName], TableName),
    ) -> Option<TableName> {
        let axis = row_height(ui) * 0.8;
        let count = names.len() as f32;
        let height = ((size.y - axis) / count - GAP).floor();
        let length = axis_length(tables);
        let mut clicked = None;
        ui.vertical(|ui| {
            for name in names {
                let lane = vec2(size.x, height);
                if self.lane(ui, lane, tables, (*name, length), *name == selected) {
                    clicked = Some(*name);
                }
            }
            self.axis(ui, vec2(size.x, axis), length);
        });
        clicked
    }

    /// Give the width of the names at the left of the pictures.
    fn lane_names(&self) -> f32 {
        self.room.wide(38.0)
    }

    /// Show the table `name`. Give `true` for a click.
    fn lane(
        &self,
        ui: &mut Ui,
        size: Vec2,
        tables: &FrameTables,
        (name, length): (TableName, u32),
        is_selected: bool,
    ) -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let text = TABS[name as usize].0;
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, true, is_selected, format!("{text} lane"))
        });
        let visuals = ui.visuals();
        let color = if is_selected || response.hovered() {
            visuals.strong_text_color()
        } else {
            visuals.text_color()
        };
        let font = small_font(ui.style());
        ui.painter()
            .text(rect.left_center(), Align2::LEFT_CENTER, text, font, color);
        let rect = rect.with_min_x(rect.left() + self.lane_names());
        ui.painter()
            .rect_filled(rect, 2.0, visuals.extreme_bg_color);
        if step_count(tables, name) == 0 {
            let (font, color) = (small_font(ui.style()), Palette::of_ui(ui).hint);
            (ui.painter()).text(rect.center(), Align2::CENTER_CENTER, "off", font, color);
        }
        let first = if is_selected {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let lane = Lane {
            rect,
            length,
            first,
            later: dim_color(visuals).gamma_multiply(0.6),
        };
        self.paint_lane(ui, &lane, tables, name);
        let hint = "What the table does after the start of a held note. The dim part: the passes of \
                    the loop. Click: edit this table.";
        response.hint(hint).clicked()
    }

    fn paint_lane(&self, ui: &Ui, lane: &Lane, tables: &FrameTables, name: TableName) {
        let playing = self.playing(name);
        let first_osc = |has: &dyn Fn(usize) -> bool| (0..3).find(|osc| has(*osc)).unwrap_or(0);
        match name {
            TableName::Wave => {
                let moves = moves(&tables.wave, lane.length);
                let osc = first_osc(&|osc| tables.wave.has_oscillator(osc));
                let knobs = self.synth.value(index::OSC[osc] + index::WAVE) as u8;
                lane.waves(ui, &moves, Waves::from_bits(knobs));
                lane.mark(ui, &moves, playing);
            }
            TableName::Pitch => {
                let moves = moves(&tables.pitch, lane.length);
                lane.line(ui, &moves, |m| m.value.part());
                lane.mark(ui, &moves, playing);
            }
            TableName::Pulse => {
                let moves = moves(&tables.pulse, lane.length);
                let osc = first_osc(&|osc| tables.pulse.has_oscillator(osc));
                let knob = self.synth.value(index::OSC[osc] + index::PULSE_WIDTH);
                lane.ramp(ui, &moves, knob);
                lane.mark(ui, &moves, playing);
            }
            TableName::Cutoff => {
                let moves = moves(&tables.cutoff, lane.length);
                lane.ramp(ui, &moves, self.synth.value(index::CUTOFF));
                lane.mark(ui, &moves, playing);
            }
        }
    }

    /// Paint the numbers of the frames under the pictures.
    fn axis(&self, ui: &mut Ui, size: Vec2, length: u32) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.hint("The time from the start of the note in frames of the frame clock");
        let area = rect.with_min_x(rect.left() + self.lane_names());
        let (font, color) = (small_mono(ui.style()), Palette::of_ui(ui).hint);
        for part in 0..=PARTS {
            let x = area.left() + area.width() * part as f32 / PARTS as f32;
            let align = match part {
                0 => Align2::LEFT_CENTER,
                PARTS => Align2::RIGHT_CENTER,
                _ => Align2::CENTER_CENTER,
            };
            let at = pos2(x, area.center().y);
            let text = (length * part / PARTS).to_string();
            ui.painter().text(at, align, text, font.clone(), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_mdrc::decode_frame_tables;

    use super::*;

    #[test]
    fn a_loop_goes_on_to_the_end_of_the_time() {
        let tables = decode_frame_tables("frametables 1 pitch:o7,s2,l1,r-:+0,+4,+7");
        let all = moves(&tables.pitch, 16);
        let steps: Vec<usize> = all.iter().map(|m| m.step).collect();
        assert_eq!(steps, [0, 1, 2, 1, 2, 1, 2, 1]);
        let from: Vec<u32> = all.iter().map(|m| m.from).collect();
        assert_eq!(from, [0, 2, 4, 6, 8, 10, 12, 14]);
        let first = all.iter().filter(|m| m.is_first).count();
        assert_eq!(first, 3);
        assert_eq!(first_pass(&tables.pitch), 6);
        assert_eq!(axis_length(&tables), 16);
    }

    /// The steps from the release on do not play while the key is down, and a table without a loop
    /// holds its last step.
    #[test]
    fn a_table_without_a_loop_ends() {
        let tables = decode_frame_tables("frametables 1 pulse:o7,s1,l-,r2:=100,+10*20,-5");
        let all = moves(&tables.pulse, 256);
        assert_eq!(all.len(), 21);
        assert!(all.iter().all(|m| m.is_first));
        assert_eq!(axis_length(&tables), 32);
        assert_eq!(moves(&tables.pitch, 256), []);
    }

    #[test]
    fn the_longest_tables_have_an_end() {
        let steps = vec!["+1*255"; 64].join(",");
        let tables = decode_frame_tables(&format!("frametables 1 cutoff:s16,l0,r-:{steps}"));
        assert_eq!(axis_length(&tables), 256);
        assert_eq!(moves(&tables.cutoff, 256).len(), 16);
    }
}

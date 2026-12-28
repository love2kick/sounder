//! The rows over the step grid: the tools of the pattern and the pages.

use eframe::egui::{
    self, Align2, Button, Color32, ComboBox, CornerRadius, DragValue, Id, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::drums::PADS;
use sounder_model::{MAX_SWING, Note, StepSettings};
use sounder_ui::{cell, wheel};

use super::pads::{MARK_SIZE, PAD_COLUMNS, SMALL_PAD_SIZE};
use super::step_grid::MIN_CELL;
use super::step_paint::Pattern;
use super::step_view::{MAX_STEPS, PAGE_BARS, PageState, Pages, StepView};
use super::{COLUMN_GAP, ROW_NAME_WIDTH, STEP_COLOR};
use crate::controller::Controller;
use crate::gui::actions::{Action, SampleAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The largest width of a bar button in points.
const BAR_WIDTH: f32 = 30.0;

/// The smallest width of a bar button with its number in points.
const BAR_NUMBER_WIDTH: f32 = 18.0;

/// The step lengths of the step view: name and divisor of a whole note.
const RESOLUTIONS: [(&str, u32); 4] = [("1/32", 32), ("1/16", 16), ("1/8", 8), ("1/4", 4)];

/// The step counts of the step view.
const STEP_COUNTS: [usize; 4] = [16, 32, 48, 64];

/// A copy of a whole pattern for "Paste pattern".
#[derive(Clone)]
struct PatternCopy {
    /// The notes of the pads, by pad index and step.
    notes: Vec<(usize, Note)>,
    length: f64,
    settings: StepSettings,
}

/// Show the note repeat button. Its step is the step length of the view.
pub(super) fn repeat_button(
    ui: &mut Ui,
    controller: &Controller,
    pattern: &Pattern<'_>,
    actions: &mut Vec<Action>,
) {
    let on = controller.note_repeat(pattern.track).is_some();
    let text = format!("Note repeat {}", resolution_name(pattern.settings.step));
    if ui
        .add_sized(
            [PAD_COLUMNS as f32 * (SMALL_PAD_SIZE.x + 4.0), 20.0],
            Button::selectable(on, text),
        )
        .hint(
            "Note repeat: hold a pad or a key and the note plays again at each step while the \
             transport plays. The step length of the view sets the rate.",
        )
        .clicked()
    {
        let rate = (!on).then_some(pattern.settings.step);
        actions.push(SampleAction::NoteRepeat(pattern.track, rate).into());
    }
}

/// Give the name of a step length, for example "1/16".
pub(super) fn resolution_name(step: f64) -> &'static str {
    let quarter = f64::from(TICKS_PER_QUARTER);
    RESOLUTIONS
        .iter()
        .find(|(_, d)| (quarter * 4.0 / f64::from(*d) - step).abs() < 1e-6)
        .map_or("other", |(name, _)| *name)
}

/// Show the toolbar of the step view: step length, step count, swing, the
/// velocity of new steps and the pattern menu. Give the velocity of new steps.
pub(super) fn toolbar(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) -> u8 {
    let velocity_id = Id::unique("drum-step-velocity");
    let mut velocity = ui.data(|d| d.get_temp::<u8>(velocity_id)).unwrap_or(100);
    ui.horizontal_wrapped(|ui| {
        ui.label("Step");
        step_length(ui, pattern, actions);
        ui.label("Steps");
        ComboBox::from_id_salt(("drum-count", pattern.track.0))
            .selected_text(pattern.count.to_string())
            .show_ui(ui, |ui| {
                for new_count in STEP_COUNTS {
                    if ui
                        .selectable_label(pattern.count == new_count, new_count.to_string())
                        .clicked()
                    {
                        actions.push(pattern.resize(new_count, "Step count"));
                    }
                }
            });
        ui.label("Swing");
        swing(ui, pattern, actions);
        ui.label("Velocity");
        ui.add(DragValue::new(&mut velocity).range(1..=127))
            .hint("The velocity of new steps");
        ui.menu_button("Pattern ⏷", |ui| pattern_menu(ui, pattern, actions));
    });
    ui.data_mut(|d| d.insert_temp(velocity_id, velocity));
    velocity
}

/// Show the menu of the step lengths.
fn step_length(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) {
    let settings = &pattern.settings;
    let quarter = f64::from(TICKS_PER_QUARTER);
    let current = resolution_name(settings.step);
    ComboBox::from_id_salt(("drum-resolution", pattern.track.0))
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (name, divisor) in RESOLUTIONS {
                if ui.selectable_label(current == name, name).clicked() {
                    let new = StepSettings {
                        step: quarter * 4.0 / f64::from(divisor),
                        ..settings.clone()
                    };
                    let new_length = pattern.count as f64 * new.step;
                    let notes = settings.convert(
                        pattern.midi.notes(),
                        &pattern.pitches,
                        pattern.length,
                        &new,
                        new_length,
                    );
                    actions.push(pattern.replace(notes, new_length, new, "Step length"));
                }
            }
        });
}

/// Show the slider of the swing. The clip gets the value at the end of the movement: one
/// undo step.
fn swing(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) {
    let (settings, length) = (&pattern.settings, pattern.length);
    let swing_id = Id::unique(("drum-swing", pattern.track.0));
    let mut swing = ui
        .data(|d| d.get_temp::<f32>(swing_id))
        .unwrap_or(settings.swing);
    // At most `50 %`.
    let text = format!("{:.0} %", swing * 100.0);
    let response = cell::slider_cell(ui, &mut swing, 0.0..=MAX_SWING, &text, 4);
    if response.dragged() || wheel::is_turning(ui.ctx(), response.id) {
        ui.data_mut(|d| d.insert_temp(swing_id, swing));
    } else {
        ui.data_mut(|d| d.remove::<f32>(swing_id));
        if (swing - settings.swing).abs() > f32::EPSILON {
            let new = StepSettings {
                swing,
                ..settings.clone()
            };
            let notes = pattern.midi.notes();
            let notes = settings.convert(notes, &pattern.pitches, length, &new, length);
            actions.push(pattern.replace(notes, length, new, "Swing"));
        }
    }
}

/// Show the page row: the bars of a page, "Used rows" and a button for each
/// bar. Give the pages and tell if only the used rows show.
///
/// `room` is the width for the steps in points: "Auto" takes the largest page
/// with cells of at least [`MIN_CELL`] points.
pub(super) fn page_row(
    ui: &mut Ui,
    view: &StepView,
    pattern: &Pattern<'_>,
    room: f32,
    state: &mut PageState,
) -> (Pages, bool) {
    let pages = |size| Pages {
        bar_steps: (view.bar / pattern.settings.step).max(1.0),
        count: pattern.count,
        size,
    };
    let size_id = Id::unique("drum-page-bars");
    let used_id = Id::unique("drum-used-rows");
    let mut choice = ui.data(|d| d.get_temp::<usize>(size_id)).unwrap_or(0);
    let mut used = ui.data(|d| d.get_temp::<bool>(used_id)).unwrap_or(false);
    let playing = view
        .play
        .map(|play| (play / pattern.settings.step).max(0.0) as usize);
    let chosen = ui
        .horizontal(|ui| {
            ui.label("Page");
            ui.selectable_value(&mut choice, 0, "Auto")
                .hint("Show as many bars as fit: 4, 2 or 1");
            for bars in PAGE_BARS {
                let hint = if bars == 1 {
                    "Show 1 bar on a page"
                } else {
                    "Show this number of bars on a page"
                };
                ui.selectable_value(&mut choice, bars, bars.to_string())
                    .hint(hint);
            }
            ui.label("bars");
            ui.separator();
            let fits = |size: &&usize| pages(**size).columns() as f32 * MIN_CELL <= room;
            let auto = PAGE_BARS.iter().rev().find(fits).copied().unwrap_or(1);
            let pages = pages(if choice == 0 { auto } else { choice });
            if ui
                .selectable_label(used, "Used rows")
                .hint(
                    "Show only the pads with steps in this clip and the selected pad. \
                     Click a pad at the left to add its row.",
                )
                .clicked()
            {
                used = !used;
                state.rows = [false; PADS];
            }
            ui.separator();
            if view.follow {
                state.follow(ui, &pages, playing);
            }
            bar_buttons(ui, pattern, &pages, playing, state);
            pages
        })
        .inner;
    ui.data_mut(|d| {
        d.insert_temp(size_id, choice);
        d.insert_temp(used_id, used);
    });
    (chosen, used)
}

/// Show a button for each bar: the bars of the page have a frame, a bar with
/// steps has a mark, and the bar that plays is lighter. A click shows the page of the bar.
fn bar_buttons(
    ui: &mut Ui,
    pattern: &Pattern<'_>,
    pages: &Pages,
    playing: Option<usize>,
    state: &mut PageState,
) {
    let bars = pages.bars();
    let height = ui.spacing().interact_size.y;
    let width = (ui.available_width() / bars as f32).min(BAR_WIDTH);
    let (area, _) = ui.allocate_exact_size(Vec2::new(width * bars as f32, height), Sense::hover());
    // A narrow bar has no room for its number: then each 4th or 16th bar has one.
    let every = [1, 4, 16]
        .into_iter()
        .find(|every| width * *every as f32 >= BAR_NUMBER_WIDTH)
        .unwrap_or(bars);
    for (bar, marked) in marked_bars(pattern, pages).into_iter().enumerate() {
        let left = area.left() + bar as f32 * width;
        let rect = Rect::from_min_size(Pos2::new(left, area.top()), Vec2::new(width, height));
        let id = Id::unique(("drum-bar", pattern.track.0, bar));
        let response = ui.interact(rect, id, Sense::click());
        let shown = pages.first(state.bar) == pages.first(bar);
        response.widget_info(|| {
            let label = format!("Bar {}", bar + 1);
            egui::WidgetInfo::selected(egui::Role::Button, true, shown, label)
        });
        let response = response.hint(
            "Show the page with this bar. A bar with steps has a mark. \"Follow\" turns the page \
             while the clip plays.",
        );
        let look = BarLook {
            plays: playing.is_some_and(|step| pages.bar_of(step) == bar),
            shown,
            marked,
            hovered: response.hovered(),
            number: bar.is_multiple_of(every).then_some(bar + 1),
        };
        look.paint(ui, rect.shrink2(Vec2::new(1.0_f32.min(width / 8.0), 1.0)));
        if response.clicked() {
            state.bar = bar;
        }
    }
}

/// Tell for each bar if it has steps of a pad.
fn marked_bars(pattern: &Pattern<'_>, pages: &Pages) -> Vec<bool> {
    let bars = pages.bars();
    let mut marks = vec![false; bars];
    for note in pattern.midi.notes() {
        let bar = pages.bar_of((note.start / pattern.settings.step).max(0.0) as usize);
        if bar < bars && pattern.pitches.contains(&note.pitch) {
            marks[bar] = true;
        }
    }
    marks
}

/// What the button of a bar shows.
struct BarLook {
    /// The bar plays now.
    plays: bool,
    /// The bar is on the page.
    shown: bool,
    /// The bar has steps.
    marked: bool,
    /// The pointer is on the button.
    hovered: bool,
    /// The number of the bar, or `None` without room for it.
    number: Option<usize>,
}

impl BarLook {
    /// Paint the button in `inner`.
    fn paint(&self, ui: &Ui, inner: Rect) {
        let palette = Palette::of_ui(ui);
        let fill = if self.plays {
            palette.step[2]
        } else {
            palette.step[usize::from(!self.shown)]
        };
        let painter = ui.painter();
        painter.rect_filled(inner, CornerRadius::same(2), fill);
        if self.marked {
            let mark = inner.with_min_y(inner.bottom() - 3.0);
            painter.rect_filled(mark, 0.0, STEP_COLOR);
        }
        if self.shown || self.hovered {
            let color = if self.shown {
                palette.selected
            } else {
                palette.text
            };
            painter.rect_stroke(inner, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
        if let Some(number) = self.number {
            painter.text(
                Pos2::new(inner.left() + 4.0, inner.center().y - 1.0),
                Align2::LEFT_CENTER,
                number.to_string(),
                crate::gui::label_font(ui.style()),
                palette.text,
            );
        }
    }
}

/// The width of the place for the marks "M" and "S" after a row name, in points.
pub(super) fn marks_width() -> f32 {
    2.0 * (MARK_SIZE[0] + 1.0) + COLUMN_GAP
}

/// Give the width of the column with the row names: the longest name fits.
pub(super) fn names_width(ui: &Ui, names: &[String]) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let widest = names
        .iter()
        .map(|name| {
            let galley = ui
                .painter()
                .layout_no_wrap(name.clone(), font.clone(), Color32::WHITE);
            galley.size().x
        })
        .fold(0.0, f32::max);
    let width = widest + 2.0 * ui.spacing().button_padding.x + 2.0;
    width.ceil().clamp(ROW_NAME_WIDTH[0], ROW_NAME_WIDTH[1])
}

/// Show the pattern menu: copy, paste, clear, double and halve.
fn pattern_menu(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) {
    let clipboard_id = Id::unique("drum-pattern-clipboard");
    let clipboard = ui.data(|d| d.get_temp::<PatternCopy>(clipboard_id));
    let notes = pattern.midi.notes();
    let is_pad = |pitch: u8| pattern.pitches.contains(&pitch);
    if ui.button("Copy pattern").clicked() {
        let copy = PatternCopy {
            notes: notes
                .iter()
                .filter_map(|n| Some((pattern.pitches.iter().position(|&p| p == n.pitch)?, *n)))
                .collect(),
            length: pattern.length,
            settings: pattern.settings.clone(),
        };
        ui.data_mut(|d| d.insert_temp(clipboard_id, copy));
        ui.close();
    }
    if let Some(copy) = clipboard
        && ui
            .button("Paste pattern")
            .hint("Put the copied pattern in this clip. The pads keep their order.")
            .clicked()
    {
        let mut new: Vec<Note> = notes.iter().filter(|n| !is_pad(n.pitch)).copied().collect();
        new.extend(copy.notes.iter().map(|&(pad, note)| Note {
            pitch: pattern.pitches[pad],
            ..note
        }));
        actions.push(pattern.replace(new, copy.length, copy.settings, "Paste pattern"));
        ui.close();
    }
    if ui.button("Clear pattern").clicked() {
        let new = notes.iter().filter(|n| !is_pad(n.pitch)).copied().collect();
        actions.push(pattern.set(new, "Clear pattern"));
        ui.close();
    }
    ui.separator();
    let double = pattern.count * 2;
    if ui
        .add_enabled(double <= MAX_STEPS, Button::new("Double"))
        .why("Double: a pattern has at most 64 steps")
        .hint("Two times the steps: the new steps are a copy of the pattern")
        .clicked()
    {
        actions.push(pattern.resize(double, "Double pattern"));
        ui.close();
    }
    if ui
        .add_enabled(pattern.count >= 2, Button::new("Halve"))
        .why("Halve: the pattern has only one step")
        .hint("Keep the first half of the steps")
        .clicked()
    {
        actions.push(pattern.resize(pattern.count / 2, "Halve pattern"));
        ui.close();
    }
}

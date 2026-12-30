//! The cheat sheet: all keys and mouse gestures on one page.
//!
//! The groups are in columns, and the group of the active view comes first. The labels, the keys
//! and the long texts come from the tables in [`super::shortcuts`]: `groups.rs` has only the
//! order. The window can stay open while the user works: it takes no keys, only its search field
//! does.

mod groups;
mod key_caps;

use std::cmp::Ordering;

use eframe::egui::{self, Align2, FontId, Pos2, Rect, Role, Sense, TextStyle, Ui, WidgetInfo};

use self::groups::{GROUPS, Group, Line};
use self::key_caps::Keys;
use super::info::Hint;
use super::shortcuts::system_keys;
use super::text::label_font;
use super::theme::Palette;

/// The title of the window.
pub const TITLE: &str = "Keyboard shortcuts";

/// The smallest width of a column in heights of the text.
const COLUMN_WIDTH: f32 = 20.0;

/// The space between two columns in points.
const COLUMN_GAP: f32 = 22.0;

/// The space under a group in points.
const GROUP_GAP: f32 = 12.0;

/// The cheat sheet window.
#[derive(Debug, Default)]
pub struct ShortcutSheet {
    /// Tells if the window is open.
    pub open: bool,
    search: String,
}

/// The sizes of the lines of a sheet.
struct Sizes {
    /// The font of the labels.
    font: FontId,
    /// The font of the keys.
    keys: FontId,
    /// The height of a line.
    line: f32,
    /// The height of a heading.
    heading: f32,
    /// The width of a column.
    column: f32,
}

/// A group with the lines that the search finds, and its place on the page.
struct Placed {
    group: &'static Group,
    lines: Vec<Line>,
    column: usize,
    top: f32,
}

impl ShortcutSheet {
    /// Make the state of a window that is open (`true`) or closed.
    pub fn with_open(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }

    /// Show the window. `place` is the place of the active view in the tables of the keys.
    pub fn show(&mut self, ctx: &egui::Context, place: &str) {
        let mut open = self.open;
        let screen = ctx.content_rect();
        let size = egui::vec2(
            (screen.width() - 48.0).clamp(300.0, 1300.0),
            (screen.height() - 110.0).max(240.0),
        );
        egui::Window::new(TITLE)
            .open(&mut open)
            .default_pos(
                Align2::CENTER_CENTER
                    .align_size_within_rect(size, screen)
                    .min,
            )
            .default_size(size - egui::vec2(16.0, 40.0))
            .min_width(280.0)
            .resizable(true)
            .constrain(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search a function or a key")
                        .desired_width(220.0)
                        .show(ui);
                    if ui
                        .add_enabled(!self.search.is_empty(), egui::Button::new("✕"))
                        .hint("Show all keys")
                        .clicked()
                    {
                        self.search.clear();
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new("Point at a line for the details.").weak(),
                        )
                        .truncate(),
                    );
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.page(ui, place));
            });
        self.open = open;
    }

    /// Show the columns with the groups.
    fn page(&self, ui: &mut Ui, place: &str) {
        let font = TextStyle::Body.resolve(ui.style());
        let width = ui.available_width() - ui.spacing().scroll.bar_width;
        let least = font.size * COLUMN_WIDTH;
        let count = ((width + COLUMN_GAP) / (least + COLUMN_GAP))
            .floor()
            .max(1.0);
        let sizes = Sizes {
            line: (font.size * 1.45).round(),
            heading: (font.size * 2.0).round(),
            column: (width - (count - 1.0) * COLUMN_GAP) / count,
            keys: label_font(ui.style()),
            font,
        };
        let groups = found(place, &self.search);
        if groups.is_empty() {
            ui.weak("No function with these words. The Help window (F1) has more texts.");
            return;
        }
        let (placed, height) = place_groups(groups, count as usize, &sizes);
        let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        for group in &placed {
            let left = area.left() + group.column as f32 * (sizes.column + COLUMN_GAP);
            group.show(ui, egui::pos2(left, area.top() + group.top), &sizes, place);
        }
    }
}

/// Give the groups with the lines that have all words of `search`. The group of the active
/// view comes first.
fn found(place: &str, search: &str) -> Vec<(&'static Group, Vec<Line>)> {
    let words: Vec<String> = (search.to_lowercase().split_whitespace())
        .map(str::to_owned)
        .collect();
    let mut groups: Vec<_> = GROUPS
        .iter()
        .map(|group| {
            let lines = group.lines().filter(|line| {
                let text = format!("{} {} {} {}", group.name, line.label, line.keys, line.text);
                let text = system_keys(&text).to_lowercase();
                words.iter().all(|word| text.contains(word))
            });
            (group, lines.collect::<Vec<_>>())
        })
        .filter(|(_, lines)| !lines.is_empty())
        .collect();
    groups.sort_by_key(|(group, _)| !group.is_for(place));
    groups
}

/// Put each group into the column with the most room, in their order. Give the height of the page.
fn place_groups(
    groups: Vec<(&'static Group, Vec<Line>)>,
    columns: usize,
    sizes: &Sizes,
) -> (Vec<Placed>, f32) {
    let mut ends = vec![0.0_f32; columns.max(1)];
    let mut placed = Vec::new();
    for (group, lines) in groups {
        let shortest = (ends.iter().enumerate())
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(Ordering::Equal));
        let column = shortest.map_or(0, |(column, _)| column);
        let top = ends[column];
        ends[column] += sizes.heading + lines.len() as f32 * sizes.line + GROUP_GAP;
        placed.push(Placed {
            group,
            lines,
            column,
            top,
        });
    }
    let height = ends.iter().fold(0.0_f32, |a, b| a.max(*b));
    (placed, height)
}

impl Placed {
    /// Paint the heading and the lines of the group from `at` on.
    fn show(&self, ui: &mut Ui, at: Pos2, sizes: &Sizes, place: &str) {
        let colors = Palette::of_ui(ui);
        let heading = Rect::from_min_size(at, egui::vec2(sizes.column, sizes.heading));
        let active = self.group.is_for(place);
        let accent = ui.visuals().selection.stroke.color;
        let painter = ui.painter().clone();
        let base = heading.bottom() - 5.0;
        let name = painter.text(
            egui::pos2(heading.left(), base - 3.0),
            Align2::LEFT_BOTTOM,
            self.group.name,
            FontId::proportional(sizes.font.size * 1.1),
            if active { accent } else { colors.strong },
        );
        if active {
            painter.text(
                egui::pos2(heading.right(), base - 3.0),
                Align2::RIGHT_BOTTOM,
                "this view",
                sizes.keys.clone(),
                accent,
            );
        }
        let line = if active {
            egui::Stroke::new(2.0, accent)
        } else {
            egui::Stroke::new(1.0, sounder_ui::widgets::dim_color(ui.visuals()))
        };
        painter.hline(heading.x_range(), base, line);
        let id = ui.scope_id().with(self.group.name);
        ui.interact(name, id, Sense::hover())
            .widget_info(|| WidgetInfo::labeled(Role::Label, true, self.group.name));
        for (index, line) in self.lines.iter().enumerate() {
            let top = heading.bottom() + index as f32 * sizes.line;
            let row =
                Rect::from_min_size(egui::pos2(at.x, top), egui::vec2(sizes.column, sizes.line));
            line.show(ui, row, sizes);
        }
    }
}

impl Line {
    /// Paint the label at the left and the keys at the right of `row`.
    fn show(&self, ui: &mut Ui, row: Rect, sizes: &Sizes) {
        let keys = system_keys(&self.keys).into_owned();
        let response = ui.interact(row, ui.scope_id().with((self.label, &keys)), Sense::hover());
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Label, true, format!("{} {keys}", self.label))
        });
        if !ui.is_rect_visible(row) {
            return;
        }
        let colors = Palette::of_ui(ui);
        if response.hovered() {
            let fill = ui.visuals().widgets.hovered.weak_bg_fill;
            ui.painter()
                .rect_filled(row.expand2(egui::vec2(4.0, 0.0)), 3.0, fill);
        }
        let keys_left = Keys::parse(&keys).paint(ui, row, &sizes.keys);
        let mut job = egui::text::LayoutJob::simple_singleline(
            self.label.to_owned(),
            sizes.font.clone(),
            colors.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(keys_left - row.left() - 6.0);
        let galley = ui.painter().layout_job(job);
        let at = egui::pos2(row.left(), row.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, colors.text);
        response.hint_with(|| format!("{keys}\n{}", system_keys(self.text)));
    }
}

#[cfg(test)]
mod tests;

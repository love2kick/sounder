//! The panel of the loudness meter: the loudness over the time with the target, and the values.

use eframe::egui::{Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::tools::{HISTORY, HISTORY_SPANS, PEAK_LIMIT, START_WITH_SONG, TARGET};
use sounder_engine::Loudness;
use sounder_model::DeviceModel;
use sounder_ui::cell::{fixed_label, strong_value_text, value_text};
use sounder_ui::graphs;
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::actions::{Action, MixerAction};
use super::curves::lufs_text;
use super::info::Hint;
use super::lfo_panel::{button_row, edit, step_menu};
use super::lfo_picture::{self, Axes, Drag, LfoHandle};
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::KeyCommand;
use super::theme::Palette;
use super::{panel_window, picture, small_mono};
use crate::controller::Controller;
use crate::controller::analyzers::loudness_history::{LoudnessHistory, LoudnessPoint};

/// The width of the panel in points.
const WIDTH: f32 = 460.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The highest and the lowest loudness of the picture in LUFS.
const RANGE: (f32, f32) = (0.0, -50.0);

/// The characters of a value cell: `-100.0 LUFS`.
const CHARS: usize = 11;

/// The longest name of a value.
const WIDEST_NAME: &str = "Max short-term";

/// How far the loudness can be over the target before it has the color of a warning, in LU.
const TOLERANCE: f32 = 1.0;

/// The usual targets in LUFS with their uses.
const TARGETS: [(f32, &str, &str); 3] = [
    (-14.0, "-14", "Target -14 LUFS: many streaming services"),
    (
        -16.0,
        "-16",
        "Target -16 LUFS: podcasts and some streaming services",
    ),
    (
        -23.0,
        "-23",
        "Target -23 LUFS: radio and television in Europe (EBU R 128)",
    ),
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 460.0], 320.0).quiet();

/// Show the panel of a loudness meter. In the large view (`large`) the picture fills the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "Loudness panel", "Reset value");
    let values = controller.device_status(device.id).and_then(|s| s.loudness);
    let panel = Panel {
        parts: &parts,
        values: values.unwrap_or_default(),
        history: controller.loudness_history(device.id),
    };
    let height = parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.vertical(|ui| {
        parts.with_knobs(|knobs| panel.show(ui, vec2(width, height), knobs, actions));
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

struct Panel<'a> {
    parts: &'a Parts<'a>,
    values: Loudness,
    history: Option<&'a LoudnessHistory>,
}

impl Panel<'_> {
    fn restart(&self) -> Action {
        Action::Mixer(MixerAction::ResetLoudness(Some(self.parts.id)))
    }

    fn show(&self, ui: &mut Ui, size: Vec2, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let parts = self.parts;
        button_row(ui, size.x, |ui| {
            let reset = eframe::egui::Button::new("Reset").min_size(vec2(46.0, BUTTON_HEIGHT));
            let hint = "Start the measurement again (Enter): the integrated loudness, the range, \
                        the true peak and the history";
            if ui.add(reset).hint(hint).clicked() {
                actions.push(self.restart());
            }
            let is_on = parts.values[START_WITH_SONG] >= 0.5;
            let hint = "Start with song: each start of the song starts the measurement again";
            let look = (vec2(98.0, BUTTON_HEIGHT), "Start with song", hint);
            let state = (START_WITH_SONG, f32::from(!is_on), is_on);
            parts.switch(ui, knobs, look, state, actions);
            ui.add_space(6.0);
            for (lufs, name, hint) in TARGETS {
                let look = (vec2(32.0, BUTTON_HEIGHT), name, hint);
                let state = (TARGET, lufs, parts.values[TARGET] == lufs);
                parts.switch(ui, knobs, look, state, actions);
            }
            ui.add_space(6.0);
            let hint = "History: the time that the picture shows";
            step_menu(ui, knobs, HISTORY, hint, actions);
            parts.large_button(ui);
        });
        ui.horizontal_top(|ui| {
            // The values keep their width: the picture takes the rest.
            let start = ui.cursor().left();
            ui.vertical(|ui| self.show_values(ui));
            let used = ui.cursor().left() - start;
            self.picture(ui, vec2((size.x - used).max(120.0), size.y), actions);
        });
        ui.horizontal_top(|ui| {
            let list = [(TARGET, "Target"), (PEAK_LIMIT, "Peak limit")];
            let hint = |label: &str| match label {
                "Target" => "Target: the integrated loudness that the song should have",
                _ => {
                    "Peak limit: a true peak over it has the color of a warning. Lossy files can \
                     clip over -1 dBTP"
                }
            };
            parts.knobs(ui, knobs, &list, hint, actions);
        });
    }

    fn show_values(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 1.0;
        let values = &self.values;
        let highest = (self.history).map_or(LoudnessPoint::SILENCE, LoudnessHistory::highest);
        let target = self.parts.values[TARGET];
        let limit = self.parts.values[PEAK_LIMIT];
        let off = if values.integrated.is_finite() {
            format!("{:+.1} LU", values.integrated - target)
        } else {
            "—".to_owned()
        };
        let seconds = self.history.map_or(0.0, LoudnessHistory::seconds) as u32;
        let lufs = |value: f32| format!("{} LUFS", lufs_text(value));
        let rows: [(&str, String, Option<&str>, &str); 9] = [
            (
                "Integrated",
                lufs(values.integrated),
                None,
                "The loudness of the whole measurement, without the silent parts",
            ),
            (
                "To target",
                off,
                (values.integrated > target + TOLERANCE)
                    .then_some("The song is louder than the target"),
                "The integrated loudness against the target",
            ),
            (
                "Short-term",
                lufs(values.short_term),
                None,
                "The loudness of the last 3 seconds",
            ),
            (
                "Momentary",
                lufs(values.momentary),
                None,
                "The loudness of the last 400 ms",
            ),
            (
                WIDEST_NAME,
                lufs(highest.short_term),
                None,
                "The highest short-term loudness",
            ),
            (
                "Max momentary",
                lufs(highest.momentary),
                None,
                "The highest momentary loudness",
            ),
            (
                "Range",
                format!("{:.1} LU", values.range),
                None,
                "The loudness range (LRA): the difference between the quiet and the loud parts",
            ),
            (
                "True peak",
                format!("{} dBTP", lufs_text(values.true_peak)),
                (values.true_peak > limit).then_some("The true peak is over the peak limit"),
                "The highest level, also between the samples",
            ),
            (
                "Time",
                format!("{}:{:02}", seconds / 60, seconds % 60),
                None,
                "The time of the measurement, without the silence of a stopped song",
            ),
        ];
        for (n, (name, text, warning, hint)) in rows.into_iter().enumerate() {
            ui.horizontal(|ui| {
                let color = match warning {
                    Some(_) => Palette::of_ui(ui).warning,
                    None => ui.visuals().text_color(),
                };
                let label = fixed_label(ui, name, WIDEST_NAME, color);
                let value = if n == 0 {
                    strong_value_text(ui, &text, CHARS)
                } else {
                    value_text(ui, &text, CHARS)
                };
                let hint = match warning {
                    Some(warning) => format!("{hint}. {warning}"),
                    None => hint.to_owned(),
                };
                label.union(value).hint(&hint);
            });
        }
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (rect, response) = lfo_picture::area(ui, size, "Loudness picture");
        response.context_menu(|ui| self.menu(ui, actions));
        parts.turn(ui, &response, TARGET, actions);
        response.hint(
            "The loudness over the time. Strong line: short-term (3 s). Area: momentary \
             (400 ms). Dashed line: the target. Dotted line: the integrated loudness.\nWheel: \
             target. Right-click for the menu.",
        );
        let inner = Rect::from_min_max(rect.min + vec2(28.0, 6.0), rect.max - vec2(6.0, 16.0));
        let axes = Axes::new(inner, RANGE.0, RANGE.1).within(rect);
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes);
        }
        let target = |y: f32| axes.value(y);
        let list = [LfoHandle {
            name: "Target handle",
            text: "T",
            index: TARGET,
            at: pos2(inner.left() + GRIP.x / 2.0, axes.y(parts.values[TARGET])),
            is_off: false,
            help: "the integrated loudness that the song should have",
            drag: Drag::Up(&target),
        }];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
    }

    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes) {
        let lines = [
            (0.0, "0"),
            (-10.0, "-10"),
            (-20.0, "-20"),
            (-30.0, "-30"),
            (-40.0, "-40"),
            (-50.0, ""),
        ];
        lfo_picture::paint_grid(ui, rect, axes, &lines);
        let span = HISTORY_SPANS[self.parts.values[HISTORY] as usize];
        let empty = (Vec::new(), 1.0);
        let (points, step) = self.history.map_or(empty, |history| history.points(span));
        // The whole measurement goes over the full width.
        let seconds = span.unwrap_or((points.len() as f32 * step).max(30.0));
        paint_times(ui, rect, axes, seconds);
        let visuals = ui.visuals();
        let painter = ui.painter_at(axes.rect);
        let accent = visuals.selection.stroke.color;
        let columns = columns_of(&points, step / seconds, axes.rect.width() as usize);
        let warning = Palette::of_ui(ui).warning;
        let limit = self.parts.values[TARGET] + TOLERANCE;
        let mut line: Vec<(Pos2, Color32)> = Vec::new();
        let mut momentary: Vec<Pos2> = Vec::new();
        for (n, column) in columns {
            let x = axes.rect.right() - n as f32 - 0.5;
            momentary.push(pos2(x, axes.y(column.momentary.max(RANGE.1))));
            let is_over = column.short_term > limit;
            let color = if is_over { warning } else { accent };
            line.push((pos2(x, axes.y(column.short_term.max(RANGE.1 - 5.0))), color));
        }
        momentary.reverse();
        graphs::fill_below(&painter, axes.rect, &momentary, accent.gamma_multiply(0.3));
        // One line for each run of one color. A run starts at the end of the one before.
        let mut from = 0;
        for to in 1..=line.len() {
            if to == line.len() || line[to].1 != line[from].1 {
                let run = line[from..(to + 1).min(line.len())]
                    .iter()
                    .map(|(at, _)| *at);
                painter.add(Shape::line(run.collect(), Stroke::new(2.0, line[from].1)));
                from = to;
            }
        }
        let across = |lufs: f32| {
            let y = axes.y(lufs);
            [pos2(axes.rect.left(), y), pos2(axes.rect.right(), y)]
        };
        let dashes = Stroke::new(1.5, visuals.text_color());
        let target = across(self.parts.values[TARGET]);
        painter.extend(Shape::dashed_line(&target, dashes, 6.0, 4.0));
        if self.values.integrated > RANGE.1 {
            let dots = Stroke::new(1.5, dim_color(visuals));
            let integrated = across(self.values.integrated);
            painter.extend(Shape::dashed_line(&integrated, dots, 1.5, 3.0));
        }
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        menu_item_with(
            ui,
            "Reset the measurement",
            KeyCommand::PanelSwitch,
            Some(self.restart()),
            actions,
        );
        ui.separator();
        for (lufs, _, name) in TARGETS {
            let action = edit(self.parts, "Target", vec![(TARGET, lufs)]);
            menu_item(ui, name, action, actions);
        }
    }

    /// Do the keys of the panel: Up and Down move the target by 1 LUFS, Page Up and Page Down the
    /// peak limit by 0.5 dB, Left and Right change the time of the history, Enter starts the
    /// measurement again. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            actions.push(self.restart());
        }
        for (index, change) in [
            (HISTORY, along),
            (TARGET, up * fine),
            (PEAK_LIMIT, page * 0.5 * fine),
        ] {
            if change != 0.0 {
                actions.push(parts.set(index, parts.values[index] + change));
            }
        }
    }
}

/// Paint the times under the picture. Now is at the right edge.
fn paint_times(ui: &Ui, rect: Rect, axes: Axes, seconds: f32) {
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    let line = visuals.widgets.noninteractive.bg_stroke.color;
    let step = [5.0, 10.0, 20.0, 60.0, 120.0, 300.0, 600.0, 1_800.0, 3_600.0]
        .into_iter()
        .find(|step| axes.rect.width() * step / seconds >= 44.0)
        .unwrap_or(7_200.0);
    for n in 1..=(seconds / step) as usize {
        let ago = n as f32 * step;
        let x = axes.x(1.0 - ago / seconds);
        painter.vline(
            x,
            axes.rect.y_range(),
            Stroke::new(1.0, line.gamma_multiply(0.5)),
        );
        let text = if ago < 60.0 {
            format!("-{ago:.0} s")
        } else {
            format!("-{:.0} min", ago / 60.0)
        };
        let font = small_mono(ui.style());
        let ink = visuals.text_color().gamma_multiply(0.8);
        let at = pos2(x, rect.bottom() - 1.0);
        let galley = painter.layout_no_wrap(text, font, ink);
        // The text at the left edge stays in the picture.
        let left = (at.x - galley.size().x / 2.0).max(rect.left() + 1.0);
        painter.galley(pos2(left, at.y - galley.size().y), galley, ink);
    }
}

/// Give the highest values for each pixel column, from the right edge (0) to the left one. A point
/// has the part `width` of the picture. The columns stop at the oldest point.
fn columns_of(
    points: &[LoudnessPoint],
    width: f32,
    count: usize,
) -> impl Iterator<Item = (usize, LoudnessPoint)> {
    let per_column = 1.0 / (width * count.max(1) as f32);
    (0..count).map_while(move |n| {
        let from = (n as f32 * per_column) as usize;
        let to = (((n + 1) as f32 * per_column) as usize).max(from + 1);
        let newest = points.len().checked_sub(from + 1)?;
        let oldest = points.len().saturating_sub(to);
        let range = points[oldest..=newest].iter().copied();
        Some((n, range.fold(LoudnessPoint::SILENCE, LoudnessPoint::max)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_has_the_highest_value_of_its_time() {
        let points: Vec<LoudnessPoint> = (0..100)
            .map(|n| LoudnessPoint {
                momentary: n as f32,
                short_term: if n == 42 { 7.0 } else { 0.0 },
            })
            .collect();
        // 100 points over the full width: 10 points in each of 10 columns.
        let columns: Vec<_> = columns_of(&points, 0.01, 10).collect();
        assert_eq!(columns.len(), 10);
        assert_eq!((columns[0].0, columns[0].1.momentary), (0, 99.0));
        assert_eq!(columns[5].1.short_term, 7.0);
        // A short measurement fills the right part only, and a wide point fills some columns.
        assert_eq!(columns_of(&points[..20], 0.01, 10).count(), 2);
        assert_eq!(columns_of(&points[..2], 0.1, 100).count(), 20);
    }
}

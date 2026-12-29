//! The picture of the bands: the spectrum, the crossovers, the thresholds and
//! the live level and gain change of each band.

use eframe::egui::{
    self, Align2, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
};
use sounder_dsp::effects::multiband::{BAND, BAND_NAMES, BANDS, HIGH_SPLIT, LOW_SPLIT};
use sounder_engine::BandLevel;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, MAX_HZ, MIN_HZ};
use sounder_ui::handle::GRIP;
use sounder_ui::wheel;
use sounder_ui::widgets::dim_color;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::history_picture::{self, BAND_GRID_DB};
use crate::gui::info::Hint;
use crate::gui::picture::{self, BAR, Spot};
use crate::gui::theme::Palette;
use crate::gui::track_controls::SOLO_COLOR;
use crate::gui::{label_font, small_mono};

/// The levels in dB at the top and at the bottom: the scale of the spectrum.
const RANGE: (f32, f32) = (0.0, -90.0);

/// The height of the row with the gain changes at the bottom in points.
const FOOT: f32 = 12.0;

/// The time in seconds whose highest levels the bars show.
const NOW_SECONDS: f32 = 0.04;

/// The space between the live bars and the end of their band in points.
const BAR_GAP: f32 = 3.0;

/// The gain in dB for one point of the wheel.
const GAIN_PER_POINT: f32 = 0.02;

/// The part of a ratio for one point of the wheel.
const RATIO_PER_POINT: f32 = 0.004;

/// The two directions of the compression of a band.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Down,
    Up,
}

/// The names of the handles for the accessibility tools.
const NAMES: [[&str; 2]; BANDS] = [
    ["Low threshold handle", "Low up threshold handle"],
    ["Mid threshold handle", "Mid up threshold handle"],
    ["High threshold handle", "High up threshold handle"],
];

impl Panel<'_> {
    /// Show the bands with their lines, handles and live levels.
    pub(super) fn bands_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let rate = self.parts.controller.sample_rate().unwrap_or(48_000) as f32;
        let spectrum = self.parts.controller.spectrum(self.parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &BAND_GRID_DB,
            foot: FOOT,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE)
        };
        // The picture has no curve over all bands: the line is under it.
        let (response, axes) = plot.show(ui, |_| 2.0 * RANGE.1);
        response.widget_info(|| {
            let text = "Bands picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        if ui.is_rect_visible(axes.rect) {
            history_picture::ask(ui.ctx(), self.parts.id);
            self.paint_bands(ui, &axes);
        }
        self.pointer(ui, &response, &axes, actions);
        response.hint(
            "The three bands over the spectrum after the device. Shaded: where a band gets quieter \
             (over T) and louder (from U to Up floor). Bars at the right of a band: its level, and the \
             way from it to the level after the gain change. Number: the gain change in dB.\nClick: \
             select a band. Wheel: its gain. Right-click for the menu.",
        );
        for (n, index) in [LOW_SPLIT, HIGH_SPLIT].into_iter().enumerate() {
            self.split_line(ui, &axes, n, index, actions);
        }
        // The handles of the selected band are the last ones: they are on top.
        let selected = self.selected(ui.ctx());
        let others = (0..BANDS).filter(|band| *band != selected);
        for band in others.chain([selected]) {
            for side in [Side::Up, Side::Down] {
                self.threshold_handle(ui, &axes, band, side, actions);
            }
        }
    }

    /// Give the lowest and the highest frequency of a band in Hz.
    fn band_range(&self, band: usize) -> (f32, f32) {
        let ends = [
            MIN_HZ,
            self.parts.values[LOW_SPLIT],
            self.parts.values[HIGH_SPLIT],
            MAX_HZ,
        ];
        (ends[band], ends[band + 1])
    }

    /// Give the area of a band on the picture.
    fn band_area(&self, axes: &FrequencyAxes, band: usize) -> Rect {
        let (low, high) = self.band_range(band);
        Rect::from_x_y_ranges(axes.x(low)..=axes.x(high), axes.rect.y_range())
    }

    /// Select a band with a click, and change its gain with the wheel.
    fn pointer(
        &self,
        ui: &Ui,
        response: &Response,
        axes: &FrequencyAxes,
        actions: &mut Vec<Action>,
    ) {
        let band_at = |at: Pos2| {
            let hz = axes.hz(at.x);
            (0..BANDS - 1)
                .filter(|band| self.band_range(*band).1 <= hz)
                .count()
        };
        if let Some(at) = response.interact_pointer_pos()
            && (response.clicked() || response.secondary_clicked())
        {
            self.select(ui.ctx(), band_at(at));
        }
        let points = wheel::turn_points(ui, response, self.part_id("wheel", 0));
        if points != 0.0
            && let Some(at) = response.hover_pos()
        {
            let band = band_at(at);
            self.select(ui.ctx(), band);
            let gain = BAND[band].gain;
            let value = self.parts.values[gain] + points * GAIN_PER_POINT;
            actions.extend(self.parts.roll_to(ui, gain, value));
        }
        let selected = self.selected(ui.ctx());
        response.context_menu(|ui| self.menu(ui, selected, actions));
    }

    /// Show the line between two bands and move it with a drag.
    fn split_line(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        n: usize,
        index: usize,
        actions: &mut Vec<Action>,
    ) {
        let (info, hz) = (&self.parts.infos[index], self.parts.values[index]);
        let line = picture::split_line(
            ui,
            axes,
            self.part_id("split", n),
            hz,
            || format!("{} line", info.name),
            || info.to_normalized(hz),
        );
        if line.response.double_clicked() {
            actions.extend(self.reset("Reset split", &[index]));
        }
        actions.extend(line.hz.and_then(|hz| self.parts.drag_to(ui, index, hz)));
        (self.parts).learn_menu(&line.response, &[index], actions, |ui, actions| {
            self.menu(ui, n, actions);
        });
        let text = format!("{} {}", info.name, info.format(hz));
        if line.hot {
            picture::tag(ui, axes.rect, line.grip, text.clone());
        }
        line.response.hint_with(|| {
            let default = info.format(info.default);
            format!(
                "{text}: the line between two bands\nDrag to change. Shift: fine steps. \
                 Double-click: {default}."
            )
        });
    }

    /// Show the handle of a threshold and take its drag, its double-click and the wheel.
    fn threshold_handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        band: usize,
        side: Side,
        actions: &mut Vec<Action>,
    ) {
        let place = &BAND[band];
        let (text, index, ratio, db, shift) = match side {
            Side::Down => {
                let db = self.parts.values[place.threshold];
                ("T", place.threshold, place.ratio, db, -0.5)
            }
            Side::Up => {
                let db = self.lifts[band].threshold;
                ("U", place.up_threshold, place.up_ratio, db, 0.5)
            }
        };
        let area = self.band_area(axes, band);
        // Next to each other: so both stay visible at the same level.
        let apart = (GRIP.x + 2.0).min((area.width() - GRIP.x).max(0.0));
        let at = pos2(area.center().x + shift * apart, axes.y(db));
        let spot = Spot {
            name: NAMES[band][side as usize],
            text,
            at,
            index,
            is_off: self.parts.values[ratio] <= 1.0,
            cursor: CursorIcon::ResizeVertical,
        };
        let id = self.part_id(text, band);
        let shown = picture::handle(ui, axes.rect, id, &spot, at, || {
            self.parts.infos[index].to_normalized(db)
        });
        let response = &shown.response;
        if response.clicked() || response.secondary_clicked() || response.drag_started() {
            self.select(ui.ctx(), band);
        }
        let points = wheel::turn_points(ui, response, self.part_id("wheel", 0));
        if response.double_clicked() {
            actions.extend(self.reset("Reset threshold", &[index]));
        } else if points != 0.0 {
            let turned = self.parts.values[ratio] * (points * RATIO_PER_POINT).exp();
            actions.extend(self.parts.roll_to(ui, ratio, turned));
        } else if let Some(place) = shown.place {
            let db = axes.db(place.y);
            let db = self.parts.settle(ui, index, db);
            let db = match side {
                Side::Down => db,
                // The engine never uses a higher one.
                Side::Up => db.min(self.parts.values[BAND[band].threshold]),
            };
            actions.push(self.parts.set(index, db));
        }
        (self.parts).learn_menu(response, &[index, ratio], actions, |ui, actions| {
            self.menu(ui, band, actions);
        });
        let info = &self.parts.infos[index];
        let value = format!(
            "{} {} · ratio {}",
            info.name,
            info.format(db),
            self.parts.text(ratio)
        );
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, value.clone());
        }
        shown.response.hint_with(|| {
            let help = match side {
                Side::Down => "louder sound of the band gets quieter",
                Side::Up if spot.is_off => "off. Turn the wheel up to make quieter sound louder",
                Side::Up => "quieter sound of the band gets louder",
            };
            let default = info.format(info.default);
            format!(
                "{value}: {help}\nDrag: threshold. Wheel: ratio. Shift: fine steps. \
                 Double-click: {default}."
            )
        });
    }

    /// Paint the names, the areas, the thresholds and the live levels of the bands.
    fn paint_bands(&self, ui: &Ui, axes: &FrequencyAxes) {
        let selected = self.selected(ui.ctx());
        let now = (self.parts.controller.level_history(self.parts.id))
            .map(|h| h.recent(NOW_SECONDS).bands);
        let solo = (0..BANDS).find(|band| self.is_solo(*band));
        for band in 0..BANDS {
            let area = self.band_area(axes, band);
            let painter = ui.painter_at(area.intersect(axes.rect));
            if solo == Some(band) {
                painter.rect_filled(area, 0.0, SOLO_COLOR.gamma_multiply(0.25));
            }
            self.paint_zones(ui, &painter, axes, area, band);
            if let Some(now) = now {
                paint_level(ui, &painter, axes, area, now[band]);
            }
            let visuals = ui.visuals();
            let color = if band == selected {
                visuals.selection.stroke.color
            } else {
                dim_color(visuals)
            };
            let at = pos2(area.center().x, area.top() + 2.0);
            let font = label_font(ui.style());
            painter.text(at, Align2::CENTER_TOP, BAND_NAMES[band], font, color);
            if solo.is_some_and(|solo| solo != band) {
                // This band is silent now.
                painter.rect_filled(area, 0.0, visuals.extreme_bg_color.gamma_multiply(0.6));
            }
        }
    }

    /// Paint the areas in which a band gets quieter and louder, and the lines at its thresholds.
    fn paint_zones(
        &self,
        ui: &Ui,
        painter: &Painter,
        axes: &FrequencyAxes,
        area: Rect,
        band: usize,
    ) {
        let palette = Palette::of_ui(ui);
        let (place, lift) = (&BAND[band], &self.lifts[band]);
        let threshold = self.parts.values[place.threshold];
        let dim = dim_color(ui.visuals());
        let zone = |from: f32, to: f32, color: egui::Color32| {
            if from > to {
                let area = Rect::from_x_y_ranges(area.x_range(), axes.y(from)..=axes.y(to));
                painter.rect_filled(area, 0.0, color.gamma_multiply(0.13));
            }
        };
        let is_down = self.parts.values[place.ratio] > 1.0;
        if is_down {
            zone(RANGE.0, threshold, palette.warning);
        }
        let color = if is_down { palette.warning } else { dim };
        let y = axes.y(threshold);
        painter.hline(area.x_range(), y, Stroke::new(1.5, color));
        let is_up = self.has_lift(band);
        if is_up {
            zone(lift.threshold, lift.floor, palette.ok);
        }
        let color = if is_up { palette.ok } else { dim };
        let y = axes.y(lift.threshold);
        let ends = [pos2(area.left(), y), pos2(area.right(), y)];
        painter.extend(Shape::dashed_line(&ends, Stroke::new(1.5, color), 4.0, 3.0));
    }
}

/// Paint the live bars of a band and its gain change as a number.
fn paint_level(ui: &Ui, painter: &Painter, axes: &FrequencyAxes, area: Rect, now: BandLevel) {
    if now.level <= RANGE.1 {
        return;
    }
    let palette = Palette::of_ui(ui);
    let accent = ui.visuals().selection.stroke.color;
    let bar = |x: f32, from: f32, to: f32, color: egui::Color32| {
        let ends = from.min(to)..=from.max(to);
        painter.rect_filled(Rect::from_x_y_ranges(x..=x + BAR, ends), 0.0, color);
    };
    let level = axes.y(now.level);
    let right = area.right() - BAR_GAP - BAR;
    bar(right - BAR - 1.0, level, area.bottom(), accent);
    let color = if now.change < 0.0 {
        palette.warning
    } else {
        palette.ok
    };
    bar(right, level, axes.y(now.level + now.change), color);
    // The sum makes `0` from `-0`.
    let change = (now.change * 10.0).round() / 10.0 + 0.0;
    let font = small_mono(ui.style());
    let color = ui.visuals().text_color();
    let text = painter.layout_no_wrap(format!("{change:+.1}"), font, color);
    // A narrow band has no room for the number.
    let room = area.width() - 2.0 * (BAR + BAR_GAP) - 4.0;
    if text.size().x <= room {
        let left = area.left() + 2.0 + (room - text.size().x) / 2.0;
        let at = pos2(left, area.bottom() - text.size().y);
        painter.galley(at, text, color);
    }
}

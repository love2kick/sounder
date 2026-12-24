//! Widgets for the mixer: faders, pan sliders, meters.

use egui::style::HandleShape;
use egui::{Align2, Color32, FontId, Rect, Response, Sense, Slider, Ui, Vec2, pos2, vec2};
use sounder_core::level::gain_to_db;

use crate::cell;
use crate::format::pan_text;
use crate::level::{
    FADER_MAX_DB, FADER_MIN_DB, METER_MIN_DB, MeterBallistics, fader_to_gain, gain_to_fader,
    meter_fraction,
};

/// Give the color of quiet lines and marks: the text color with the weak opacity of the
/// theme. It is too dark for a text to read: hints use `Visuals::weak_text_color`.
pub fn dim_color(visuals: &egui::Visuals) -> Color32 {
    visuals.text_color().gamma_multiply(visuals.weak_text_alpha)
}

/// The meter color below -18 dB.
const GREEN: Color32 = Color32::from_rgb(70, 190, 90);
/// The meter color from -18 dB to -6 dB.
const YELLOW: Color32 = Color32::from_rgb(220, 200, 60);
/// The meter color above -6 dB.
const RED: Color32 = Color32::from_rgb(230, 70, 60);
/// The color of the limiter gain reduction.
const ORANGE: Color32 = Color32::from_rgb(240, 150, 40);
/// The background of a meter in the dark themes.
const METER_BACKGROUND: Color32 = Color32::from_rgb(45, 45, 50);
/// The background of a meter in the light theme: no dark cells on a light panel.
const METER_BACKGROUND_LIGHT: Color32 = Color32::from_rgb(200, 200, 206);

/// Give the background of a meter in the theme of `ui`.
fn meter_background(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        METER_BACKGROUND
    } else {
        METER_BACKGROUND_LIGHT
    }
}

/// The largest gain reduction that the reduction meter shows, in dB.
const MAX_REDUCTION_DB: f32 = 24.0;

/// The characters of the value box of a level slider: `-59.9`, `-inf`
/// and `12.0`.
pub const LEVEL_CHARS: usize = 5;

/// The characters of the value box of a pan slider: `L100`.
const PAN_CHARS: usize = 4;

/// The numbers of the meter scale in dB.
const METER_TICKS: [i8; 5] = [0, -6, -12, -24, -48];

/// The width of one bar of a small meter in points.
const BAR_WIDTH: f32 = 7.0;

/// The space between the two bars of a stereo meter in points.
const BAR_GAP: f32 = 3.0;

/// The height of the handle of a volume fader in points.
const FADER_HANDLE: f32 = 14.0;

/// The width of a slider of egui divided by the width of its handle.
const HANDLE_PART: f32 = 1.25;

/// The length of the 0 dB marks at the two sides of a fader in points.
const FADER_MARK: f32 = 4.0;

/// Add the clicks to the response of a slider: a slider of egui takes only
/// drags, so its double-click and its right-click do nothing. `rail` is the
/// area without the value box: the value box keeps its own clicks.
fn with_clicks(ui: &Ui, response: &Response, rail: Rect) -> Response {
    let clicks = ui.interact(rail, response.id.with("clicks"), Sense::click());
    response.union(clicks)
}

/// Show a vertical volume fader in dB. Give the response: `changed()` tells if `gain` changed.
///
/// `gain` is a linear gain. A double click sets 0 dB. The caller gives the hint.
/// Two short marks at the sides of the rail show the place of the handle at 0 dB.
/// The full `size` takes the pointer: the handle is as wide as the fader allows.
pub fn volume_fader(ui: &mut Ui, gain: &mut f32, size: Vec2) -> Response {
    let mut db = gain_to_fader(*gain);
    let handle = vec2(size.x / HANDLE_PART, FADER_HANDLE);
    let shape = HandleShape::Rect {
        aspect_ratio: handle.y / handle.x,
    };
    let mut response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = size.y;
            ui.spacing_mut().interact_size.y = size.x;
            ui.spacing_mut().slider_rail_height = (size.x / 4.0).max(8.0);
            ui.visuals_mut().handle_shape = shape;
            ui.add(
                Slider::new(&mut db, FADER_MIN_DB..=FADER_MAX_DB)
                    .vertical()
                    .show_value(false)
                    .trailing_fill(true),
            )
        })
        .inner;
    let rect = response.rect;
    let zero = fader_y(rect, 0.0);
    let stroke = egui::Stroke::new(1.0, ui.visuals().text_color());
    for x in [rect.left(), rect.right() - FADER_MARK] {
        ui.painter().hline(x..=x + FADER_MARK, zero, stroke);
    }
    // The line on the handle is at the exact level.
    let line = Rect::from_center_size(
        pos2(rect.center().x, fader_y(rect, db)),
        vec2(handle.x - 8.0, 2.0),
    );
    let color = ui.visuals().strong_text_color();
    ui.painter().rect_filled(line, 1.0, color);
    response = with_clicks(ui, &response, rect);
    if response.double_clicked() {
        db = 0.0;
        response.mark_changed();
    }
    if response.changed() {
        *gain = fader_to_gain(db);
    }
    response
}

/// Give the y position of the handle of a vertical fader in `rect` at `db`: the
/// handle stays inside the slider, as egui places it.
fn fader_y(rect: Rect, db: f32) -> f32 {
    let range = rect.y_range().shrink(FADER_HANDLE / 2.0);
    egui::remap(db, FADER_MIN_DB..=FADER_MAX_DB, range.max..=range.min)
}

/// Give the width of [`stereo_meter`] in points with bars of `bar` points.
pub fn stereo_meter_width(bar: f32) -> f32 {
    bar * 2.0 + BAR_GAP
}

/// The lines between the parts of a [`parts_row`].
#[derive(Debug, Default)]
pub struct PartLines {
    /// The place of each line from the left of the window in points.
    places: Vec<f32>,
}

impl PartLines {
    /// End a part: the next part comes after a line.
    pub fn next(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(6.0, 0.0), Sense::hover());
        self.places.push(rect.center().x);
    }
}

/// Show parts from the left with a line between two parts.
///
/// The lines are as high as the highest part. A separator of egui takes all the
/// height of the area, so a box with one is as high as its panel.
pub fn parts_row<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui, &mut PartLines) -> R) -> R {
    let mut lines = PartLines::default();
    let row = ui.horizontal_top(|ui| contents(ui, &mut lines));
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    for x in lines.places {
        ui.painter().vline(x, row.response.rect.y_range(), stroke);
    }
    row.inner
}

/// Show a horizontal volume slider in dB. Give the response.
///
/// `gain` is a linear gain. The lowest position is silence. A double click sets 0 dB.
pub fn level_slider(ui: &mut Ui, gain: &mut f32, width: f32) -> Response {
    let mut db = gain_to_fader(*gain);
    let mut response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            let slider = Slider::new(&mut db, FADER_MIN_DB..=FADER_MAX_DB)
                .trailing_fill(true)
                .custom_formatter(|value, _| {
                    if value <= f64::from(FADER_MIN_DB) {
                        "-inf".to_owned()
                    } else {
                        format!("{value:.1}")
                    }
                });
            cell::slider_box(ui, slider, LEVEL_CHARS)
        })
        .inner;
    response = with_clicks(ui, &response, rail(response.rect, width));
    if response.double_clicked() {
        db = 0.0;
        response.mark_changed();
    }
    if response.changed() {
        *gain = fader_to_gain(db);
    }
    response
}

/// Give the part of a horizontal slider in `rect` without its value box.
fn rail(rect: Rect, width: f32) -> Rect {
    rect.with_max_x(rect.left() + width)
}

/// Show a horizontal pan slider (-1 to 1). Give the response. A double click sets the center.
pub fn pan_slider(ui: &mut Ui, pan: &mut f32, width: f32) -> Response {
    let mut response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            let slider = Slider::new(pan, -1.0..=1.0)
                .custom_formatter(|value, _| pan_text(value as f32))
                .custom_parser(parse_pan);
            cell::slider_box(ui, slider, PAN_CHARS)
        })
        .inner;
    response = with_clicks(ui, &response, rail(response.rect, width));
    if response.double_clicked() {
        *pan = 0.0;
        response.mark_changed();
    }
    response
}

/// Read a pan value that a user typed: `C`, `L50`, `R25` or a number from -1 to 1.
pub fn parse_pan(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_uppercase();
    if text == "C" {
        return Some(0.0);
    }
    let percent = |rest: &str| {
        rest.trim()
            .parse::<f64>()
            .ok()
            .map(|p| p.clamp(0.0, 100.0) / 100.0)
    };
    if let Some(rest) = text.strip_prefix('L') {
        return percent(rest).map(|p| -p);
    }
    if let Some(rest) = text.strip_prefix('R') {
        return percent(rest);
    }
    text.parse::<f64>().ok().map(|v| v.clamp(-1.0, 1.0))
}

/// The values for one side of a stereo meter.
#[derive(Debug, Clone, Copy, Default)]
pub struct MeterSide {
    /// The peak display with ballistics.
    pub peak: MeterBallistics,
    /// The RMS display with ballistics.
    pub rms: MeterBallistics,
}

/// Add a narrow level meter to `mesh`: the peak level of the louder side as
/// one bar in `rect`, on the scale of [`stereo_meter`]. One mesh for all
/// meters of a view costs less to draw than one widget for each meter.
pub fn level_bar(ui: &Ui, mesh: &mut egui::Mesh, rect: Rect, sides: &[MeterSide; 2]) {
    let level = sides[0].peak.level_db.max(sides[1].peak.level_db);
    mesh.add_colored_rect(rect, meter_background(ui));
    if level > METER_MIN_DB {
        let top = level_y(rect, level);
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(rect.left(), top), rect.right_bottom()),
            zone_color(level),
        );
    }
}

/// Show a stereo meter: one bar for each side.
///
/// The bar is the RMS level. The thin bright line is the peak level. The
/// short line is the peak hold. The scale is -48 dB to +6 dB, with a mark at 0 dB.
pub fn stereo_meter(ui: &mut Ui, sides: &[MeterSide; 2], bar: f32, height: f32) -> Response {
    let size = vec2(stereo_meter_width(bar), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    // One mesh of plain rectangles: the meters change in each frame while
    // the transport plays, and a mesh costs less to draw than rounded shapes.
    let mut mesh = egui::Mesh::default();
    let background = meter_background(ui);
    let hold = ui.visuals().strong_text_color();
    // A horizontal line of `width` points at `y`, on the pixels that egui
    // gives to a line shape of the same width.
    let line = |mesh: &mut egui::Mesh, left: f32, right: f32, y: f32, width: f32, color| {
        let center = if width == 1.0 {
            (y - 0.5).round() + 0.5
        } else {
            y.round()
        };
        let half = width / 2.0;
        mesh.add_colored_rect(
            Rect::from_x_y_ranges(left..=right, center - half..=center + half),
            color,
        );
    };
    for (index, side) in sides.iter().enumerate() {
        let left = rect.left() + index as f32 * (bar + BAR_GAP);
        let bar = Rect::from_min_size(pos2(left, rect.top()), vec2(bar, height));
        mesh.add_colored_rect(bar, background);
        let rms_top = level_y(bar, side.rms.level_db);
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(bar.left(), rms_top), bar.right_bottom()),
            zone_color(side.rms.level_db),
        );
        if side.peak.level_db > METER_MIN_DB {
            let y = level_y(bar, side.peak.level_db);
            line(
                &mut mesh,
                bar.left(),
                bar.right(),
                y,
                2.0,
                zone_color(side.peak.level_db),
            );
        }
        if side.peak.hold_db > METER_MIN_DB {
            let y = level_y(bar, side.peak.hold_db);
            line(&mut mesh, bar.left(), bar.right(), y, 1.0, hold);
        }
    }
    let zero = level_y(rect, 0.0);
    line(
        &mut mesh,
        rect.left(),
        rect.right(),
        zero,
        1.0,
        Color32::from_gray(140),
    );
    ui.painter()
        .with_clip_rect(rect)
        .add(egui::Shape::mesh(mesh));
    let hold = sides[0].peak.hold_db.max(sides[1].peak.hold_db);
    response.on_hover_text(format!(
        "Peak hold: {}",
        if hold <= METER_MIN_DB {
            "-inf dB".to_owned()
        } else {
            format!("{hold:.1} dB")
        }
    ))
}

/// Paint the marks of the meter scale (0, -6, -12, -24 and -48 dB) at the right
/// of a meter in `rect`: a short line and its number in `font`.
pub fn meter_scale(ui: &Ui, rect: Rect, font: &FontId) {
    let color = ui.visuals().text_color();
    let half = font.size / 2.0;
    for db in METER_TICKS {
        let y = level_y(rect, f32::from(db));
        let stroke = egui::Stroke::new(1.0, color.gamma_multiply(0.6));
        let line = rect.right() + 1.0..=rect.right() + 4.0;
        ui.painter().hline(line, y, stroke);
        // The lowest number stays in the height of the meter.
        let center = y.clamp(rect.top() + half, rect.bottom() - half);
        let place = pos2(rect.right() + 6.0, center);
        let (align, text) = (Align2::LEFT_CENTER, db.to_string());
        ui.painter().text(place, align, text, font.clone(), color);
    }
}

/// Show the gain reduction of a limiter as a bar from the top down (0 to -24 dB).
pub fn reduction_meter(ui: &mut Ui, limiter_gain: f32, height: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(BAR_WIDTH, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 1.0, meter_background(ui));
    let reduction = (-gain_to_db(limiter_gain.clamp(0.0, 1.0))).clamp(0.0, MAX_REDUCTION_DB);
    let bottom = rect.top() + rect.height() * reduction / MAX_REDUCTION_DB;
    painter.rect_filled(
        Rect::from_min_max(rect.left_top(), pos2(rect.right(), bottom)),
        1.0,
        ORANGE,
    );
    response.on_hover_text("Limiter gain reduction")
}

/// Show the output peak of a device as a small horizontal bar. `peak` is a linear gain.
pub fn device_meter(ui: &mut Ui, peak: f32, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 1.0, meter_background(ui));
    let db = gain_to_db(peak);
    let right = rect.left() + rect.width() * meter_fraction(db);
    painter.rect_filled(
        Rect::from_min_max(rect.left_top(), pos2(right, rect.bottom())),
        1.0,
        zone_color(db),
    );
    response
}

/// Show a gain reduction in dB (0 or less) as a bar from the right side to the left (0 to -24 dB).
pub fn gain_reduction_bar(ui: &mut Ui, reduction_db: f32, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 1.0, meter_background(ui));
    let reduction = (-reduction_db).clamp(0.0, MAX_REDUCTION_DB);
    let left = rect.right() - rect.width() * reduction / MAX_REDUCTION_DB;
    painter.rect_filled(
        Rect::from_min_max(pos2(left, rect.top()), rect.right_bottom()),
        1.0,
        ORANGE,
    );
    response
}

/// Show a small round mark that lights up while `on` (for example MIDI activity).
pub fn activity_dot(ui: &mut Ui, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    let color = if on { GREEN } else { meter_background(ui) };
    ui.painter().circle_filled(rect.center(), 3.5, color);
    response
}

/// Show a small text label in a fixed width, centered.
pub fn small_label(ui: &mut Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.0),
        ui.visuals().text_color(),
    );
}

/// Give the y position of a level in a meter rect.
fn level_y(rect: Rect, db: f32) -> f32 {
    rect.bottom() - rect.height() * meter_fraction(db)
}

/// Give the meter color for a level.
fn zone_color(db: f32) -> Color32 {
    if db >= -6.0 {
        RED
    } else if db >= -18.0 {
        YELLOW
    } else {
        GREEN
    }
}

/// The size of a meter for a height, for layout.
pub fn meter_size(height: f32) -> Vec2 {
    vec2(BAR_WIDTH * 2.0 + BAR_GAP, height)
}

#[cfg(test)]
mod tests {
    use egui::Pos2;

    use super::*;
    use crate::level::METER_MAX_DB;

    #[test]
    fn parse_pan_values() {
        assert_eq!(parse_pan("C"), Some(0.0));
        assert_eq!(parse_pan("l50"), Some(-0.5));
        assert_eq!(parse_pan("R 25"), Some(0.25));
        assert_eq!(parse_pan("R200"), Some(1.0));
        assert_eq!(parse_pan("-0.3"), Some(-0.3));
        assert_eq!(parse_pan("x"), None);
    }

    #[test]
    fn meter_y_positions() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(10.0, 54.0));
        assert_eq!(level_y(rect, METER_MAX_DB), 0.0);
        assert_eq!(level_y(rect, METER_MIN_DB), 54.0);
        assert_eq!(level_y(rect, 0.0), 6.0);
    }

    #[test]
    fn zone_colors() {
        assert_eq!(zone_color(-30.0), GREEN);
        assert_eq!(zone_color(-10.0), YELLOW);
        assert_eq!(zone_color(0.0), RED);
    }
}

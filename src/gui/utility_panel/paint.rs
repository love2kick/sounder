//! The painted parts of the utility panel: the points of the sound, the correlation bar and the
//! bands.

use eframe::egui::{Align2, Color32, Mesh, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::{SoundParts, StereoParts, stereo_band_range};
use sounder_ui::graphs::FrequencyAxes;

use crate::controller::level_history::LevelHistory;
use crate::gui::label_mono;
use crate::gui::theme::Palette;

/// The time in which a point of the sound goes away in seconds.
const POINT_SECONDS: f32 = 0.4;

/// The size of a point of the sound in points.
const POINT: f32 = 1.5;

/// The height of the row with the correlation bar in points, at the interface size 100 %.
const BAR_ROW: f32 = 18.0;

/// The areas of the stereo picture.
pub struct Areas {
    /// The whole picture.
    pub rect: Rect,
    /// The area of the points.
    pub field: Rect,
    /// The row of the correlation.
    bar: Rect,
}

impl Areas {
    pub fn new(rect: Rect) -> Self {
        let split = rect.bottom() - BAR_ROW;
        Self {
            rect,
            field: Rect::from_min_max(rect.min, pos2(rect.right(), split)),
            bar: Rect::from_min_max(pos2(rect.left(), split), rect.max),
        }
    }

    /// The place of silence.
    pub fn center(&self) -> Pos2 {
        self.field.center()
    }

    /// The distance of a full-scale sound from the center in points.
    fn radius(&self) -> f32 {
        self.field.size().min_elem() / 2.0 - 2.0
    }
}

/// Give the place of a frame from the center: -1 to 1 on both axes for a full-scale mono or side
/// sound. The root gives quiet sounds more room and keeps the direction.
fn place(left: f32, right: f32) -> Vec2 {
    let at = vec2((right - left) / 2.0, -(left + right) / 2.0);
    let length = at.length();
    if length < 1e-5 {
        return Vec2::ZERO;
    }
    let (sin, cos) = (at.x / length, at.y / length);
    vec2(sin, cos) * length.sqrt().min(1.0)
}

/// Paint the points of the last time and the correlation of `sound`.
pub fn stereo(ui: &Ui, areas: &Areas, sound: Option<&StereoParts>, history: Option<&LevelHistory>) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(areas.rect);
    painter.rect_filled(areas.rect, 3.0, visuals.extreme_bg_color);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let faint = Stroke::new(1.0, line.color.gamma_multiply(0.6));
    let (center, radius) = (areas.center(), areas.radius());
    // The axes: mono up, the difference to the sides, and the two sides alone.
    painter.vline(center.x, center.y - radius..=center.y + radius, line);
    painter.hline(center.x - radius..=center.x + radius, center.y, line);
    for side in [-1.0, 1.0] {
        let end = vec2(side, -1.0) * radius * 0.7;
        painter.line_segment([center - end, center + end], faint);
        let name = if side < 0.0 { "L" } else { "R" };
        let ink = visuals.text_color().gamma_multiply(0.8);
        let font = label_mono(ui.style());
        painter.text(center + end, Align2::CENTER_CENTER, name, font, ink);
    }
    if let (Some(history), Some(_)) = (history, sound) {
        let color = visuals.selection.stroke.color;
        let mut mesh = Mesh::default();
        let mut ago = 0.0;
        for point in history.newest_first() {
            if ago >= POINT_SECONDS {
                break;
            }
            if let SoundParts::Stereo(parts) = &point.parts {
                let color = color.gamma_multiply(1.0 - ago / POINT_SECONDS);
                for [left, right] in parts.points.iter() {
                    let at = center + place(left, right) * radius;
                    mesh.add_colored_rect(Rect::from_center_size(at, Vec2::splat(POINT)), color);
                }
            }
            ago += point.seconds;
        }
        painter.add(Shape::mesh(mesh));
    }
    correlation(ui, areas.bar, sound);
}

/// Paint the correlation as a bar from the middle, and as a number.
fn correlation(ui: &Ui, row: Rect, sound: Option<&StereoParts>) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(row);
    let value = sound.and_then(|sound| sound.total.correlation());
    let font = label_mono(ui.style());
    let text = value.map_or_else(|| "—".to_owned(), |value| format!("{value:+.2}"));
    let at = pos2(row.right() - 4.0, row.center().y);
    let widest = painter.layout_no_wrap("+0.00".to_owned(), font.clone(), Color32::WHITE);
    let room = widest.size().x + 10.0;
    painter.text(at, Align2::RIGHT_CENTER, text, font, visuals.text_color());
    let bar = Rect::from_min_max(row.min + vec2(4.0, 6.0), row.max - vec2(room, 6.0));
    painter.rect_filled(bar, 1.0, visuals.widgets.noninteractive.bg_stroke.color);
    let zero = bar.center().x;
    if let Some(value) = value {
        let x = zero + bar.width() / 2.0 * value;
        let level = Rect::from_x_y_ranges(zero.min(x)..=zero.max(x), bar.y_range());
        painter.rect_filled(level, 0.0, color_of(ui, value));
    }
    painter.vline(
        zero,
        row.shrink(3.0).y_range(),
        Stroke::new(1.0, visuals.text_color()),
    );
}

/// A sound that gets quiet in mono has the color of a warning.
fn color_of(ui: &Ui, correlation: f32) -> Color32 {
    if correlation < 0.0 {
        Palette::of_ui(ui).warning
    } else {
        ui.visuals().selection.stroke.color
    }
}

/// Paint the correlation of each band from the zero line. The sound under `mono_to` Hz is mono.
pub fn bands(ui: &Ui, axes: &FrequencyAxes, sound: Option<&StereoParts>, mono_to: Option<f32>) {
    let painter = ui.painter_at(axes.rect);
    if let Some(hz) = mono_to {
        let area = Rect::from_min_max(axes.rect.min, pos2(axes.x(hz), axes.rect.bottom()));
        let color = ui.visuals().selection.bg_fill.gamma_multiply(0.25);
        painter.rect_filled(area, 3.0, color);
        let line = Stroke::new(1.0, ui.visuals().selection.stroke.color);
        painter.vline(area.right(), axes.rect.y_range(), line);
    }
    for (band, powers) in sound
        .iter()
        .flat_map(|sound| sound.bands.iter().enumerate())
    {
        let Some(value) = powers.correlation() else {
            continue;
        };
        let (low, high) = stereo_band_range(band);
        let (zero, y) = (axes.y(0.0), axes.y(value));
        let bar = Rect::from_min_max(
            pos2(axes.x(low) + 1.0, zero.min(y) - 1.0),
            pos2(axes.x(high) - 1.0, zero.max(y) + 1.0),
        );
        let color = color_of(ui, value);
        painter.rect_filled(bar, 1.0, color.gamma_multiply(0.55));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mono_sound_goes_up_and_a_side_goes_to_its_corner() {
        assert_eq!(place(0.0, 0.0), Vec2::ZERO);
        let mono = place(1.0, 1.0);
        assert!(mono.x.abs() < 1e-6 && (mono.y + 1.0).abs() < 1e-6);
        let left = place(0.5, 0.0);
        assert!(left.x < 0.0 && (left.x - left.y).abs() < 1e-6);
        let opposite = place(-0.3, 0.3);
        assert!(opposite.x > 0.0 && opposite.y.abs() < 1e-6);
        // A sound over full scale stays at the edge.
        assert!((place(4.0, 4.0).length() - 1.0).abs() < 1e-6);
    }
}

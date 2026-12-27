//! The picture of the levels of the last seconds.
//!
//! The texture has the lines of the analyzer in a ring: a frame writes only the new ones. The
//! picture is made of two parts of the texture, so nothing moves in it. It gets all its lines
//! again only when the range, the tilt or the theme changes.

use eframe::egui::{Align2, Color32, ColorImage, Id, Pos2, Rect, Rgba, Stroke, TextureHandle};
use eframe::egui::{TextureOptions, Ui, pos2};
use sounder_dsp::SmallLevel;
use sounder_engine::DeviceId;
use sounder_ui::analyzer::{Analyzer, LINE_PLACES, LINES};
use sounder_ui::graphs::{MAX_HZ, MIN_HZ};

use super::tilt_db;
use crate::gui::small_mono;
use crate::gui::theme::Palette;
use crate::settings::Theme;

/// The number of the colors of the picture.
const COLORS: usize = 256;

/// The space between two times at the left edge in points.
const TIME_SPACE: f32 = 28.0;

/// What the colors of the texture depend on.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    /// The spectrogram.
    id: u64,
    range: f32,
    tilt: f32,
    theme: Theme,
}

/// The texture of a device in the egui memory.
#[derive(Clone)]
struct Texture {
    key: Key,
    handle: TextureHandle,
    /// The number of the lines that the texture has.
    count: u64,
}

/// The colors of the levels.
struct Colors {
    table: Vec<Color32>,
    range: f32,
    /// The change of the level by the tilt at each place in dB.
    tilt: Vec<f32>,
}

/// Give the frequency of a place of a line in Hz.
fn hz_of(place: usize) -> f32 {
    MIN_HZ * (MAX_HZ / MIN_HZ).powf((place as f32 + 0.5) / LINE_PLACES as f32)
}

impl Colors {
    fn new(heat: [Color32; 5], range: f32, tilt: f32) -> Self {
        let color = |n: usize| {
            let place = n as f32 / (COLORS - 1) as f32 * (heat.len() - 1) as f32;
            let low = (place as usize).min(heat.len() - 2);
            let part = place - low as f32;
            let [a, b] = [heat[low], heat[low + 1]].map(Rgba::from);
            Color32::from(a * (1.0 - part) + b * part)
        };
        Self {
            table: (0..COLORS).map(color).collect(),
            range,
            tilt: (0..LINE_PLACES).map(|n| tilt_db(tilt, hz_of(n))).collect(),
        }
    }

    /// Add the colors of a line.
    fn add(&self, line: &[SmallLevel], pixels: &mut Vec<Color32>) {
        let scale = (COLORS - 1) as f32 / self.range;
        pixels.extend(line.iter().zip(&self.tilt).map(|(level, tilt)| {
            // The cast keeps the lower limit.
            let place = ((level.db() + tilt + self.range) * scale) as usize;
            self.table[place.min(COLORS - 1)]
        }));
    }
}

/// Give the image of the lines from `from` to `to`.
fn image(analyzer: &Analyzer, colors: &Colors, from: u64, to: u64) -> ColorImage {
    let count = (to - from) as usize;
    let mut pixels = Vec::with_capacity(count * LINE_PLACES);
    for line in from..to {
        colors.add(analyzer.line(line), &mut pixels);
    }
    ColorImage::new([LINE_PLACES, count], pixels)
}

/// Give the parts of the ring for the lines from `from` to `to`: the first line and the end of
/// each part. A part does not go over the end of the ring.
fn runs(from: u64, to: u64) -> impl Iterator<Item = (u64, u64)> {
    let size = LINES as u64;
    let split = (from / size + 1) * size;
    [(from, to.min(split)), (split, to)]
        .into_iter()
        .filter(|(from, to)| from < to)
}

/// Bring the new lines into the texture of a device.
fn update(ui: &Ui, device: DeviceId, analyzer: &Analyzer, (range, tilt): (f32, f32)) -> Texture {
    let palette = Palette::of_ui(ui);
    let key = Key {
        id: analyzer.id(),
        range,
        tilt,
        theme: palette.theme,
    };
    let id = Id::unique(("spectrogram", device.0));
    let (count, size) = (analyzer.line_count(), LINES as u64);
    let kept = ui.data(|d| d.get_temp::<Texture>(id));
    if let Some(texture) = &kept
        && texture.key == key
        && texture.count == count
    {
        return texture.clone();
    }
    let colors = Colors::new(palette.heat, range, tilt);
    let known = kept
        .as_ref()
        .filter(|texture| texture.key == key && count.saturating_sub(texture.count) < size)
        .map(|texture| texture.count);
    let options = TextureOptions::LINEAR;
    let texture = match (kept, known) {
        (Some(mut texture), Some(known)) => {
            for (from, to) in runs(known, count) {
                let place = [0, (from % size) as usize];
                (texture.handle).set_partial(place, image(analyzer, &colors, from, to), options);
            }
            texture.count = count;
            texture
        }
        (kept, _) => {
            // The lines in the order of the ring: a place without a line yet is silent.
            let all = image(analyzer, &colors, 0, size);
            let handle = match kept {
                Some(mut texture) => {
                    texture.handle.set(all, options);
                    texture.handle
                }
                None => ui.ctx().load_texture("spectrogram", all, options),
            };
            Texture { key, handle, count }
        }
    };
    ui.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

/// Give the two parts of the picture in `rect` with their parts of the texture. The newest line is
/// at the top. A part ends in the middle of its lines, so the ends of the ring do not mix.
fn parts(rect: Rect, count: u64) -> [(Rect, Rect); 2] {
    let size = LINES as f32;
    // The lines from the start of the ring to the newest one.
    let new = ((count.max(1) - 1) % LINES as u64 + 1) as f32;
    let split = rect.top() + rect.height() * new / size;
    let part = |top: f32, bottom: f32, first: f32, last: f32| {
        let area = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), bottom));
        let uv = Rect::from_min_max(
            pos2(0.0, (first - 0.5) / size),
            pos2(1.0, (last + 0.5) / size),
        );
        (area, uv)
    };
    [
        part(rect.top(), split, new, 0.0),
        part(split, rect.bottom(), size, new),
    ]
}

/// Paint the lines of an analyzer with a range in dB and a tilt.
pub fn paint(ui: &Ui, rect: Rect, (device, analyzer): (DeviceId, &Analyzer), look: (f32, f32)) {
    let texture = update(ui, device, analyzer, look);
    let painter = ui.painter_at(rect);
    for (area, uv) in parts(rect, texture.count) {
        if area.height() > 0.0 {
            painter.image(texture.handle.id(), area, uv, Color32::WHITE);
        }
    }
}

/// Paint the times at the left edge.
pub fn paint_times(ui: &Ui, rect: Rect, analyzer: &Analyzer) {
    let seconds = analyzer.line_seconds() * LINES as f32;
    let step = [1.0, 2.0, 4.0]
        .into_iter()
        .find(|step| rect.height() * step / seconds >= TIME_SPACE)
        .unwrap_or(8.0);
    let painter = ui.painter_at(rect);
    // The colors of the picture are dark for quiet sounds in the dark theme and light in the
    // light one: the text has the color of the text.
    let ink = ui.visuals().strong_text_color();
    for n in 1..=(seconds / step) as usize {
        let ago = n as f32 * step;
        let y = rect.top() + rect.height() * ago / seconds;
        painter.hline(rect.left()..=rect.left() + 5.0, y, Stroke::new(1.0, ink));
        let at = pos2(rect.left() + 8.0, y);
        let font = small_mono(ui.style());
        painter.text(at, Align2::LEFT_CENTER, format!("-{ago:.0} s"), font, ink);
    }
}

/// Give the level at a place of the picture in dB, or `None` at a time before the first line.
pub fn level_at(rect: Rect, analyzer: &Analyzer, at: Pos2) -> Option<f32> {
    let part = |value: f32, start: f32, size: f32, count: usize| {
        (((value - start) / size * count as f32) as usize).min(count - 1)
    };
    let ago = part(at.y, rect.top(), rect.height(), LINES) as u64;
    let place = part(at.x, rect.left(), rect.width(), LINE_PLACES);
    let line = analyzer.line_count().checked_sub(ago + 1)?;
    Some(analyzer.line(line)[place].db())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_lines_go_into_the_ring_in_one_or_two_parts() {
        let size = LINES as u64;
        let all = |from, to| runs(from, to).collect::<Vec<_>>();
        assert_eq!(all(5, 5), []);
        assert_eq!(all(5, 8), [(5, 8)]);
        assert_eq!(
            all(size - 1, size + 2),
            [(size - 1, size), (size, size + 2)]
        );
        assert_eq!(all(size, size + 1), [(size, size + 1)]);
    }

    /// A frame writes the new lines at their places in the ring, and all lines for another range.
    #[test]
    fn a_frame_writes_only_the_new_lines() {
        let ctx = eframe::egui::Context::default();
        let mut analyzer = Analyzer::default();
        let mut written = |lines: usize, range: f32| {
            analyzer.push(&vec![[0.1; 2]; lines * 1_024]);
            let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
                update(ui, DeviceId(1), &analyzer, (range, 0.0));
            });
            let deltas = output.textures_delta.set.values().flatten();
            let found: Vec<_> = deltas
                .map(|delta| (delta.image.resolution(), delta.pos))
                .filter(|(size, _)| size[0] == LINE_PLACES)
                .collect();
            output.textures_delta.clear();
            found
        };
        assert_eq!(written(9, 90.0), [([512, 400], None)]);
        assert_eq!(written(2, 90.0), [([512, 2], Some([0, 9]))]);
        assert_eq!(written(0, 90.0), []);
        assert_eq!(written(388, 90.0), [([512, 388], Some([0, 11]))]);
        // Over the end of the ring: two parts.
        let both = [([512, 1], Some([0, 399])), ([512, 2], Some([0, 0]))];
        assert_eq!(written(3, 90.0), both);
        assert_eq!(written(1, 60.0), [([512, 400], None)]);
    }

    /// The first part starts with the newest line and ends with the start of the ring, the second
    /// one starts at the end of the ring.
    #[test]
    fn the_newest_line_is_at_the_top() {
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 420.0));
        let size = LINES as f32;
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} {b}");
        for (count, lines) in [(100, 100.0), (LINES as u64 + 7, 7.0), (LINES as u64, size)] {
            let [(first, uv), (second, other)] = parts(rect, count);
            near(first.height(), rect.height() * lines / size);
            near(first.bottom(), second.top());
            near(uv.top(), (lines - 0.5) / size);
            near(uv.bottom(), 0.5 / size);
            near(other.top(), (size - 0.5) / size);
            near(other.bottom(), (lines + 0.5) / size);
        }
    }

    #[test]
    fn the_colors_follow_the_range_and_the_tilt() {
        let heat = [0, 60, 120, 180, 240].map(Color32::from_gray);
        let line = [SmallLevel::of_peak(0.001); LINE_PLACES];
        let color = |range, tilt, place: usize| {
            let mut pixels = Vec::new();
            Colors::new(heat, range, tilt).add(&line, &mut pixels);
            pixels[place].r()
        };
        // -60 dB is at the bottom of 60 dB, and in the middle of 120 dB.
        assert_eq!(color(60.0, 0.0, 9), 0);
        assert!((118..=122).contains(&color(120.0, 0.0, 9)));
        let (low, high) = (color(120.0, 6.0, 9), color(120.0, 6.0, LINE_PLACES - 9));
        assert!(low < 60 && high > 165, "{low} {high}");
    }
}

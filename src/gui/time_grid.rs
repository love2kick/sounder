//! The common parts of the pictures of repeats over the time: the grid in seconds or in
//! notes, a time axis that stays during a drag, and the two lanes for the left and the right side.
//!
//! The delay ([`super::delay_panel`]), the grain delay ([`super::grain_panel`]) and the filter
//! delay ([`super::filter_delay_panel`]) use it.

use eframe::egui::{Id, Rect, Response, Sense, Ui, Vec2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::echo;
use sounder_ui::graphs::{TimeAxes, TimePlot};

use super::small_mono;

/// Show the grid of a picture of `size` that has `seconds` seconds. With the tempo `bpm` the grid
/// is in notes, else in seconds.
pub fn show(ui: &mut Ui, size: Vec2, seconds: f32, bpm: Option<f64>) -> (Response, TimeAxes) {
    let font = small_mono(ui.style());
    let grid = bpm.and_then(|bpm| beat_grid(bpm, seconds, size.x, 3.8 * font.size));
    let plot = TimePlot {
        size,
        seconds,
        bend: 1.0,
        range_db: (0.0, -60.0),
        levels: &[],
        grid: grid.as_deref(),
        sense: Sense::click(),
        font,
    };
    plot.show(ui)
}

/// Give the times in seconds and the texts of the grid in notes: the shortest notes with at least
/// `space` points between two lines of a picture with `width` points.
fn beat_grid(bpm: f64, seconds: f32, width: f32, space: f32) -> Option<Vec<(f32, String)>> {
    let beat = (60.0 / bpm) as f32;
    let step = (-3..8)
        .map(|power| 2.0_f32.powi(power))
        .find(|step| step * beat / seconds * width >= space)?;
    let count = (seconds / (step * beat)) as usize;
    let grid = (1..=count).map(|n| {
        let beats = n as f32 * step;
        (beats * beat, beats_text(beats))
    });
    Some(grid.collect())
}

/// Give a length in quarter notes as a short text: `1/8`, `3/4`, `2 bars`.
fn beats_text(beats: f32) -> String {
    if beats % 4.0 == 0.0 {
        let bars = beats / 4.0;
        return format!("{bars} bar{}", if bars == 1.0 { "" } else { "s" });
    }
    let (mut count, mut unit) = (beats, 4);
    while count.fract() != 0.0 && unit < 64 {
        count *= 2.0;
        unit *= 2;
    }
    format!("{count:.0}/{unit}")
}

/// Give the length of the time axis in seconds: `span`. While a button of the mouse is down the
/// axis with the ID `id` stays, so a handle follows the pointer.
pub fn held_span(ui: &Ui, id: Id, span: f32) -> f32 {
    let is_down = ui.input(|i| i.pointer.any_down());
    if is_down && let Some(span) = ui.data(|d| d.get_temp::<f32>(id)) {
        return span;
    }
    ui.data_mut(|d| d.insert_temp(id, span));
    span
}

/// Give the step of a Sync parameter ([`echo::SYNC_STEPS`]) that is nearest to a length in
/// seconds at the tempo `bpm`.
pub fn nearest_step(seconds: f32, bpm: f64) -> usize {
    let beats = (f64::from(seconds) * bpm / 60.0).max(1e-6);
    let far = |step: &usize| (echo::note_beats(*step, false) / beats).ln().abs();
    let steps = 1..echo::SYNC_STEPS.len();
    steps
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap_or_default()
}

/// The two lanes of a picture: the left side over the centre line, the right side under it. A
/// level in dB goes from the centre line to an edge.
#[derive(Clone, Copy)]
pub struct Lanes {
    /// The area of the picture.
    pub rect: Rect,
    /// The level at the edges in dB.
    pub top_db: f32,
    /// The level at the centre line in dB.
    pub floor_db: f32,
}

impl Lanes {
    /// Give the y position of a gain on a side (0: left, up).
    pub fn y(self, side: usize, gain: f32) -> f32 {
        let part = (gain_to_db(gain) - self.floor_db) / (self.top_db - self.floor_db);
        self.rect.center().y + up(side) * part.clamp(0.0, 1.0) * self.rect.height() / 2.0
    }

    /// Give the gain at a y position. The centre line is silence.
    pub fn gain(self, side: usize, y: f32) -> f32 {
        let part = up(side) * (y - self.rect.center().y) / (self.rect.height() / 2.0);
        if part <= 0.0 {
            0.0
        } else {
            db_to_gain(self.floor_db + (self.top_db - self.floor_db) * part)
        }
    }
}

/// Give the direction of a side on the screen.
fn up(side: usize) -> f32 {
    if side == 0 { -1.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{pos2, vec2};

    use super::*;

    #[test]
    fn the_grid_has_texts_in_notes_and_bars() {
        let texts = [0.125, 0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0].map(beats_text);
        let wanted = [
            "1/32", "1/16", "1/8", "1/4", "3/8", "2/4", "3/4", "1 bar", "6/4", "2 bars",
        ];
        assert_eq!(texts, wanted);
        // A second at 120 BPM has two quarter notes.
        let grid = beat_grid(120.0, 1.0, 100.0, 40.0).unwrap();
        assert_eq!(grid, [(0.5, "1/4".to_owned()), (1.0, "2/4".to_owned())]);
    }

    #[test]
    fn the_nearest_step_is_a_note_value() {
        for step in 1..echo::SYNC_STEPS.len() {
            let seconds = echo::note_beats(step, false) as f32 * 60.0 / 97.0;
            assert_eq!(nearest_step(seconds * 1.1, 97.0), step);
        }
        assert_eq!([0.0, 99.0].map(|s| nearest_step(s, 120.0)), [1, 7]);
    }

    #[test]
    fn the_lanes_find_the_gain_of_a_place() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 120.0));
        let lanes = Lanes {
            rect,
            top_db: 0.0,
            floor_db: -60.0,
        };
        assert_eq!([lanes.y(0, 1.0), lanes.y(1, 1.0)], [20.0, 140.0]);
        assert_eq!(lanes.y(0, 0.0), 80.0);
        for side in 0..2 {
            let gain = lanes.gain(side, lanes.y(side, 0.2));
            assert!((gain - 0.2).abs() < 1e-3, "{gain}");
            assert_eq!(lanes.gain(side, 80.0), 0.0);
        }
        // An edge over 0 dB.
        let high = Lanes {
            top_db: 6.0,
            ..lanes
        };
        assert!((high.y(0, 1.0) - (80.0 - 60.0 * 60.0 / 66.0)).abs() < 1e-3);
    }
}

//! The frame, the axes and the color bar of the time and frequency plots.

use sounder_dsp::param::{note_frequency, note_name};
use sounder_dsp::spectrogram::{hz_at, place_of};

use super::SCALE;
use super::spectrogram::{DIFFERENCE_RANGE_DB, LOW_VIEW_HZ};
use crate::mcp::pictures::{self, Canvas, GRID, TEXT};

/// The width of the color scale at the right of a plot in pixels.
pub(super) const LEGEND_WIDTH: i64 = 80;

/// The width of the note names at the right of the low-end plot in pixels.
const NOTES_WIDTH: i64 = 32;

/// The space between two strips of the stem panel in pixels.
pub(super) const STRIP_GAP: i64 = 4;

/// The parts of a picture: the plot area and the margins.
pub(super) struct Frame {
    pub(super) left: i64,
    pub(super) top: i64,
    pub(super) width: i64,
    pub(super) height: i64,
}

impl Frame {
    /// Give the x of a time in seconds.
    pub(super) fn x(&self, seconds: f64, total: f64) -> i64 {
        self.left + (seconds / total.max(1e-9) * self.width as f64).round() as i64
    }

    /// Give the x of the first pixel at the right of the plot.
    pub(super) fn right(&self) -> i64 {
        self.left + self.width
    }
}

/// The frequency axis of a time and frequency plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Axis {
    /// 20 Hz to 20 kHz on a log axis.
    Log,
    /// [`LOW_VIEW_HZ`] on a linear axis, with the note names at the right.
    Low,
}

impl Axis {
    /// Give the frequency at the place `v` of the axis, from 0 (bottom) to 1 (top).
    pub(super) fn hz(self, v: f64) -> f64 {
        match self {
            Self::Log => hz_at(v),
            Self::Low => LOW_VIEW_HZ.0 + v * (LOW_VIEW_HZ.1 - LOW_VIEW_HZ.0),
        }
    }

    /// Give the place of a frequency on the axis, from 0 (bottom) to 1 (top).
    pub(super) fn place(self, hz: f64) -> f64 {
        match self {
            Self::Log => place_of(hz),
            Self::Low => (hz - LOW_VIEW_HZ.0) / (LOW_VIEW_HZ.1 - LOW_VIEW_HZ.0),
        }
    }

    /// The frequencies with a number on the axis.
    pub(super) fn marks(self) -> &'static [(f64, &'static str)] {
        match self {
            Self::Log => &[
                (50.0, "50"),
                (100.0, "100"),
                (200.0, "200"),
                (500.0, "500"),
                (1_000.0, "1k"),
                (2_000.0, "2k"),
                (5_000.0, "5k"),
                (10_000.0, "10k"),
            ],
            Self::Low => &[
                (50.0, "50"),
                (100.0, "100"),
                (150.0, "150"),
                (200.0, "200"),
                (250.0, "250"),
                (300.0, "300"),
            ],
        }
    }

    /// The width at the right of the plot in pixels.
    fn right_margin(self) -> i64 {
        match self {
            Self::Log => LEGEND_WIDTH,
            Self::Low => NOTES_WIDTH + LEGEND_WIDTH,
        }
    }
}

/// The color scale of a plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Legend {
    /// The [`pictures::heat`] colors from `top_db` (the brightest) down
    /// `range_db`, in dB where a full-scale sine is 0 dB.
    Level { top_db: f32, range_db: f32 },
    /// The [`pictures::diverging`] colors of a difference of
    /// [`DIFFERENCE_RANGE_DB`] up and down.
    Difference,
}

impl Legend {
    /// Draw the color scale from `top` with the height `height`, with its
    /// left edge at `x`: a color bar with the dB values at its right.
    pub(super) fn draw(self, canvas: &mut Canvas, x: i64, top: i64, height: i64) {
        let range = DIFFERENCE_RANGE_DB;
        let marks: Vec<(f32, String)> = match self {
            Self::Level { top_db, range_db } => {
                canvas.gradient(x, top, 12, height, pictures::heat);
                let step = if range_db > 60.0 { 20.0 } else { 10.0 };
                let floor = top_db - range_db;
                let first = (floor / step).ceil() as i32;
                let last = (top_db / step).floor() as i32;
                (first..=last)
                    .map(|k| k as f32 * step)
                    .map(|db| ((db - floor) / range_db, format!("{db:.0}")))
                    .collect()
            }
            Self::Difference => {
                canvas.gradient(x, top, 12, height, |v| pictures::diverging(2.0 * v - 1.0));
                [1.0, 0.5, 0.0, -0.5, -1.0]
                    .into_iter()
                    .map(|k: f32| ((k + 1.0) / 2.0, format!("{:+.0}", k * range)))
                    .map(|(v, text)| (v, text.replace("+0", "0")))
                    .collect()
            }
        };
        for (v, text) in marks {
            let y = top + ((1.0 - v) * (height - 1) as f32).round() as i64;
            canvas.hline(x + 12, x + 14, y, TEXT);
            canvas.text(x + 18, y - 7, &text, SCALE, TEXT);
        }
        canvas.text(x, top - 22, "dB", SCALE, TEXT);
    }
}

/// Give the plot frame of a time and frequency plot with the axis `axis`.
pub(super) fn plot_frame(width: usize, height: usize, axis: Axis) -> Frame {
    Frame {
        left: 64,
        top: 64,
        width: width as i64 - 64 - axis.right_margin(),
        height: height as i64 - 64 - 34,
    }
}

/// Draw the notes of the low-end plot `frame` at its right: a tick for each
/// semitone and the names that have room, C first, then A, E and G.
pub(super) fn note_names(canvas: &mut Canvas, frame: &Frame) {
    const ORDER: [u8; 12] = [0, 9, 4, 7, 2, 5, 11, 1, 3, 6, 8, 10];
    let y_of = |note: u8| {
        let hz = f64::from(note_frequency(f32::from(note)));
        frame.top + frame.height - (Axis::Low.place(hz) * frame.height as f64).round() as i64
    };
    let notes: Vec<u8> = (0..=127)
        .filter(|n| {
            (LOW_VIEW_HZ.0..=LOW_VIEW_HZ.1).contains(&f64::from(note_frequency(f32::from(*n))))
        })
        .collect();
    let mut named: Vec<i64> = Vec::new();
    for class in ORDER {
        for note in notes.iter().filter(|n| *n % 12 == class) {
            let y = y_of(*note);
            if named.iter().all(|other| (y - other).abs() >= 10) {
                named.push(y);
                canvas.hline(frame.right(), frame.right() + 5, y, TEXT);
                canvas.text(frame.right() + 8, y - 3, &note_name(*note), 1, TEXT);
            } else {
                canvas.hline(frame.right(), frame.right() + 2, y, GRID);
            }
        }
    }
}

/// Give the width of the names at the left of a picture `width` pixels
/// wide: 12 characters, at most a third of the picture.
pub(super) fn names_width(width: usize) -> i64 {
    (pictures::text_width("MMMMMMMMMMMM", SCALE) as i64 + 16).min(width as i64 / 3)
}

/// Give the left edge and the plot width of a stem panel `width` pixels
/// wide: the names, then the small frequency numbers.
pub(super) fn panel_columns(width: usize) -> (i64, i64) {
    let left = names_width(width) + pictures::text_width("10k", 1) as i64 + 8;
    (left, width as i64 - left - LEGEND_WIDTH)
}

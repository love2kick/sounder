//! The pictures with a column for each bar: the song map and the repetition.

use super::plot::names_width;
use super::spectrogram::LOUDNESS_FLOOR;
use super::{BarNumbers, LOCATOR, SCALE};
use crate::mcp::pictures::{self, Canvas, GRID, Rgb, TEXT};

/// The activity of one track in one bar of the arrangement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activity {
    /// Nothing plays.
    Rest,
    /// MIDI notes start in the bar: the number of notes.
    Notes(usize),
    /// An audio clip plays in the bar.
    Audio,
    /// A MIDI note from an earlier bar still sounds.
    Held,
}

/// What one track plays in each bar of a range.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackBars {
    /// The track name, with "(muted)" for a muted track.
    pub name: String,
    /// Tells if the track is muted.
    pub muted: bool,
    /// The activity in each bar.
    pub activity: Vec<Activity>,
    /// The note pattern of each bar: the pitch and the 1/16 step of each
    /// note start, sorted.
    pub patterns: Vec<Vec<(u8, u16)>>,
}

/// A row of values under the loudness of a bar picture: one value from 0
/// to 1 for each bar, or `None` for no value.
#[derive(Debug, Clone)]
pub struct Row {
    /// The name at the left.
    pub label: &'static str,
    /// The value of each bar.
    pub values: Vec<Option<f64>>,
    /// The color of the values.
    pub color: Rgb,
}

/// A span of bars with a name in a bar picture: for example a repeat.
#[derive(Debug, Clone)]
pub struct Span {
    /// The index of the first and of the last bar of the span.
    pub bars: (usize, usize),
    /// The name in the span.
    pub label: String,
    /// The color of the span.
    pub color: Rgb,
}

/// The color of the loudness of the bars.
const LOUDNESS_COLOR: Rgb = [250, 140, 40];

/// The columns of a picture with one column for each bar, as in the song
/// map: pictures with the same width put their bars at the same place.
struct BarGrid {
    left: i64,
    plot_width: i64,
    count: i64,
    /// A bar number at each `every` bars.
    every: i64,
}

impl BarGrid {
    /// Make the columns of `count` bars in a picture `width` pixels wide.
    fn new(count: usize, width: usize) -> Self {
        let left = names_width(width);
        let plot_width = width as i64 - left - 12;
        let count = count.max(1) as i64;
        let label_width = pictures::text_width("000", SCALE) as i64 + 10;
        let every = [1_i64, 2, 4, 8, 16, 32, 64]
            .into_iter()
            .find(|k| plot_width / count * k >= label_width)
            .unwrap_or(128);
        Self {
            left,
            plot_width,
            count,
            every,
        }
    }

    /// Give the x of the left edge of bar column `i`.
    fn x(&self, i: usize) -> i64 {
        self.left + i as i64 * self.plot_width / self.count
    }

    /// Tell if bar number `bar` gets a number and a line.
    fn labelled(&self, bar: u64) -> bool {
        (bar as i64 - 1) % self.every == 0
    }

    /// Draw the bar numbers above `top`.
    fn numbers(&self, canvas: &mut Canvas, bars: &[u64], top: i64) {
        for (i, bar) in bars.iter().enumerate() {
            let x = self.x(i);
            let text = bar.to_string();
            let fits =
                x + pictures::text_width(&text, SCALE) as i64 <= self.left + self.plot_width + 8;
            if self.labelled(*bar) && fits {
                canvas.text(x + 1, top - 18, &text, SCALE, TEXT);
            }
        }
    }

    /// Draw a row of values from `y` with the height `h`: a column from the
    /// bottom for each value.
    fn row(&self, canvas: &mut Canvas, row: &Row, y: i64, h: i64) {
        canvas.text(8, y + h / 2 - 7, row.label, SCALE, TEXT);
        for (i, value) in row.values.iter().enumerate() {
            let Some(v) = value else {
                continue;
            };
            let filled = (v.clamp(0.0, 1.0) * h as f64).round() as i64;
            let (x0, x1) = (self.x(i), self.x(i + 1));
            canvas.fill(
                x0 + 1,
                y + h - filled,
                (x1 - x0 - 1).max(1),
                filled,
                row.color,
            );
        }
        canvas.hline(self.left, self.left + self.plot_width, y + h, [35, 35, 42]);
    }

    /// Draw the bar lines from `top` to `bottom` and the sections (the
    /// locators) under `bottom`.
    fn lines(&self, canvas: &mut Canvas, bars: &[(u64, Option<&str>)], top: i64, bottom: i64) {
        let mut section: Option<&str> = None;
        for (i, (bar, name)) in bars.iter().enumerate() {
            let x = self.x(i);
            if self.labelled(*bar) {
                canvas.vline(x, top, bottom, GRID);
            }
            if *name != section {
                section = *name;
                if let Some(name) = section {
                    canvas.vline(x, top, bottom + 4, LOCATOR);
                    canvas.label(x + 3, bottom + 8, name, SCALE, LOCATOR);
                }
            }
        }
    }
}

/// The height of a row of values in a bar picture.
const ROW_HEIGHT: i64 = 30;

/// Draw the arrangement map: a row for each track and a column for each bar,
/// with the loudness of each bar above, the `rows` of values under it, the
/// bar numbers and the locators.
pub fn map_picture(
    tracks: &[TrackBars],
    bars: &[BarNumbers],
    rows: &[Row],
    width: usize,
    title: &str,
) -> Canvas {
    let row = 22_i64;
    let loud_height = 90_i64;
    let values_height = (ROW_HEIGHT + 6) * rows.len() as i64;
    let height =
        (64 + loud_height + 10 + values_height + row * tracks.len() as i64 + 40).max(200) as usize;
    let mut canvas = Canvas::new(width, height);
    canvas.text(8, 6, title, SCALE, TEXT);
    let grid = BarGrid::new(bars.len(), width);
    let top = 64_i64;
    // The loudness of each bar.
    let loudness = Row {
        label: "LUFS",
        values: bars
            .iter()
            .map(|b| Some((b.loudness_lufs - LOUDNESS_FLOOR) / -LOUDNESS_FLOOR))
            .collect(),
        color: LOUDNESS_COLOR,
    };
    grid.row(&mut canvas, &loudness, top, loud_height);
    let numbers: Vec<u64> = bars.iter().map(|b| b.bar).collect();
    grid.numbers(&mut canvas, &numbers, top);
    let mut y = top + loud_height + 10;
    for values in rows {
        grid.row(&mut canvas, values, y, ROW_HEIGHT);
        y += ROW_HEIGHT + 6;
    }
    let grid_top = y;
    let palette: [Rgb; 6] = [
        [90, 170, 250],
        [120, 220, 120],
        [240, 120, 120],
        [220, 170, 250],
        [250, 200, 90],
        [100, 220, 220],
    ];
    let most = tracks
        .iter()
        .flat_map(|t| t.activity.iter())
        .map(|a| match a {
            Activity::Notes(n) => *n,
            _ => 0,
        })
        .max()
        .unwrap_or(1)
        .max(1);
    for (t, track) in tracks.iter().enumerate() {
        let y = grid_top + t as i64 * row;
        let short: String = track.name.chars().take(12).collect();
        canvas.text(8, y + 4, &short, SCALE, TEXT);
        let color = palette[t % palette.len()];
        for (i, a) in track.activity.iter().enumerate() {
            let (x0, x1) = (grid.x(i), grid.x(i + 1));
            let strength = match a {
                Activity::Rest => continue,
                Activity::Audio => 1.0,
                Activity::Held => 0.3,
                Activity::Notes(n) => 0.35 + 0.65 * (*n as f32 / most as f32).sqrt(),
            };
            let shade = color.map(|c| (f32::from(c) * strength) as u8);
            canvas.fill(x0 + 1, y + 2, (x1 - x0 - 1).max(1), row - 4, shade);
        }
        canvas.hline(
            grid.left,
            grid.left + grid.plot_width,
            y + row - 1,
            [35, 35, 42],
        );
    }
    let bottom = grid_top + row * tracks.len() as i64;
    let sections: Vec<(u64, Option<&str>)> =
        bars.iter().map(|b| (b.bar, b.section.as_deref())).collect();
    grid.lines(&mut canvas, &sections, top, bottom);
    canvas
}

/// Draw a picture with the columns of the song map: the `rows` of values,
/// then one line of `spans` for each list, with the bar numbers and the
/// locators. `bars` has the number and the section of each bar.
pub fn bar_picture(
    bars: &[(u64, Option<&str>)],
    rows: &[(Row, i64)],
    spans: &[(&'static str, Vec<Span>)],
    width: usize,
    title: &str,
) -> Canvas {
    let lane = 22_i64;
    let rows_height: i64 = rows.iter().map(|(_, h)| h + 10).sum();
    let height = (64 + rows_height + lane * spans.len() as i64 + 40).max(160) as usize;
    let mut canvas = Canvas::new(width, height);
    canvas.text(8, 6, title, SCALE, TEXT);
    let grid = BarGrid::new(bars.len(), width);
    let top = 64_i64;
    let numbers: Vec<u64> = bars.iter().map(|(b, _)| *b).collect();
    grid.numbers(&mut canvas, &numbers, top);
    let mut y = top;
    for (row, h) in rows {
        grid.row(&mut canvas, row, y, *h);
        y += h + 10;
    }
    for (label, list) in spans {
        canvas.text(8, y + 4, label, SCALE, TEXT);
        for span in list {
            let (x0, x1) = (grid.x(span.bars.0), grid.x(span.bars.1 + 1));
            canvas.fill(x0 + 1, y + 2, (x1 - x0 - 1).max(1), lane - 4, span.color);
            if pictures::text_width(&span.label, 1) as i64 + 4 <= x1 - x0 {
                canvas.text(x0 + 3, y + 7, &span.label, 1, pictures::BACKGROUND);
            }
        }
        canvas.hline(
            grid.left,
            grid.left + grid.plot_width,
            y + lane - 1,
            [35, 35, 42],
        );
        y += lane;
    }
    grid.lines(&mut canvas, bars, top, y);
    canvas
}

//! The picture of `profile_compare`.

use super::Kind;
use super::measure::{Measured, SILENT_LUFS};
use super::store::Profile;
use crate::mcp::checks;
use crate::mcp::pictures::{Canvas, GRID, Rgb, TEXT};

/// The height of each panel of the picture in pixels.
pub(super) const PANEL_HEIGHT: usize = 300;

/// The color of the song in the picture.
const SONG_COLOR: Rgb = [255, 150, 40];

/// Draw the loudness of each bar of the song on the boxes of the loudness
/// range of the references in each section, then one panel of tone curves
/// for each kind of section.
pub(super) fn picture(profile: &Profile, song: &Measured, width: usize) -> Canvas {
    let mut panels = vec![loudness_panel(profile, song, width)];
    for kind in Kind::ALL {
        let section = profile.section(kind);
        let numbers = song.numbers(kind);
        if section.is_none() && numbers.is_none() {
            continue;
        }
        let tone = section.map_or_else(Vec::new, |s| s.tone_db.clone());
        let mean: Vec<(f64, f64)> = tone.iter().map(|t| (t.hz, t.stat.mean)).collect();
        let range: Vec<(f64, f64, f64)> = tone
            .iter()
            .map(|t| (t.hz, t.stat.min, t.stat.max))
            .collect();
        let title = match (section, numbers) {
            (Some(_), Some(_)) => format!(
                "{} - tone of the references (grey: mean, box: range) and the song (orange)",
                kind.title()
            ),
            (Some(_), None) => format!(
                "{} - tone of the references (grey: mean, box: range) - the song has none",
                kind.title()
            ),
            _ => format!(
                "{} - tone of the song (orange) - the references have none",
                kind.title()
            ),
        };
        panels.push(checks::curves_picture(
            &title,
            &mean,
            numbers.map_or(&[][..], |n| &n.tone_db),
            &range,
            width,
            PANEL_HEIGHT,
        ));
    }
    Canvas::stack(&panels)
}

/// Draw the loudness of each bar of the song (orange) on a box for each
/// section with the loudness range of the references in that kind of section.
fn loudness_panel(profile: &Profile, song: &Measured, width: usize) -> Canvas {
    let mut canvas = Canvas::new(width, PANEL_HEIGHT);
    let (left, top, right, bottom) = (70_i64, 50_i64, width as i64 - 20, PANEL_HEIGHT as i64 - 40);
    let count = song.bars.len().max(1);
    let x = |bar: usize| left + (bar as f64 / count as f64 * (right - left) as f64) as i64;
    let sounding: Vec<f64> = song
        .bars
        .iter()
        .map(|b| b.2)
        .filter(|l| *l > SILENT_LUFS)
        .chain(
            profile
                .sections
                .iter()
                .flat_map(|s| [s.loudness_lufs.min, s.loudness_lufs.max]),
        )
        .collect();
    let high = (sounding.iter().copied().fold(f64::MIN, f64::max) / 3.0).ceil() * 3.0 + 3.0;
    let low = (sounding.iter().copied().fold(f64::MAX, f64::min) / 3.0).floor() * 3.0 - 3.0;
    let y = |lufs: f64| {
        let v = ((lufs - low) / (high - low).max(1.0)).clamp(0.0, 1.0);
        bottom - (v * (bottom - top) as f64) as i64
    };
    canvas.text(
        10,
        12,
        "Loudness of each bar in LUFS - song (orange), range of the references in each section (box)",
        2,
        TEXT,
    );
    for (kind, a, b) in &song.runs {
        let (x0, x1) = (x(*a), x(*b + 1));
        if let Some(s) = profile.section(*kind) {
            let (y0, y1) = (y(s.loudness_lufs.max), y(s.loudness_lufs.min));
            canvas.fill(x0, y0, x1 - x0, (y1 - y0).max(2), kind.color());
        }
        canvas.vline(x0, top, bottom, GRID);
        canvas.text(x0 + 4, top + 4, &kind.title().to_lowercase(), 2, TEXT);
    }
    let mut lufs = (low / 6.0).ceil() * 6.0;
    while lufs <= high {
        canvas.hline(left, right, y(lufs), GRID);
        canvas.text(8, y(lufs) - 7, &format!("{lufs}"), 2, TEXT);
        lufs += 6.0;
    }
    let step = (count * 48)
        .div_ceil((right - left).max(1) as usize)
        .next_power_of_two();
    for (i, bar) in song.bars.iter().enumerate().step_by(step) {
        canvas.text(x(i), bottom + 10, &bar.0.to_string(), 2, TEXT);
    }
    let mut previous: Option<i64> = None;
    for (i, bar) in song.bars.iter().enumerate() {
        if bar.2 <= SILENT_LUFS {
            previous = None;
            continue;
        }
        let level = y(bar.2);
        for dy in 0..2 {
            canvas.hline(x(i), x(i + 1), level + dy, SONG_COLOR);
        }
        if let Some(p) = previous {
            canvas.vline(x(i), p, level, SONG_COLOR);
        }
        previous = Some(level);
    }
    canvas
}

//! The tool `arrangement_map`: the numbers and the picture of the full song.

use std::sync::Arc;

use serde_json::{Value, json};

use super::files::{RENDER_FOLDER, folder, next_call, remove_old_files};
use super::request::{check_render_length, clock_at, range_of, rate_of, request, size_of};
use super::{Export, Pictures, Task};
use crate::controller::Controller;
use crate::mcp::hearing::{self, Activity, Row};
use crate::mcp::tools::checks::MapArgs;
use crate::mcp::{analysis, repetition, rhythm};
use crate::project_io::{ExportContent, ExportProgress, range_ticks};

/// The punch in dB at the top of the punch row of the song map.
const MAP_PUNCH_DB: f64 = 12.0;

/// Prepare `arrangement_map`: the tracks that play in each bar from the
/// project, and the loudness and the transients of each bar from a render.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn arrangement_map(
    c: &mut Controller,
    args: MapArgs,
    progress: Arc<ExportProgress>,
) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    let bars = repetition::bars_of(c, (start, end));
    let tracks = repetition::track_bars(c.project(), c.settings().tempo, &bars, (start, end));
    c.store_plugin_states();
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "map-", ".wav", 2);
    let call = next_call();
    let export: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("map-{call}.wav")),
            range,
            0.0,
            ExportContent::Mix,
        ),
        progress,
    ));
    let options = c.import_options(rate_of(c));
    let clock = clock_at(c, start);
    let image = args.image.unwrap_or(true);
    let (width, _) = size_of(args.image_width, None);
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let hearing = hearing::listen(&buffer, clock.clone());
        let index_of = |bar: u64| bars.iter().position(|(b, ..)| *b == bar);
        // A short piece of the next bar at the end of the render does not
        // count: the map has the columns of `repetition_check`.
        let numbers: Vec<_> = hearing
            .detail
            .bars
            .iter()
            .filter(|n| index_of(n.bar).is_some())
            .cloned()
            .collect();
        let numbers = &numbers;
        // The punch of the hits of the mix and the novelty of each bar of `bars`.
        let bar_numbers: Vec<u64> = bars.iter().map(|(b, ..)| *b).collect();
        let punch = rhythm::punch_by_bar(&buffer, &clock, &bar_numbers);
        let prints = repetition::prints(&buffer, &repetition::spans_of(&bars, &clock));
        let novelty = repetition::Bars::new(prints, &tracks).novelty();
        let mut table =
            String::from("bar | section | LUFS | transients | punch dB | new % | notes | tracks\n");
        let rows: Vec<Value> = numbers
            .iter()
            .map(|n| {
                let index = index_of(n.bar);
                let playing: Vec<&str> = tracks
                    .iter()
                    .filter(|t| index.is_some_and(|i| t.activity[i] != Activity::Rest))
                    .map(|t| t.name.as_str())
                    .collect();
                let notes: usize = tracks
                    .iter()
                    .filter_map(|t| match index.map(|i| t.activity[i]) {
                        Some(Activity::Notes(k)) => Some(k),
                        _ => None,
                    })
                    .sum();
                let punch = index.and_then(|i| punch[i]);
                let new = index.and_then(|i| novelty[i]);
                let text = |v: Option<f64>| v.map_or("-".to_owned(), |v| v.to_string());
                table.push_str(&format!(
                    "{} | {} | {} | {} | {} | {} | {} | {}\n",
                    n.bar,
                    n.section.as_deref().unwrap_or("-"),
                    n.loudness_lufs,
                    n.onsets,
                    text(punch),
                    text(new),
                    notes,
                    playing.join(", ")
                ));
                json!({
                    "bar": n.bar,
                    "section": n.section,
                    "loudness_lufs": n.loudness_lufs,
                    "transients": n.onsets,
                    "punch_db": punch,
                    "novelty_percent": new,
                    "notes": notes,
                    "tracks": playing,
                })
            })
            .collect();
        let value = json!({
            "range": range_name,
            "summary": map_summary(&bar_numbers, &punch, &novelty),
            "table": table,
            "bars": rows,
            "note": "`punch_db` is the mean level of the first 30 ms of the hits of the mix \
                     against their body (see `rhythm_check`): low in a bar where the drums do \
                     not stand out. `novelty_percent` is 100 % minus the similarity of the bar \
                     to the most similar of the 8 bars before it (see `repetition_check`).",
        });
        let mut pictures = Pictures::new();
        if image {
            let row = |label, values: &[Option<f64>], scale: f64, color| Row {
                label,
                values: numbers
                    .iter()
                    .map(|n| index_of(n.bar).and_then(|i| values[i]).map(|v| v / scale))
                    .collect(),
                color,
            };
            let rows = [
                row("Punch", &punch, MAP_PUNCH_DB, [240, 100, 100]),
                row("New %", &novelty, 100.0, repetition::NOVELTY_COLOR),
            ];
            pictures.push((
                "map".to_owned(),
                hearing::map_picture(
                    &tracks,
                    numbers,
                    &rows,
                    width,
                    &format!("Song map - {range_name}"),
                )
                .png()?,
            ));
        }
        Ok((value, pictures))
    }))
}

/// Give the summary of the song map: the number of bars, the bar with the
/// least punch and the bar with the most novelty.
fn map_summary(bars: &[u64], punch: &[Option<f64>], novelty: &[Option<f64>]) -> String {
    let extreme = |values: &[Option<f64>], most: bool| {
        bars.iter()
            .zip(values)
            .filter_map(|(bar, v)| v.map(|v| (*bar, v)))
            .reduce(|a, b| {
                if (b.1 > a.1) == most && b.1 != a.1 {
                    b
                } else {
                    a
                }
            })
    };
    let mut text = format!("{} bars.", bars.len());
    if let Some((bar, db)) = extreme(punch, false) {
        text.push_str(&format!(" The least punch: bar {bar} ({db} dB)."));
    }
    if let Some((bar, percent)) = extreme(novelty, true) {
        text.push_str(&format!(" The most novelty: bar {bar} ({percent} %)."));
    }
    text
}

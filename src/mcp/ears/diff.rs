//! The tool `render_diff`: a range now and in a second state.

use std::sync::Arc;

use serde_json::{Value, json};
use sounder_engine::DeviceId;

use super::files::{RENDER_FOLDER, folder, next_call, remove_old_files};
use super::request::{check_render_length, clock_at, range_of, rate_of, request, size_of, tail_of};
use super::{Export, Pictures, Task};
use crate::controller::Controller;
use crate::mcp::analysis::{self, Analysis};
use crate::mcp::hearing::{self, BarClock, Hearing};
use crate::mcp::tools::render::RenderDiffArgs;
use crate::project_io::{ExportContent, range_ticks};

/// Prepare `render_diff`: two renders of the same range, now and in the
/// other state, and their difference.
///
/// # Errors
///
/// Gives a message for an incorrect input.
pub fn render_diff(c: &mut Controller, args: RenderDiffArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    let tail = tail_of(args.tail_seconds, 0.0)?;
    check_render_length(c, range, ExportContent::Mix, tail)?;
    c.store_plugin_states();
    let (other, other_settings, compared) = match (args.undo_steps, args.bypass_device) {
        (Some(steps), None) => {
            let (project, settings, label) = c.project_back(steps as usize).ok_or_else(|| {
                format!(
                    "The undo history has {} steps: give `undo_steps` from 1 to that number.",
                    c.history_depth()
                )
            })?;
            (
                project,
                settings,
                format!("{steps} undo steps back (before `{label}`)"),
            )
        }
        (None, Some(id)) => {
            let mut project = c.project().clone();
            let device = project
                .device_mut(DeviceId(id))
                .ok_or_else(|| format!("Device {id} does not exist."))?;
            device.bypass = !device.bypass;
            let state = if device.bypass { "bypassed" } else { "on" };
            (project, *c.settings(), format!("device {id} {state}"))
        }
        _ => return Err("Give `undo_steps` or `bypass_device` (one of them).".into()),
    };
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "diff-", ".wav", 4);
    let call = next_call();
    let now: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("diff-{call}-now.wav")),
            range,
            tail,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let before: Export = Box::new(c.export_task_of(
        other,
        other_settings,
        request(
            renders.join(format!("diff-{call}-other.wav")),
            range,
            tail,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let start = range_ticks(c.project(), c.settings(), range).0;
    let (clock_now, clock_other) = (clock_at(c, start), clock_at(c, start));
    let image = args.image.unwrap_or(true);
    let (width, height) = size_of(args.image_width, args.image_height);
    Ok(Box::new(move || {
        let listen = |export: Export, clock: BarClock| -> Result<(Analysis, Hearing), String> {
            let summary = export()?;
            let file = summary.files.first().ok_or("The render gave no file.")?;
            let buffer = analysis::read_file(file, &options)?;
            Ok((analysis::analyze(&buffer), hearing::listen(&buffer, clock)))
        };
        let (a_now, h_now) = listen(now, clock_now)?;
        let (a_other, h_other) = listen(before, clock_other)?;
        let mut pictures = Pictures::new();
        if image {
            let title = format!("Now minus the other state - {range_name}");
            pictures.push((
                "difference".to_owned(),
                h_now
                    .difference_picture(&h_other, width, height, &title)
                    .png()?,
            ));
        }
        Ok((
            diff_answer(&a_now, &h_now, &a_other, &h_other, &compared, &range_name),
            pictures,
        ))
    }))
}

/// The start of the summary of [`diff_answer`] when two renders sound the same.
pub(in crate::mcp) const NO_DIFFERENCE: &str = "No audible difference";

/// Give the difference of two renders: now minus the other state.
pub(in crate::mcp) fn diff_answer(
    a_now: &Analysis,
    h_now: &Hearing,
    a_other: &Analysis,
    h_other: &Hearing,
    compared: &str,
    range: &str,
) -> Value {
    let d = |x: f64, y: f64| (10.0 * (x - y)).round() / 10.0;
    let levels = |a: &Analysis| {
        json!({
            "loudness_lufs": a.loudness_lufs,
            "true_peak_dbtp": a.true_peak_dbtp,
            "peak_dbfs": a.peak_dbfs,
            "rms_dbfs": a.rms_dbfs,
        })
    };
    let bands: Vec<Value> = h_now
        .detail
        .bands_db
        .iter()
        .zip(&h_other.detail.bands_db)
        .map(|(n, o)| json!({ "band": n.band, "db": d(n.db, o.db) }))
        .collect();
    let thirds: Vec<(f64, f64)> = h_now
        .detail
        .third_octaves
        .iter()
        .zip(&h_other.detail.third_octaves)
        // Bands that are silent in both states do not count.
        .filter(|(n, o)| n.db > -90.0 || o.db > -90.0)
        .map(|(n, o)| (n.hz, d(n.db, o.db)))
        .collect();
    let loudness = d(a_now.loudness_lufs, a_other.loudness_lufs);
    let mut largest = thirds.clone();
    largest.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let changes: Vec<String> = largest
        .iter()
        .take(3)
        .filter(|(_, db)| db.abs() >= 0.5)
        .map(|(hz, db)| format!("{db:+} dB at {}", hz_text(*hz)))
        .collect();
    let summary = if loudness.abs() < 0.1 && changes.is_empty() {
        format!("{NO_DIFFERENCE}: the loudness and all bands are within 0.5 dB.")
    } else {
        let level = if loudness.abs() < 0.1 {
            "The same loudness.".to_owned()
        } else if loudness > 0.0 {
            format!("Louder by {loudness} LU.")
        } else {
            format!("Quieter by {} LU.", -loudness)
        };
        if changes.is_empty() {
            level
        } else {
            format!("{level} The largest changes: {}.", changes.join(", "))
        }
    };
    json!({
        "compared": format!("now minus the project {compared}"),
        "range": range,
        "summary": summary,
        "now": levels(a_now),
        "other": levels(a_other),
        "difference": {
            "loudness_lu": loudness,
            "true_peak_db": d(a_now.true_peak_dbtp, a_other.true_peak_dbtp),
            "peak_db": d(a_now.peak_dbfs, a_other.peak_dbfs),
            "rms_db": d(a_now.rms_dbfs, a_other.rms_dbfs),
            "bands_db": bands,
            "third_octaves_db": thirds
                .iter()
                .map(|(hz, db)| json!({ "hz": hz, "db": db }))
                .collect::<Vec<_>>(),
        },
    })
}

/// Give a frequency for people, for example `63 Hz` or `2.5 kHz`.
fn hz_text(hz: f64) -> String {
    if hz >= 1_000.0 {
        format!("{} kHz", (hz / 100.0).round() / 10.0)
    } else {
        format!("{hz} Hz")
    }
}

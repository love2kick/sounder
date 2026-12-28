//! The tool `reference_compare`: the tone, the loudness and the key of a reference.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use sounder_core::buffer::AudioBuffer;

use super::masking::r1;
use super::mono;
use crate::controller::Controller;
use crate::mcp::analysis::{self, Analysis};
use crate::mcp::ears::{
    Export, Pictures, Task, clock_at, folder, next_call, rate_of, request, size_of,
};
use crate::mcp::hearing::{self, Hearing};
use crate::mcp::pictures::{Canvas, GRID, Rgb, TEXT};
use crate::mcp::tools::references::ReferenceArgs;
use crate::mcp::{harmony, music};
use crate::project_io::{ExportContent, range_ticks};

/// Give the key of an audio signal and the correlation, or `None`.
pub fn audio_key(signal: &[f32], rate: f64) -> Option<(String, f64)> {
    music::find_key(&harmony::chroma(signal, rate)).map(|(k, r)| (k.name(), r))
}

/// Give a third-octave curve with its mean from 250 Hz to 4 kHz at 0 dB:
/// the tone balance without the loudness.
pub(in crate::mcp) fn tilt(hearing: &Hearing) -> Vec<(f64, f64)> {
    let thirds = &hearing.detail.third_octaves;
    let middle: Vec<f64> = thirds
        .iter()
        .filter(|t| (250.0..=4_000.0).contains(&t.hz))
        .map(|t| t.db)
        .collect();
    let mean = middle.iter().sum::<f64>() / middle.len().max(1) as f64;
    thirds.iter().map(|t| (t.hz, t.db - mean)).collect()
}

/// The broad bands of a tone curve for people: name, low edge and high edge in Hz.
const BROAD_BANDS: [(&str, f64, f64); 7] = [
    ("sub", 20.0, 60.0),
    ("bass", 60.0, 250.0),
    ("low mid", 250.0, 500.0),
    ("mid", 500.0, 2_000.0),
    ("high mid", 2_000.0, 4_000.0),
    ("presence", 4_000.0, 8_000.0),
    ("air", 8_000.0, 20_000.0),
];

/// Give the mean of a curve of `(hz, db)` points in each band of
/// [`BROAD_BANDS`] that has a point, with the name and the range of the band.
pub(in crate::mcp) fn broad_bands(curve: &[(f64, f64)]) -> Vec<(String, f64)> {
    BROAD_BANDS
        .iter()
        .filter_map(|(name, low, high)| {
            let values: Vec<f64> = curve
                .iter()
                .filter(|(hz, _)| hz >= low && hz < high)
                .map(|(_, d)| *d)
                .collect();
            (!values.is_empty()).then(|| {
                (
                    format!("{name} {low}-{high} Hz"),
                    r1(values.iter().sum::<f64>() / values.len() as f64),
                )
            })
        })
        .collect()
}

/// Draw two tone curves under `title`: the reference in grey, the other in
/// orange. `range` gives a band behind the curves as `(hz, low dB, high dB)`
/// points (empty for none).
pub(in crate::mcp) fn curves_picture(
    title: &str,
    reference: &[(f64, f64)],
    project: &[(f64, f64)],
    range: &[(f64, f64, f64)],
    width: usize,
    height: usize,
) -> Canvas {
    const RANGE_DB: f64 = 30.0;
    let mut canvas = Canvas::new(width, height);
    let (left, top, right, bottom) = (70i64, 50i64, width as i64 - 20, height as i64 - 40);
    let x = |hz: f64| left + ((hz / 20.0).log10() / 3.0 * (right - left) as f64) as i64;
    let y = |db: f64| {
        let v = (db.clamp(-RANGE_DB, RANGE_DB) + RANGE_DB) / (2.0 * RANGE_DB);
        bottom - (v * (bottom - top) as f64) as i64
    };
    canvas.text(10, 12, title, 2, TEXT);
    for db in [-24.0, -12.0, 0.0, 12.0, 24.0] {
        canvas.hline(left, right, y(db), GRID);
        canvas.text(8, y(db) - 7, &format!("{db:+}"), 2, TEXT);
    }
    for (hz, label) in [
        (50.0, "50"),
        (100.0, "100"),
        (250.0, "250"),
        (1_000.0, "1k"),
        (4_000.0, "4k"),
        (10_000.0, "10k"),
    ] {
        canvas.vline(x(hz), top, bottom, GRID);
        canvas.text(x(hz) - 8, bottom + 10, label, 2, TEXT);
    }
    let draw = |canvas: &mut Canvas, curve: &[(f64, f64)], color: Rgb| {
        for pair in curve.windows(2) {
            if pair[0].1 > -100.0 && pair[1].1 > -100.0 {
                for dy in 0..2 {
                    canvas.line(
                        (x(pair[0].0), y(pair[0].1) + dy),
                        (x(pair[1].0), y(pair[1].1) + dy),
                        color,
                    );
                }
            }
        }
    };
    for pair in range.windows(2) {
        let ((hz0, low0, high0), (hz1, low1, high1)) = (pair[0], pair[1]);
        if low0 <= -100.0 || low1 <= -100.0 {
            continue;
        }
        let (x0, x1) = (x(hz0), x(hz1));
        for px in x0..x1 {
            let t = (px - x0) as f64 / (x1 - x0).max(1) as f64;
            let low = low0 + (low1 - low0) * t;
            let high = high0 + (high1 - high0) * t;
            canvas.vline(px, y(low), y(high), [55, 55, 75]);
        }
    }
    draw(&mut canvas, reference, [150, 150, 160]);
    draw(&mut canvas, project, [255, 150, 40]);
    canvas
}

/// Prepare `reference_compare`: analyze a reference file and a render of the
/// project, and give the differences.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn reference_compare(
    c: &mut Controller,
    path: PathBuf,
    args: &ReferenceArgs,
) -> Result<Task, String> {
    let (range, range_name) = crate::mcp::ears::range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    c.store_plugin_states();
    let renders = folder(c, crate::mcp::ears::files::RENDER_FOLDER)?;
    crate::mcp::ears::files::remove_old_files(&renders, "compare-", ".wav", 2);
    let export: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("compare-{}.wav", next_call())),
            range,
            0.0,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let start = range_ticks(c.project(), c.settings(), range).0;
    let (clock_project, clock_reference) = (clock_at(c, start), clock_at(c, 0.0));
    let (width, height) = size_of(args.image_width, args.image_height);
    let image = args.image.unwrap_or(true);
    Ok(Box::new(move || {
        let listen = |buffer: &AudioBuffer, clock| {
            (analysis::analyze(buffer), hearing::listen(buffer, clock))
        };
        let reference = analysis::read_file(&path, &options)?;
        let (a_ref, h_ref) = listen(&reference, clock_reference);
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let project = analysis::read_file(file, &options)?;
        let (a_pro, h_pro) = listen(&project, clock_project);
        let (t_ref, t_pro) = (tilt(&h_ref), tilt(&h_pro));
        let diff: Vec<(f64, f64)> = t_pro
            .iter()
            .zip(&t_ref)
            .filter(|(p, r)| p.1 > -100.0 && r.1 > -100.0)
            .map(|(p, r)| (p.0, r1(p.1 - r.1)))
            .collect();
        let bands = broad_bands(&diff);
        let mut tone: Vec<String> = bands
            .iter()
            .filter(|(_, d)| d.abs() >= 2.0)
            .map(|(b, d)| {
                format!(
                    "{} dB {} at {b}",
                    r1(d.abs()),
                    if *d > 0.0 { "more" } else { "less" }
                )
            })
            .collect();
        if tone.is_empty() {
            tone.push("The tone balance is within 2 dB of the reference in all bands.".into());
        }
        let width_of = |h: &Hearing| {
            h.detail
                .stereo
                .iter()
                .map(|s| json!({ "band": s.band, "width_percent": s.width_percent }))
                .collect::<Vec<_>>()
        };
        let key = |b: &AudioBuffer| audio_key(&mono(b), f64::from(b.sample_rate()));
        let numbers = |a: &Analysis, h: &Hearing, b: &AudioBuffer| {
            json!({
                "loudness_lufs": a.loudness_lufs,
                "loudness_range_lu": a.loudness_range_lu,
                "true_peak_dbtp": a.true_peak_dbtp,
                "tempo_bpm": a.tempo_bpm,
                "key": key(b).map(|(k, r)| json!({ "name": k, "correlation": r })),
                "stereo": width_of(h),
            })
        };
        let loud = r1(a_pro.loudness_lufs - a_ref.loudness_lufs);
        let lra = r1(a_pro.loudness_range_lu - a_ref.loudness_range_lu);
        let summary = format!(
            "The project is {} LU {} and has {} LU {} loudness range than the reference. Tone (the \
             project against the reference, without the loudness): {}.",
            loud.abs(),
            if loud >= 0.0 { "louder" } else { "quieter" },
            lra.abs(),
            if lra >= 0.0 { "more" } else { "less" },
            tone.join(", ")
        );
        let mut pictures = Pictures::new();
        if image {
            pictures.push((
                "tone".to_owned(),
                curves_picture(
                    "Tone balance - reference (grey) and project (orange)",
                    &t_ref,
                    &t_pro,
                    &[],
                    width,
                    height,
                )
                .png()?,
            ));
        }
        Ok((
            json!({
                "range": range_name,
                "summary": summary,
                "reference": numbers(&a_ref, &h_ref, &reference),
                "project": numbers(&a_pro, &h_pro, &project),
                "difference": {
                    "loudness_lu": loud,
                    "loudness_range_lu": lra,
                    "bands_db": bands.iter().map(|(b, d)| json!({ "band": b, "db": d })).collect::<Vec<_>>(),
                    "third_octaves_db": diff.iter().map(|(hz, d)| json!({ "hz": hz, "db": d })).collect::<Vec<_>>(),
                },
                "note": "The tone curves have their mean from 250 Hz to 4 kHz at 0 dB, so they \
                         compare the balance, not the loudness. Positive dB: the project has more.",
            }),
            pictures,
        ))
    }))
}

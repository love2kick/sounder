//! The stems of a render: their exports, groups and numbers.

use serde_json::{Value, json};
use sounder_io::import::ImportOptions;

use super::Export;
use super::cache::{cache_folder, cached_export, run_exports};
use crate::controller::{Controller, Stem};
use crate::mcp::analysis;
use crate::mcp::hearing::{Hearing, Strip};
use crate::project_io::ExportRange;

/// Give the exports of all stems of the project. A stem whose copy did not
/// change since an earlier call comes from the render cache.
pub(in crate::mcp) fn stem_exports(
    c: &mut Controller,
    range: ExportRange,
    tail: f64,
    leaf: bool,
) -> Result<Vec<(String, Export)>, String> {
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let mut exports = Vec::new();
    for (name, stem) in c.stems_of(leaf) {
        let Some(project) = c.stem_project(stem) else {
            continue;
        };
        exports.push((name, cached_export(c, &dir, project, settings, range, tail)));
    }
    Ok(exports)
}

/// The kind of each stem of [`Controller::stems_of`] and the group of a
/// track inside a group, in the order of the stems.
pub(in crate::mcp) fn stem_groups(
    c: &Controller,
    leaf: bool,
) -> Vec<(&'static str, Option<String>)> {
    let project = c.project();
    c.stems_of(leaf)
        .into_iter()
        .map(|(_, stem)| match stem {
            Stem::Track(id) => {
                let track = project.track(id);
                let kind = if track.is_some_and(|t| t.routing.group) {
                    "group"
                } else {
                    "track"
                };
                let group = track
                    .and_then(|t| t.routing.output)
                    .and_then(|g| project.track(g))
                    .map(|g| g.name.clone());
                (kind, group)
            }
            Stem::Return(_) => ("return", None),
        })
        .collect()
}

/// The note of a stem with most of its energy under 100 Hz.
pub(super) const LOW_SOUND: &str = "low sound: LUFS reads it low";

/// Render the stems and put the list of the stems with their numbers, the
/// table and the note into `value`. With `strip_axis` (a width and the
/// hearing of the mix), give the strip of each stem for a stem panel of that
/// width on the time axis of the mix. `groups` has the kind and the group
/// of each stem.
pub(super) fn stems_answer(
    stems: Vec<(String, Export)>,
    groups: &[(&'static str, Option<String>)],
    options: &ImportOptions,
    strip_axis: Option<(usize, &Hearing)>,
    value: &mut Value,
) -> Result<Vec<(String, Strip)>, String> {
    let mut rows = Vec::new();
    let mut strips = Vec::new();
    for (index, (name, summary)) in run_exports(stems).into_iter().enumerate() {
        let summary = summary?;
        let Some(file) = summary.files.into_iter().next() else {
            continue;
        };
        let buffer = analysis::read_file(&file, options)?;
        if let Some((width, mix)) = strip_axis {
            strips.push((name.clone(), Strip::new(&buffer, width, mix)));
        }
        let energy: f64 = (0..buffer.channel_count())
            .filter_map(|ch| buffer.channel(ch))
            .flat_map(|samples| samples.iter())
            .map(|x| f64::from(*x) * f64::from(*x))
            .sum();
        let (kind, group) = groups.get(index).cloned().unwrap_or(("track", None));
        rows.push((name, file, analysis::analyze(&buffer), energy, kind, group));
    }
    let total: f64 = rows.iter().map(|r| r.3).sum();
    let mut table = String::from(
        "stem | LUFS | RMS dBFS | peak dBFS | share of the mix | strongest band | note\n",
    );
    let stems: Vec<Value> = rows
        .iter()
        .map(|(name, file, a, energy, kind, group)| {
            let share = if total > 0.0 {
                (1_000.0 * energy / total).round() / 10.0
            } else {
                0.0
            };
            let strongest = a
                .bands
                .iter()
                .max_by(|x, y| x.percent.total_cmp(&y.percent))
                .map_or(String::new(), |b| format!("{} ({}%)", b.band, b.percent));
            let low = a.under_100hz_percent > 50.0;
            let note = if low { LOW_SOUND } else { "" };
            table.push_str(&format!(
                "{name} | {} | {} | {} | {share}% | {strongest} | {note}\n",
                a.loudness_lufs, a.rms_dbfs, a.peak_dbfs
            ));
            json!({
                "name": name,
                "kind": kind,
                "group": group,
                "file": file,
                "share_percent": share,
                "loudness_lufs": a.loudness_lufs,
                "rms_dbfs": a.rms_dbfs,
                "peak_dbfs": a.peak_dbfs,
                "under_100hz_percent": a.under_100hz_percent,
                "note": low.then_some(LOW_SOUND),
                "true_peak_dbtp": a.true_peak_dbtp,
                "bands": a.bands,
                "pitch_note": a.pitch_note,
                "stereo_correlation": a.stereo_correlation,
            })
        })
        .collect();
    value["stems"] = Value::Array(stems);
    value["stems_table"] = json!(table);
    value["stems_note"] = json!(
        "Each stem is one track (after its devices, volume and sends) or one return \
         track, without the master effects. A track inside a group (`stems: \"leaf\"`) \
         plays without the devices of its group. The share is the share of the signal \
         energy: low sounds (kick, bass) have much energy. The shares add up to 100 %. \
         LUFS reads a sound with most energy under 100 Hz low: compare such a stem by \
         RMS and peak."
    );
    Ok(strips)
}

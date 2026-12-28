//! The tools `render` and `analyze_file`.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_engine::TrackId;
use sounder_io::import::ImportOptions;

use super::files::{MAX_RENDER_FILES, RENDER_FOLDER, folder, next_call, remove_old_files};
use super::request::{
    HEIGHT, check_render_length, clock_at, range_of, rate_of, request, size_of, tail_of,
};
use super::stems::{stem_exports, stem_groups, stems_answer};
use super::{Export, Pictures, Task};
use crate::controller::{Controller, Stem};
use crate::mcp::analysis;
use crate::mcp::hearing::{self, BarClock, Hearing};
use crate::mcp::paths::unix_seconds;
use crate::mcp::tools::render::{
    AnalyzeArgs, DEFAULT_VIEWS, RenderArgs, RenderContent, StemsArg, StemsMode, View,
};
use crate::project_io::{ExportContent, ExportProgress, ExportSummary, range_ticks};

/// Give the pictures of the input `images` and `views`: the views if given,
/// else the default views with `images`.
fn views_of(images: bool, views: Option<&[View]>) -> Vec<View> {
    match views {
        Some(views) => views.to_vec(),
        None if images => DEFAULT_VIEWS.to_vec(),
        None => Vec::new(),
    }
}

/// Give the height of a stem panel with `stems` stems: the input height,
/// else 72 pixels for each stem, with the limits of the pictures.
fn panel_height(height: Option<u32>, stems: usize) -> usize {
    let default = (98 + 72 * stems as u32).max(HEIGHT.1);
    height.unwrap_or(default).clamp(HEIGHT.1, HEIGHT.2) as usize
}

/// Prepare `render`: the render of the mix or of one track, its analysis,
/// and on request the stems, the numbers over time and the pictures.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn render(
    c: &mut Controller,
    args: RenderArgs,
    progress: Arc<ExportProgress>,
) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    let tail = tail_of(args.tail_seconds, 2.0)?;
    let content = match args.content {
        RenderContent::Mix => ExportContent::Mix,
        RenderContent::SessionClips => ExportContent::SessionClips,
    };
    let views = views_of(args.images, args.views.as_deref());
    let panel = views.contains(&View::StemPanel);
    // The stem panel needs the stems: each track alone if no stems are asked.
    let stems_arg = if panel && !args.stems.on() {
        StemsArg::Mode(StemsMode::Leaf)
    } else {
        args.stems
    };
    let extras = stems_arg.on() || args.detail || !views.is_empty() || args.track.is_some();
    if content == ExportContent::SessionClips && extras {
        return Err(
            "`track`, `stems`, `detail`, `images` and `views` work with the mix only.".into(),
        );
    }
    check_render_length(c, range, content, tail)?;
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "render-", ".wav", MAX_RENDER_FILES - 1);
    // The plugins of the copies start from the current plugin states.
    c.store_plugin_states();
    let settings = *c.settings();
    let (project, what) = match args.track {
        Some(n) => (
            c.stem_project(Stem::Track(TrackId(n)))
                .ok_or_else(|| format!("Track {n} does not exist."))?,
            format!("track {n}"),
        ),
        None => (c.project().clone(), "mix".to_owned()),
    };
    let path = renders.join(format!("render-{}-{}.wav", unix_seconds(), next_call()));
    let main: Export = Box::new(c.export_task_of(
        project,
        settings,
        request(path, range, tail, content),
        progress,
    ));
    let (stem_groups, stems) = if stems_arg.on() {
        let leaf = stems_arg.leaf();
        (stem_groups(c, leaf), stem_exports(c, range, tail, leaf)?)
    } else {
        (Vec::new(), Vec::new())
    };
    let report = RenderReport {
        options: c.import_options(rate_of(c)),
        clock: clock_at(c, range_ticks(c.project(), c.settings(), range).0),
        tempo: settings.tempo,
        what,
        range_name,
        detail: args.detail,
        views,
        size: size_of(args.image_width, args.image_height),
        panel_height: panel_height(args.image_height, stems.len()),
    };
    Ok(Box::new(move || {
        let summary = main()?;
        let mut value = report.answer(&summary);
        let (hearing, mut pictures) = report.listen(&summary, &mut value)?;
        if !stems.is_empty() {
            let mix = hearing.as_ref().filter(|_| panel);
            let strip_axis = mix.map(|mix| (report.size.0, mix));
            let options = &report.options;
            let strips = stems_answer(stems, &stem_groups, options, strip_axis, &mut value)?;
            if let Some(mix) = mix {
                let title = format!("Stem panel - {}", report.range_name);
                let picture = mix.stem_panel(&strips, report.size.0, report.panel_height, &title);
                pictures.push(("stem_panel".to_owned(), picture.png()?));
            }
        }
        Ok((value, pictures))
    }))
}

/// What the answer of `render` tells about the file of the render.
struct RenderReport {
    options: ImportOptions,
    clock: BarClock,
    /// The tempo of the project in BPM.
    tempo: f64,
    /// The mix or the track, for people.
    what: String,
    range_name: String,
    /// Tells if the answer has the numbers over time.
    detail: bool,
    views: Vec<View>,
    /// The width and the height of a picture.
    size: (usize, usize),
    panel_height: usize,
}

impl RenderReport {
    /// Give the analysis of each file and the summary.
    fn answer(&self, summary: &ExportSummary) -> Value {
        let files: Vec<Value> = summary
            .files
            .iter()
            .map(|file| match analysis::analyze_file(file, &self.options) {
                Ok(mut a) => {
                    a.fit_tempo(self.tempo);
                    json!({ "file": file, "analysis": a })
                }
                Err(e) => json!({ "file": file, "error": e }),
            })
            .collect();
        let (what, range) = (&self.what, &self.range_name);
        let line = match files.first().map(|f| &f["analysis"]) {
            Some(a) if a.is_object() => format!(
                "The render of the {what} ({range}, {} s): {} LUFS, peak {} dBFS, RMS {} dBFS.",
                summary.seconds, a["loudness_lufs"], a["peak_dbfs"], a["rms_dbfs"]
            ),
            _ => format!(
                "The render of the {what} ({range}) has {} files.",
                files.len()
            ),
        };
        json!({ "summary": line, "seconds": summary.seconds, "files": files })
    }

    /// Listen to the first file if the input asks for numbers over time or pictures.
    fn listen(
        &self,
        summary: &ExportSummary,
        value: &mut Value,
    ) -> Result<(Option<Hearing>, Pictures), String> {
        let wanted = self.detail || !self.views.is_empty();
        let Some(file) = summary.files.first().filter(|_| wanted) else {
            return Ok((None, Pictures::new()));
        };
        let buffer = analysis::read_file(file, &self.options)?;
        let hearing = hearing::listen(&buffer, self.clock.clone());
        if self.detail {
            value["detail"] = json!(hearing.detail);
        }
        let pictures = pictures_of(
            &hearing,
            &buffer,
            &self.views,
            self.size,
            &self.what,
            &self.range_name,
        )?;
        Ok((Some(hearing), pictures))
    }
}

/// Give the pictures of `views` of a hearing and its `buffer`, without the
/// stem panel (it needs the stems). `size` is the width and the height.
fn pictures_of(
    hearing: &Hearing,
    buffer: &AudioBuffer,
    views: &[View],
    (width, height): (usize, usize),
    what: &str,
    range: &str,
) -> Result<Pictures, String> {
    let mut pictures = Pictures::new();
    for view in views {
        let (name, picture) = match view {
            View::Spectrogram => (
                "spectrogram",
                hearing.spectrogram(width, height, &format!("Spectrogram - {what} - {range}")),
            ),
            View::Loudness => (
                "loudness",
                hearing.loudness_picture(
                    width,
                    height,
                    &format!("Waveform and loudness - {what} - {range}"),
                ),
            ),
            View::LowEnd => (
                "low_end",
                hearing.low_end_picture(
                    buffer,
                    width,
                    height,
                    &format!("Low end 20-300 Hz - {what} - {range}"),
                ),
            ),
            View::StemPanel => continue,
        };
        pictures.push((name.to_owned(), picture.png()?));
    }
    Ok(pictures)
}

/// Prepare `analyze_file` for a file in an allowed folder.
///
/// # Errors
///
/// Gives a message for an incorrect input.
pub fn analyze(c: &Controller, path: PathBuf, args: &AnalyzeArgs) -> Result<Task, String> {
    let options = c.import_options(rate_of(c));
    let start_bar = args.start_bar.unwrap_or(1).max(1);
    if start_bar > sounder_model::MAX_BARS {
        return Err(format!("Bars must be {} or less.", sounder_model::MAX_BARS));
    }
    let timeline = c.tempo_timeline(f64::from(rate_of(c)));
    let clock = clock_at(c, timeline.bar_tick(start_bar));
    let size = size_of(args.image_width, args.image_height);
    let views = views_of(args.images, args.views.as_deref());
    if views.contains(&View::StemPanel) {
        return Err("`stem_panel` works with `render` only.".into());
    }
    let detail = args.detail;
    let tempo = c.settings().tempo;
    Ok(Box::new(move || {
        let buffer = analysis::read_file(&path, &options)?;
        let mut analysis = analysis::analyze(&buffer);
        analysis.fit_tempo(tempo);
        let mut value = json!(analysis);
        let mut pictures = Pictures::new();
        if detail || !views.is_empty() {
            let hearing = hearing::listen(&buffer, clock);
            if detail {
                value["detail"] = json!(hearing.detail);
            }
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            pictures.extend(pictures_of(&hearing, &buffer, &views, size, &name, "file")?);
        }
        Ok((value, pictures))
    }))
}

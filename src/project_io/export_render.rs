//! The render of one file of an export.

use std::fs;
use std::path::Path;

use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::{RenderSettings, render_with};
use sounder_io::export::AudioExport;
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_model::Project;
use sounder_plugin::PluginHost;

use super::export::{EXPORT_CANCELLED, EXPORT_CHANNELS, ExportContext, measure};
use super::export_jobs::ExportJob;
use super::memory::memory_project;

/// What the render of one file gives.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rendered {
    /// The length of the audio in seconds.
    pub(super) seconds: f64,
    /// The highest absolute sample, after the gain.
    pub(super) peak: f32,
}

/// Render one file of an export with `workers` worker threads for its
/// tracks. `meter` gets the samples of the file. `done` gets the part of the
/// file that is done.
///
/// # Errors
///
/// Gives a message if the file cannot be written or the export is
/// cancelled. Then the file is removed.
pub(super) fn render_job(
    project: &Project,
    job: &ExportJob,
    context: &ExportContext<'_>,
    workers: usize,
    mut meter: Option<&mut LoudnessMeter>,
    done: impl FnMut(f32),
) -> Result<Rendered, String> {
    let mut file = create_file(project, job, context)?;
    let mut scaled = Vec::new();
    let mut peak = 0.0_f32;
    let rendered = render_audio(
        job,
        context,
        workers,
        |block| {
            let block = if context.gain == 1.0 {
                block
            } else {
                scaled.clear();
                scaled.extend(block.iter().map(|x| x * context.gain));
                &scaled
            };
            if let Some(meter) = meter.as_deref_mut() {
                measure(meter, block);
            }
            peak = block.iter().fold(peak, |peak, x| peak.max(x.abs()));
            file.write(block)
        },
        done,
    );
    let seconds = match rendered {
        Ok(seconds) => seconds,
        Err(message) => {
            drop(file);
            if context.progress.cancelled() {
                remove_unfinished(&job.path);
            }
            return Err(message);
        }
    };
    finish_file(&job.path, context, file, Ok(()))?;
    Ok(Rendered { seconds, peak })
}

/// Give the message of an error of the file at `path`.
pub(super) fn write_error(path: &Path, error: &std::io::Error) -> String {
    format!("Cannot write {}: {error}", path.display())
}

/// Remove a file that is not complete. A failed removal leaves a broken file,
/// which is no worse than the cancel itself.
fn remove_unfinished(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Make the file of `job` with the format and the tags of the export.
pub(super) fn create_file(
    project: &Project,
    job: &ExportJob,
    context: &ExportContext<'_>,
) -> Result<AudioExport, String> {
    let request = context.request;
    let mp3 = request
        .mp3
        .settings(&job.path, request.content, project, context.settings.tempo);
    AudioExport::create(
        &job.path,
        request.file_type,
        request.format,
        request.dither,
        &mp3,
        context.sample_rate,
        EXPORT_CHANNELS,
    )
    .map_err(|e| write_error(&job.path, &e))
}

/// Finish the file at `path` after the write of its samples gave `written`,
/// or remove it if the export is cancelled.
pub(super) fn finish_file(
    path: &Path,
    context: &ExportContext<'_>,
    file: AudioExport,
    written: std::io::Result<()>,
) -> Result<(), String> {
    if context.progress.cancelled() {
        drop(file);
        remove_unfinished(path);
        return Err(EXPORT_CANCELLED.into());
    }
    written
        .and_then(|()| file.finish())
        .map_err(|e| write_error(path, &e))
}

/// Render the audio of `job` into `sink`, without the gain of `context`.
/// Gives the length in seconds.
///
/// # Errors
///
/// Gives a message for an error of `sink` and for a cancelled export.
pub(super) fn render_audio(
    job: &ExportJob,
    context: &ExportContext<'_>,
    workers: usize,
    mut sink: impl FnMut(&[f32]) -> std::io::Result<()>,
    done: impl FnMut(f32),
) -> Result<f64, String> {
    let (settings, sample_rate) = (context.settings, context.sample_rate);
    let (memory, warnings) =
        memory_project(&job.project, settings.tempo, sample_rate, context.options);
    for warning in &warnings {
        tracing::warn!(warning, "Export");
    }
    let render_settings = RenderSettings {
        sample_rate,
        start: job.start,
        end: job.end,
        tail_seconds: context.request.tail_seconds,
        limiter: job.limiter,
        workers,
    };
    let timeline = memory.song().timeline(
        f64::from(sample_rate),
        settings.tempo,
        settings.time_signature,
    );
    let seconds = (render_settings.range_frames_in(&timeline) + render_settings.tail_frames())
        as f64
        / f64::from(sample_rate);
    // The export has its own plugin instances: the live engine keeps its instances.
    let mut host = PluginHost::new(context.plugins.clone());
    let rendered = render_with(
        &memory,
        settings,
        &render_settings,
        &mut host,
        |block| {
            if context.progress.cancelled() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            sink(block)
        },
        done,
    );
    if context.progress.cancelled() {
        return Err(EXPORT_CANCELLED.into());
    }
    rendered.map_err(|e| write_error(&job.path, &e))?;
    Ok(seconds)
}

/// Decode an exported file and measure its loudness and true peak.
pub(super) fn decoded_loudness(
    path: &Path,
    sample_rate: u32,
    options: &ImportOptions,
) -> Result<sounder_engine::Loudness, String> {
    // The rate of the file: no resampler changes the peaks.
    let options = ImportOptions {
        sample_rate,
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let imported = import_audio_file(path, &options)
        .map_err(|e| format!("Cannot measure {}: {e}", path.display()))?;
    let ImportedSource::Memory(buffer) = imported.source else {
        return Err(format!(
            "Cannot measure {}: no audio in memory.",
            path.display()
        ));
    };
    let left = buffer.channel(0).unwrap_or_default();
    let right = buffer.channel(1).unwrap_or(left);
    Ok(LoudnessMeter::measure(
        left,
        right,
        buffer.sample_rate() as f32,
    ))
}

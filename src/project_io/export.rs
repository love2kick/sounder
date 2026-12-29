//! The export of the mix, the stems and the session clips into files.
//!
//! See [`Exporter`]. It runs in a worker thread, never in the audio thread.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use sounder_core::file_name;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::EngineSettings;
use sounder_io::export::{FileType, WavFormat};
use sounder_io::import::ImportOptions;
use sounder_model::Project;
use sounder_plugin::Catalog;

use super::export_jobs::{ExportJob, export_jobs};
use super::export_render::{
    Rendered, create_file, decoded_loudness, finish_file, render_audio, render_job, write_error,
};
use super::export_request::{ExportContent, ExportRequest};
use super::export_summary::{ExportSummary, silent_pads_warning};
use super::loudness::{self, LoudnessResult, LoudnessTarget, Spool};

/// The sample rate of an export without a running audio output, in Hz.
pub const EXPORT_RATE: u32 = 48_000;

/// The number of output channels of an export.
pub(super) const EXPORT_CHANNELS: u16 = 2;

/// The progress of an export, shared between the export thread and its owner.
#[derive(Debug, Default)]
pub struct ExportProgress {
    /// The part of the work that is done, as `f32` bits from 0 to 1.
    done: AtomicU32,
    /// Tells if the owner asks the export to stop.
    cancel: AtomicBool,
}

impl ExportProgress {
    /// Give the part of the work that is done, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        f32::from_bits(self.done.load(Ordering::Relaxed))
    }

    /// Ask the export to stop. It stops after the current block and removes the
    /// file that it writes.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Tell if the owner asked the export to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Set the part of the work that is done.
    pub(super) fn set(&self, fraction: f32) {
        self.done.store(fraction.to_bits(), Ordering::Relaxed);
    }
}

/// The error text of a cancelled export.
pub const EXPORT_CANCELLED: &str = "The export was cancelled.";

/// The settings that all files of one export share.
pub(super) struct ExportContext<'a> {
    /// The project of the user. Each file renders its own copy with changes.
    pub(super) project: &'a Project,
    pub(super) settings: &'a EngineSettings,
    pub(super) request: &'a ExportRequest,
    /// The render rate in Hz: the rate of the file.
    pub(super) sample_rate: u32,
    pub(super) plugins: &'a Catalog,
    pub(super) options: &'a ImportOptions,
    pub(super) progress: &'a ExportProgress,
    /// The gain of the samples before the file: the MP3 margin, else 1. A
    /// loudness target replaces it.
    pub(super) gain: f32,
    /// The worker threads beside the export thread.
    pub(super) workers: usize,
}

/// What each export needs beside the project: the sample rate, the plugins and the import
/// options. It can go to a worker thread.
#[derive(Clone)]
pub struct Exporter {
    sample_rate: u32,
    plugins: Catalog,
    options: ImportOptions,
}

impl Exporter {
    /// Make an exporter. MP3 files have their own sample rate (see [`ExportRequest::mp3`]).
    pub fn new(sample_rate: u32, plugins: Catalog, options: ImportOptions) -> Self {
        Self {
            sample_rate,
            plugins,
            options,
        }
    }

    /// Export a project with the transport `settings`. The audio of each rendered project loads
    /// into memory first (see [`super::memory::memory_project`]).
    ///
    /// The export uses [`export_threads`] threads: the mix renders its tracks on
    /// all of them, and stems and session clips render that many files at a
    /// time. The bytes of the files are the same with any thread count.
    ///
    /// `progress` gets the part of the work that is done. If its owner cancels
    /// it, the export stops, removes the files that it writes and gives
    /// [`EXPORT_CANCELLED`]. The files that are complete stay.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is empty, there is nothing to export, a
    /// file cannot be written, or the export is cancelled.
    pub fn export(
        &self,
        project: &Project,
        settings: &EngineSettings,
        request: &ExportRequest,
        progress: &ExportProgress,
    ) -> Result<ExportSummary, String> {
        file_name::check_path(&request.path)?;
        // MP3 has only some sample rates: the render runs at the rate of the file.
        let (sample_rate, gain) = match request.file_type {
            FileType::Mp3 if request.target.is_some() => (request.mp3.sample_rate, 1.0),
            FileType::Mp3 => (
                request.mp3.sample_rate,
                sounder_core::level::db_to_gain(-request.mp3.margin()),
            ),
            FileType::Wav | FileType::Flac => (self.sample_rate, 1.0),
        };
        export_in(&ExportContext {
            project,
            settings,
            request,
            sample_rate,
            plugins: &self.plugins,
            options: &self.options,
            progress,
            gain,
            workers: export_threads() - 1,
        })
    }
}

/// Give the number of threads of an export: the physical cores (see
/// [`crate::settings::suggested_threads`]), at least 1. The value of the
/// first call stays: the window asks for it at each frame.
pub fn export_threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| crate::settings::suggested_threads() + 1)
}

/// Export a project like [`Exporter::export`] with the settings of `context`.
pub(super) fn export_in(context: &ExportContext<'_>) -> Result<ExportSummary, String> {
    match (context.request.target, context.request.content) {
        (None, _) => export_files(context, 0.0),
        (Some(_), ExportContent::SessionClips) => Err(
            "A loudness target works for the mix and the stems, not for the session clips.".into(),
        ),
        (Some(target), ExportContent::Mix | ExportContent::Track) => export_mix_to(context, target),
        (Some(target), ExportContent::Stems) => export_stems_to(context, target),
    }
}

/// The part of the progress of an export with a target that the render of the mix takes.
const RENDER_PART: f32 = 0.9;

/// Export the mix with the gain that brings it to `target`.
///
/// The render goes into a temporary file, so the gain, and an encoder that
/// needs a second pass, do not render the song again.
fn export_mix_to(
    context: &ExportContext<'_>,
    target: LoudnessTarget,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let request = context.request;
    let mut jobs = export_jobs(context.project, context.settings, request)?;
    let job = jobs.remove(0);
    let mut spool = Spool::create(&job.path).map_err(|e| write_error(&job.path, &e))?;
    let mut meter = LoudnessMeter::new(context.sample_rate as f32);
    let seconds = render_audio(
        &job,
        context,
        context.workers,
        |block| {
            measure(&mut meter, block);
            spool.write(block)
        },
        |done| context.progress.set(done * RENDER_PART),
    )?;
    let mut gain_db = target.gain_db(&meter.loudness());
    let mut pass = 0;
    let (input, loudness) = loop {
        let input = write_spool(&mut spool, &job, context, gain_db)?;
        // The limit is for the file that the user gets: measure the decoded MP3.
        let loudness = match request.file_type {
            FileType::Mp3 => decoded_loudness(&job.path, context.sample_rate, context.options)?,
            FileType::Wav | FileType::Flac => input,
        };
        match target.correction_db(&loudness, pass) {
            Some(change) if pass + 1 < loudness::MAX_PASSES => gain_db += change,
            _ => break (input, loudness),
        }
        pass += 1;
    };
    context.progress.set(1.0);
    let mp3 = request.file_type == FileType::Mp3;
    Ok(ExportSummary {
        files: vec![job.path],
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
        threads: context.workers + 1,
        loudness: Some(loudness),
        encoder_input: mp3.then_some(input),
        margin_db: 0.0,
        target: Some(LoudnessResult {
            target,
            gain_db,
            loudness,
        }),
        clipped_files: 0,
        silent_pads: silent_pads_warning(context.project),
    })
}

/// Write the file of `job` from the samples of `spool` with the gain `gain_db`. Give the
/// loudness of the samples in the file.
fn write_spool(
    spool: &mut Spool,
    job: &ExportJob,
    context: &ExportContext<'_>,
    gain_db: f32,
) -> Result<sounder_engine::Loudness, String> {
    let gain = sounder_core::level::db_to_gain(gain_db);
    let mut meter = LoudnessMeter::new(context.sample_rate as f32);
    let mut file = create_file(job, context)?;
    let written = spool.read(|block| {
        if context.progress.cancelled() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
        }
        for sample in block.iter_mut() {
            *sample *= gain;
        }
        measure(&mut meter, block);
        file.write(block)
    });
    finish_file(&job.path, context, file, written)?;
    Ok(meter.loudness())
}

/// Export the stems with the gain that brings the mix to `target`: together
/// the stems give the mix with this gain. The mix renders first, without a file.
fn export_stems_to(
    context: &ExportContext<'_>,
    target: LoudnessTarget,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let mix = ExportRequest {
        content: ExportContent::Mix,
        ..context.request.clone()
    };
    let job = export_jobs(context.project, context.settings, &mix)?.remove(0);
    let part = 1.0 / (context.project.tracks().len() + 1) as f32;
    let mut meter = LoudnessMeter::new(context.sample_rate as f32);
    render_audio(
        &job,
        context,
        context.workers,
        |block| {
            measure(&mut meter, block);
            Ok(())
        },
        |done| context.progress.set(done * part),
    )?;
    let before = meter.loudness();
    let gain_db = target.gain_db(&before);
    let context = ExportContext {
        gain: sounder_core::level::db_to_gain(gain_db),
        ..*context
    };
    let summary = export_files(&context, part)?;
    Ok(ExportSummary {
        elapsed: started.elapsed().as_secs_f64(),
        margin_db: 0.0,
        target: Some(LoudnessResult {
            target,
            gain_db,
            loudness: sounder_engine::Loudness {
                integrated: before.integrated + gain_db,
                true_peak: before.true_peak + gain_db,
                ..before
            },
        }),
        ..summary
    })
}

/// Add a block of stereo samples to a loudness meter.
pub(super) fn measure(meter: &mut LoudnessMeter, block: &[f32]) {
    for [left, right] in block.as_chunks::<{ EXPORT_CHANNELS as usize }>().0 {
        meter.process(*left, *right);
    }
}

/// Render and write the files of an export with the gain of `context`.
/// `before` is the part of the progress that is done before the files.
fn export_files(context: &ExportContext<'_>, before: f32) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let request = context.request;
    let jobs = export_jobs(context.project, context.settings, request)?;
    // Only the mix gets a loudness: a stem alone does not tell the loudness of the song.
    let mut meter = (request.content == ExportContent::Mix)
        .then(|| LoudnessMeter::new(context.sample_rate as f32));
    let fractions: Vec<AtomicU32> = jobs.iter().map(|_| AtomicU32::new(0)).collect();
    let report = |index: usize, done: f32| {
        fractions[index].store(done.to_bits(), Ordering::Relaxed);
        let sum: f32 = fractions
            .iter()
            .map(|f| f32::from_bits(f.load(Ordering::Relaxed)))
            .sum();
        let done = sum / jobs.len() as f32;
        context.progress.set(before + (1.0 - before) * done);
    };
    let (results, threads) = if let [job] = jobs.as_slice() {
        let result = render_job(job, context, context.workers, meter.as_mut(), |done| {
            report(0, done);
        });
        (vec![result], context.workers + 1)
    } else {
        render_parallel(&jobs, context, &report)
    };
    let mut files = Vec::new();
    let mut seconds = 0.0;
    let mut clipped_files = 0;
    let float = request.file_type == FileType::Wav && request.format == WavFormat::Float32;
    for (job, result) in jobs.into_iter().zip(results) {
        let rendered = result?;
        seconds += rendered.seconds;
        clipped_files += usize::from(rendered.peak > 1.0 && !float);
        files.push(job.path);
    }
    let input = meter.map(|m| m.loudness());
    let mp3 = request.file_type == FileType::Mp3;
    // The encoder changes the peaks: measure the MP3 that the user gets (D118).
    let decoded = files
        .first()
        .filter(|_| mp3 && input.is_some())
        .and_then(|path| {
            decoded_loudness(path, context.sample_rate, context.options)
                .inspect_err(|message| tracing::warn!(message, "Export"))
                .ok()
        });
    Ok(ExportSummary {
        files,
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
        threads,
        loudness: decoded.or(input),
        encoder_input: decoded.and(input),
        margin_db: if mp3 { request.mp3.margin() } else { 0.0 },
        target: None,
        clipped_files,
        silent_pads: silent_pads_warning(context.project),
    })
}

/// Render `jobs` on `context.workers + 1` threads, each job on one thread.
/// Gives the result of each job in the order of `jobs`, and the thread count.
/// After an error, the jobs that did not start do not run.
fn render_parallel(
    jobs: &[ExportJob],
    context: &ExportContext<'_>,
    report: &(dyn Fn(usize, f32) + Sync),
) -> (Vec<Result<Rendered, String>>, usize) {
    let threads = (context.workers + 1).min(jobs.len());
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let run = || {
        let mut results = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(index) else {
                break;
            };
            let result = render_job(job, context, 0, None, |done| report(index, done));
            failed.fetch_or(result.is_err(), Ordering::Relaxed);
            results.push((index, result));
        }
        results
    };
    let mut results: Vec<Option<Result<Rendered, String>>> = jobs.iter().map(|_| None).collect();
    thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        for handle in handles {
            match handle.join() {
                Ok(done) => {
                    for (index, result) in done {
                        results[index] = Some(result);
                    }
                }
                Err(_) => failed.store(true, Ordering::Relaxed),
            }
        }
    });
    let results = results
        .into_iter()
        .map(|r| r.unwrap_or_else(|| Err("The export stopped after an error.".into())))
        .collect();
    (results, threads)
}

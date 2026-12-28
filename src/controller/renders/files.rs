//! The files of a render: the places of the clips, their tails and one file for each clip.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use sounder_core::buffer::AudioBuffer;
use sounder_engine::EngineSettings;
use sounder_io::export::{FileType, WavExport, WavFormat};
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_model::{Project, TrackModel};

use super::{chrono_stamp, sanitize};
use crate::controller::RenderRegion;
use crate::project_io::{ExportContent, ExportProgress, ExportRange, ExportRequest, Exporter};

/// The longest release tail after a MIDI clip of a frozen or converted
/// track, in seconds: the tail of the instrument and the effects.
pub(super) const TAIL_SECONDS: f64 = 10.0;

/// The level under which the tail after a MIDI clip ends (−90 dBFS).
const TAIL_LEVEL: f32 = 3.2e-5;

/// The names of the files of one render.
pub(super) struct RenderNames {
    folder: PathBuf,
    track: String,
    stamp: String,
}

impl RenderNames {
    /// Make the names for the track `track` in `folder`, and make the folder.
    ///
    /// # Errors
    ///
    /// Gives a message if the folder cannot be made.
    pub(super) fn new(folder: PathBuf, track: &str) -> Result<Self, String> {
        // Two renders in one second must not share a file.
        static RENDERS: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
        let count = RENDERS.fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            folder,
            track: sanitize(track),
            stamp: format!("{}-{count}", chrono_stamp()),
        })
    }

    /// The file of the arrangement.
    pub(super) fn arrangement(&self) -> PathBuf {
        self.folder
            .join(format!("{}-{}.wav", self.track, self.stamp))
    }

    /// The file of the clip in the slot of scene `scene`.
    pub(super) fn slot(&self, scene: usize) -> PathBuf {
        self.folder
            .join(format!("{}-S{}-{}.wav", self.track, scene + 1, self.stamp))
    }
}

/// The work of the thread of a render: one file for each project.
pub(super) struct RenderTask {
    settings: EngineSettings,
    exporter: Exporter,
    /// The import options for the search of the tails.
    options: ImportOptions,
    files: Vec<(Project, PathBuf)>,
    /// The file of the arrangement, or `None`.
    arrangement: Option<PathBuf>,
    pub(super) range: ExportRange,
    /// The tail after the range in seconds.
    pub(super) tail_seconds: f64,
    /// The places of the clips in the arrangement.
    pub(super) regions: Vec<RenderRegion>,
}

impl RenderTask {
    /// Make a task without a file, for the full arrangement and without a tail.
    pub(super) fn new(
        settings: EngineSettings,
        exporter: Exporter,
        options: ImportOptions,
    ) -> Self {
        Self {
            settings,
            exporter,
            options,
            files: Vec::new(),
            arrangement: None,
            range: ExportRange::Arrangement,
            tail_seconds: 0.0,
            regions: Vec::new(),
        }
    }

    /// Render `project` into `file`.
    pub(super) fn add(&mut self, project: Project, file: PathBuf) {
        self.files.push((project, file));
    }

    /// Render `project` into `file`: the file with the regions.
    pub(super) fn add_arrangement(&mut self, project: Project, file: PathBuf) {
        self.arrangement = Some(file.clone());
        self.add(project, file);
    }

    /// The file of the arrangement, or `None`.
    pub(super) fn arrangement(&self) -> Option<&PathBuf> {
        self.arrangement.as_ref()
    }

    /// Write the files. Give the regions with their tails.
    ///
    /// # Errors
    ///
    /// Gives the message of the first file that cannot be written.
    pub(super) fn run(self) -> Result<Vec<RenderRegion>, String> {
        for (project, path) in self.files {
            let request = ExportRequest {
                path,
                file_type: FileType::Wav,
                format: WavFormat::Float32,
                dither: false,
                range: self.range,
                tail_seconds: self.tail_seconds,
                content: ExportContent::Track,
                mp3: Default::default(),
                target: None,
            };
            self.exporter.export(
                &project,
                &self.settings,
                &request,
                &ExportProgress::default(),
            )?;
        }
        match &self.arrangement {
            Some(path) if !self.regions.is_empty() => find_tails(path, self.regions, &self.options),
            _ => Ok(self.regions),
        }
    }
}

/// Give the places of the timeline clips of a track at `tempo` (BPM), with
/// their frames in a render with the tempo map `timeline`: sorted, and the
/// places that overlap joined into one.
pub(super) fn clip_regions(
    track: &TrackModel,
    tempo: f64,
    timeline: &sounder_core::time::TempoTimeline,
) -> Vec<RenderRegion> {
    // The cast is exact for a position in frames.
    let frame = |tick: f64| timeline.ticks_to_samples(tick).round().max(0.0) as u64;
    let mut places: Vec<(f64, f64, &str, Option<u8>)> = track
        .clips
        .iter()
        .map(|clip| {
            (
                clip.start(),
                clip.end(tempo),
                clip.name.as_str(),
                clip.color,
            )
        })
        .collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut regions: Vec<RenderRegion> = Vec::new();
    for (start, end, name, color) in places {
        match regions.last_mut() {
            Some(last) if frame(start) < last.to => last.to = last.to.max(frame(end)),
            _ => regions.push(RenderRegion {
                start,
                name: name.to_owned(),
                color,
                from: frame(start),
                to: frame(end),
                end: frame(end),
                file: None,
                fade_out: 0,
            }),
        }
    }
    regions
}

/// Load the render `path` and give `regions` with the end of each tail: the
/// frame after the last frame over [`TAIL_LEVEL`] after the clip end and
/// before the next clip.
pub(super) fn find_tails(
    path: &Path,
    mut regions: Vec<RenderRegion>,
    options: &ImportOptions,
) -> Result<Vec<RenderRegion>, String> {
    let options = ImportOptions {
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let audio = import_audio_file(path, &options)
        .map_err(|e| format!("Cannot read the render {}: {e}", path.display()))?;
    let ImportedSource::Memory(buffer) = audio.source else {
        return Ok(regions);
    };
    let frames = buffer.frames() as u64;
    let starts: Vec<u64> = regions.iter().map(|r| r.from).collect();
    for (index, region) in regions.iter_mut().enumerate() {
        let limit = starts.get(index + 1).copied().unwrap_or(frames).min(frames);
        region.end = sound_end(&buffer, region.to, limit).max(region.to);
    }
    // One short file for each clip and its tail (D94). Then the long render
    // is not needed.
    let stem = path.with_extension("");
    for (index, region) in regions.iter_mut().enumerate() {
        let file = PathBuf::from(format!("{}-{}.wav", stem.display(), index + 1));
        write_frames(&file, &buffer, region.from, region.end.min(frames))
            .map_err(|e| format!("Cannot write {}: {e}", file.display()))?;
        region.file = Some(file);
    }
    let _ = fs::remove_file(path);
    Ok(regions)
}

/// Write the frames `from..to` of `buffer` to a 32-bit float WAV file.
fn write_frames(path: &Path, buffer: &AudioBuffer, from: u64, to: u64) -> std::io::Result<()> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    // The casts are exact for positions in a buffer in memory.
    let (from, to) = (from as usize, (to as usize).min(buffer.frames()));
    let mut wav = WavExport::create(
        path,
        WavFormat::Float32,
        buffer.sample_rate(),
        channels.len().max(1) as u16,
    )?;
    let mut interleaved = Vec::with_capacity((to.saturating_sub(from)) * channels.len());
    for frame in from..to.max(from) {
        interleaved.extend(channels.iter().map(|c| c[frame]));
    }
    // A clip of no frames still gets a valid file of one silent frame.
    if interleaved.is_empty() {
        interleaved.resize(channels.len().max(1), 0.0);
    }
    wav.write(&interleaved)?;
    wav.finish()
}

/// Give the frame after the last frame over [`TAIL_LEVEL`] in the frames
/// `from..to` of `buffer`, or `from` if all are under it.
fn sound_end(buffer: &AudioBuffer, from: u64, to: u64) -> u64 {
    // The casts are exact for positions in a buffer in memory.
    let (from, to) = (from as usize, (to as usize).min(buffer.frames()));
    let mut end = from;
    for channel in 0..buffer.channel_count() {
        if let Some(samples) = buffer.channel(channel).and_then(|c| c.get(from..to))
            && let Some(last) = samples.iter().rposition(|s| s.abs() > TAIL_LEVEL)
        {
            end = end.max(from + last + 1);
        }
    }
    end as u64
}

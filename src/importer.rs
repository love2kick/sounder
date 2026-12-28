//! The background import of audio files and the disk thread.
//!
//! Imports of one file at one sample rate share one buffer in memory while a
//! clip or a sample keeps it ([`SharedBuffers`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;
use std::time::SystemTime;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::{ClipParams, ClipSource, TrackId};
use sounder_io::disk::DiskStreamer;
use sounder_io::import::{
    ImportError, ImportOptions, ImportedAudio, ImportedSource, import_audio_file,
    import_into_memory,
};
use sounder_model::ClipModel;

use crate::overview::Peaks;
use crate::preview_level::PreviewLevel;

/// The longest reference in seconds: 12 minutes. All of it stays in memory.
pub const MAX_REFERENCE_SECONDS: u32 = 12 * 60;

/// The place of a MIDI clip on the timeline of a track that renders. The
/// render of a freeze becomes one audio clip for each place.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRegion {
    /// The start in ticks.
    pub start: f64,
    /// The name of the clip.
    pub name: String,
    /// The color index of the clip, or `None` for the color of the track.
    pub color: Option<u8>,
    /// The first frame of the clip in the render.
    pub from: u64,
    /// The frame after the clip end in the render.
    pub to: u64,
    /// The frame after the tail: the last frame over the silence level before
    /// the next clip, at least `to`. The render thread finds it.
    pub end: u64,
    /// The short file of the clip and its tail (D94), or `None` before the
    /// render thread writes it. Its frames start at `from`.
    pub file: Option<PathBuf>,
    /// The fade at the end of the audio clip in frames.
    pub fade_out: u32,
}

/// What to do with the result of an import.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    /// Make a new track.
    NewTrack,
    /// Put clips onto the timeline of a track that exists. All clips use the same audio.
    Place {
        /// The track.
        track: TrackId,
        /// The positions of the clips.
        placements: Vec<ClipPlacement>,
        /// Tells if the clips replace the timeline content in their range (a recording).
        replace: bool,
        /// Tells if each clip also goes into a new take lane (a recording).
        /// Then only the last clip goes onto the timeline.
        takes: bool,
    },
    /// Replace the audio of all timeline clips from this file. The engine sample rate changed.
    ReloadClips,
    /// Put the clip into a clip slot (track, scene index).
    Slot {
        /// The track.
        track: TrackId,
        /// The scene index.
        scene: usize,
        /// Tells if the clip repeats until a stop.
        looped: bool,
    },
    /// Replace the clip of a clip slot (track, scene index). The engine sample rate changed.
    ReloadSlot(TrackId, usize),
    /// Put the audio into the sampler of a track, or into a drum machine pad
    /// (track, sample index). A load by the user: one undo step.
    Sample(TrackId, usize),
    /// Put the audio into a sample that has the file already (track, sample
    /// index): a project load, a kit, a relink or a new sample rate. All undo
    /// states get it, with no undo step.
    ReloadSample(TrackId, usize),
    /// Play the audio once through the preview voice of the engine (the browser).
    Preview,
    /// Try the audio at a pad or in a sampler (see [`crate::controller::Try`]).
    Try {
        /// The number of the request: only the newest one counts.
        ticket: u64,
        /// The sample that the try replaces, to measure its loudness, or `None`.
        before: Option<Arc<AudioBuffer>>,
    },
    /// Keep the audio in memory as the reference of the monitor.
    Reference,
    /// Keep the audio as the impulse of the convolution reverbs with this file.
    Impulse,
    /// Put the render of a frozen or converted track onto its audio track,
    /// with no undo step: the render made the step.
    Render {
        /// The audio track.
        track: TrackId,
        /// The scene index, the loop and the MIDI slot that the audio
        /// replaces, or `None` for the timeline.
        slot: Option<(usize, bool, SlotTemplate)>,
        /// The places of the MIDI clips on the timeline: each gets one audio
        /// clip. Empty for one clip from the start (a bounce).
        regions: Vec<RenderRegion>,
    },
    /// Put the audio into all clips and slots of the file: a project load.
    /// The clips have placeholder audio and the settings from the project file.
    Open,
}

/// The MIDI slot that the render of a slot clip replaces: its name, launch
/// settings and mixer envelopes go to the audio slot.
#[derive(Debug, Clone)]
pub struct SlotTemplate(pub Box<sounder_model::SlotModel>);

impl PartialEq for SlotTemplate {
    /// Tell if both are the same slot model in memory: a slot has no `PartialEq`.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(&*self.0, &*other.0)
    }
}

/// The position of a new clip on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipPlacement {
    /// The clip start in ticks.
    pub start: f64,
    /// The clip length in ticks if the clip content repeats, or `None` to play it one time.
    pub loop_length: Option<f64>,
    /// The time in seconds at the start of the audio that the clip does not play.
    pub skip_seconds: f64,
    /// The longest time in seconds that the clip plays, or `None` for all audio.
    pub max_seconds: Option<f64>,
}

impl ClipPlacement {
    /// Give the clip settings for audio of `frames` frames at `sample_rate` Hz.
    pub fn params(&self, frames: u64, sample_rate: u32) -> ClipParams {
        let seconds = |s: f64| (s.max(0.0) * f64::from(sample_rate)).round() as u64;
        let skip = seconds(self.skip_seconds).min(frames);
        let end = self
            .max_seconds
            .map_or(frames, |max| (skip + seconds(max)).min(frames));
        ClipParams {
            looped: self.loop_length.is_some(),
            loop_length: self.loop_length.unwrap_or(0.0),
            source_start: skip,
            source_end: end.max(skip),
            ..ClipParams::full(frames, self.start, sample_rate as f32)
        }
    }
}

/// A function that reads an audio file.
type Decode = fn(&Path, &ImportOptions) -> Result<ImportedAudio, ImportError>;

/// What the monitor shows of a reference.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceFacts {
    /// The integrated loudness in LUFS, or `None` for silence.
    pub loudness: Option<f32>,
    /// The overview of the full file.
    pub peaks: Peaks,
}

impl ReferenceFacts {
    /// Measure a buffer as the reference plays it: a mono file on both sides.
    pub fn measure(buffer: &AudioBuffer) -> Self {
        // The meter works in place: the other measures need a copy of the file.
        let mut meter = LoudnessMeter::new(buffer.sample_rate() as f32);
        for frame in 0..buffer.frames() {
            let (left, right) = buffer.stereo_frame(frame);
            meter.process(left, right);
        }
        let loudness = meter.loudness().integrated;
        Self {
            loudness: loudness.is_finite().then_some(loudness),
            peaks: Peaks::new(buffer),
        }
    }
}

/// Import `path`, or give the buffer of an earlier import of the file at the
/// same sample rate that is still in memory.
///
/// `decode` reads a file that is not in memory.
///
/// With `measure`, audio in memory comes with its level for a preview. The table
/// keeps the level with the buffer.
fn import_shared(
    path: &Path,
    options: &ImportOptions,
    shared: &SharedBuffers,
    decode: Decode,
    measure: bool,
) -> Result<(ImportedAudio, Option<PreviewLevel>), ImportError> {
    // A file system without change times gives `None`: the length still tells most changes.
    let metadata = std::fs::metadata(path).ok();
    let modified = metadata.as_ref().and_then(|m| m.modified().ok());
    let length = metadata.map_or(0, |m| m.len());
    let key = (path.to_owned(), options.sample_rate, modified, length);
    let entry = {
        let mut table = shared.lock().unwrap_or_else(PoisonError::into_inner);
        // Forget the files that no clip keeps. An entry that a worker locks is in use.
        table.retain(|_, entry| {
            entry
                .try_lock()
                .map_or(true, |entry| entry.buffer.strong_count() > 0)
        });
        Arc::clone(table.entry(key).or_default())
    };
    let mut entry = entry.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(buffer) = entry.buffer.upgrade()
        && buffer.frames() as u64 <= options.stream_threshold
    {
        if measure && entry.level.is_none() {
            entry.level = Some(PreviewLevel::measure(&buffer));
        }
        let audio = ImportedAudio {
            source_rate: entry.source_rate,
            sample_rate: entry.sample_rate,
            channels: entry.channels,
            frames: buffer.frames() as u64,
            source: ImportedSource::Memory(buffer),
        };
        return Ok((audio, entry.level));
    }
    let audio = decode(path, options)?;
    let mut level = None;
    if let ImportedSource::Memory(buffer) = &audio.source {
        level = measure.then(|| PreviewLevel::measure(buffer));
        *entry = SharedBuffer {
            level,
            buffer: Arc::downgrade(buffer),
            source_rate: audio.source_rate,
            sample_rate: audio.sample_rate,
            channels: audio.channels,
        };
    }
    Ok((audio, level))
}

/// A finished import.
pub struct ImportDone {
    /// What to do with the result.
    pub kind: ImportKind,
    /// The source file.
    pub path: PathBuf,
    /// The imported audio or the error.
    pub result: Result<ImportedAudio, ImportError>,
    /// The tempo of a loop in BPM for an import onto the timeline or into a slot (see
    /// [`crate::sample_info::loop_tempo`]), or `None`.
    pub loop_tempo: Option<f64>,
    /// The level of the audio for [`ImportKind::Preview`] and [`ImportKind::Try`], or
    /// `None` for the other kinds and for audio that streams from disk.
    pub level: Option<PreviewLevel>,
    /// The level of the sample `before` of [`ImportKind::Try`].
    pub before_level: Option<PreviewLevel>,
    /// The facts of the audio of [`ImportKind::Reference`].
    pub reference: Option<ReferenceFacts>,
}

/// The key of a decoded file: the path, the engine sample rate in Hz, the
/// change time and the length in bytes of the file (a changed file decodes again).
type BufferKey = (PathBuf, u32, Option<SystemTime>, u64);

/// A decoded file in memory: the buffer while a clip or a sample keeps it,
/// and the values of its import.
#[derive(Default)]
struct SharedBuffer {
    buffer: Weak<AudioBuffer>,
    source_rate: Option<u32>,
    sample_rate: u32,
    channels: usize,
    /// The level for a preview, from the first preview of the file.
    level: Option<PreviewLevel>,
}

/// The decoded files in memory by key. A worker locks the entry of its key
/// while it decodes: a second import of the file waits for it and shares the buffer.
type SharedBuffers = Arc<Mutex<HashMap<BufferKey, Arc<Mutex<SharedBuffer>>>>>;

/// The import workers and the disk thread.
pub struct Importer {
    disk: DiskStreamer,
    shared: SharedBuffers,
    done_tx: Sender<ImportDone>,
    done_rx: Receiver<ImportDone>,
    cache_dir: PathBuf,
    stream_threshold_seconds: f64,
    pending: usize,
}

impl Importer {
    /// Set the length in seconds above which new imports stream from disk.
    pub fn set_stream_threshold(&mut self, seconds: f64) {
        self.stream_threshold_seconds = seconds.max(0.0);
    }

    /// Start the disk thread. Imported files longer than `stream_threshold_seconds` stream from disk.
    pub fn new(cache_dir: PathBuf, stream_threshold_seconds: f64) -> io::Result<Self> {
        let (done_tx, done_rx) = mpsc::channel();
        Ok(Self {
            disk: DiskStreamer::start()?,
            shared: SharedBuffers::default(),
            done_tx,
            done_rx,
            cache_dir,
            stream_threshold_seconds,
            pending: 0,
        })
    }

    /// Give the import settings for the engine sample rate `sample_rate` (Hz).
    pub fn options(&self, sample_rate: u32) -> ImportOptions {
        ImportOptions {
            sample_rate,
            cache_dir: self.cache_dir.clone(),
            stream_threshold: (self.stream_threshold_seconds * f64::from(sample_rate)) as u64,
        }
    }

    /// Start an import in a worker thread. [`Importer::poll`] gives the result.
    pub fn start(&mut self, path: PathBuf, kind: ImportKind, sample_rate: u32) {
        let mut options = self.options(sample_rate);
        let mut decode: Decode = import_audio_file;
        if kind == ImportKind::Reference {
            options.stream_threshold = u64::from(MAX_REFERENCE_SECONDS) * u64::from(sample_rate);
            decode = import_into_memory;
        }
        let done_tx = self.done_tx.clone();
        let shared = Arc::clone(&self.shared);
        self.pending += 1;
        thread::spawn(move || {
            let measure = matches!(kind, ImportKind::Preview | ImportKind::Try { .. });
            let before_level = match &kind {
                ImportKind::Try { before, .. } => before.as_deref().map(PreviewLevel::measure),
                _ => None,
            };
            let (result, level) = match import_shared(&path, &options, &shared, decode, measure) {
                Ok((audio, level)) => (Ok(audio), level),
                Err(error) => (Err(error), None),
            };
            let new_clip = matches!(
                kind,
                ImportKind::NewTrack
                    | ImportKind::Slot { .. }
                    | ImportKind::Place {
                        replace: false,
                        takes: false,
                        ..
                    }
            );
            let loop_tempo = match &result {
                Ok(audio) if new_clip => {
                    let seconds = audio.frames as f64 / f64::from(audio.sample_rate.max(1));
                    let buffer = match &audio.source {
                        ImportedSource::Memory(buffer) => Some(buffer.as_ref()),
                        ImportedSource::Stream(_) => None,
                    };
                    crate::sample_info::loop_tempo(&path, seconds, buffer)
                }
                _ => None,
            };
            let reference = match (&kind, &result) {
                (ImportKind::Reference, Ok(audio)) => match &audio.source {
                    ImportedSource::Memory(buffer) => Some(ReferenceFacts::measure(buffer)),
                    ImportedSource::Stream(_) => None,
                },
                _ => None,
            };
            // The receiver is gone only when Sounder stops.
            let _ = done_tx.send(ImportDone {
                kind,
                path,
                result,
                loop_tempo,
                level,
                before_level,
                reference,
            });
        });
    }

    /// Give the next finished import, or `None`.
    pub fn poll(&mut self) -> Option<ImportDone> {
        let done = self.done_rx.try_recv().ok()?;
        self.pending -= 1;
        Some(done)
    }

    /// The number of imports in progress.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// Make a clip for imported audio. `params` `None` gives the full file at tick 0.
    ///
    /// # Errors
    ///
    /// Gives an error if the cache file of a stream cannot be opened.
    pub fn clip(&self, audio: &ImportedAudio, params: Option<ClipParams>) -> io::Result<ClipModel> {
        let source = match &audio.source {
            ImportedSource::Memory(buffer) => ClipSource::Memory(Arc::clone(buffer)),
            ImportedSource::Stream(file) => ClipSource::Stream(self.disk.open(file)?),
        };
        let params =
            params.unwrap_or_else(|| ClipParams::full(audio.frames, 0.0, audio.sample_rate as f32));
        Ok(ClipModel {
            source,
            sample_rate: audio.sample_rate,
            params,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_audio(sample_rate: u32, frames: usize) -> ImportedAudio {
        ImportedAudio {
            source_rate: Some(sample_rate),
            sample_rate,
            channels: 1,
            frames: frames as u64,
            source: ImportedSource::Memory(Arc::new(AudioBuffer::new(
                sample_rate,
                vec![vec![0.0; frames]],
            ))),
        }
    }

    #[test]
    fn clip_without_params_plays_full_file_at_start() {
        let importer = Importer::new(sounder_test_dir::process_dir().join("cache"), 60.0).unwrap();
        let clip = importer.clip(&memory_audio(44_100, 1_000), None).unwrap();
        assert_eq!(clip.sample_rate, 44_100);
        assert_eq!(clip.params.start, 0.0);
        assert_eq!(clip.params.source_end, 1_000);
        assert!(matches!(clip.source, ClipSource::Memory(_)));
    }

    #[test]
    fn placement_gives_looped_clip_at_start() {
        let placement = ClipPlacement {
            start: 3_840.0,
            loop_length: Some(7_680.0),
            skip_seconds: 0.0,
            max_seconds: None,
        };
        let params = placement.params(88_200, 44_100);
        assert_eq!(params.start, 3_840.0);
        assert!(params.looped);
        assert_eq!(params.loop_length, 7_680.0);
        assert_eq!(params.source_end, 88_200);

        let one_time = ClipPlacement {
            loop_length: None,
            ..placement
        };
        assert!(!one_time.params(88_200, 44_100).looped);
        let skipped = ClipPlacement {
            skip_seconds: 0.5,
            ..one_time
        };
        assert_eq!(skipped.params(88_200, 44_100).source_start, 22_050);
    }

    /// Import `path` at 48 kHz and give the result.
    fn import(importer: &mut Importer, path: &Path) -> ImportedAudio {
        import_as(importer, path, ImportKind::Preview).0
    }

    /// Import `path` at 48 kHz for `kind` and give the result with the level.
    fn import_as(
        importer: &mut Importer,
        path: &Path,
        kind: ImportKind,
    ) -> (ImportedAudio, Option<PreviewLevel>) {
        importer.start(path.to_owned(), kind, 48_000);
        let start = std::time::Instant::now();
        loop {
            if let Some(done) = importer.poll() {
                return (done.result.unwrap(), done.level);
            }
            assert!(start.elapsed().as_secs() < 20, "the import hangs");
            thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn buffer(audio: &ImportedAudio) -> &Arc<AudioBuffer> {
        match &audio.source {
            ImportedSource::Memory(buffer) => buffer,
            ImportedSource::Stream(_) => panic!("a stream"),
        }
    }

    #[test]
    fn imports_of_one_file_share_one_buffer_while_a_clip_keeps_it() {
        let mut importer =
            Importer::new(sounder_test_dir::process_dir().join("cache"), 60.0).unwrap();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
        let first = import(&mut importer, &path);
        let second = import(&mut importer, &path);
        assert!(Arc::ptr_eq(buffer(&first), buffer(&second)));
        assert_eq!(
            (
                first.source_rate,
                first.sample_rate,
                first.channels,
                first.frames
            ),
            (
                second.source_rate,
                second.sample_rate,
                second.channels,
                second.frames
            )
        );
        // Without a clip that keeps it, the next import decodes the file again.
        let old = Arc::downgrade(buffer(&first));
        drop((first, second));
        let again = import(&mut importer, &path);
        assert!(old.upgrade().is_none());
        assert_eq!(Arc::strong_count(buffer(&again)), 1);
        let entries = importer.shared.lock().unwrap().len();
        assert_eq!(entries, 1);
    }

    /// LS-2: only a preview measures its audio, also when a clip has the buffer.
    #[test]
    fn a_preview_comes_with_its_level() {
        let mut importer =
            Importer::new(sounder_test_dir::process_dir().join("cache"), 60.0).unwrap();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/kick.wav");
        let (clip, none) = import_as(&mut importer, &path, ImportKind::NewTrack);
        assert_eq!(none, None);
        let (preview, level) = import_as(&mut importer, &path, ImportKind::Preview);
        assert!(Arc::ptr_eq(buffer(&clip), buffer(&preview)));
        assert_eq!(level, Some(PreviewLevel::measure(buffer(&clip))));
        drop((clip, preview));
        let (_, again) = import_as(&mut importer, &path, ImportKind::Preview);
        assert_eq!(again, level);
        importer.set_stream_threshold(0.01);
        let (_, stream) = import_as(&mut importer, &path, ImportKind::Preview);
        assert_eq!(stream, None);
    }

    #[test]
    fn clip_keeps_given_params() {
        let importer = Importer::new(sounder_test_dir::process_dir().join("cache"), 60.0).unwrap();
        let params = ClipParams {
            start: 960.0,
            ..ClipParams::full(500, 0.0, 48_000.0)
        };
        let clip = importer
            .clip(&memory_audio(48_000, 1_000), Some(params))
            .unwrap();
        assert_eq!(clip.params, params);
    }
}

//! The tracks of the session and the background import of audio files.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use sounder_engine::{AudioTrack, ClipParams, ClipPlayer, ClipSource, TrackId};
use sounder_io::disk::DiskStreamer;
use sounder_io::import::{
    ImportError, ImportOptions, ImportedAudio, ImportedSource, import_audio_file,
};

/// What to do with the result of an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// Make a new track.
    NewTrack,
    /// Replace the audio of a track. The engine sample rate changed.
    Reload(TrackId),
}

/// A finished import.
pub struct ImportDone {
    /// What to do with the result.
    pub kind: ImportKind,
    /// The source file.
    pub path: PathBuf,
    /// The imported audio or the error.
    pub result: Result<ImportedAudio, ImportError>,
}

/// One track of the session, as the UI thread keeps it.
pub struct TrackEntry {
    /// The track ID.
    pub id: TrackId,
    /// The file name for people.
    pub name: String,
    /// The source file.
    pub path: PathBuf,
    /// The sample rate of the imported audio in Hz.
    pub sample_rate: u32,
    /// The audio in memory or the stream cache.
    pub source: ClipSource,
    /// The clip settings.
    pub params: ClipParams,
    /// The track gain as a linear gain.
    pub gain: f32,
}

impl TrackEntry {
    /// Make a new engine track with the audio and the settings of this entry.
    pub fn engine_track(&self) -> Box<AudioTrack> {
        let rate = self.sample_rate as f32;
        let player = ClipPlayer::new(self.source.clone(), self.params, rate);
        Box::new(AudioTrack::new(self.id, player, self.gain, rate))
    }

    /// The length of the audio in seconds.
    pub fn duration_seconds(&self) -> f64 {
        self.source.frames() as f64 / f64::from(self.sample_rate)
    }
}

/// The tracks, the disk thread and the import workers.
pub struct Tracks {
    entries: Vec<TrackEntry>,
    next_id: u32,
    disk: DiskStreamer,
    done_tx: Sender<ImportDone>,
    done_rx: Receiver<ImportDone>,
    cache_dir: PathBuf,
    stream_threshold_seconds: f64,
    pending: usize,
}

impl Tracks {
    /// Start the disk thread. Imported files longer than `stream_threshold_seconds` stream from disk.
    pub fn new(cache_dir: PathBuf, stream_threshold_seconds: f64) -> io::Result<Self> {
        let (done_tx, done_rx) = mpsc::channel();
        Ok(Self {
            entries: Vec::new(),
            next_id: 1,
            disk: DiskStreamer::start()?,
            done_tx,
            done_rx,
            cache_dir,
            stream_threshold_seconds,
            pending: 0,
        })
    }

    /// Start an import in a worker thread. [`Tracks::poll_import`] gives the result.
    pub fn start_import(&mut self, path: PathBuf, kind: ImportKind, sample_rate: u32) {
        let options = ImportOptions {
            sample_rate,
            cache_dir: self.cache_dir.clone(),
            stream_threshold: (self.stream_threshold_seconds * f64::from(sample_rate)) as u64,
        };
        let done_tx = self.done_tx.clone();
        self.pending += 1;
        thread::spawn(move || {
            let result = import_audio_file(&path, &options);
            // The receiver is gone only when Sounder stops.
            let _ = done_tx.send(ImportDone { kind, path, result });
        });
    }

    /// Give the next finished import, or `None`.
    pub fn poll_import(&mut self) -> Option<ImportDone> {
        let done = self.done_rx.try_recv().ok()?;
        self.pending -= 1;
        Some(done)
    }

    /// The number of imports in progress.
    pub fn pending_imports(&self) -> usize {
        self.pending
    }

    /// Add a track with imported audio. The clip starts at tick 0.
    ///
    /// # Errors
    ///
    /// Gives an error if the cache file of a stream cannot be opened.
    pub fn add(&mut self, path: &Path, audio: ImportedAudio) -> io::Result<&TrackEntry> {
        let source = self.clip_source(&audio)?;
        let params = ClipParams::full(audio.frames, 0.0, audio.sample_rate as f32);
        let id = TrackId(self.next_id);
        self.next_id += 1;
        self.entries.push(TrackEntry {
            id,
            name: path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            path: path.to_owned(),
            sample_rate: audio.sample_rate,
            source,
            params,
            gain: 1.0,
        });
        Ok(&self.entries[self.entries.len() - 1])
    }

    /// Replace the audio of a track after a sample rate change.
    ///
    /// The frame values of the clip settings change by the rate ratio. The
    /// positions in ticks do not change. Gives `None` if the track does not exist.
    ///
    /// # Errors
    ///
    /// Gives an error if the cache file of a stream cannot be opened.
    pub fn replace_audio(
        &mut self,
        id: TrackId,
        audio: ImportedAudio,
    ) -> io::Result<Option<&TrackEntry>> {
        let source = self.clip_source(&audio)?;
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        let ratio = f64::from(audio.sample_rate) / f64::from(entry.sample_rate);
        let scale = |frames: u64| (frames as f64 * ratio).round() as u64;
        let params = &mut entry.params;
        params.source_start = scale(params.source_start);
        params.source_end = scale(params.source_end).min(audio.frames);
        params.fade_in = scale(u64::from(params.fade_in)) as u32;
        params.fade_out = scale(u64::from(params.fade_out)) as u32;
        entry.sample_rate = audio.sample_rate;
        entry.source = source;
        Ok(Some(entry))
    }

    /// Remove a track. Gives the removed entry.
    pub fn remove(&mut self, id: TrackId) -> Option<TrackEntry> {
        let index = self.entries.iter().position(|e| e.id == id)?;
        Some(self.entries.remove(index))
    }

    /// The track with the ID `id`.
    pub fn get_mut(&mut self, id: TrackId) -> Option<&mut TrackEntry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// All tracks in the order of creation.
    pub fn iter(&self) -> impl Iterator<Item = &TrackEntry> {
        self.entries.iter()
    }

    /// Make the clip source: the buffer in memory, or a new stream cache from the disk thread.
    fn clip_source(&self, audio: &ImportedAudio) -> io::Result<ClipSource> {
        match &audio.source {
            ImportedSource::Memory(buffer) => Ok(ClipSource::Memory(Arc::clone(buffer))),
            ImportedSource::Stream(file) => self.disk.open(file).map(ClipSource::Stream),
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::buffer::AudioBuffer;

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

    fn tracks() -> Tracks {
        Tracks::new(std::env::temp_dir().join("sounder-test-tracks"), 60.0).unwrap()
    }

    #[test]
    fn new_tracks_get_increasing_ids() {
        let mut tracks = tracks();
        let first = tracks
            .add(Path::new("/a/kick.wav"), memory_audio(48_000, 100))
            .unwrap()
            .id;
        let second = tracks
            .add(Path::new("/a/snare.wav"), memory_audio(48_000, 100))
            .unwrap()
            .id;
        assert_eq!((first, second), (TrackId(1), TrackId(2)));
        assert_eq!(tracks.iter().next().unwrap().name, "kick.wav");
    }

    #[test]
    fn reload_scales_frame_values_and_keeps_ticks() {
        let mut tracks = tracks();
        let id = tracks
            .add(Path::new("/a/loop.wav"), memory_audio(48_000, 48_000))
            .unwrap()
            .id;
        let entry = tracks.get_mut(id).unwrap();
        entry.params.start = 3_840.0;
        entry.params.source_start = 24_000;
        entry.params.fade_in = 480;

        let entry = tracks
            .replace_audio(id, memory_audio(44_100, 44_100))
            .unwrap()
            .unwrap();
        assert_eq!(entry.sample_rate, 44_100);
        assert_eq!(entry.params.start, 3_840.0);
        assert_eq!(entry.params.source_start, 22_050);
        assert_eq!(entry.params.source_end, 44_100);
        assert_eq!(entry.params.fade_in, 441);
    }

    #[test]
    fn reload_of_removed_track_gives_none() {
        let mut tracks = tracks();
        let id = tracks
            .add(Path::new("/a/x.wav"), memory_audio(48_000, 10))
            .unwrap()
            .id;
        assert!(tracks.remove(id).is_some());
        assert!(
            tracks
                .replace_audio(id, memory_audio(44_100, 10))
                .unwrap()
                .is_none()
        );
    }
}

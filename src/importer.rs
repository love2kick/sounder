//! The background import of audio files and the disk thread.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use sounder_engine::{ClipParams, ClipSource, TrackId};
use sounder_io::disk::DiskStreamer;
use sounder_io::import::{
    ImportError, ImportOptions, ImportedAudio, ImportedSource, import_audio_file,
};
use sounder_model::ClipModel;

/// What to do with the result of an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// Make a new track.
    NewTrack,
    /// Replace the clip of a track. The engine sample rate changed.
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

/// The import workers and the disk thread.
pub struct Importer {
    disk: DiskStreamer,
    done_tx: Sender<ImportDone>,
    done_rx: Receiver<ImportDone>,
    cache_dir: PathBuf,
    stream_threshold_seconds: f64,
    pending: usize,
}

impl Importer {
    /// Start the disk thread. Imported files longer than `stream_threshold_seconds` stream from disk.
    pub fn new(cache_dir: PathBuf, stream_threshold_seconds: f64) -> io::Result<Self> {
        let (done_tx, done_rx) = mpsc::channel();
        Ok(Self {
            disk: DiskStreamer::start()?,
            done_tx,
            done_rx,
            cache_dir,
            stream_threshold_seconds,
            pending: 0,
        })
    }

    /// Start an import in a worker thread. [`Importer::poll`] gives the result.
    pub fn start(&mut self, path: PathBuf, kind: ImportKind, sample_rate: u32) {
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

    #[test]
    fn clip_without_params_plays_full_file_at_start() {
        let importer =
            Importer::new(std::env::temp_dir().join("sounder-test-importer"), 60.0).unwrap();
        let clip = importer.clip(&memory_audio(44_100, 1_000), None).unwrap();
        assert_eq!(clip.sample_rate, 44_100);
        assert_eq!(clip.params.start, 0.0);
        assert_eq!(clip.params.source_end, 1_000);
        assert!(matches!(clip.source, ClipSource::Memory(_)));
    }

    #[test]
    fn clip_keeps_given_params() {
        let importer =
            Importer::new(std::env::temp_dir().join("sounder-test-importer"), 60.0).unwrap();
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

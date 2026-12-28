//! A copy of a project with all its audio in memory.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::ClipSource;
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_model::{ClipModel, Project, SlotClip, TimelineContent};

/// Give a copy of the project with all arrangement audio in memory at `sample_rate` Hz.
///
/// Streamed clips, placeholder clips (missing or not loaded files), clips at
/// another sample rate and sampler samples get their audio from their files
/// again. Warped clips get the time-stretch for `tempo`. Gives also a message
/// for each file that cannot be loaded: its clips stay silent.
pub fn memory_project(
    project: &Project,
    tempo: f64,
    sample_rate: u32,
    options: &ImportOptions,
) -> (Project, Vec<String>) {
    let needs_load = |clip: &ClipModel| {
        clip.sample_rate != sample_rate
            || clip.source.is_placeholder()
            || matches!(clip.source, ClipSource::Stream(_))
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for track in project.tracks() {
        for clip in &track.clips {
            if let (TimelineContent::Audio(audio), Some(file)) = (&clip.content, &clip.file)
                && needs_load(&audio.clip)
                && !files.contains(file)
            {
                files.push(file.clone());
            }
        }
        for sample in track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten())
        {
            if (sample.buffer.frames() == 0 || sample.buffer.sample_rate() != sample_rate)
                && let Some(file) = &sample.file
                && !files.contains(file)
            {
                files.push(file.clone());
            }
        }
    }

    let options = ImportOptions {
        sample_rate,
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let (loaded, mut warnings) = load_files(&files, &options);
    let mut copy = project.clone();
    let timeline = project.song().timeline(48_000.0, tempo, Default::default());
    for clip in copy.clips_mut() {
        let start = clip.start();
        let TimelineContent::Audio(audio) = &mut clip.content else {
            continue;
        };
        if let Some(buffer) = clip.file.as_ref().and_then(|f| loaded.get(f)) {
            let ratio = f64::from(sample_rate) / f64::from(audio.clip.sample_rate);
            audio.clip = ClipModel {
                source: ClipSource::Memory(Arc::clone(buffer)),
                sample_rate,
                params: audio.clip.params.rescaled(ratio, buffer.frames() as u64),
            };
            audio.stretched = None;
        }
        let ClipSource::Memory(original) = &audio.clip.source else {
            continue;
        };
        let tempo = audio.clip_tempo(&timeline, start);
        let ready = audio.is_rendered(&tempo)
            && audio
                .stretched
                .as_ref()
                .is_some_and(|s| matches!(s.source, ClipSource::Memory(_)));
        if audio.needs_render() && !ready && original.frames() > 0 {
            let original = Arc::clone(original);
            audio.stretched = Some(crate::warp_render::render(audio, &original, &tempo));
        }
    }
    let ids: Vec<_> = copy.tracks().iter().map(|t| t.id).collect();
    for id in ids {
        let Some(track) = copy.track_mut(id) else {
            continue;
        };
        for sample in track
            .instrument
            .iter_mut()
            .flat_map(|i| i.samples.iter_mut().flatten())
        {
            if let Some(buffer) = sample.file.as_ref().and_then(|f| loaded.get(f)) {
                sample.buffer = Arc::clone(buffer);
            }
        }
        // The export plays the arrangement only: the clip slots are not needed.
        for slot in track.slots.iter_mut().flatten() {
            if let SlotClip::Audio(audio) = &mut slot.clip
                && matches!(audio.clip.source, ClipSource::Stream(_))
            {
                audio.clip.source = ClipSource::placeholder(audio.clip.sample_rate);
                audio.stretched = None;
            }
        }
    }
    warnings.sort();
    (copy, warnings)
}

/// Import files into memory, in parallel. Gives the buffers and a message for each error.
fn load_files(
    files: &[PathBuf],
    options: &ImportOptions,
) -> (HashMap<PathBuf, Arc<AudioBuffer>>, Vec<String>) {
    let workers = thread::available_parallelism().map_or(2, |n| n.get());
    let mut loaded = HashMap::new();
    let mut errors = Vec::new();
    for group in files.chunks(workers) {
        let results: Vec<_> = thread::scope(|scope| {
            let handles: Vec<_> = group
                .iter()
                .map(|file| scope.spawn(move || (file, import_audio_file(file, options))))
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (file, result) in results {
            match result.map(|audio| audio.source) {
                Ok(ImportedSource::Memory(buffer)) => {
                    loaded.insert(file.clone(), buffer);
                }
                Ok(ImportedSource::Stream(_)) => {
                    errors.push(format!("{} did not load into memory.", file.display()));
                }
                Err(error) => errors.push(format!(
                    "Cannot load {}: {error}. Its clips are silent.",
                    file.display()
                )),
            }
        }
    }
    (loaded, errors)
}

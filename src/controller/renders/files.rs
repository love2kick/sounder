//! The files of a render: the places of the clips, their tails and one file for each clip.

use std::path::{Path, PathBuf};

use sounder_model::TrackModel;

use crate::controller::RenderRegion;

/// The longest release tail after a MIDI clip of a frozen or converted
/// track, in seconds: the tail of the instrument and the effects.
pub(super) const TAIL_SECONDS: f64 = 10.0;

/// The level under which the tail after a MIDI clip ends (−90 dBFS).
const TAIL_LEVEL: f32 = 3.2e-5;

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
    options: &sounder_io::import::ImportOptions,
) -> Result<Vec<RenderRegion>, String> {
    let options = sounder_io::import::ImportOptions {
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let audio = sounder_io::import::import_audio_file(path, &options)
        .map_err(|e| format!("Cannot read the render {}: {e}", path.display()))?;
    let sounder_io::import::ImportedSource::Memory(buffer) = audio.source else {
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
    let _ = std::fs::remove_file(path);
    Ok(regions)
}

/// Write the frames `from..to` of `buffer` to a 32-bit float WAV file.
fn write_frames(
    path: &Path,
    buffer: &sounder_core::buffer::AudioBuffer,
    from: u64,
    to: u64,
) -> std::io::Result<()> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    // The casts are exact for positions in a buffer in memory.
    let (from, to) = (from as usize, (to as usize).min(buffer.frames()));
    let mut wav = sounder_io::export::WavExport::create(
        path,
        sounder_io::export::WavFormat::Float32,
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
fn sound_end(buffer: &sounder_core::buffer::AudioBuffer, from: u64, to: u64) -> u64 {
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

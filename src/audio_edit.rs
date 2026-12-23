//! Offline audio edits of timeline clips: consolidate, slice, drum
//! conversion and the quantize of audio.
//!
//! The functions work on a copy of the clips and give new audio. They
//! allocate: the controller calls them in the UI thread for short clips, or
//! in a worker thread.

use std::io;
use std::path::Path;

use sounder_core::buffer::AudioBuffer;
use sounder_core::midi::ControlPoint;
use sounder_dsp::onset;
use sounder_engine::{ClipPlayer, TransportFrame};
use sounder_io::export::{WavExport, WavFormat};
use sounder_model::{
    AudioTimelineClip, FULL_CHANCE, MidiClip, Note, TimelineClip, TimelineContent, WarpMarker,
    frames_per_tick,
};

/// The time before the range that the players run first, so their declick
/// ramp ends before the range starts. In frames.
const PRE_ROLL: usize = 512;

/// The most slices of a sample: one for each drum machine pad.
pub const MAX_SLICES: usize = sounder_model::DRUM_PADS;

/// The first note of the slices: the first pad of the drum machine.
pub const FIRST_SLICE_NOTE: u8 = 36;

/// How to cut a sample into slices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliceMode {
    /// At the transients.
    Transients,
    /// At a grid of this many ticks.
    Grid(f64),
}

/// Give the audio of the audio clips of a track from `start` to `end` ticks,
/// as the engine plays it, at `rate` Hz and `tempo` BPM.
///
/// Clips with another sample rate are silent. The output is stereo.
pub fn render_range(
    clips: &[TimelineClip],
    start: f64,
    end: f64,
    rate: u32,
    tempo: f64,
) -> AudioBuffer {
    let spt = frames_per_tick(rate, tempo);
    let frames = ((end - start) * spt).round().max(0.0) as usize;
    let mut left = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    for clip in clips {
        let TimelineContent::Audio(audio) = &clip.content else {
            continue;
        };
        if clip.start() >= end || clip.end(tempo) <= start {
            continue;
        }
        let model = audio.playback();
        if model.sample_rate != rate {
            continue;
        }
        let mut player = ClipPlayer::new(model.source, model.params, rate as f32);
        for n in 0..PRE_ROLL + frames {
            let position = start + (n as f64 - PRE_ROLL as f64) / spt;
            let frame = TransportFrame {
                playing: true,
                position,
                generation: 0,
                samples_per_tick: spt,
                loop_start: None,
                read_ahead: 0.0,
                tempo_generation: 0,
            };
            let (l, r) = player.next_frame(&frame);
            if let Some(i) = n.checked_sub(PRE_ROLL) {
                left[i] += l;
                right[i] += r;
            }
        }
    }
    AudioBuffer::new(rate, vec![left, right])
}

/// Give one MIDI clip with the notes of the MIDI clips from `start` to `end`
/// ticks, as they play (loops repeat). Notes and controller values that start
/// in the range stay.
pub fn merge_midi(clips: &[TimelineClip], start: f64, end: f64, tempo: f64) -> MidiClip {
    let mut notes = Vec::new();
    let mut controls = Vec::new();
    for clip in clips {
        let TimelineContent::Midi(midi) = &clip.content else {
            continue;
        };
        let content = midi.clip.length().max(1.0);
        let loop_start = midi.clip.loop_start();
        let (clip_start, clip_end) = (clip.start(), clip.end(tempo).min(end));
        // Each pass: the content tick 0 is at `pass_start`. The passes after
        // the first play only the loop range, from the loop start.
        let mut pass_start = clip_start - midi.offset;
        let mut first = 0.0;
        while pass_start + first < clip_end {
            for note in midi.clip.notes().iter().filter(|n| n.start >= first) {
                let at = pass_start + note.start;
                if at >= clip_start.max(start) && at < clip_end {
                    notes.push(Note {
                        start: at - start,
                        ..*note
                    });
                }
            }
            for control in midi.clip.controls().iter().filter(|c| c.tick >= first) {
                let at = pass_start + control.tick;
                if at >= clip_start.max(start) && at < clip_end {
                    controls.push(ControlPoint {
                        tick: at - start,
                        ..*control
                    });
                }
            }
            if !midi.clip.looped {
                break;
            }
            pass_start += content - first;
            if first == 0.0 {
                // The second pass plays the loop range right after the content end.
                pass_start -= loop_start;
                first = loop_start;
            }
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    MidiClip::new(notes, end - start, false).with_controls(controls)
}

/// Give the start frames of the slices of the source content of `audio` (in
/// source frames), at most [`MAX_SLICES`]. The first slice starts at the content start.
pub fn slice_points(
    audio: &AudioTimelineClip,
    buffer: &AudioBuffer,
    mode: SliceMode,
    tempo: f64,
) -> Vec<u64> {
    let params = audio.clip.params;
    let (first, last) = (params.source_start, params.source_end);
    let mut points = vec![first];
    match mode {
        SliceMode::Transients => {
            points.extend(
                onset::transients(buffer, crate::warp_render::BEATS_SENSITIVITY)
                    .into_iter()
                    .filter(|&t| t > first && t < last),
            );
        }
        SliceMode::Grid(ticks) => {
            let first_tick = audio.tick_of(first as f64, tempo);
            let mut tick = first_tick + ticks;
            while tick < audio.tick_of(last as f64, tempo) {
                points.push(audio.frame_of(tick, tempo).round() as u64);
                tick += ticks;
            }
        }
    }
    points.truncate(MAX_SLICES);
    points
}

/// Give the audio of each slice: from each point to the next (the last to `end`).
pub fn slices(buffer: &AudioBuffer, points: &[u64], end: u64) -> Vec<AudioBuffer> {
    points
        .iter()
        .enumerate()
        .map(|(index, &from)| {
            let to = points.get(index + 1).copied().unwrap_or(end) as usize;
            let channels = (0..buffer.channel_count())
                .filter_map(|c| buffer.channel(c))
                .map(|c| c[(from as usize).min(c.len())..to.min(c.len())].to_vec())
                .collect();
            AudioBuffer::new(buffer.sample_rate(), channels)
        })
        .collect()
}

/// Give a MIDI clip that plays the slices at their places: slice `i` is note
/// [`FIRST_SLICE_NOTE`] + `i`. `length` is the clip length in ticks.
pub fn slice_clip(audio: &AudioTimelineClip, points: &[u64], length: f64, tempo: f64) -> MidiClip {
    let first_tick = audio.tick_of(points.first().copied().unwrap_or(0) as f64, tempo);
    let starts: Vec<f64> = points
        .iter()
        .map(|&p| audio.tick_of(p as f64, tempo) - first_tick)
        .collect();
    let notes = starts
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let next = starts.get(index + 1).copied().unwrap_or(length);
            Note {
                start,
                length: (next - start).max(1.0),
                pitch: FIRST_SLICE_NOTE + index as u8,
                velocity: 100,
                chance: FULL_CHANCE,
                ..Default::default()
            }
        })
        .collect();
    MidiClip::new(notes, length, false)
}

/// Give a MIDI clip with the drum hits of the source content of `audio`, with
/// General MIDI drum notes. `length` is the clip length in ticks.
pub fn drum_clip(
    audio: &AudioTimelineClip,
    buffer: &AudioBuffer,
    length: f64,
    tempo: f64,
) -> MidiClip {
    let params = audio.clip.params;
    let first_tick = audio.tick_of(params.source_start as f64, tempo);
    // A sixteenth note is long enough for a drum hit.
    let note_length = f64::from(sounder_core::time::TICKS_PER_QUARTER) / 4.0;
    let notes = onset::drum_hits(buffer)
        .into_iter()
        .filter(|hit| hit.frame >= params.source_start && hit.frame < params.source_end)
        .map(|hit| Note {
            start: audio.tick_of(hit.frame as f64, tempo) - first_tick,
            length: note_length,
            pitch: hit.kind.note(),
            velocity: hit.velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        })
        .collect();
    MidiClip::new(notes, length, false)
}

/// Give the warp markers that move the transients of `audio` toward the grid.
///
/// The grid starts at the first frame of the content (`source_start`), so a
/// clip that starts on a grid line puts its hits on the grid of the project.
/// Each transient moves by `strength` (0 to 1) of its distance to the nearest
/// grid step. Of the transients near one grid step only the nearest one gets
/// a marker. The markers replace the old markers.
///
/// Args:
///     audio: The clip with warp on. Its warp map gives the tick of each transient.
///     transients: The transients in source frames, sorted.
///     grid: The grid step in ticks.
///     strength: How far each transient moves, from 0 to 1.
pub fn quantize_markers(
    audio: &AudioTimelineClip,
    transients: &[u64],
    grid: f64,
    strength: f64,
) -> Vec<WarpMarker> {
    let Some(bpm) = audio.warp else {
        return Vec::new();
    };
    let p = &audio.clip.params;
    let origin = audio.tick_of(p.source_start as f64, bpm);
    // The nearest transient of each grid step: (step, distance, frame, new tick).
    let mut chosen: Vec<(i64, f64, u64, f64)> = Vec::new();
    for &frame in transients {
        if frame == 0 || frame <= p.source_start || frame >= p.source_end {
            continue;
        }
        let tick = audio.tick_of(frame as f64, bpm);
        let step = ((tick - origin) / grid).round();
        let target = origin + step * grid;
        let distance = (target - tick).abs();
        let new = tick + (target - tick) * strength.clamp(0.0, 1.0);
        match chosen.iter_mut().find(|c| c.0 == step as i64) {
            Some(old) if distance < old.1 => *old = (step as i64, distance, frame, new),
            Some(_) => {}
            None => chosen.push((step as i64, distance, frame, new)),
        }
    }
    chosen.sort_by_key(|c| c.2);
    // The ticks must increase from marker to marker, at least one tick apart.
    let mut markers: Vec<WarpMarker> = Vec::new();
    let mut last = origin.min(0.0);
    for (_, _, frame, tick) in chosen {
        if tick > last + 1.0 {
            markers.push(WarpMarker { frame, tick });
            last = tick;
        }
    }
    markers
}

/// Write `buffer` to a 24-bit WAV file at `path`.
///
/// # Errors
///
/// Gives an error if the file cannot be written.
pub fn write_wav(path: &Path, buffer: &AudioBuffer) -> io::Result<()> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    let mut file = WavExport::create(
        path,
        WavFormat::Int24,
        buffer.sample_rate(),
        channels.len() as u16,
    )?;
    let mut interleaved = Vec::with_capacity(buffer.frames() * channels.len());
    for i in 0..buffer.frames() {
        interleaved.extend(channels.iter().map(|c| c[i]));
    }
    file.write(&interleaved)?;
    file.finish()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_model::{ClipId, ClipModel, ClipParams, ClipSource, MidiArrangementClip};

    use super::*;

    /// At 48 kHz and 120 BPM one tick is 25 frames.
    const RATE: u32 = 48_000;

    fn audio_clip(samples: Vec<f32>, start: f64) -> TimelineClip {
        let frames = samples.len() as u64;
        let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
        let params = ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames, start, RATE as f32)
        };
        TimelineClip {
            color: None,
            id: ClipId(1),
            name: "a".into(),
            file: None,
            content: TimelineContent::Audio(AudioTimelineClip::new(ClipModel {
                source: ClipSource::Memory(buffer),
                sample_rate: RATE,
                params,
            })),
            envelopes: Vec::new(),
        }
    }

    fn audio_of(clip: &TimelineClip) -> &AudioTimelineClip {
        let TimelineContent::Audio(audio) = &clip.content else {
            panic!()
        };
        audio
    }

    #[test]
    fn render_range_plays_clips_at_their_places() {
        let clips = [
            audio_clip(vec![0.5; 2_500], 100.0),
            audio_clip(vec![0.25; 2_500], 200.0),
        ];
        let out = render_range(&clips, 100.0, 300.0, RATE, 120.0);
        assert_eq!(out.frames(), 5_000);
        let left = out.channel(0).unwrap();
        assert!((left[1_000] - 0.5).abs() < 1e-6);
        assert!((left[3_000] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn merge_midi_repeats_loops_in_the_range() {
        let note = Note {
            start: 0.0,
            length: 10.0,
            pitch: 60,
            velocity: 90,
            chance: FULL_CHANCE,
            ..Default::default()
        };
        let clip = TimelineClip {
            color: None,
            id: ClipId(2),
            name: "m".into(),
            file: None,
            content: TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(MidiClip::new(vec![note], 960.0, true)),
                start: 960.0,
                length: 2_880.0,
                offset: 0.0,
            }),
            envelopes: Vec::new(),
        };
        let merged = merge_midi(&[clip], 0.0, 3_840.0, 120.0);
        let starts: Vec<f64> = merged.notes().iter().map(|n| n.start).collect();
        assert_eq!(starts, vec![960.0, 1_920.0, 2_880.0]);
        assert_eq!(merged.length(), 3_840.0);
    }

    #[test]
    fn grid_slices_and_their_clip() {
        let clip = audio_clip(vec![0.1; 48_000], 0.0);
        let audio = audio_of(&clip);
        let ClipSource::Memory(buffer) = &audio.clip.source else {
            unreachable!()
        };
        // 48000 frames are 1920 ticks: a grid of 480 ticks gives 4 slices.
        let points = slice_points(audio, buffer, SliceMode::Grid(480.0), 120.0);
        assert_eq!(points, vec![0, 12_000, 24_000, 36_000]);
        let parts = slices(buffer, &points, 48_000);
        assert!(parts.iter().all(|p| p.frames() == 12_000));
        let midi = slice_clip(audio, &points, 1_920.0, 120.0);
        let notes: Vec<(f64, u8)> = midi.notes().iter().map(|n| (n.start, n.pitch)).collect();
        assert_eq!(
            notes,
            vec![(0.0, 36), (480.0, 37), (960.0, 38), (1_440.0, 39)]
        );
    }

    #[test]
    fn write_wav_gives_a_file() {
        let dir = std::env::temp_dir().join(format!("sounder-test-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.wav");
        write_wav(
            &path,
            &AudioBuffer::new(RATE, vec![vec![0.5; 100], vec![0.25; 100]]),
        )
        .unwrap();
        let options = sounder_io::import::ImportOptions {
            sample_rate: RATE,
            cache_dir: dir.join("cache"),
            stream_threshold: u64::MAX,
        };
        let read = sounder_io::import::import_audio_file(&path, &options).unwrap();
        assert_eq!(read.frames, 100);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quantize_markers_take_the_nearest_hit_of_each_step() {
        let frames = 96_000_u64;
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; 96_000]]))),
            sample_rate: RATE,
            params: ClipParams::full(frames, 0.0, RATE as f32),
        };
        let mut audio = AudioTimelineClip::new(clip);
        audio.warp = Some(120.0);
        // 25 frames a tick: a quarter (960 ticks) is 24 000 frames. Two hits
        // near beat 2: the nearer one wins. A hit at frame 0 gets no marker.
        let transients = [0, 23_000, 24_500, 47_000, 72_100];
        let markers = quantize_markers(&audio, &transients, 960.0, 1.0);
        let ticks: Vec<(u64, f64)> = markers.iter().map(|m| (m.frame, m.tick)).collect();
        assert_eq!(
            ticks,
            vec![(24_500, 960.0), (47_000, 1_920.0), (72_100, 2_880.0)]
        );
        let half = quantize_markers(&audio, &transients, 960.0, 0.5);
        assert_eq!(half[0].tick, (980.0 + 960.0) / 2.0);
        audio.warp = None;
        assert!(quantize_markers(&audio, &transients, 960.0, 1.0).is_empty());
    }
}

//! The place of recorded audio on the timeline: the block timings, the loop passes and the punch.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sounder_engine::{BlockStatus, TrackId};
use sounder_io::record::RecordingResult;

use crate::controller::{Controller, NoticeKind};
use crate::importer::{ClipPlacement, ImportKind};

/// The number of block timings that the controller keeps (about 20 s of audio).
const MAX_TIMINGS: usize = 4_000;

impl Controller {
    /// Keep the timing of a block, for the placement of audio recordings.
    pub(in crate::controller) fn keep_timing(&mut self, block: BlockStatus) {
        let timings = &mut self.timeline.timings;
        if timings.len() >= MAX_TIMINGS {
            timings.pop_front();
        }
        timings.push_back(block);
    }

    /// Import a finished audio recording onto the record tracks, at the
    /// position where its first frame was audible.
    pub(super) fn place_recording(&mut self, result: RecordingResult) {
        if result.dropped > 0 {
            self.notice(
                NoticeKind::Error,
                format!(
                    "The recording lost {} frames: the disk was too slow.",
                    result.dropped
                ),
            );
        }
        let (Some(rate), Some(time)) = (self.sample_rate(), result.start_time) else {
            self.notice(NoticeKind::Error, "The recording has no audio.".into());
            return;
        };
        if result.frames == 0 {
            self.notice(NoticeKind::Error, "The recording has no audio.".into());
            return;
        }
        let tick = self.tick_at_time(time).unwrap_or(self.settings.position);
        let spt = self.timeline_spt();
        let seconds_per_tick = spt / f64::from(rate);
        let length = result.frames as f64 * f64::from(rate) / f64::from(result.sample_rate) / spt;
        let placements = self.placements(tick, length, seconds_per_tick);
        self.notice(
            NoticeKind::Info,
            format!(
                "Recorded {:.1} s at {} Hz.",
                result.frames as f64 / f64::from(result.sample_rate),
                result.sample_rate
            ),
        );
        let tracks = std::mem::take(&mut self.timeline.record_tracks);
        self.import_takes(tracks, result.paths, &placements, rate);
    }

    /// Give the placements of a recording of `length` ticks whose first frame is at `tick`, for
    /// the loop and the punch settings.
    pub(super) fn placements(
        &self,
        tick: f64,
        length: f64,
        seconds_per_tick: f64,
    ) -> Vec<ClipPlacement> {
        let settings = &self.settings;
        take_placements(
            Take {
                tick,
                length,
                record_start: self.timeline.record_start,
            },
            (settings.loop_range.start(), settings.loop_range.end()),
            settings.loop_enabled,
            (self.timeline.punch_in, self.timeline.punch_out),
            seconds_per_tick,
        )
    }

    /// Import the recorded file of each track at `placements`, as takes.
    pub(super) fn import_takes(
        &mut self,
        tracks: Vec<TrackId>,
        paths: Vec<PathBuf>,
        placements: &[ClipPlacement],
        rate: u32,
    ) {
        for (track, path) in tracks.into_iter().zip(paths) {
            let kind = ImportKind::Place {
                track,
                placements: placements.to_vec(),
                replace: true,
                takes: true,
            };
            self.importer.start(path, kind, rate);
        }
    }

    /// The samples per tick of the last block, or of the project tempo.
    pub(super) fn timeline_spt(&self) -> f64 {
        self.timeline.timings.back().map_or_else(
            || {
                let rate = self.sample_rate().unwrap_or(48_000);
                sounder_model::frames_per_tick(rate, self.settings.tempo)
            },
            |block| block.samples_per_tick,
        )
    }

    /// Give the transport position in ticks that was audible at `time`
    /// (nanoseconds on the engine clock), or `None` without block timings.
    fn tick_at_time(&self, time: u64) -> Option<f64> {
        let latency = self.output.latency_nanos();
        let rate = self.sample_rate()?;
        tick_at(&self.timeline.timings, latency, rate, time)
    }
}

/// Give the transport position in ticks that was audible at `time` (nanoseconds
/// on the engine clock), from the block timings.
///
/// The first frame of a block is audible `latency` nanoseconds after the
/// block time. The function uses the last playing block that was audible
/// before `time`, or else the first playing block after it. Gives `None`
/// without playing blocks.
pub(super) fn tick_at(
    timings: &VecDeque<BlockStatus>,
    latency: u64,
    rate: u32,
    time: u64,
) -> Option<f64> {
    let playing = || timings.iter().filter(|b| b.playing);
    let block = playing()
        .rev()
        .find(|b| b.time + latency <= time)
        .or_else(|| playing().next())?;
    let audible = (block.time + latency) as f64;
    let frames = (time as f64 - audible) * f64::from(rate) / 1e9;
    Some(block.start_position + frames / block.samples_per_tick)
}

/// Give the file name of the take number `take` of a track: the time, the number and the track.
pub(super) fn take_name(take: u32, track: &str) -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let track: String = track
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("take-{seconds}-{take}-{track}.wav")
}

/// The timing of a recording, in ticks.
#[derive(Debug, Clone, Copy)]
pub(super) struct Take {
    /// The timeline position of the first recorded frame.
    pub(super) tick: f64,
    /// The recording length.
    pub(super) length: f64,
    /// The position where the recording started: audio before it (the
    /// count-in) is cut away.
    pub(super) record_start: f64,
}

/// Give the placements of a recording: one for each loop pass, cut by the punch range.
///
/// `range` is the loop range in ticks. With the loop on, each pass through
/// the loop becomes one placement. `punch` (in, out) cuts the audio to the
/// loop range also with the loop off. Audio before tick 0 is cut away.
pub(super) fn take_placements(
    take: Take,
    range: (f64, f64),
    loop_on: bool,
    punch: (bool, bool),
    seconds_per_tick: f64,
) -> Vec<ClipPlacement> {
    let Take {
        tick,
        length,
        record_start,
    } = take;
    let (loop_start, loop_end) = range;
    // A part of the recording: the timeline position and the recording time range.
    let placement = |at: f64, from: f64, to: f64| ClipPlacement {
        start: at,
        loop_length: None,
        skip_seconds: (from - tick).max(0.0) * seconds_per_tick,
        max_seconds: Some((to - from).max(0.0) * seconds_per_tick),
    };
    let first = record_start.max(0.0).max(tick);
    let end = tick + length;
    let mut parts = Vec::new();
    let (mut time, mut position) = (first, first);
    while time < end {
        // The timeline jumps back to the loop start at the loop end; the recording time runs on.
        let wraps = loop_on && loop_end > loop_start && position < loop_end;
        let pass_end = if wraps {
            (time + (loop_end - position)).min(end)
        } else {
            end
        };
        let (mut from, mut at, mut to) = (time, position, pass_end);
        if punch.0 && at < loop_start {
            from += loop_start - at;
            at = loop_start;
        }
        if punch.1 {
            to = to.min(from + (loop_end - at).max(0.0));
        }
        if to > from {
            parts.push(placement(at, from, to));
        }
        if !wraps {
            break;
        }
        time = pass_end;
        position = loop_start;
    }
    parts
}

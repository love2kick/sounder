//! The reports of the engine: what plays, levels, recorded notes and finished recordings.

use std::time::{Instant, SystemTime};

use sounder_core::time::TimeSignature;
use sounder_engine::{LaneStatus, Status, TrackId};

use super::Controller;

/// A report of the engine about what plays.
enum Report {
    Block(sounder_engine::BlockStatus),
    Lane(TrackId, LaneStatus),
    Scene(sounder_engine::SceneStatus),
    /// The tempo and the time signature that play now.
    Values(f64, TimeSignature),
}

impl Controller {
    pub(super) fn read_engine_status(&mut self) {
        let values = (self.play_tempo(), self.play_signature());
        let Some(audio) = &mut self.audio else {
            return;
        };
        let mut recorded = Vec::new();
        let mut finished = Vec::new();
        let mut sessions = Vec::new();
        let mut displays = Vec::new();
        let mut timings = Vec::new();
        let mut stops = false;
        // The reports of what plays, in their order.
        let mut reports = Vec::new();
        while let Some(status) = audio.engine.pop_status() {
            match status {
                Status::ResampleStarted(position) => self.timeline.resample_start = Some(position),
                Status::MasterLoudness(loudness) => {
                    self.monitor.note_mix(&loudness);
                    self.meters.master_loudness = Some(loudness);
                }
                Status::Monitor(status) => self.monitor.note_output(status, SystemTime::now()),
                Status::Block(block) => {
                    self.load.add_block(
                        block.load,
                        block.worker_load,
                        block.playing,
                        Instant::now(),
                    );
                    self.peak = self.peak.max(block.peak);
                    self.limiter_gain = self.limiter_gain.min(block.limiter_gain);
                    self.recent_limiter_gain = self.recent_limiter_gain.min(block.limiter_gain);
                    let stopped = self.settings.playing && !block.playing;
                    self.record.count_in_beats = block.count_in;
                    self.settings.position = block.song_position;
                    self.settings.playing = block.playing;
                    reports.push(Report::Block(block));
                    if block.playing {
                        self.link.play_sent = None;
                    }
                    timings.push(block);
                    if stopped {
                        stops = true;
                        self.record.started_transport.clear();
                    }
                }
                Status::Session(track, lane) => {
                    sessions.push((track, lane));
                    reports.push(Report::Lane(track, lane));
                }
                Status::Meter(target, levels) => {
                    self.meters.levels.insert(target, levels);
                    let hold = self.meters.hold.entry(target).or_default();
                    hold[0] = hold[0].max(levels.peak[0]);
                    hold[1] = hold[1].max(levels.peak[1]);
                }
                Status::TrackLoad(track, load) => {
                    self.load.add_track(track, load, Instant::now());
                }
                Status::Device(id, status) => {
                    if let Some(values) = &status.loudness {
                        let is_playing = self.settings.playing;
                        (self.analyzers.loudness).report(&self.project, id, values, is_playing);
                    }
                    self.feedback.device(id, status);
                }
                Status::Trace(id, point) => self.histories.push(id, point),
                Status::MidiTrace(id, point) => self.histories.push_notes(id, point),
                Status::Instrument(track, status) => {
                    self.feedback.instrument(track, status);
                    displays.push((track, status.display));
                }
                Status::PadHits(track, hits) => {
                    let latency = audio.output.latency_nanos();
                    let now = self.midi.clock().now();
                    self.feedback.pad_hits(track, hits, latency, now);
                }
                Status::Scene(scene) => reports.push(Report::Scene(scene)),
                Status::Transport(tempo, signature) => {
                    reports.push(Report::Values(tempo, signature));
                }
                Status::Recorded(track, event) => recorded.push((track, event)),
                Status::RecordingFinished(track, recording) => finished.push((track, recording)),
            }
        }
        // Free the old graphs here: the audio thread never frees memory.
        let mut freed = false;
        while let Some(graph) = audio.engine.pop_returned() {
            drop(graph);
            freed = true;
        }
        if freed {
            // The old graphs held plugin processors: their instances can go now.
            self.collect_plugins();
        }
        for report in reports {
            match report {
                Report::Block(block) => self.follow_source(&block),
                Report::Lane(track, lane) => {
                    self.follow_cells(track, &lane);
                    self.session.insert(track, lane);
                }
                Report::Scene(scene) => {
                    self.scenes.status = scene;
                    self.follow_line(scene.playing);
                }
                Report::Values(tempo, signature) => self.follow_play_values(tempo, signature),
            }
        }
        for (track, event) in recorded {
            self.add_recorded(track, event);
        }
        for (track, recording) in finished {
            self.finish_recording(track, recording);
        }
        for block in timings {
            self.keep_timing(block);
            // Blocks from before the start can have the position before a jump.
            if block.playing {
                self.follow_take_position(block.position);
            }
        }
        for (track, display) in displays {
            self.measured(track, display);
        }
        for (track, lane) in sessions {
            self.capture_session(track, &lane);
            self.follow_clip_overdub(track, &lane);
        }
        self.prepare_recordings();
        if stops {
            // A transport stop ends the arrangement recording.
            self.end_arrangement_recording();
        }
        if values != (self.play_tempo(), self.play_signature()) {
            // A line changed the tempo, or the arrangement plays again: the
            // warped slot clips follow it.
            self.refresh_warp();
        }
    }
}

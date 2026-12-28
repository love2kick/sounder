//! The reports of the engine: what plays, levels, recorded notes and finished recordings.

use std::time::{Instant, SystemTime};

use sounder_core::time::TimeSignature;
use sounder_engine::{
    BlockStatus, FinishedRecording, LaneStatus, RecordedEvent, SceneStatus, Status, TrackId,
};

use super::Controller;

/// A report of the engine about what plays.
enum Report {
    Block(BlockStatus),
    Lane(TrackId, LaneStatus),
    Scene(SceneStatus),
    /// The tempo and the time signature that play now.
    Values(f64, TimeSignature),
}

/// The reports that wait until the controller took all of them, each kind in its order.
#[derive(Default)]
struct Later {
    /// What plays.
    playing: Vec<Report>,
    recorded: Vec<(TrackId, RecordedEvent)>,
    finished: Vec<(TrackId, FinishedRecording)>,
    sessions: Vec<(TrackId, LaneStatus)>,
    displays: Vec<(TrackId, f32)>,
    timings: Vec<BlockStatus>,
    /// Tells if the transport stopped.
    stopped: bool,
}

impl Controller {
    /// Take the reports of the engine since the last call.
    pub(super) fn read_engine_status(&mut self) {
        let values = (self.play_tempo(), self.play_signature());
        let latency = self.output.latency_nanos();
        let Some(engine) = self.output.engine() else {
            return;
        };
        let statuses: Vec<Status> = std::iter::from_fn(|| engine.pop_status()).collect();
        // Free the old graphs here: the audio thread never frees memory.
        let freed = std::iter::from_fn(|| engine.pop_returned()).count() > 0;
        let mut later = Later::default();
        for status in statuses {
            self.take_status(status, latency, &mut later);
        }
        if freed {
            // The old graphs held plugin processors: their instances can go now.
            self.collect_plugins();
        }
        self.use_reports(later);
        if values != (self.play_tempo(), self.play_signature()) {
            // A line changed the tempo, or the arrangement plays again: the
            // warped slot clips follow it.
            self.refresh_warp();
        }
    }

    /// Keep one report of the engine. What changes the project or the transport goes into
    /// `later`.
    fn take_status(&mut self, status: Status, latency: u64, later: &mut Later) {
        match status {
            Status::ResampleStarted(position) => self.timeline.resample_start = Some(position),
            Status::MasterLoudness(loudness) => {
                self.monitor.note_mix(&loudness);
                self.levels.set_master_loudness(loudness);
            }
            Status::Monitor(status) => self.monitor.note_output(status, SystemTime::now()),
            Status::Block(block) => {
                self.take_block(&block, later);
                later.playing.push(Report::Block(block));
                later.timings.push(block);
            }
            Status::Session(track, lane) => {
                later.sessions.push((track, lane));
                later.playing.push(Report::Lane(track, lane));
            }
            Status::Meter(target, levels) => self.levels.add_channel(target, levels),
            Status::TrackLoad(track, load) => self.load.add_track(track, load, Instant::now()),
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
                later.displays.push((track, status.display));
            }
            Status::PadHits(track, hits) => {
                let now = self.midi.clock().now();
                self.feedback.pad_hits(track, hits, latency, now);
            }
            Status::Scene(scene) => later.playing.push(Report::Scene(scene)),
            Status::Transport(tempo, signature) => {
                later.playing.push(Report::Values(tempo, signature));
            }
            Status::Recorded(track, event) => later.recorded.push((track, event)),
            Status::RecordingFinished(track, recording) => {
                later.finished.push((track, recording));
            }
        }
    }

    /// Keep the levels and the transport state of one block.
    fn take_block(&mut self, block: &BlockStatus, later: &mut Later) {
        (self.load).add_block(block.load, block.worker_load, block.playing, Instant::now());
        self.levels.add_block(block.peak, block.limiter_gain);
        if self.settings.playing && !block.playing {
            later.stopped = true;
            self.record.started_transport.clear();
        }
        self.record.count_in_beats = block.count_in;
        self.settings.position = block.song_position;
        self.settings.playing = block.playing;
        if block.playing {
            self.link.play_sent = None;
        }
    }

    /// Follow what plays, and put what the engine recorded into the project.
    fn use_reports(&mut self, reports: Later) {
        for report in reports.playing {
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
        for (track, event) in reports.recorded {
            self.add_recorded(track, event);
        }
        for (track, recording) in reports.finished {
            self.finish_recording(track, recording);
        }
        for block in reports.timings {
            self.keep_timing(block);
            // Blocks from before the start can have the position before a jump.
            if block.playing {
                self.follow_take_position(block.position);
            }
        }
        for (track, display) in reports.displays {
            self.measured(track, display);
        }
        for (track, lane) in reports.sessions {
            self.capture_session(track, &lane);
            self.follow_clip_overdub(track, &lane);
        }
        self.prepare_recordings();
        if reports.stopped {
            // A transport stop ends the arrangement recording.
            self.end_arrangement_recording();
        }
    }
}

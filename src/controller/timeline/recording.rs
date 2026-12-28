//! The arrangement recording: start, stop, cancel, count-in and punch.

use std::path::PathBuf;

use sounder_engine::{ResampleSet, TrackId};
use sounder_io::record::{AudioRecorder, RecordOutput};

use super::capture::Capture;
use super::takes::take_name;
use crate::controller::{Controller, NoticeKind};

impl Controller {
    /// Set the folder for new audio recordings.
    pub fn set_record_dir(&mut self, dir: PathBuf) {
        self.timeline.record_dir = dir;
    }

    /// Set the input device for recordings by its ID, or the default input device (`None`).
    pub fn set_input_device(&mut self, id: Option<String>) {
        self.timeline.input_device = id;
    }

    /// The start of the last arrangement recording in ticks.
    pub fn record_start(&self) -> f64 {
        self.timeline.record_start
    }

    /// Tell if the arrangement recording runs.
    pub fn is_arrangement_recording(&self) -> bool {
        self.timeline.recording
    }

    /// Start or stop the arrangement recording.
    ///
    /// The recording puts three things on the timeline:
    ///
    /// - The audio input, on each armed audio track.
    /// - The MIDI input, on each armed MIDI track (see [`crate::controller::midi_record`]).
    ///   With no armed track: on the keys track (see [`crate::controller::keys`]).
    /// - The session clips that play, as timeline clips on their tracks.
    ///
    /// A start with the transport stopped starts the transport. A transport
    /// stop ends the recording.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run or the input device cannot start.
    pub fn set_arrangement_record(&mut self, on: bool) -> Result<(), String> {
        if on == self.timeline.recording {
            return Ok(());
        }
        if !on {
            self.end_arrangement_recording();
            return Ok(());
        }
        self.stop_try();
        self.sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        let tracks: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| {
                t.armed
                    && !t.is_midi()
                    && !t.routing.group
                    && !t.routing.resample
                    && t.routing.audio_input.is_none()
            })
            .map(|t| t.id)
            .collect();
        self.start_resample()?;
        if !tracks.is_empty() {
            self.timeline.takes += 1;
            let take = self.timeline.takes;
            let outputs: Vec<RecordOutput> = tracks
                .iter()
                .filter_map(|&id| self.project.track(id))
                .map(|track| RecordOutput {
                    path: self.timeline.record_dir.join(take_name(take, &track.name)),
                    channels: track.routing.external.channels(),
                })
                .collect();
            // The recorder feeds the monitoring too: one stream for each device.
            self.timeline.monitor = None;
            let recorder = AudioRecorder::start(
                self.timeline.input_device.as_deref(),
                &outputs,
                self.midi.clock().origin(),
                self.input_link(),
            )
            .map_err(|error| format!("Cannot start the audio input: {error}."))?;
            self.notice(
                NoticeKind::Info,
                format!(
                    "Recording {} tracks from {} into {}.",
                    outputs.len(),
                    recorder.device_name(),
                    self.timeline.record_dir.display()
                ),
            );
            self.timeline.recorder = Some(recorder);
        }
        self.timeline.record_tracks = tracks;
        self.start_capture();
        self.start_keys_take();
        let mut midi = self.project.tracks().iter().filter(|t| t.is_midi());
        if midi.any(|t| self.track_records(t.id)) {
            self.start_midi_take();
        }
        if !self.settings.playing {
            self.send(sounder_engine::Command::CountIn(self.timeline.count_in));
        }
        Ok(())
    }

    /// Start an arrangement recording without an audio output, for window tests.
    #[cfg(test)]
    pub(crate) fn start_capture_for_tests(&mut self) {
        self.start_capture();
    }

    /// Set the count-in in bars before a recording from stop: 0, 1, 2 or 4.
    pub fn set_count_in(&mut self, bars: u32) {
        self.timeline.count_in = bars.min(4);
    }

    /// The count-in in bars before a recording from stop.
    pub fn count_in(&self) -> u32 {
        self.timeline.count_in
    }

    /// Turn punch in and punch out on or off. With punch in, a recording keeps
    /// only the audio after the loop start, with punch out only the audio
    /// before the loop end.
    pub fn set_punch(&mut self, punch_in: bool, punch_out: bool) {
        self.timeline.punch_in = punch_in;
        self.timeline.punch_out = punch_out;
    }

    /// The punch in and punch out settings.
    pub fn punch(&self) -> (bool, bool) {
        (self.timeline.punch_in, self.timeline.punch_out)
    }

    /// End the arrangement recording: the open session clips become timeline
    /// clips, and the recorded audio goes to the armed tracks.
    pub(in crate::controller) fn end_arrangement_recording(&mut self) {
        if !self.timeline.recording {
            return;
        }
        self.timeline.recording = false;
        self.send(sounder_engine::Command::SetArrangementRecord(false));
        let end = self.settings.position;
        let open: Vec<(TrackId, Capture)> = self.timeline.capture.drain().collect();
        for (track, capture) in open {
            self.capture_clip(track, capture, end);
        }
        self.end_midi_take(end);
        self.end_keys_take();
        self.end_resample();
        let Some(recorder) = self.timeline.recorder.take() else {
            return;
        };
        match recorder.finish() {
            Ok(result) => self.place_recording(result),
            Err(error) => self.notice(
                NoticeKind::Error,
                format!("Cannot write the recording: {error}."),
            ),
        }
    }

    /// Cancel the arrangement recording in its count-in: it makes no clip and
    /// leaves no audio file.
    pub(in crate::controller) fn cancel_arrangement_recording(&mut self) {
        if !std::mem::take(&mut self.timeline.recording) {
            return;
        }
        self.send(sounder_engine::Command::SetArrangementRecord(false));
        self.timeline.capture.clear();
        self.timeline.record_tracks.clear();
        self.cancel_midi_take();
        self.end_keys_take();
        let mut results = Vec::new();
        if let Some(recorder) = self.timeline.recorder.take() {
            results.push(recorder.finish());
        }
        if let Some((recorder, _)) = self.timeline.resample.take() {
            self.send(sounder_engine::Command::Resample(ResampleSet::default()));
            let (result, consumer) = recorder.finish();
            if let (Some(consumer), Some(engine)) = (consumer, self.output.engine()) {
                engine.put_resample(consumer);
            }
            results.push(result);
        }
        for path in results.into_iter().flatten().flat_map(|r| r.paths) {
            if let Err(error) = std::fs::remove_file(&path) {
                tracing::warn!(%error, "Cannot remove the count-in audio {}", path.display());
            }
        }
    }
}

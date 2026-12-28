//! The recording of tracks with an input from another track or from the master.

use sounder_engine::{MAX_RESAMPLE, ResampleSet, ResampleSource, TrackId};
use sounder_io::record::{QueueRecorder, RecordOutput, RecordingResult};

use super::takes::take_name;
use crate::controller::{Controller, NoticeKind};

/// The recording of tracks with an input from another track or from the master.
#[derive(Default)]
pub(in crate::controller) struct Resample {
    /// The recorder and its tracks in the order of the outputs, or `None`.
    recorder: Option<(QueueRecorder, Vec<TrackId>)>,
    /// The play position of the first recorded frame, from the engine.
    start: Option<f64>,
}

impl Resample {
    /// Keep the play position of the first recorded frame.
    pub(in crate::controller) fn started_at(&mut self, position: f64) {
        self.start = Some(position);
    }
}

impl Controller {
    /// Start the resample recording of the armed audio tracks with an input
    /// from another track or from the master, if there are some.
    ///
    /// # Errors
    ///
    /// Gives a message for more than [`MAX_RESAMPLE`] tracks, or if a file cannot be made.
    pub(super) fn start_resample(&mut self) -> Result<(), String> {
        let sources: Vec<(TrackId, ResampleSource)> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.armed && !t.is_midi() && !t.routing.group)
            .filter_map(|t| {
                let source = if t.routing.resample {
                    ResampleSource::Master
                } else {
                    let input = t.routing.audio_input?;
                    ResampleSource::Track(input.track, input.tap)
                };
                Some((t.id, source))
            })
            .collect();
        if sources.is_empty() {
            return Ok(());
        }
        let kinds: Vec<ResampleSource> = sources.iter().map(|&(_, s)| s).collect();
        let set = ResampleSet::new(&kinds).ok_or_else(|| {
            format!("At most {MAX_RESAMPLE} tracks can record an input from other tracks.")
        })?;
        let rate = self.sample_rate().ok_or("The audio output does not run.")?;
        let consumer = self
            .output
            .engine()
            .and_then(sounder_engine::EngineHandle::take_resample)
            .ok_or("A resample recording runs already.")?;
        self.timeline.takes += 1;
        let take = self.timeline.takes;
        let outputs: Vec<RecordOutput> = sources
            .iter()
            .enumerate()
            .filter_map(|(index, &(id, _))| {
                let track = self.project.track(id)?;
                Some(RecordOutput {
                    path: self.timeline.record_dir.join(take_name(take, &track.name)),
                    channels: index * 2..index * 2 + 2,
                })
            })
            .collect();
        let channels = (sources.len() * 2) as u16;
        let recorder = QueueRecorder::start(consumer, channels, rate, &outputs)
            .map_err(|error| format!("Cannot start the resample recording: {error}."))?;
        self.timeline.resample = Resample {
            recorder: Some((recorder, sources.iter().map(|&(id, _)| id).collect())),
            start: None,
        };
        self.send(sounder_engine::Command::Resample(set));
        Ok(())
    }

    /// Stop the resample recorder and give its queue back to the engine. Give the files with
    /// their tracks, or `None` if no recorder runs.
    pub(super) fn stop_resample(
        &mut self,
    ) -> Option<(std::io::Result<RecordingResult>, Vec<TrackId>)> {
        let (recorder, tracks) = self.timeline.resample.recorder.take()?;
        self.send(sounder_engine::Command::Resample(ResampleSet::default()));
        let (result, consumer) = recorder.finish();
        if let (Some(consumer), Some(engine)) = (consumer, self.output.engine()) {
            engine.put_resample(consumer);
        }
        Some((result, tracks))
    }

    /// End the resample recording and put its files on the timeline.
    pub(super) fn end_resample(&mut self) {
        let Some((result, tracks)) = self.stop_resample() else {
            return;
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot write the resample recording: {error}."),
                );
                return;
            }
        };
        let (Some(tick), Some(rate)) = (self.timeline.resample.start.take(), self.sample_rate())
        else {
            self.notice(
                NoticeKind::Error,
                "The resample recording has no audio.".into(),
            );
            return;
        };
        if result.frames == 0 {
            self.notice(
                NoticeKind::Error,
                "The resample recording has no audio.".into(),
            );
            return;
        }
        let spt = self.timeline_spt();
        let length = result.frames as f64 / spt;
        let placements = self.placements(tick, length, spt / f64::from(rate));
        self.import_takes(tracks, result.paths, &placements, rate);
    }
}

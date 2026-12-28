//! The input stream for the monitoring of audio tracks while no recording runs.

use std::sync::Arc;

use sounder_io::record::AudioRecorder;

use crate::controller::{Controller, NoticeKind};

impl Controller {
    /// Tell if an audio track plays the input device now: it monitors
    /// ("In", or "Auto" and armed) and takes the input device channels.
    fn monitors_input(&self) -> bool {
        self.project.tracks().iter().any(|t| {
            !t.is_midi()
                && !t.routing.group
                && !t.routing.resample
                && t.routing.audio_input.is_none()
                && t.monitor.plays(t.armed)
        })
    }

    /// Start or stop the input stream for the monitoring of audio tracks.
    ///
    /// The stream runs while an audio track monitors the input and no
    /// recording runs (the recorder feeds the monitoring itself). A new
    /// engine (after an output restart) gets a new stream.
    pub(in crate::controller) fn update_input_monitoring(&mut self) {
        let link = self.input_link();
        let wanted = self.monitors_input() && self.timeline.recorder.is_none();
        let current = self
            .timeline
            .monitor
            .as_ref()
            .is_some_and(|(_, used)| link.as_ref().is_some_and(|l| Arc::ptr_eq(l, used)));
        if !wanted {
            self.timeline.monitor = None;
            self.timeline.monitor_failed = false;
            return;
        }
        if current || self.timeline.monitor_failed {
            return;
        }
        self.timeline.monitor = None;
        let Some(link) = link else {
            return;
        };
        match AudioRecorder::start(
            self.timeline.input_device.as_deref(),
            &[],
            self.midi.clock().origin(),
            Some(Arc::clone(&link)),
        ) {
            Ok(stream) => self.timeline.monitor = Some((stream, link)),
            Err(error) => {
                self.timeline.monitor_failed = true;
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot start the audio input for the monitoring: {error}."),
                );
            }
        }
    }
}

//! The input stream for the monitoring of audio tracks while no recording runs.

use std::sync::Arc;

use sounder_core::input::InputLink;
use sounder_io::record::AudioRecorder;

use crate::controller::{Controller, NoticeKind};

/// The input stream while no recording runs.
#[derive(Default)]
pub(super) struct InputMonitor {
    /// The stream, and the link that it feeds.
    stream: Option<(AudioRecorder, Arc<InputLink>)>,
    /// Tells if the last start of the stream failed. The next try comes after
    /// the monitoring is off and on again.
    failed: bool,
}

impl InputMonitor {
    /// Stop the stream: a recording starts its own one.
    pub(super) fn stop(&mut self) {
        self.stream = None;
    }

    /// Tell if the stream feeds `link`.
    fn feeds(&self, link: Option<&Arc<InputLink>>) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|(_, used)| link.is_some_and(|l| Arc::ptr_eq(l, used)))
    }
}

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
        if !wanted {
            self.timeline.monitor = InputMonitor::default();
            return;
        }
        if self.timeline.monitor.feeds(link.as_ref()) || self.timeline.monitor.failed {
            return;
        }
        self.timeline.monitor.stop();
        let Some(link) = link else {
            return;
        };
        match AudioRecorder::start(
            self.timeline.input_device.as_deref(),
            &[],
            self.midi.clock().origin(),
            Some(Arc::clone(&link)),
        ) {
            Ok(stream) => self.timeline.monitor.stream = Some((stream, link)),
            Err(error) => {
                self.timeline.monitor.failed = true;
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot start the audio input for the monitoring: {error}."),
                );
            }
        }
    }
}

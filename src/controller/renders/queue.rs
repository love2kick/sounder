//! The renders of a batch: the ones that run, the ones that wait and the progress.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;

use sounder_engine::TrackId;
use sounder_model::Project;

use super::heavy::HeavyWatch;
use super::{RenderMode, RenderProgress};
use crate::controller::RenderRegion;

/// The most renders of tracks at the same time. Each render plays only the
/// tracks that feed its track, on its own thread.
pub(super) fn render_threads() -> usize {
    thread::available_parallelism()
        .map_or(2, |n| n.get() / 2)
        .clamp(2, 4)
}

/// What the thread of a render gives: the regions with their tails, or the error.
pub(super) type RenderResult = Result<Vec<RenderRegion>, String>;

/// A render of a track in a worker thread.
pub(super) struct RenderJob {
    pub(super) source: TrackId,
    pub(super) mode: RenderMode,
    /// The file of the arrangement, or `None` if the track has no timeline clips.
    pub(super) file: Option<PathBuf>,
    /// The files of the MIDI slot clips (scene index, file).
    pub(super) slots: Vec<(usize, PathBuf)>,
    /// The label of the undo step, or `None` for a later track of a batch:
    /// the first track of the batch made the step.
    pub(super) label: Option<&'static str>,
    pub(super) done: Receiver<RenderResult>,
}

/// A render that runs, or that waits for the renders before it with its result.
struct RunningRender {
    job: RenderJob,
    result: Option<RenderResult>,
}

/// A batch of renders: one track, or all MIDI tracks of "Freeze all".
pub(super) struct RenderBatch {
    pub(super) total: usize,
    done: usize,
    verb: &'static str,
    pub(super) past: &'static str,
    pub(super) started: Instant,
}

/// A render that waits for the render before it.
pub(super) struct QueuedRender {
    pub(super) source: TrackId,
    pub(super) mode: RenderMode,
    /// The project at the start of the batch: each track renders with the
    /// same side-chain sources as before the first freeze.
    pub(super) project: Arc<Project>,
    pub(super) label: Option<&'static str>,
}

/// The renders of tracks into audio.
#[derive(Default)]
pub(in crate::controller) struct RenderState {
    /// The renders that run, in the order of the batch. A finished render
    /// waits for the renders before it, so the tracks change in order and
    /// the first one makes the undo step.
    running: VecDeque<RunningRender>,
    /// The batch of the renders, or `None`.
    batch: Option<RenderBatch>,
    /// The renders that wait, the next first.
    waiting: VecDeque<QueuedRender>,
    /// The rendered files that wait for their import onto the audio track.
    importing: usize,
    pub(super) heavy: HeavyWatch,
}

impl RenderState {
    /// Tell if a render runs or waits, or if its files wait for their import.
    pub(super) fn is_active(&self) -> bool {
        !self.running.is_empty() || !self.waiting.is_empty() || self.importing > 0
    }

    /// Count the renders that run now.
    pub(super) fn running(&self) -> usize {
        let runs = |render: &&RunningRender| render.result.is_none();
        self.running.iter().filter(runs).count()
    }

    /// Tell if track `id` renders or waits for its render.
    pub(super) fn has(&self, id: TrackId) -> bool {
        self.running.iter().any(|render| render.job.source == id)
            || self.waiting.iter().any(|render| render.source == id)
    }

    /// Give the progress of the batch, or `None` without a batch.
    pub(super) fn progress(&self) -> Option<RenderProgress> {
        self.batch.as_ref().map(|batch| RenderProgress {
            done: batch.done,
            total: batch.total,
            running: self.running(),
            verb: batch.verb,
        })
    }

    /// Begin a batch of `total` renders.
    pub(super) fn begin_batch(&mut self, total: usize, mode: RenderMode) {
        self.batch = Some(RenderBatch {
            total,
            done: 0,
            verb: mode.verb(),
            past: mode.past(),
            started: Instant::now(),
        });
    }

    /// Take the batch when no render runs or waits, or give `None`.
    pub(super) fn end_batch(&mut self) -> Option<RenderBatch> {
        if self.is_active() {
            return None;
        }
        self.batch.take()
    }

    /// Count one track of the batch as done.
    pub(super) fn count_done(&mut self) {
        if let Some(batch) = &mut self.batch {
            batch.done = (batch.done + 1).min(batch.total);
        }
    }

    /// Let the tracks `sources` of `project` wait for their renders with `mode`. The first one
    /// makes the undo step `label`.
    pub(super) fn wait(
        &mut self,
        sources: &[TrackId],
        mode: RenderMode,
        project: &Arc<Project>,
        label: &'static str,
    ) {
        for (index, &source) in sources.iter().enumerate() {
            self.waiting.push_back(QueuedRender {
                source,
                mode,
                project: Arc::clone(project),
                label: (index == 0).then_some(label),
            });
        }
    }

    /// Take the next render that waits if there is a free thread, or give `None`.
    pub(super) fn next_waiting(&mut self) -> Option<QueuedRender> {
        if self.running.len() >= render_threads() {
            return None;
        }
        self.waiting.pop_front()
    }

    /// Give the undo step label of a render that did not start to the next one that waits.
    pub(super) fn pass_label_to_waiting(&mut self, label: Option<&'static str>) {
        if let (Some(label), Some(next)) = (label, self.waiting.front_mut()) {
            next.label.get_or_insert(label);
        }
    }

    /// Give the undo step label of a failed render to the next track of the batch.
    pub(super) fn pass_label(&mut self, label: Option<&'static str>) {
        let Some(next) = self.running.front_mut() else {
            self.pass_label_to_waiting(label);
            return;
        };
        if let Some(label) = label {
            next.job.label.get_or_insert(label);
        }
    }

    /// Keep a render that runs.
    pub(super) fn add_running(&mut self, job: RenderJob) {
        self.running.push_back(RunningRender { job, result: None });
    }

    /// Take the results of the threads that ended.
    pub(super) fn poll(&mut self) {
        for render in &mut self.running {
            if render.result.is_none() {
                render.result = match render.job.done.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(Err("The render stopped with an error.".into()))
                    }
                };
            }
        }
    }

    /// Take the first render if it has its result: the tracks change in the order of the batch.
    pub(super) fn next_finished(&mut self) -> Option<(RenderJob, RenderResult)> {
        self.running.front()?.result.as_ref()?;
        let render = self.running.pop_front()?;
        Some((render.job, render.result?))
    }

    /// Count a rendered file that waits for its import.
    pub(super) fn add_import(&mut self) {
        self.importing += 1;
    }

    /// Count a rendered file as on its track (or failed).
    pub(super) fn end_import(&mut self) {
        self.importing = self.importing.saturating_sub(1);
    }
}

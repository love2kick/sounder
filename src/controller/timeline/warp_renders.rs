//! The warp renders: which clips need one, the queue and the use of the finished renders.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TempoTimeline;
use sounder_engine::TrackId;
use sounder_model::{
    AudioTimelineClip, ClipSource, ClipTempo, Project, SlotClip, Stretched, TimelineContent,
};

use crate::controller::warp_queue::{
    PLAYING, RenderKey, SLOT, TIMELINE, WarpDone, WarpJob, WarpQueue, WarpTarget,
};
use crate::controller::{ClipRef, Controller, NoticeKind};

/// A render that a clip needs: the priority, the clip, its original audio,
/// the clip and the tempo of the render.
type WarpNeed = (
    u8,
    WarpTarget,
    Arc<AudioBuffer>,
    AudioTimelineClip,
    ClipTempo,
);

/// The renders that wait or run, the renders that failed, and what each of them is for.
///
/// Clips with the same audio, settings and tempo share one render: a big project has the same
/// loop in many slots.
pub(in crate::controller) struct WarpRenders {
    queue: WarpQueue,
    done: Receiver<WarpDone>,
    /// The renders in progress or in the queue: clip, tempo and render key.
    pending: Vec<RenderKey>,
    /// The clips and slots of the last jobs that play now.
    playing: Vec<WarpTarget>,
    /// The renders that failed. A clip does not ask again for the same render.
    failed: Vec<RenderKey>,
    /// The audio, the tempo key and the render key of the renders in
    /// progress or in the queue: a clip with the same render waits for it.
    sources: Vec<(usize, u64, u64)>,
    /// The number of finished renders.
    finished: usize,
}

impl Default for WarpRenders {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self::with_queue(WarpQueue::new(tx), rx)
    }
}

impl WarpRenders {
    /// Make the state for the results `done` of `queue`.
    pub(super) fn with_queue(queue: WarpQueue, done: Receiver<WarpDone>) -> Self {
        Self {
            queue,
            done,
            pending: Vec::new(),
            playing: Vec::new(),
            failed: Vec::new(),
            sources: Vec::new(),
            finished: 0,
        }
    }

    /// Tell the queue about a tempo change (see [`WarpQueue::tempo_changed`]).
    pub(in crate::controller) fn tempo_changed(&mut self) {
        self.queue.tempo_changed();
    }

    /// Start the renders `jobs` that do not wait or run, and cancel the waiting renders of
    /// clips that are not in `jobs`.
    fn start(&mut self, jobs: Vec<WarpNeed>) {
        // A waiting job of a clip that needs no render now is stale: the clip
        // is gone, has no warp, or has its render.
        let needed: Vec<WarpTarget> = jobs.iter().map(|job| job.1).collect();
        self.playing = jobs
            .iter()
            .filter(|job| job.0 == PLAYING)
            .map(|job| job.1)
            .collect();
        let stale = self.queue.cancel(|target| needed.contains(&target));
        self.pending.retain(|key| !stale.contains(key));
        let mut started = Vec::new();
        for (priority, target, original, audio, tempo) in jobs {
            let key = (target, tempo.key(), audio.render_key_for(&tempo));
            if self.failed.contains(&key) {
                continue;
            }
            if self.pending.contains(&key) {
                // A clip that starts to play moves its waiting render to the front.
                self.queue.set_priority(priority, target);
                continue;
            }
            let render = (Arc::as_ptr(&original) as usize, key.1, key.2);
            if started.contains(&render) || self.runs_for_another(target, render) {
                continue;
            }
            started.push(render);
            self.sources.push(render);
            self.pending.push(key);
            let job = WarpJob {
                key,
                original,
                audio,
                tempo,
            };
            if let Some(old) = self.queue.push(priority, job) {
                // The newer job replaced a job that did not start.
                self.pending.retain(|k| *k != old);
            }
        }
    }

    /// Tell if the same `render` waits or runs for another clip than `target`.
    fn runs_for_another(&self, target: WarpTarget, render: (usize, u64, u64)) -> bool {
        let other = |k: &RenderKey| k.0 != target && k.1 == render.1 && k.2 == render.2;
        self.pending.iter().any(other) && self.sources.contains(&render)
    }

    /// Take the next finished render, or `None`.
    fn next(&mut self) -> Option<WarpDone> {
        let done = self.done.try_recv().ok()?;
        self.finished += 1;
        self.pending.retain(|pending| *pending != done.key);
        Some(done)
    }

    /// Forget that the audio `original` renders with the settings `render_key`.
    fn release(&mut self, original: &Arc<AudioBuffer>, render_key: u64) {
        let source = Arc::as_ptr(original) as usize;
        self.sources
            .retain(|render| render.0 != source || render.2 != render_key);
    }

    /// Tell if the last render of `target` failed and no new render waits or runs for it.
    fn has_failed(&self, target: WarpTarget) -> bool {
        let pending = self.pending.iter().any(|k| k.0 == target);
        !pending && self.failed.iter().any(|k| k.0 == target)
    }

    /// The queue, for the tests.
    #[cfg(test)]
    pub(super) fn queue(&self) -> &WarpQueue {
        &self.queue
    }

    /// The number of finished renders, for the tests.
    #[cfg(test)]
    pub(super) fn finished(&self) -> usize {
        self.finished
    }
}

/// A finished render that goes to each clip and slot that it fits.
struct FinishedRender {
    /// The source that the render used.
    original: ClipSource,
    stretched: Stretched,
    /// The tempo map of the project at 48 kHz.
    timeline: TempoTimeline,
}

impl FinishedRender {
    /// Tell if the render is for the settings of `audio` at `tempo`. A render for an old tempo
    /// or old settings is not used: a newer render comes.
    fn fits(&self, audio: &AudioTimelineClip, tempo: &ClipTempo) -> bool {
        audio.render_key_for(&self.stretched.tempo) == self.stretched.key
            && (audio.warp.is_none() || self.stretched.tempo == *tempo)
            && audio.clip.source.same_data(&self.original)
    }

    /// Put the render into the clip or the slot `target` of `project`. Tell if it fits.
    fn put(&self, project: &mut Project, target: WarpTarget) -> bool {
        let mut changed = false;
        match target {
            WarpTarget::Clip(clip) => {
                project.change_clip(clip, |clip| {
                    let start = clip.start();
                    if let TimelineContent::Audio(audio) = &mut clip.content
                        && self.fits(audio, &audio.clip_tempo(&self.timeline, start))
                    {
                        audio.stretched = Some(self.stretched.clone());
                        changed = true;
                    }
                });
            }
            WarpTarget::Slot(track, scene) => {
                if let Some(slot) = project.slot_mut(track, scene)
                    && let SlotClip::Audio(audio) = &mut slot.clip
                    && audio.render_key_for(&self.stretched.tempo) == self.stretched.key
                {
                    audio.stretched = Some(self.stretched.clone());
                    changed = true;
                }
            }
            WarpTarget::Sample(..) => {}
        }
        changed
    }
}

impl Controller {
    /// Give the renders that the clips need now, with their priority: the
    /// clips at the play position and the playing slots first, then the
    /// other timeline clips, then the other slots.
    pub(super) fn warp_jobs(&self) -> Vec<WarpNeed> {
        // A warped timeline clip follows the tempo map over its length. A
        // slot clip has no place on the timeline: it renders for its line.
        let timeline = self.tempo_timeline(48_000.0);
        let play_tempo = ClipTempo::constant(self.play_tempo());
        let position = self.settings.position;
        let mut jobs = Vec::new();
        let mut add = |priority, target, audio: &AudioTimelineClip, tempo: ClipTempo| {
            if let ClipSource::Memory(buffer) = &audio.clip.source
                && audio.needs_render()
                && !audio.is_rendered(&tempo)
                && buffer.frames() > 0
            {
                jobs.push((priority, target, Arc::clone(buffer), audio.clone(), tempo));
            }
        };
        for track in self.project.tracks() {
            let lane = self.session.get(&track.id);
            for clip in &track.clips {
                if let TimelineContent::Audio(audio) = &clip.content {
                    let tempo = audio.clip_tempo(&timeline, clip.start());
                    let playing = lane.is_none_or(|lane| lane.arrangement)
                        && (clip.start()..clip.end(self.settings.tempo)).contains(&position);
                    let priority = if playing { PLAYING } else { TIMELINE };
                    add(priority, WarpTarget::Clip(clip.id), audio, tempo);
                }
            }
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(audio) = slot.as_ref().and_then(|s| s.clip.audio()) {
                    let playing = lane.is_some_and(|lane| {
                        lane.playing == Some(scene)
                            || lane.queued == Some(sounder_engine::Queued::Launch(scene))
                    });
                    let priority = if playing { PLAYING } else { SLOT };
                    let target = WarpTarget::Slot(track.id, scene);
                    let tempo = ClipTempo::constant(self.slot_tempo(track.id, scene));
                    add(priority, target, audio, tempo);
                }
            }
        }
        for (track, index, audio) in self.sample_warp_jobs() {
            add(
                SLOT,
                WarpTarget::Sample(track, index),
                &audio,
                play_tempo.clone(),
            );
        }
        jobs
    }

    /// The tempo in BPM that a slot clip plays with: now, if it plays, else the
    /// tempo that its line sets, or that of the song or the grid. The warp
    /// render of the clip is for this tempo.
    pub fn slot_tempo(&self, track: TrackId, scene: usize) -> f64 {
        let plays = |lane: &sounder_engine::LaneStatus| lane.playing == Some(scene);
        if self.session.get(&track).is_some_and(plays) {
            return self.play_tempo();
        }
        let own = (self.project.scenes().get(scene)).and_then(|line| line.tempo);
        own.unwrap_or_else(|| match self.line_order() {
            // In order, a line without a tempo plays with that of the song.
            Some(_) => self.settings.tempo,
            None => self.play_tempo(),
        })
    }

    /// Start the render of each clip with warp or a transpose that has no
    /// audio for its settings and the current tempo: the timeline clips and
    /// the audio clips of the session slots.
    pub(in crate::controller) fn refresh_warp(&mut self) {
        let jobs = self.warp_jobs();
        self.timeline.warp.start(jobs);
    }

    /// Tell if the last warp render of a clip failed and no new render waits
    /// or runs for it. The clip then plays the real-time stretch (D77).
    pub fn render_failed(&self, clip: ClipRef) -> bool {
        let target = match clip {
            ClipRef::Timeline(id) => WarpTarget::Clip(id),
            ClipRef::Slot(track, scene) => WarpTarget::Slot(track, scene),
        };
        self.timeline.warp.has_failed(target)
    }

    /// Tell if the last warp render of sampler sample `index` of a track failed
    /// and no new render waits or runs for it (D77).
    pub fn sample_render_failed(&self, track: TrackId, index: usize) -> bool {
        self.timeline
            .warp
            .has_failed(WarpTarget::Sample(track, index))
    }

    /// The number of the warp renders that wait or run.
    pub fn warp_renders_pending(&self) -> usize {
        self.timeline.warp.pending.len()
    }

    /// The number of the warp renders that wait or run for clips that play now.
    pub fn warp_renders_playing(&self) -> usize {
        let renders = &self.timeline.warp;
        let plays = |key: &&RenderKey| renders.playing.contains(&key.0);
        renders.pending.iter().filter(plays).count()
    }

    /// Use the finished warp renders.
    pub(in crate::controller) fn handle_warp_results(&mut self) {
        let mut changed = false;
        while let Some(done) = self.timeline.warp.next() {
            let WarpDone {
                key,
                original,
                stretched,
            } = done;
            let Some(stretched) = stretched else {
                self.timeline.warp.release(&original, key.2);
                // The clip plays the real-time stretch. One notice for each render.
                self.timeline.warp.failed.push(key);
                self.notice(
                    NoticeKind::Error,
                    "A warp render failed. The clip plays with the real-time stretch. \
                     Change the warp of the clip to try again."
                        .into(),
                );
                continue;
            };
            changed |= match key.0 {
                WarpTarget::Sample(track, index) => {
                    self.take_sample_render(track, index, &original, &stretched)
                }
                target => {
                    self.timeline.warp.release(&original, stretched.key);
                    self.use_render(
                        target,
                        &FinishedRender {
                            original: ClipSource::Memory(original),
                            stretched,
                            timeline: self.tempo_timeline(48_000.0),
                        },
                    )
                }
            };
        }
        if changed {
            self.rebuild_graph();
        }
    }

    /// Put a render of the clip `target` into each clip and slot that it fits: clips with the
    /// same audio, settings and tempo share it (their jobs did not start). Tell if one has it.
    fn use_render(&mut self, target: WarpTarget, render: &FinishedRender) -> bool {
        let mut targets = Vec::new();
        for track in self.project.tracks() {
            for clip in &track.clips {
                if let TimelineContent::Audio(audio) = &clip.content
                    && (WarpTarget::Clip(clip.id) == target
                        || render.fits(audio, &audio.clip_tempo(&render.timeline, clip.start())))
                {
                    targets.push(WarpTarget::Clip(clip.id));
                }
            }
            for (scene, slot) in track.slots.iter().enumerate() {
                let tempo = ClipTempo::constant(self.slot_tempo(track.id, scene));
                if let Some(audio) = slot.as_ref().and_then(|s| s.clip.audio())
                    && render.fits(audio, &tempo)
                {
                    targets.push(WarpTarget::Slot(track.id, scene));
                }
            }
        }
        let mut changed = false;
        self.apply_everywhere(|project| {
            for &target in &targets {
                changed |= render.put(project, target);
            }
        });
        changed
    }
}

//! The warp renders: which clips need one, the queue and the use of the finished renders.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::TrackId;
use sounder_model::{AudioTimelineClip, ClipSource, ClipTempo, SlotClip, TimelineContent};

use crate::controller::warp_queue::{
    PLAYING, RenderKey, SLOT, TIMELINE, WarpDone, WarpJob, WarpTarget,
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
        // A waiting job of a clip that needs no render now is stale: the clip
        // is gone, has no warp, or has its render.
        let needed: Vec<WarpTarget> = jobs.iter().map(|job| job.1).collect();
        self.timeline.warp_playing = jobs
            .iter()
            .filter(|job| job.0 == PLAYING)
            .map(|job| job.1)
            .collect();
        let stale = self
            .timeline
            .warp_queue
            .cancel(|target| needed.contains(&target));
        self.timeline
            .warp_pending
            .retain(|key| !stale.contains(key));
        // Clips with the same audio, settings and tempo share one render: a
        // big project has the same loop in many slots.
        let mut started = Vec::new();
        for (priority, target, original, audio, tempo) in jobs {
            let key = (target, tempo.key(), audio.render_key_for(&tempo));
            if self.timeline.warp_failed.contains(&key) {
                continue;
            }
            if self.timeline.warp_pending.contains(&key) {
                // A clip that starts to play moves its waiting render to the front.
                self.timeline.warp_queue.set_priority(priority, target);
                continue;
            }
            let render = (Arc::as_ptr(&original) as usize, key.1, key.2);
            let other = |k: &RenderKey| k.0 != target && k.1 == render.1 && k.2 == render.2;
            if started.contains(&render)
                || (self.timeline.warp_pending.iter().any(other)
                    && self.timeline.warp_sources.contains(&render))
            {
                continue;
            }
            started.push(render);
            self.timeline.warp_sources.push(render);
            self.timeline.warp_pending.push(key);
            let job = WarpJob {
                key,
                original,
                audio,
                tempo,
            };
            if let Some(old) = self.timeline.warp_queue.push(priority, job) {
                // The newer job replaced a job that did not start.
                self.timeline.warp_pending.retain(|k| *k != old);
            }
        }
    }

    /// Tell if the last warp render of a clip failed and no new render waits
    /// or runs for it. The clip then plays the real-time stretch (D77).
    pub fn render_failed(&self, clip: ClipRef) -> bool {
        let target = match clip {
            ClipRef::Timeline(id) => WarpTarget::Clip(id),
            ClipRef::Slot(track, scene) => WarpTarget::Slot(track, scene),
        };
        let pending = self.timeline.warp_pending.iter().any(|k| k.0 == target);
        !pending && self.timeline.warp_failed.iter().any(|k| k.0 == target)
    }

    /// Tell if the last warp render of sampler sample `index` of a track failed
    /// and no new render waits or runs for it (D77).
    pub fn sample_render_failed(&self, track: TrackId, index: usize) -> bool {
        let target = WarpTarget::Sample(track, index);
        let pending = self.timeline.warp_pending.iter().any(|k| k.0 == target);
        !pending && self.timeline.warp_failed.iter().any(|k| k.0 == target)
    }

    /// The number of the warp renders that wait or run.
    pub fn warp_renders_pending(&self) -> usize {
        self.timeline.warp_pending.len()
    }

    /// The number of the warp renders that wait or run for clips that play now.
    pub fn warp_renders_playing(&self) -> usize {
        self.timeline
            .warp_pending
            .iter()
            .filter(|key| self.timeline.warp_playing.contains(&key.0))
            .count()
    }

    /// Use the finished warp renders.
    pub(in crate::controller) fn handle_warp_results(&mut self) {
        let mut changed = false;
        while let Ok(done) = self.timeline.warp_rx.try_recv() {
            self.timeline.warp_renders += 1;
            let WarpDone {
                key,
                original,
                stretched,
            } = done;
            let target = key.0;
            self.timeline.warp_pending.retain(|pending| *pending != key);
            let Some(stretched) = stretched else {
                let source = Arc::as_ptr(&original) as usize;
                self.timeline
                    .warp_sources
                    .retain(|render| render.0 != source || render.2 != key.2);
                // The clip plays the real-time stretch. One notice for each render.
                self.timeline.warp_failed.push(key);
                self.notice(
                    NoticeKind::Error,
                    "A warp render failed. The clip plays with the real-time stretch. \
                     Change the warp of the clip to try again."
                        .into(),
                );
                continue;
            };
            if let WarpTarget::Sample(track, index) = target {
                changed |= self.take_sample_render(track, index, &original, &stretched);
                continue;
            }
            let source = Arc::as_ptr(&original) as usize;
            let original = ClipSource::Memory(original);
            let timeline = self.tempo_timeline(48_000.0);
            // A render for an old tempo or old settings is not used: a newer render comes.
            let fits = |audio: &AudioTimelineClip, tempo: &ClipTempo| {
                audio.render_key_for(&stretched.tempo) == stretched.key
                    && (audio.warp.is_none() || stretched.tempo == *tempo)
                    && audio.clip.source.same_data(&original)
            };
            // The render goes to each clip and slot that it fits: clips with the
            // same audio, settings and tempo share it (their jobs did not start).
            self.timeline
                .warp_sources
                .retain(|render| render.0 != source || render.2 != stretched.key);
            let mut targets = Vec::new();
            for track in self.project.tracks() {
                for clip in &track.clips {
                    if let TimelineContent::Audio(audio) = &clip.content
                        && (WarpTarget::Clip(clip.id) == target
                            || fits(audio, &audio.clip_tempo(&timeline, clip.start())))
                    {
                        targets.push(WarpTarget::Clip(clip.id));
                    }
                }
                for (scene, slot) in track.slots.iter().enumerate() {
                    let tempo = ClipTempo::constant(self.slot_tempo(track.id, scene));
                    if let Some(audio) = slot.as_ref().and_then(|s| s.clip.audio())
                        && fits(audio, &tempo)
                    {
                        targets.push(WarpTarget::Slot(track.id, scene));
                    }
                }
            }
            self.apply_everywhere(|project| {
                for &target in &targets {
                    match target {
                        WarpTarget::Clip(clip) => {
                            project.change_clip(clip, |clip| {
                                let start = clip.start();
                                if let TimelineContent::Audio(audio) = &mut clip.content
                                    && fits(audio, &audio.clip_tempo(&timeline, start))
                                {
                                    audio.stretched = Some(stretched.clone());
                                    changed = true;
                                }
                            });
                        }
                        WarpTarget::Slot(track, scene) => {
                            if let Some(slot) = project.slot_mut(track, scene)
                                && let SlotClip::Audio(audio) = &mut slot.clip
                                && audio.render_key_for(&stretched.tempo) == stretched.key
                            {
                                audio.stretched = Some(stretched.clone());
                                changed = true;
                            }
                        }
                        WarpTarget::Sample(..) => {}
                    }
                }
            });
        }
        if changed {
            self.rebuild_graph();
        }
    }
}

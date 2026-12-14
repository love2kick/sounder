//! The Session view in the audio thread: clip slots, launches and stops.
//!
//! Each track has one [`SessionLane`]. A press, a release or a stop makes a
//! pending action. The action waits for the next step of the launch grid and
//! fires at the first sample at or after that tick, the same rule as the
//! metronome beats. Thus a launch is exact to the sample.
//!
//! Rules (as in Ableton Live):
//!
//! - One session clip plays on each track at a time. A launch stops the clip
//!   that plays on the track.
//! - A launch takes the track away from the arrangement: the arrangement clip
//!   fades out. "Back to arrangement" stops the session clips and fades the
//!   arrangement clips in again.
//! - A press on an empty slot stops the track.
//! - A launch with the transport stopped starts the transport and the clip at once.
//! - A transport stop stops all session clips and clears the pending actions.
//! - A transport jump (locate, loop wrap, tempo change) moves a pending action
//!   to the next grid step after the new position.

use sounder_dsp::SmoothedValue;
use sounder_model::{ClipParams, LaunchMode, TrackModel};

use crate::clip::{ClipPlayer, TransportFrame};
use crate::mixer::continued;

/// The fade of the arrangement clip when a session clip takes the track, in seconds.
const ARRANGEMENT_FADE_SECONDS: f32 = 0.004;

/// The tolerance in ticks for float errors in grid positions.
const GRID_EPSILON: f64 = 1e-6;

/// An action that waits for the launch grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queued {
    /// Launch the clip in this slot (scene index).
    Launch(usize),
    /// Stop the session clip of the track.
    Stop,
}

/// The session state of a track, for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneStatus {
    /// The slot (scene index) that plays, or `None`.
    pub playing: Option<usize>,
    /// The action that waits for the launch grid, or `None`.
    pub queued: Option<Queued>,
    /// Tells if the track plays its arrangement clip.
    pub arrangement: bool,
}

/// When a pending action fires.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FireAt {
    /// At the next frame.
    Now,
    /// At the next grid step. The lane calculates it at the next frame.
    NextStep,
    /// At this tick. The value is valid for one transport generation.
    Tick(f64, u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pending {
    action: Queued,
    at: FireAt,
}

/// The play state of one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceState {
    Idle,
    Playing,
    /// The clip fades out after a stop.
    Releasing,
}

/// One clip slot in the audio thread.
struct SlotNode {
    player: ClipPlayer,
    /// The clip settings from the model. A launch sets the start.
    base: ClipParams,
    mode: LaunchMode,
    state: VoiceState,
}

/// The session clips of one track.
pub(crate) struct SessionLane {
    /// One entry for each scene.
    slots: Vec<Option<SlotNode>>,
    playing: Option<usize>,
    pending: Option<Pending>,
    /// The slot that the user holds in repeat mode.
    repeat: Option<usize>,
    arrangement: bool,
    arrangement_level: SmoothedValue,
    transport_playing: bool,
    /// Tells if the status changed since the last report.
    dirty: bool,
}

impl SessionLane {
    /// Make the lane of a track. Call this in the UI thread: it allocates.
    ///
    /// A slot clip with a different sample rate is not in the lane.
    pub(crate) fn new(track: &TrackModel, sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        let slots = track
            .slots
            .iter()
            .map(|slot| {
                let slot = slot.as_ref()?;
                let clip = &slot.clip;
                (clip.sample_rate == sample_rate).then(|| SlotNode {
                    player: ClipPlayer::new(clip.source.clone(), clip.params, rate),
                    base: clip.params,
                    mode: slot.mode,
                    state: VoiceState::Idle,
                })
            })
            .collect();
        let fade = SmoothedValue::ramp_samples_for(ARRANGEMENT_FADE_SECONDS, rate);
        Self {
            slots,
            playing: None,
            pending: None,
            repeat: None,
            arrangement: true,
            arrangement_level: SmoothedValue::new(1.0, fade),
            transport_playing: false,
            dirty: true,
        }
    }

    /// The state for the user.
    pub(crate) fn status(&self) -> LaneStatus {
        LaneStatus {
            playing: self.playing,
            queued: self.pending.map(|p| p.action),
            arrangement: self.arrangement,
        }
    }

    /// Give the status if it changed since the last call. `report` gives `false`
    /// if it cannot take the status now: then the next call tries again.
    pub(crate) fn report_change(&mut self, report: impl FnOnce(LaneStatus) -> bool) {
        if self.dirty && report(self.status()) {
            self.dirty = false;
        }
    }

    /// Continue the play state of `old` after a graph swap. Does not allocate.
    ///
    /// The slots match by their audio data, so a new or removed scene does not
    /// stop a clip that plays.
    pub(crate) fn take_state_from(&mut self, old: &SessionLane) {
        self.arrangement = old.arrangement;
        self.arrangement_level = continued(
            old.arrangement_level,
            if old.arrangement { 1.0 } else { 0.0 },
        );
        self.transport_playing = old.transport_playing;
        self.dirty = true;

        let map = |index: Option<usize>| index.and_then(|i| self.matching_slot(old, i));
        let playing = map(old.playing);
        let repeat = map(old.repeat);
        let pending = old.pending.and_then(|p| match p.action {
            Queued::Stop => Some(p),
            Queued::Launch(i) => map(Some(i)).map(|j| Pending {
                action: Queued::Launch(j),
                ..p
            }),
        });

        for (index, old_slot) in old.slots.iter().enumerate() {
            let Some(old_node) = old_slot.as_ref().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            if let Some(node) = self
                .matching_slot(old, index)
                .and_then(|j| self.slots[j].as_mut())
            {
                node.player.take_play_state_from(&old_node.player);
                node.state = old_node.state;
            }
        }
        self.playing = playing;
        self.repeat = repeat;
        self.pending = pending;
    }

    /// Give the index of the slot in this lane with the same audio data as slot `index` of `old`.
    fn matching_slot(&self, old: &SessionLane, index: usize) -> Option<usize> {
        let source = old.slots.get(index)?.as_ref()?.player.source();
        // The same index first: two slots can use the same data.
        let same = |j: usize| {
            self.slots
                .get(j)
                .and_then(Option::as_ref)
                .is_some_and(|n| n.player.source().same_data(source))
        };
        if same(index) {
            return Some(index);
        }
        (0..self.slots.len()).find(|&j| same(j))
    }

    /// Change the launch mode of a slot. Give `false` if the slot is empty.
    pub(crate) fn set_mode(&mut self, slot: usize, mode: LaunchMode) -> bool {
        match self.slots.get_mut(slot).and_then(Option::as_mut) {
            Some(node) => {
                node.mode = mode;
                true
            }
            None => false,
        }
    }

    /// Handle a press on a slot. `now` fires the action at the next frame.
    pub(crate) fn press(&mut self, slot: usize, now: bool) {
        let Some(mode) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| n.mode)
        else {
            self.request(Queued::Stop, now);
            return;
        };
        match mode {
            LaunchMode::Trigger | LaunchMode::Gate => self.request(Queued::Launch(slot), now),
            LaunchMode::Toggle => {
                if self.pending.map(|p| p.action) == Some(Queued::Launch(slot)) {
                    self.pending = None;
                    self.dirty = true;
                } else if self.playing == Some(slot) {
                    self.request(Queued::Stop, now);
                } else {
                    self.request(Queued::Launch(slot), now);
                }
            }
            LaunchMode::Repeat => {
                self.repeat = Some(slot);
                self.request(Queued::Launch(slot), now);
            }
        }
    }

    /// Handle the release of a slot.
    pub(crate) fn release(&mut self, slot: usize, now: bool) {
        let Some(mode) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| n.mode)
        else {
            return;
        };
        let active = self.playing == Some(slot)
            || self.pending.map(|p| p.action) == Some(Queued::Launch(slot));
        match mode {
            LaunchMode::Gate if active => self.request(Queued::Stop, now),
            LaunchMode::Repeat if self.repeat == Some(slot) => {
                self.repeat = None;
                self.request(Queued::Stop, now);
            }
            _ => {}
        }
    }

    /// Launch a slot with trigger behavior (a scene launch). An empty slot stops the track.
    pub(crate) fn launch(&mut self, slot: usize, now: bool) {
        self.repeat = None;
        let action = if self.slots.get(slot).is_some_and(Option::is_some) {
            Queued::Launch(slot)
        } else {
            Queued::Stop
        };
        self.request(action, now);
    }

    /// Stop the session clip at the next grid step.
    pub(crate) fn stop(&mut self, now: bool) {
        self.repeat = None;
        self.request(Queued::Stop, now);
    }

    /// Stop the session clip now and play the arrangement clip again.
    pub(crate) fn back_to_arrangement(&mut self) {
        self.stop_now();
        self.arrangement = true;
        self.arrangement_level.set_target(1.0);
        self.dirty = true;
    }

    /// Give the next level of the arrangement clip: 1 when the arrangement plays, 0 when not.
    pub(crate) fn next_arrangement_level(&mut self) -> f32 {
        self.arrangement_level.next_value()
    }

    /// Process one frame: fire a pending action that is due and mix the slot clips.
    pub(crate) fn process(&mut self, transport: &TransportFrame, grid: Option<f64>) -> (f32, f32) {
        if self.transport_playing && !transport.playing {
            self.stop_now();
        }
        self.transport_playing = transport.playing;
        if transport.playing {
            self.update_pending(transport, grid);
        }

        let mut out = (0.0, 0.0);
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(node) = slot.as_mut().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            let (left, right) = node.player.next_frame(transport);
            out.0 += left;
            out.1 += right;
            let ended = match node.state {
                VoiceState::Releasing => node.player.is_silent(),
                _ => node.player.has_ended(transport.samples_per_tick),
            };
            if ended {
                node.state = VoiceState::Idle;
                if self.playing == Some(index) {
                    self.playing = None;
                    self.dirty = true;
                }
            }
        }
        out
    }

    fn request(&mut self, action: Queued, now: bool) {
        let at = if now { FireAt::Now } else { FireAt::NextStep };
        self.pending = Some(Pending { action, at });
        self.dirty = true;
    }

    /// Calculate the fire tick of the pending action and fire it when it is due.
    fn update_pending(&mut self, transport: &TransportFrame, grid: Option<f64>) {
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        let position = transport.position;
        let tick = match pending.at {
            FireAt::Now => position,
            FireAt::Tick(tick, generation) if generation == transport.generation => tick,
            // A new step, or the position jumped: use the next step after the position.
            FireAt::NextStep | FireAt::Tick(..) => {
                let tick = next_step(position, grid);
                pending.at = FireAt::Tick(tick, transport.generation);
                tick
            }
        };
        if position + GRID_EPSILON >= tick {
            let action = pending.action;
            self.fire(action, tick, transport.generation, grid);
        }
    }

    fn fire(&mut self, action: Queued, tick: f64, generation: u64, grid: Option<f64>) {
        self.pending = None;
        self.dirty = true;
        match action {
            Queued::Stop => {
                self.repeat = None;
                if let Some(playing) = self.playing.take() {
                    self.release_slot(playing);
                }
            }
            Queued::Launch(slot) => {
                let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) else {
                    return;
                };
                let looped = node.base.looped;
                node.player.set_params(ClipParams {
                    start: tick,
                    // A looped session clip repeats until a stop.
                    loop_length: if looped { f64::INFINITY } else { 0.0 },
                    ..node.base
                });
                node.state = VoiceState::Playing;
                if let Some(previous) = self.playing.replace(slot)
                    && previous != slot
                {
                    self.release_slot(previous);
                }
                self.arrangement = false;
                self.arrangement_level.set_target(0.0);
                if self.repeat == Some(slot)
                    && let Some(step) = grid
                {
                    self.pending = Some(Pending {
                        action: Queued::Launch(slot),
                        at: FireAt::Tick(tick + step, generation),
                    });
                }
            }
        }
    }

    /// Stop now: fade out the session clip and clear the pending action.
    fn stop_now(&mut self) {
        if let Some(playing) = self.playing.take() {
            self.release_slot(playing);
        }
        self.pending = None;
        self.repeat = None;
        self.dirty = true;
    }

    fn release_slot(&mut self, slot: usize) {
        if let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            node.player.release();
            node.state = VoiceState::Releasing;
        }
    }
}

/// Give the first grid step at or after `position`. No grid gives `position`.
fn next_step(position: f64, grid: Option<f64>) -> f64 {
    match grid {
        Some(step) => ((position - GRID_EPSILON) / step).ceil().max(0.0) * step,
        None => position,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::{TempoMap, TimeSignature};
    use sounder_model::{ClipModel, ClipSource, Project, SlotModel};

    use super::*;
    use crate::transport::{LoopRange, Transport};

    /// At 48 kHz and 120 BPM, one tick is 25 samples and one bar is 96000 samples.
    const RATE: u32 = 48_000;
    const BAR: usize = 96_000;
    const BAR_TICKS: f64 = 3_840.0;

    /// A slot with `frames` frames of `value`, without fades.
    fn slot(value: f32, frames: usize, looped: bool, mode: LaunchMode) -> SlotModel {
        slot_with(vec![value; frames], looped, mode)
    }

    fn slot_with(samples: Vec<f32>, looped: bool, mode: LaunchMode) -> SlotModel {
        let frames = samples.len() as u64;
        let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
        SlotModel {
            name: "clip".into(),
            file: None,
            clip: ClipModel {
                source: ClipSource::Memory(buffer),
                sample_rate: RATE,
                params: ClipParams {
                    looped,
                    fade_in: 0,
                    fade_out: 0,
                    ..ClipParams::full(frames, 0.0, RATE as f32)
                },
            },
            mode,
        }
    }

    fn lane(slots: Vec<Option<SlotModel>>) -> SessionLane {
        let mut project = Project::new();
        for _ in &slots {
            project.add_scene("scene");
        }
        let track = project.add_track("t", None, None);
        for (scene, slot) in slots.into_iter().enumerate() {
            project.set_slot(track, scene, slot).unwrap();
        }
        SessionLane::new(project.track(track).unwrap(), RATE)
    }

    fn transport() -> Transport {
        Transport::new(
            TempoMap::new(f64::from(RATE), 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, BAR_TICKS * 4.0).unwrap(),
            false,
        )
    }

    fn frame_of(t: &Transport) -> TransportFrame {
        TransportFrame {
            playing: t.is_playing(),
            position: t.position(),
            generation: t.generation(),
            samples_per_tick: t.samples_per_tick(),
            loop_start: t.active_loop_start(),
        }
    }

    /// Run `samples` samples. Give the left channel.
    fn run(
        lane: &mut SessionLane,
        t: &mut Transport,
        samples: usize,
        grid: Option<f64>,
    ) -> Vec<f32> {
        (0..samples)
            .map(|_| {
                let out = lane.process(&frame_of(t), grid);
                t.step();
                out.0
            })
            .collect()
    }

    fn first_sound(samples: &[f32]) -> Option<usize> {
        samples.iter().position(|&s| s != 0.0)
    }

    #[test]
    fn launch_starts_at_next_bar_exactly() {
        let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        assert_eq!(lane.status().queued, Some(Queued::Launch(0)));
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        // The run started at sample 1000. The next bar is sample 96000.
        assert_eq!(first_sound(&out), Some(BAR - 1_000));
        assert_eq!(lane.status().playing, Some(0));
        assert_eq!(lane.status().queued, None);
        assert_eq!(out[out.len() - 1], 0.5);
    }

    #[test]
    fn launch_without_grid_starts_at_once() {
        let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, None);
        lane.press(0, false);
        assert_eq!(first_sound(&run(&mut lane, &mut t, 100, None)), Some(0));
    }

    #[test]
    fn looped_clip_repeats_and_one_shot_ends() {
        let mut looped = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        looped.press(0, true);
        let out = run(&mut looped, &mut t, 1_000, None);
        assert_eq!(out[999], 0.5);
        assert_eq!(looped.status().playing, Some(0));

        let mut one_shot = lane(vec![Some(slot(0.5, 100, false, LaunchMode::Trigger))]);
        one_shot.press(0, true);
        let out = run(&mut one_shot, &mut t, 1_000, None);
        assert_eq!(out[999], 0.0);
        assert_eq!(one_shot.status().playing, None);
    }

    #[test]
    fn one_clip_plays_on_each_track() {
        let mut lane = lane(vec![
            Some(slot(0.5, 100, true, LaunchMode::Trigger)),
            Some(slot(0.25, 100, true, LaunchMode::Trigger)),
        ]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, None);
        lane.press(1, true);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.25);
        assert_eq!(lane.status().playing, Some(1));
    }

    #[test]
    fn stop_waits_for_grid_and_fades_out() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.stop(false);
        assert_eq!(lane.status().queued, Some(Queued::Stop));
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(out[BAR - 1_000 - 1], 0.5);
        // The 4 ms fade is 192 samples.
        assert!(out[BAR - 1_000 + 200..].iter().all(|&s| s == 0.0));
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn gate_stops_on_release() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Gate))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, None);
        lane.release(0, false);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.0);
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn trigger_ignores_release() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        lane.release(0, false);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.5);
    }

    #[test]
    fn toggle_starts_and_stops() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Toggle))]);
        let mut t = transport();
        t.play();
        lane.press(0, false);
        run(&mut lane, &mut t, 10, None);
        assert_eq!(lane.status().playing, Some(0));
        lane.press(0, false);
        run(&mut lane, &mut t, 1_000, None);
        assert_eq!(lane.status().playing, None);
        // A second press before the launch cancels it.
        lane.press(0, false);
        lane.press(0, false);
        assert_eq!(lane.status().queued, None);
    }

    #[test]
    fn repeat_launches_again_at_each_step_until_release() {
        // A ramp: the output shows the play position in the clip.
        let ramp: Vec<f32> = (0..50_000).map(|n| n as f32 / 50_000.0).collect();
        let mut lane = lane(vec![Some(slot_with(
            ramp.clone(),
            true,
            LaunchMode::Repeat,
        ))]);
        let mut t = transport();
        t.play();
        let quarter = 960.0;
        lane.press(0, false);
        // One quarter note is 24000 samples. The launch is at sample 0.
        let out = run(&mut lane, &mut t, 24_000 + 1_000, Some(quarter));
        // After the second launch and its 192-sample crossfade, the clip is at frame 1000 again.
        assert!((out[24_000 + 999] - ramp[999]).abs() < 1e-6);
        lane.release(0, false);
        assert_eq!(lane.status().queued, Some(Queued::Stop));
        let out = run(&mut lane, &mut t, 24_000, Some(quarter));
        assert_eq!(out[out.len() - 1], 0.0);
    }

    #[test]
    fn empty_slot_stops_the_track() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger)), None]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 100, None);
        lane.press(1, false);
        run(&mut lane, &mut t, 1_000, None);
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn transport_stop_stops_clips_and_clears_pending() {
        let mut lane = lane(vec![
            Some(slot(0.5, 100, true, LaunchMode::Trigger)),
            Some(slot(0.25, 100, true, LaunchMode::Trigger)),
        ]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 100, Some(BAR_TICKS));
        lane.press(1, false);
        t.stop();
        let out = run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        assert_eq!(out[999], 0.0);
        assert_eq!(lane.status().playing, None);
        assert_eq!(lane.status().queued, None);
    }

    #[test]
    fn jump_moves_pending_launch_to_next_step_after_new_position() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        run(&mut lane, &mut t, 10, Some(BAR_TICKS));
        // Jump to bar 5 and a half: the launch moves to the start of bar 6.
        t.locate(BAR_TICKS * 4.5);
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(first_sound(&out), Some(BAR / 2));
    }

    #[test]
    fn launch_takes_track_from_arrangement() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        assert!(lane.status().arrangement);
        lane.press(0, true);
        run(&mut lane, &mut t, 1, None);
        assert!(!lane.status().arrangement);
        for _ in 0..500 {
            lane.next_arrangement_level();
        }
        assert_eq!(lane.next_arrangement_level(), 0.0);

        lane.back_to_arrangement();
        assert!(lane.status().arrangement);
        assert_eq!(lane.status().playing, None);
        for _ in 0..500 {
            lane.next_arrangement_level();
        }
        assert_eq!(lane.next_arrangement_level(), 1.0);
    }

    #[test]
    fn report_change_sends_once_after_each_change() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut reports = 0;
        lane.report_change(|_| {
            reports += 1;
            true
        });
        lane.report_change(|_| {
            reports += 1;
            true
        });
        assert_eq!(reports, 1);
        lane.press(0, false);
        // A full status queue: the lane tries again at the next call.
        lane.report_change(|_| false);
        lane.report_change(|status| {
            reports += 1;
            status.queued == Some(Queued::Launch(0))
        });
        assert_eq!(reports, 2);
    }

    #[test]
    fn graph_swap_keeps_playing_clip_in_moved_slot() {
        let clip = slot(0.5, 100, true, LaunchMode::Trigger);
        let mut old = lane(vec![Some(clip.clone()), None]);
        let mut t = transport();
        t.play();
        old.press(0, true);
        run(&mut old, &mut t, 1_000, None);

        // A new scene at the top moves the clip to slot 1.
        let mut new = lane(vec![None, Some(clip)]);
        new.take_state_from(&old);
        assert_eq!(new.status().playing, Some(1));
        assert!(!new.status().arrangement);
        let out = run(&mut new, &mut t, 10, None);
        assert!(out.iter().all(|&s| s == 0.5));
    }

    #[test]
    fn next_step_rounds_up_to_grid() {
        assert_eq!(next_step(0.0, Some(960.0)), 0.0);
        assert_eq!(next_step(1.0, Some(960.0)), 960.0);
        assert_eq!(next_step(960.0 - 1e-9, Some(960.0)), 960.0);
        assert_eq!(next_step(123.4, None), 123.4);
    }
}

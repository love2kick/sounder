//! Scene launches in the audio thread: scene tempo, time signature and follow actions.
//!
//! A scene launch waits for the global launch grid like a clip launch. The
//! engine finds the launch tick, and at that tick it:
//!
//! 1. Sets the tempo and the time signature of the scene, if the scene has them.
//! 2. Tells each track to launch its slot of the scene at the same tick.
//! 3. Starts the follow time of the scene.
//!
//! The engine ends a graph block before the frame of a scene event. Thus the
//! tracks process the frames after the event with the new tempo, the new
//! launch grid and their new pending launches. A transport jump moves a
//! pending scene launch to the next grid step, the same rule as the tracks.

use sounder_core::time::TimeSignature;
use sounder_model::{FollowAction, FollowKind, SceneModel};

use crate::session::{FULL_VELOCITY, GRID_EPSILON, next_step};

/// The settings of a scene in the render graph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SceneNode {
    /// The tempo in BPM that a launch sets, or `None`.
    pub tempo: Option<f64>,
    /// The time signature that a launch sets, or `None`.
    pub signature: Option<TimeSignature>,
    /// The follow action, or `None`.
    pub follow: Option<FollowAction>,
}

impl SceneNode {
    /// Make the node of a scene.
    pub(crate) fn new(scene: &SceneModel) -> Self {
        Self {
            tempo: scene.tempo,
            signature: scene.time_signature(),
            follow: scene.follow,
        }
    }
}

/// The scene state for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneStatus {
    /// The last scene that started, or `None` after a stop.
    pub playing: Option<usize>,
    /// The scene that waits for the launch grid, or `None`.
    pub queued: Option<usize>,
}

/// A scene event that is due now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SceneEvent {
    /// Launch a scene at a tick with a velocity.
    Launch {
        /// The scene index.
        scene: usize,
        /// The launch tick.
        tick: f64,
        /// The launch velocity from 1 to 127.
        velocity: u8,
        /// Tells if the tracks got the launch before: [`ScenePlayer::request`]
        /// came for it, and not a follow action.
        queued: bool,
    },
    /// Stop all session clips at a tick (a follow action).
    Stop {
        /// The stop tick.
        tick: f64,
    },
}

/// The launch tick of a scene that starts with the transport, after a count-in.
pub(crate) const AT_START: f64 = f64::NEG_INFINITY;

#[derive(Debug, Clone, Copy, PartialEq)]
struct PendingScene {
    scene: usize,
    tick: f64,
    generation: u64,
    velocity: u8,
}

/// The scene launches and the scene follow actions of the engine.
#[derive(Debug, Clone)]
pub(crate) struct ScenePlayer {
    pending: Option<PendingScene>,
    playing: Option<usize>,
    /// The tick of the follow action of the playing scene, or `None`.
    follow_at: Option<f64>,
    /// The state of the random numbers for follow actions.
    random: u32,
    /// Tells if the status changed since the last report.
    dirty: bool,
}

impl Default for ScenePlayer {
    fn default() -> Self {
        Self {
            pending: None,
            playing: None,
            follow_at: None,
            random: 0x2545_F491,
            dirty: false,
        }
    }
}

impl ScenePlayer {
    /// Queue a scene launch at `tick` of the transport generation `generation`,
    /// or with the start of the transport ([`AT_START`]).
    /// The follow action of the playing scene does not act any more.
    pub(crate) fn request(&mut self, scene: usize, tick: f64, generation: u64, velocity: u8) {
        self.pending = Some(PendingScene {
            scene,
            tick,
            generation,
            velocity,
        });
        self.follow_at = None;
        self.dirty = true;
    }

    /// Forget the pending launch, the playing scene and its follow action.
    pub(crate) fn clear(&mut self) {
        if self.pending.is_some() || self.playing.is_some() || self.follow_at.is_some() {
            self.dirty = true;
        }
        self.pending = None;
        self.playing = None;
        self.follow_at = None;
    }

    /// Forget the launch that waits. Give `false` if none waits.
    pub(crate) fn cancel_launch(&mut self) -> bool {
        let waited = self.pending.take().is_some();
        self.dirty |= waited;
        waited
    }

    /// Tell if no launch waits and no follow action runs.
    pub(crate) fn is_idle(&self) -> bool {
        self.pending.is_none() && self.follow_at.is_none()
    }

    /// Forget the scenes from index `count`: a graph with fewer scenes came.
    pub(crate) fn limit(&mut self, count: usize) {
        let outside = |scene: Option<usize>| scene.is_some_and(|s| s >= count);
        if outside(self.pending.map(|p| p.scene)) || outside(self.playing) {
            self.clear();
        }
    }

    /// Move the scene indices after a change of the scenes: entry `i` of
    /// `map` is the new index of old scene `i`, or `None` for a removed scene.
    pub(crate) fn remap(&mut self, map: &[Option<usize>]) {
        let new = |scene: usize| map.get(scene).copied().flatten();
        if let Some(pending) = &mut self.pending {
            match new(pending.scene) {
                Some(scene) => pending.scene = scene,
                None => self.pending = None,
            }
        }
        self.playing = self.playing.and_then(new);
        if self.playing.is_none() {
            self.follow_at = None;
        }
        self.dirty = true;
    }

    /// Tell if an event is due at `position`. Call this once for each frame.
    ///
    /// A new transport generation moves a pending launch to the next grid step
    /// after `position`.
    pub(crate) fn is_due(
        &mut self,
        position: f64,
        generation: u64,
        (grid, origin): (Option<f64>, f64),
    ) -> bool {
        if let Some(pending) = &mut self.pending {
            if pending.generation != generation && pending.tick != AT_START {
                pending.tick = next_step(position, grid, origin);
                pending.generation = generation;
            }
            return position + GRID_EPSILON >= pending.tick;
        }
        self.follow_at
            .is_some_and(|at| position + GRID_EPSILON >= at)
    }

    /// Take the event that [`ScenePlayer::is_due`] found, or `None` if the
    /// follow action does nothing. `scenes` are the scenes of the graph.
    pub(crate) fn take_event(&mut self, scenes: &[SceneNode]) -> Option<SceneEvent> {
        if let Some(pending) = self.pending.take() {
            self.dirty = true;
            return Some(SceneEvent::Launch {
                scene: pending.scene,
                tick: pending.tick,
                velocity: pending.velocity,
                queued: true,
            });
        }
        let tick = self.follow_at.take()?;
        let current = self.playing?;
        let follow = scenes.get(current)?.follow?;
        let kind = follow.choose(self.next_random());
        if kind == FollowKind::Stop {
            return Some(SceneEvent::Stop { tick });
        }
        let scene = kind.target(current, scenes.len(), self.next_random())?;
        Some(SceneEvent::Launch {
            scene,
            tick,
            velocity: FULL_VELOCITY,
            queued: false,
        })
    }

    /// Note that a scene started at `tick`. A follow time in ticks (more than
    /// 0) starts the follow action. It waits at least one tick: a smaller time
    /// can round to the launch tick and launch again in the same frame.
    pub(crate) fn started(&mut self, scene: usize, tick: f64, follow_time: Option<f64>) {
        self.playing = Some(scene);
        self.follow_at = follow_time.filter(|&t| t > 0.0).map(|t| tick + t.max(1.0));
        self.dirty = true;
    }

    /// Give the status if it changed since the last call. `report` gives
    /// `false` if it cannot take the status now: then the next call tries again.
    pub(crate) fn report_change(&mut self, report: impl FnOnce(SceneStatus) -> bool) {
        let status = SceneStatus {
            playing: self.playing,
            queued: self.pending.map(|p| p.scene),
        };
        if self.dirty && report(status) {
            self.dirty = false;
        }
    }

    /// Give the next random value in `0.0..1.0` (xorshift).
    fn next_random(&mut self) -> f32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn follow(a: FollowKind, time: f64) -> Option<FollowAction> {
        Some(FollowAction {
            a,
            time,
            ..FollowAction::default()
        })
    }

    fn scenes(count: usize, follow: Option<FollowAction>) -> Vec<SceneNode> {
        vec![
            SceneNode {
                tempo: None,
                signature: None,
                follow,
            };
            count
        ]
    }

    #[test]
    fn a_tiny_follow_time_waits_one_tick() {
        let mut player = ScenePlayer::default();
        player.started(0, 1_000.0, Some(1e-13));
        // The follow action is not due at the launch tick: it waits one tick.
        assert_eq!(player.follow_at, Some(1_001.0));
    }

    #[test]
    fn pending_launch_is_due_at_its_tick() {
        let mut player = ScenePlayer::default();
        player.request(1, 3_840.0, 5, 100);
        assert!(!player.is_due(3_000.0, 5, (Some(3_840.0), 0.0)));
        assert!(player.is_due(3_840.0, 5, (Some(3_840.0), 0.0)));
        assert_eq!(
            player.take_event(&scenes(2, None)),
            Some(SceneEvent::Launch {
                scene: 1,
                tick: 3_840.0,
                velocity: 100,
                queued: true,
            })
        );
        assert!(!player.is_due(3_840.0, 5, (Some(3_840.0), 0.0)));
    }

    #[test]
    fn jump_moves_pending_launch_to_next_step() {
        let mut player = ScenePlayer::default();
        player.request(0, 3_840.0, 5, FULL_VELOCITY);
        // A locate to bar 3 and a bit: the launch moves to bar 4.
        assert!(!player.is_due(7_700.0, 6, (Some(3_840.0), 0.0)));
        assert!(!player.is_due(11_000.0, 6, (Some(3_840.0), 0.0)));
        assert!(player.is_due(11_520.0, 6, (Some(3_840.0), 0.0)));
    }

    #[test]
    fn follow_action_launches_next_scene_at_its_time() {
        let scenes = scenes(3, follow(FollowKind::Next, 1_920.0));
        let mut player = ScenePlayer::default();
        player.started(2, 0.0, Some(1_920.0));
        assert!(!player.is_due(1_919.0, 1, (None, 0.0)));
        assert!(player.is_due(1_920.0, 1, (None, 0.0)));
        // Scene 3 is the last one: "next" goes to scene 1.
        assert_eq!(
            player.take_event(&scenes),
            Some(SceneEvent::Launch {
                scene: 0,
                tick: 1_920.0,
                velocity: FULL_VELOCITY,
                queued: false,
            })
        );
    }

    #[test]
    fn follow_stop_and_new_request_and_clear() {
        let scenes = scenes(2, follow(FollowKind::Stop, 100.0));
        let mut player = ScenePlayer::default();
        player.started(0, 0.0, Some(100.0));
        assert!(player.is_due(100.0, 1, (None, 0.0)));
        assert_eq!(
            player.take_event(&scenes),
            Some(SceneEvent::Stop { tick: 100.0 })
        );

        // A new request cancels the follow action of the playing scene.
        player.started(0, 0.0, Some(100.0));
        player.request(1, 3_840.0, 1, FULL_VELOCITY);
        assert!(!player.is_due(200.0, 1, (None, 0.0)));
        player.clear();
        assert!(!player.is_due(5_000.0, 1, (None, 0.0)));
    }

    #[test]
    fn remap_moves_scene_indices() {
        let mut player = ScenePlayer::default();
        player.started(0, 0.0, Some(100.0));
        player.request(2, 3_840.0, 1, FULL_VELOCITY);
        player.remap(&[Some(1), None, None]);
        assert!(player.pending.is_none());
        assert_eq!(player.playing, Some(1));
        player.remap(&[None, None]);
        assert_eq!(player.playing, None);
        assert!(player.is_idle());
    }

    #[test]
    fn status_reports_once_after_change() {
        let mut player = ScenePlayer::default();
        let mut reports = Vec::new();
        player.request(1, 0.0, 0, FULL_VELOCITY);
        player.report_change(|s| {
            reports.push(s);
            true
        });
        player.report_change(|s| {
            reports.push(s);
            true
        });
        assert_eq!(
            reports,
            [SceneStatus {
                playing: None,
                queued: Some(1)
            }]
        );
    }
}

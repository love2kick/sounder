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
//!
//! In the order mode ([`crate::Command::PlayLines`]) the scenes play one after
//! the other like in a song: each scene plays its length times its repeats, and
//! the last one stops the clips. The follow actions of the scenes and of the
//! clips rest then. The tracks get each step shortly before its tick, so it is
//! exact also when they read ahead by the latency.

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
    /// The time of the scene in the order mode.
    pub time: LineTime,
}

/// The time of a scene in the order mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineTime {
    /// The length of one pass in ticks.
    pub length: f64,
    /// The number of passes.
    pub repeats: u32,
    /// Tells if the scene plays: the order skips a scene without a clip and
    /// without a length of the user.
    pub plays: bool,
}

impl SceneNode {
    /// Make the node of a scene.
    pub(crate) fn new(scene: &SceneModel) -> Self {
        Self {
            tempo: scene.tempo,
            signature: scene.time_signature(),
            follow: scene.follow,
            // `RenderGraph::set_line_times` gives the values of the project.
            time: LineTime {
                length: f64::from(TimeSignature::default().ticks_per_bar()),
                repeats: 1,
                plays: false,
            },
        }
    }
}

/// Give the first scene from index `from` on that plays in the order mode, or `None`.
pub(crate) fn next_line(scenes: &[SceneNode], from: usize) -> Option<usize> {
    let rest = scenes.get(from..)?;
    rest.iter().position(|s| s.time.plays).map(|i| from + i)
}

/// The scene state for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneStatus {
    /// The last scene that started, or `None` after a stop.
    pub playing: Option<usize>,
    /// The scene that waits for the launch grid, or `None`.
    pub queued: Option<usize>,
    /// The state of the order mode, or `None` if it is off.
    pub order: Option<OrderStatus>,
}

/// The state of the order mode for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderStatus {
    /// The scene after the current one, or `None`: then the clips stop.
    pub next: Option<usize>,
    /// The pass of the scene that plays, from 1. It is 0 while the first scene waits.
    pub pass: u32,
}

/// The order mode: the scenes play one after the other.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Order {
    /// The pass of the scene that plays, from 1. It is 0 until a scene starts.
    pass: u32,
    /// The start of this pass in ticks.
    since: f64,
    /// The step that the tracks know already, and its tick.
    step: Option<(f64, OrderStep)>,
    /// Tells if the mode ends after the step that the tracks know.
    leaves: bool,
}

/// The next step of the order mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrderStep {
    /// The scene plays one more time.
    Repeat(usize),
    /// Another scene starts.
    Line(usize),
    /// The clips stop after the last scene.
    End,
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
    /// The start of the playing scene in ticks.
    since: f64,
    /// The order mode, or `None`.
    order: Option<Order>,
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
            since: 0.0,
            order: None,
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
        if let Some(order) = &mut self.order {
            order.step = None;
        }
        self.dirty = true;
    }

    /// Queue the launch of the next scene of the order mode, which the tracks know.
    pub(crate) fn queue_line(&mut self, scene: usize, tick: f64, generation: u64) {
        let order = self.order;
        self.request(scene, tick, generation, FULL_VELOCITY);
        self.order = order;
    }

    /// Start the order mode with the scene that waits for its launch, or go on
    /// in order from the scene that plays. `position` is the play position in
    /// ticks. Without a scene, nothing changes.
    pub(crate) fn start_order(&mut self, scenes: &[SceneNode], position: f64) {
        let mut order = Order {
            pass: 0,
            since: 0.0,
            step: None,
            leaves: false,
        };
        if self.pending.is_none() {
            let Some(line) = self.playing.and_then(|scene| scenes.get(scene)) else {
                return;
            };
            let passes = ((position - self.since) / line.time.length).max(0.0) as u32;
            order.pass = passes + 1;
            order.since = self.since + f64::from(passes) * line.time.length;
        }
        self.order = Some(order);
        self.follow_at = None;
        self.dirty = true;
    }

    /// End the order mode. The scene that plays goes on in a loop. A step that
    /// the tracks know already still comes: it is less than a moment away.
    pub(crate) fn leave_order(&mut self) {
        match &mut self.order {
            Some(order) if order.step.is_some() => order.leaves = true,
            _ => self.drop_order(),
        }
    }

    /// End the order mode at once.
    pub(crate) fn drop_order(&mut self) {
        self.dirty |= self.order.take().is_some();
    }

    /// Tell if the order mode is on.
    pub(crate) fn in_order(&self) -> bool {
        self.order.is_some()
    }

    /// Give the next step of the order mode and its tick, if the tracks must
    /// know it now: it comes before `until` ticks. The tracks are at `ahead`
    /// ticks (the play position and the latency). Call it before each graph
    /// block, and give the step to the tracks.
    pub(crate) fn order_step(
        &mut self,
        scenes: &[SceneNode],
        ahead: f64,
        until: f64,
    ) -> Option<(f64, OrderStep)> {
        let order = self.order.as_mut()?;
        if order.step.is_some() || order.pass == 0 || self.pending.is_some() {
            return None;
        }
        let scene = self.playing?;
        let time = scenes.get(scene)?.time;
        let mut tick = order.since + time.length;
        if tick < ahead {
            // The line got shorter while it plays: it ends at its next pass.
            tick += ((ahead - tick) / time.length).ceil() * time.length;
        }
        if tick > until {
            return None;
        }
        let step = if order.pass < time.repeats {
            OrderStep::Repeat(scene)
        } else {
            next_line(scenes, scene + 1).map_or(OrderStep::End, OrderStep::Line)
        };
        order.step = Some((tick, step));
        Some((tick, step))
    }

    /// Give the launch that waits: its scene, its tick and its transport generation.
    pub(crate) fn waiting_launch(&self) -> Option<(usize, f64, u64)> {
        self.pending.map(|p| (p.scene, p.tick, p.generation))
    }

    /// Forget the pending launch, the playing scene and its follow action, and
    /// end the order mode.
    pub(crate) fn clear(&mut self) {
        if !self.is_idle() || self.playing.is_some() {
            self.dirty = true;
        }
        self.order = None;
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

    /// Tell if no launch waits, no follow action runs and the order mode is off.
    pub(crate) fn is_idle(&self) -> bool {
        self.pending.is_none() && self.follow_at.is_none() && self.order.is_none()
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
        if let Some(order) = &mut self.order {
            // The step comes again if its scene is gone.
            let line = matches!(order.step, Some((_, OrderStep::Line(_))));
            if line && self.pending.is_none() {
                order.step = None;
            }
            if self.playing.is_none() && self.pending.is_none() {
                self.order = None;
            }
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
        let step = self.order.and_then(|o| o.step).map(|(tick, _)| tick);
        step.or(self.follow_at)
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
        if let Some((tick, step)) = self.order.as_mut().and_then(|o| o.step.take()) {
            self.take_order_step(tick, step);
            return None;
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

    /// Note that a step of the order mode without a new scene is at its tick.
    /// The tracks have acted on it.
    fn take_order_step(&mut self, tick: f64, step: OrderStep) {
        let Some(order) = &mut self.order else {
            return;
        };
        if matches!(step, OrderStep::Repeat(_)) {
            order.pass += 1;
            order.since = tick;
            if order.leaves {
                self.order = None;
            }
        } else {
            self.clear();
        }
        self.dirty = true;
    }

    /// Note that a scene started at `tick`. A follow time in ticks (more than
    /// 0) starts the follow action. It waits at least one tick: a smaller time
    /// can round to the launch tick and launch again in the same frame.
    pub(crate) fn started(&mut self, scene: usize, tick: f64, follow_time: Option<f64>) {
        self.playing = Some(scene);
        self.since = tick;
        self.order = self.order.filter(|o| !o.leaves).map(|_| Order {
            pass: 1,
            since: tick,
            step: None,
            leaves: false,
        });
        self.follow_at = follow_time
            .filter(|&t| t > 0.0 && self.order.is_none())
            .map(|t| tick + t.max(1.0));
        self.dirty = true;
    }

    /// Give the status if it changed since the last call. `report` gives
    /// `false` if it cannot take the status now: then the next call tries again.
    pub(crate) fn report_change(
        &mut self,
        scenes: &[SceneNode],
        report: impl FnOnce(SceneStatus) -> bool,
    ) {
        let queued = self.pending.map(|p| p.scene);
        let status = SceneStatus {
            playing: self.playing,
            queued,
            order: self.order.map(|order| OrderStatus {
                next: queued
                    .or(self.playing)
                    .and_then(|scene| next_line(scenes, scene + 1)),
                pass: order.pass,
            }),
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
                time: LineTime {
                    length: 100.0,
                    repeats: 1,
                    plays: true,
                },
            };
            count
        ]
    }

    #[test]
    fn the_order_repeats_skips_and_ends() {
        let mut nodes = scenes(4, follow(FollowKind::First, 10.0));
        nodes[0].time.repeats = 2;
        nodes[1].time.plays = false;
        let mut player = ScenePlayer::default();
        player.request(0, 1_000.0, 1, FULL_VELOCITY);
        player.start_order(&nodes, 0.0);
        assert_eq!(player.order_step(&nodes, 0.0, 9_999.0), None, "it waits");
        assert!(player.is_due(1_000.0, 1, (None, 0.0)));
        let _ = player.take_event(&nodes);
        player.started(0, 1_000.0, Some(10.0));
        assert_eq!(player.follow_at, None, "the follow action rests");

        assert_eq!(player.order_step(&nodes, 1_000.0, 1_099.0), None);
        let step = player.order_step(&nodes, 1_095.0, 1_105.0);
        assert_eq!(step, Some((1_100.0, OrderStep::Repeat(0))));
        assert_eq!(
            player.order_step(&nodes, 1_095.0, 1_105.0),
            None,
            "one time"
        );
        assert!(!player.is_due(1_099.0, 1, (None, 0.0)));
        assert!(player.is_due(1_100.0, 1, (None, 0.0)));
        assert_eq!(player.take_event(&nodes), None);

        // The line gets shorter: its second pass ends at the next multiple.
        nodes[0].time.length = 30.0;
        let step = player.order_step(&nodes, 1_150.0, 1_170.0);
        assert_eq!(step, Some((1_160.0, OrderStep::Line(2))));
        player.request(2, 1_160.0, 1, FULL_VELOCITY);
        let _ = player.take_event(&nodes);
        player.started(2, 1_160.0, None);
        // A step that the tracks know still comes after "leave".
        let step = player.order_step(&nodes, 1_255.0, 1_265.0);
        assert_eq!(step, Some((1_260.0, OrderStep::Line(3))));
        player.request(3, 1_260.0, 1, FULL_VELOCITY);
        let _ = player.take_event(&nodes);
        player.started(3, 1_260.0, None);
        let step = player.order_step(&nodes, 1_355.0, 1_365.0);
        assert_eq!(step, Some((1_360.0, OrderStep::End)));
        assert!(player.is_due(1_360.0, 1, (None, 0.0)));
        assert_eq!(player.take_event(&nodes), None);
        assert!(player.is_idle() && player.playing.is_none());
    }

    #[test]
    fn the_order_starts_in_a_line_that_plays_and_ends_without_a_stop() {
        let mut nodes = scenes(2, None);
        nodes[0].time.repeats = 4;
        let mut player = ScenePlayer::default();
        player.start_order(&nodes, 0.0);
        assert!(player.is_idle(), "no line plays");
        player.started(0, 50.0, Some(10.0));
        // The third pass runs: one more pass comes.
        player.start_order(&nodes, 270.0);
        let mut status = None;
        player.report_change(&nodes, |s| {
            status = s.order;
            true
        });
        let next = Some(1);
        assert_eq!(status, Some(OrderStatus { next, pass: 3 }));
        let step = player.order_step(&nodes, 345.0, 351.0);
        assert_eq!(step, Some((350.0, OrderStep::Repeat(0))));
        player.leave_order();
        assert!(player.in_order(), "the step comes");
        assert!(player.is_due(350.0, 1, (None, 0.0)));
        assert_eq!(player.take_event(&nodes), None);
        assert!(!player.in_order());
        assert_eq!(player.playing, Some(0));
        // A removed line ends the order.
        player.start_order(&nodes, 360.0);
        player.remap(&[None, Some(0)]);
        assert!(player.is_idle());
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
        for _ in 0..2 {
            player.report_change(&[], |s| {
                reports.push(s);
                true
            });
        }
        assert_eq!(
            reports,
            [SceneStatus {
                playing: None,
                queued: Some(1),
                order: None,
            }]
        );
    }
}

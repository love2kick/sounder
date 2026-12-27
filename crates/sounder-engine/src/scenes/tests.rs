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

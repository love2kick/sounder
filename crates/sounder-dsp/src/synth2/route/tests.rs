use sounder_core::route::{Link, Node, RoutePatch};

use super::*;

const RATE: f32 = 48_000.0;

fn patch(links: &[(Node, Node, f32)]) -> RoutePatch {
    RoutePatch {
        links: links
            .iter()
            .map(|(from, to, level)| Link {
                level: *level,
                ..Link::new(*from, *to)
            })
            .collect(),
        ..RoutePatch::default()
    }
}

#[test]
fn an_empty_patch_is_the_fixed_flow_and_the_classic_links_are_a_graph() {
    let fixed = Schedule::compile(&RoutePatch::default());
    assert!(!fixed.is_graph());
    assert!(fixed.order().is_empty());
    let serial = Schedule::compile(&RoutePatch {
        links: RoutePatch::classic_links(false),
        ..RoutePatch::default()
    });
    assert!(serial.is_graph());
    assert_eq!(
        serial.order(),
        vec![Node::Filter(0), Node::Filter(1), Node::Out]
    );
    assert!(serial.delayed_links().is_empty());
    assert!(!serial.runs_insert(0));
}

#[test]
fn each_node_comes_after_the_nodes_it_reads() {
    let schedule = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Insert(2), 1.0),
        (Node::Insert(2), Node::Filter(0), 1.0),
        (Node::Filter(0), Node::Insert(0), 1.0),
        (Node::Insert(0), Node::Out, 1.0),
    ]));
    assert_eq!(
        schedule.order(),
        vec![Node::Insert(2), Node::Filter(0), Node::Insert(0), Node::Out]
    );
    assert!(schedule.runs_insert(2) && schedule.runs_insert(0));
    assert!(!schedule.runs_insert(1));
}

#[test]
fn a_loop_reads_the_frame_before_and_phase_links_too() {
    let schedule = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Filter(0), 1.0),
        (Node::Filter(0), Node::Filter(1), 1.0),
        (Node::Filter(1), Node::Filter(0), 0.5),
        (Node::Filter(1), Node::Out, 1.0),
        (Node::Insert(3), Node::Insert(3), 0.5),
        (Node::Osc(1), Node::Insert(3), 1.0),
        (Node::Insert(3), Node::Osc(2), 0.3),
        (Node::Osc(2), Node::Out, 1.0),
    ]));
    assert_eq!(
        schedule.order(),
        vec![Node::Insert(3), Node::Filter(0), Node::Filter(1), Node::Out]
    );
    let delayed = schedule.delayed_links();
    assert!(delayed.contains(&(Node::Filter(1), Node::Filter(0))));
    assert!(delayed.contains(&(Node::Insert(3), Node::Insert(3))));
    assert!(delayed.contains(&(Node::Insert(3), Node::Osc(2))));
    assert!(!delayed.contains(&(Node::Filter(0), Node::Filter(1))));
    assert_eq!(delayed.len(), 3);
}

#[test]
fn nodes_without_a_way_to_the_output_do_not_run() {
    let schedule = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Filter(0), 1.0),
        (Node::Filter(0), Node::Out, 1.0),
        (Node::Osc(1), Node::Insert(1), 1.0),
        (Node::Insert(1), Node::Filter(1), 1.0),
    ]));
    assert_eq!(schedule.order(), vec![Node::Filter(0), Node::Out]);
    assert!(!schedule.runs_insert(1));
}

#[test]
fn both_filters_into_one_node_get_the_balance() {
    let schedule = Schedule::compile(&RoutePatch {
        links: RoutePatch::classic_links(true),
        ..RoutePatch::default()
    });
    let balances: Vec<_> = schedule
        .links()
        .iter()
        .filter(|l| l.to == Node::Out.index() as u8)
        .map(|l| l.balance)
        .collect();
    assert_eq!(balances, vec![Balance::First, Balance::Second]);
    let serial = Schedule::compile(&RoutePatch {
        links: RoutePatch::classic_links(false),
        ..RoutePatch::default()
    });
    assert!(serial.links().iter().all(|l| l.balance == Balance::None));
}

#[test]
fn levels_do_not_change_the_topology() {
    let a = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Insert(0), 1.0),
        (Node::Insert(0), Node::Out, 1.0),
    ]));
    let b = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Insert(0), 0.2),
        (Node::Insert(0), Node::Out, 1.0),
    ]));
    let c = Schedule::compile(&patch(&[
        (Node::Osc(0), Node::Insert(1), 1.0),
        (Node::Insert(1), Node::Out, 1.0),
    ]));
    assert_eq!(a.topology, b.topology);
    assert_ne!(a.topology, c.topology);
    let (da, db) = (
        RouteData::new(&patch(&[(Node::Osc(0), Node::Out, 1.0)]), 2, RATE),
        RouteData::new(&patch(&[(Node::Osc(0), Node::Out, 0.5)]), 2, RATE),
    );
    assert_ne!(da.key, db.key);
}

#[test]
fn data_has_lines_only_for_the_inserts_that_run() {
    let data = RouteData::new(
        &patch(&[
            (Node::Osc(0), Node::Insert(1), 1.0),
            (Node::Insert(1), Node::Out, 1.0),
        ]),
        4,
        RATE,
    );
    assert_eq!(data.voices.len(), 4);
    assert_eq!(data.lines.len(), 4 * 2 * insert::line_length(RATE));
    assert_eq!(data.insert_lines, [None, Some(0), None, None]);
    let fixed = RouteData::new(&RoutePatch::default(), 4, RATE);
    assert!(fixed.voices.is_empty() && fixed.lines.is_empty());
}

#[test]
fn a_new_topology_fades_out_swaps_and_fades_in() {
    let one = patch(&[(Node::Osc(0), Node::Out, 1.0)]);
    let two = patch(&[
        (Node::Osc(0), Node::Insert(0), 1.0),
        (Node::Insert(0), Node::Out, 1.0),
    ]);
    let mut running = VoiceRoute::new(&one, 2, RATE);
    let mut fresh = VoiceRoute::new(&two, 2, RATE);
    let key = fresh.current.key;
    running.take_from(&mut fresh);
    assert!(running.waiting);
    // The new instance holds the spare box now: the window thread frees it.
    assert!(fresh.current.voices.is_empty());
    let fade = (FADE_SECONDS * RATE) as usize;
    let gains: Vec<f32> = (0..3 * fade).map(|_| running.next_gain(false)).collect();
    assert!(
        gains
            .windows(2)
            .all(|w| (w[1] - w[0]).abs() <= running.step + 1e-6)
    );
    let low = gains.iter().position(|g| *g == 0.0).unwrap();
    assert!((fade - 2..=fade + 1).contains(&low), "{low}");
    assert_eq!(running.current.key, key);
    assert_eq!(*gains.last().unwrap(), 1.0);
    // The same route again changes nothing.
    let mut again = VoiceRoute::new(&two, 2, RATE);
    running.take_from(&mut again);
    assert!(!running.waiting);
    assert_eq!(again.current.key, key);
}

#[test]
fn new_levels_glide_without_a_fade_and_an_idle_synth_swaps_at_once() {
    let one = patch(&[(Node::Osc(0), Node::Out, 1.0)]);
    let quiet = patch(&[(Node::Osc(0), Node::Out, 0.0)]);
    let mut running = VoiceRoute::new(&one, 2, RATE);
    running.take_from(&mut VoiceRoute::new(&quiet, 2, RATE));
    assert!(!running.waiting);
    assert_eq!(running.current.gains[0], 1.0);
    running.next_gain(false);
    let first = running.current.gains[0];
    assert!(first < 1.0 && first > 0.9, "{first}");
    for _ in 0..(RATE as usize / 10) {
        assert_eq!(running.next_gain(false), 1.0);
    }
    assert_eq!(running.current.gains[0], 0.0);
    let other = patch(&[(Node::Osc(1), Node::Out, 1.0)]);
    running.take_from(&mut VoiceRoute::new(&other, 2, RATE));
    assert_eq!(running.next_gain(true), 0.0);
    assert!(!running.waiting);
    assert_eq!(running.current.schedule.order(), vec![Node::Out]);
}

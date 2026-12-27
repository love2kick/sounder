//! Tests of beat repeat.

use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn playing() -> TransportInfo {
    TransportInfo {
        playing: true,
        tempo: 120.0,
        beats: -0.5,
        beats_per_frame: 2.0 / RATE as f64,
        ..TransportInfo::default()
    }
}

#[test]
fn repeats_the_first_grid_on_the_bar_until_the_gate_ends() {
    // Interval 1 bar, offset 0, grid 1/16 (6000 frames), gate 4/16 (24000 frames), insert.
    let mut params = defaults(&PARAMS);
    params[OFFSET] = 0.0;
    params[MODE] = 1.0;
    let mut device = BeatRepeat::new(RATE, &params);
    device.set_transport(&playing());
    // Half a beat (12000 frames) before the bar. Each input frame has its own value.
    let out: Vec<f32> = (0..60_000)
        .map(|n| device.process(n as f32, 0.0).0)
        .collect();
    // The start can be one frame late: the beat position adds up in steps.
    let start = out[12_000 + 6_000 + 3_000] as usize - 3_000;
    assert!((12_000..=12_001).contains(&start), "{start}");
    // The first grid plays as it is.
    assert_eq!(out[start + 100], (start + 100) as f32);
    // The second and the third grid repeat the first (away from the fades).
    for k in [200, 3_000, 5_800] {
        assert_eq!(out[start + 6_000 + k], (start + k) as f32, "{k}");
        assert_eq!(out[start + 12_000 + k], (start + k) as f32, "{k}");
    }
    // After the gate the input plays again.
    assert_eq!(out[start + 24_100], (start + 24_100) as f32);
}

#[test]
fn pitch_decay_reads_each_repeat_slower() {
    // The same set-up as above, with 12 semitones of pitch decay: the
    // first repeat reads at half speed, the second at a quarter.
    let mut params = defaults(&PARAMS);
    params[OFFSET] = 0.0;
    params[MODE] = 1.0;
    params[PITCH_DECAY] = 12.0;
    let mut device = BeatRepeat::new(RATE, &params);
    device.set_transport(&playing());
    let out: Vec<f32> = (0..60_000)
        .map(|n| device.process(n as f32, 0.0).0)
        .collect();
    let start = out[12_000 + 3_000] as usize - 3_000;
    assert_eq!(out[start + 3_000], (start + 3_000) as f32);
    let first = out[start + 6_000 + 3_000] - start as f32;
    let second = out[start + 12_000 + 3_000] - start as f32;
    assert!((first - 1_500.0).abs() < 1.0, "{first}");
    assert!((second - 750.0).abs() < 1.0, "{second}");
}

#[test]
fn stopped_transport_repeats_nothing() {
    let mut device = BeatRepeat::new(RATE, &defaults(&PARAMS));
    for n in 0..96_000 {
        let x = n as f32;
        assert_eq!(device.process(x, x), (x, x));
    }
}

#[test]
fn zero_chance_repeats_nothing() {
    let mut params = defaults(&PARAMS);
    params[CHANCE] = 0.0;
    params[MODE] = 2.0;
    let mut device = BeatRepeat::new(RATE, &params);
    device.set_transport(&playing());
    assert!((0..200_000).all(|_| device.process(1.0, 1.0) == (0.0, 0.0)));
}

/// Play a device in insert mode from half a beat before the song start with a value for each frame.
fn insert(changes: &[(usize, f32)], frames: usize) -> (Vec<f32>, BeatRepeat) {
    let mut params = defaults(&PARAMS);
    params[OFFSET] = 0.0;
    params[MODE] = 1.0;
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = BeatRepeat::new(RATE, &params);
    device.set_transport(&playing());
    let out = (0..frames)
        .map(|n| device.process(n as f32, 0.0).0)
        .collect();
    (out, device)
}

/// Give the frame of the input that sounds at `n`, with one frame of tolerance.
fn plays(out: &[f32], n: usize, wanted: usize) {
    assert!(
        (out[n] - wanted as f32).abs() <= 1.5,
        "{n}: {} {wanted}",
        out[n]
    );
}

#[test]
fn a_triplet_repeats_six_times_in_a_quarter_note() {
    let (out, _) = insert(&[(TRIPLET, 1.0)], 60_000);
    for n in 0..6 {
        plays(&out, 12_000 + n * 4_000 + 1_000, 13_000);
    }
    plays(&out, 37_000, 37_000);
}

/// The variation takes half or double the grid, and the chance keeps its random row.
#[test]
fn the_variation_changes_the_grid_by_chance() {
    let lengths = |variation: f32| -> Vec<usize> {
        let changes = [(INTERVAL, 0.0), (VARIATION, variation), (CHANCE, 0.6)];
        let (_, mut device) = insert(&changes, 0);
        let mut lengths = Vec::new();
        for _ in 0..200 {
            for _ in 0..24_000 {
                device.process(0.1, 0.1);
            }
            let is_new = device.draw.unwrap() < 0.6;
            lengths.push(if is_new { device.grid_frames } else { 0 });
        }
        lengths
    };
    let (still, moved) = (lengths(0.0), lengths(0.5));
    let is_near = |a: usize, b: usize| a.abs_diff(b) <= 1;
    assert!(still.iter().all(|n| *n == 0 || is_near(*n, 6_000)));
    // The same intervals have repeats.
    assert!(
        still
            .iter()
            .zip(&moved)
            .all(|(a, b)| (*a == 0) == (*b == 0))
    );
    let count = |length| moved.iter().filter(|n| is_near(**n, length)).count();
    let (all, short, long) = (
        moved.iter().filter(|n| **n > 0).count(),
        count(3_000),
        count(12_000),
    );
    assert!(short + long + count(6_000) == all);
    assert!(short > 15 && long > 15 && (short + long).abs_diff(all / 2) < 20);
    // At the ends of the list there is one way.
    let (_, mut device) = insert(&[(GRID, 0.0), (VARIATION, 1.0)], 0);
    assert!((0..20).all(|_| device.varied_grid() == 1.0));
    device.set_param(GRID, 4.0);
    assert!((0..20).all(|_| device.varied_grid() == 3.0));
}

/// Hold repeats from the next grid line, also without a chance, and ends with its repeat.
#[test]
fn hold_repeats_until_it_goes_off() {
    let (_, mut device) = insert(&[(CHANCE, 0.0)], 14_000);
    device.set_param(HOLD, 1.0);
    let mut out = vec![0.0; 14_000];
    let mut run = |device: &mut BeatRepeat, to: usize| {
        let from = out.len();
        out.extend((from..to).map(|n| device.process(n as f32, 0.0).0));
        out.clone()
    };
    run(&mut device, 170_000);
    device.set_param(HOLD, 0.0);
    let out = run(&mut device, 190_000);
    plays(&out, 17_000, 17_000);
    // From the line at 18 000 on, over the bar line at 108 000.
    for n in [1, 7, 15, 24] {
        plays(&out, 18_000 + n * 6_000 + 2_000, 20_000);
    }
    plays(&out, 173_000, 23_000);
    plays(&out, 175_000, 175_000);
    // A value that comes a little after its line starts there.
    let (_, mut device) = insert(&[(CHANCE, 0.0)], 18_020);
    device.set_param(HOLD, 1.0);
    let out: Vec<f32> = (18_020..30_000)
        .map(|n| device.process(n as f32, 0.0).0)
        .collect();
    assert_eq!(out[6_000 + 1_000], 19_020.0);
}

/// The filter shapes only the repeats. Its type and its switch change without a click.
#[test]
fn the_filter_shapes_the_repeats() {
    use crate::effects::testing::{clicks, sine};
    // One long repeat from 36 000 to 60 000.
    let play = |filter: f32, hz: f32, moves: &[(usize, f32)]| {
        let changes = [(INTERVAL, 1.0), (GRID, 3.0), (GATE, 8.0), (FILTER, filter)];
        let (_, mut device) = insert(&changes, 0);
        let mut out = sine(hz, 0.5, 60_000);
        for (n, frame) in out.iter_mut().enumerate() {
            let change = n.checked_sub(40_000).filter(|n| n % 700 == 0);
            if let Some((index, value)) = change.and_then(|n| moves.get(n / 700)) {
                device.set_param(*index, *value);
            }
            *frame = device.process(frame.0, frame.1);
        }
        out
    };
    let level = |frames: &[(f32, f32)]| {
        let sum: f32 = frames.iter().map(|f| f.0 * f.0).sum();
        10.0 * (2.0 * sum / frames.len() as f32).log10()
    };
    for (kind, hz) in [(1.0, 200.0), (2.0, 4_000.0), (3.0, 200.0), (4.0, 1_300.0)] {
        let frames = play(kind, hz, &[]);
        let change = level(&frames[42_000..54_000]) - level(&frames[15_000..27_000]);
        let mut params = defaults(&PARAMS);
        params[FILTER] = kind;
        let wanted = Plan::new(&params).filter_db(hz).unwrap();
        assert!(
            (change - wanted).abs() < 0.3,
            "{kind}: {change}, not {wanted}"
        );
    }
    assert_eq!(Plan::new(&defaults(&PARAMS)).filter_db(100.0), None);
    let moves = [
        (FILTER, 1.0),
        (FILTER, 2.0),
        (FILTER, 4.0),
        (FILTER, 3.0),
        (FILTER, 0.0),
        (FILTER, 2.0),
        (FREQUENCY, 200.0),
        (QUALITY, 8.0),
    ];
    let still = clicks(&play(0.0, 100.0, &[])[37_000..59_000]);
    let moved = clicks(&play(0.0, 100.0, &moves)[37_000..59_000]);
    assert!(moved < still + 0.01, "{moved} {still}");
}

/// The trace tells what the chance did and which repeats play.
#[test]
fn the_trace_tells_the_repeats_of_now() {
    let state = |device: &mut BeatRepeat| match device.take_trace(0.01).unwrap().playback {
        Playback::Repeat(state) => state,
        other => panic!("{other:?}"),
    };
    let (_, mut device) = insert(&[], 0);
    assert!(device.take_trace(0.01).is_none());
    device.set_traced(true);
    let run = |device: &mut BeatRepeat, frames: usize| {
        let mut frames = vec![(0.5, 0.5); frames];
        device.process_frames(&mut frames);
        state(device)
    };
    let before = run(&mut device, 6_000);
    assert_eq!((before.draw, before.running), (None, None));
    assert!((before.place - 3.75).abs() < 1e-4);
    let now = run(&mut device, 12_000);
    let running = now.running.unwrap();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
    near(now.place, 0.25);
    near(running.grid, 0.25);
    near(running.gate, 1.0);
    near(running.elapsed, 0.25);
    device.set_param(CHANCE, 0.0);
    let skipped = run(&mut device, 96_000);
    assert!(skipped.draw.is_some() && skipped.running.is_none());
    device.set_param(HOLD, 1.0);
    assert_eq!(
        run(&mut device, 12_000).running.unwrap().gate,
        f32::INFINITY
    );
    device.set_transport(&TransportInfo::default());
    let mut frames = [(0.5, 0.5)];
    device.process_frames(&mut frames);
    let point = device.take_trace(0.01).unwrap();
    assert_eq!(point.playback, Playback::Input);
}

/// The plan of the picture has the places, the levels and the pitches of the sound.
#[test]
fn the_plan_has_the_repeats_of_the_sound() {
    let mut params = defaults(&PARAMS);
    for (index, value) in [(OFFSET, 6.0), (INTERVAL, 0.0), (GATE, 3.0), (GRID, 2.0)] {
        params[index] = value;
    }
    (params[DECAY], params[PITCH_DECAY]) = (0.5, 3.0);
    let plan = Plan::new(&params);
    assert_eq!((plan.interval, plan.start), (1.0, 0.5));
    let repeats: Vec<Repeat> = plan.repeats(64).collect();
    let wanted = Repeat {
        number: 1,
        beats: (0.5, 0.75),
        gain: 0.5,
        semitones: -3.0,
    };
    assert_eq!(repeats[1..], [wanted]);
    assert_eq!((repeats[0].beats, repeats[0].gain), ((0.0, 0.5), 1.0));
    params[TRIPLET] = 1.0;
    params[GATE] = 4.0;
    assert_eq!(Plan::new(&params).repeats(64).count(), 3);
    params[GRID] = 0.0;
    assert_eq!(Plan::new(&params).repeats(5).count(), 5);
}

/// A triplet grid that the gate cuts fades out.
#[test]
fn a_cut_triplet_does_not_click() {
    use crate::effects::testing::{sine, step};
    let (_, mut device) = insert(&[(TRIPLET, 1.0), (GRID, 2.0), (GATE, 3.0), (MODE, 2.0)], 0);
    let mut out = sine(100.0, 0.5, 48_000);
    for frame in &mut out {
        *frame = device.process(frame.0, frame.1);
    }
    assert!(out[20_000..].iter().any(|f| f.0.abs() > 0.4));
    assert!(step(&out) < 0.02, "{}", step(&out));
}

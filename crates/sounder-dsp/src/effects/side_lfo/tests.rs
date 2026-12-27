use super::*;
use crate::effects::drawn_shape::LineKind;

const RATE: f32 = 48_000.0;

fn fixed(shape: LfoShape) -> LfoWave {
    LfoWave::Fixed(shape)
}

/// Without a fade and a smoother the values are the ones of [`Lfo`], bit for bit.
#[test]
fn the_values_are_the_ones_of_the_lfo() {
    for (shape, sync) in [(LfoShape::Sine, 0.0), (LfoShape::SampleHold, 6.0)] {
        let mut lfo = Lfo::new(0.0, 9);
        let mut both = SideLfo::new(9, fixed(shape), 0.0, RATE);
        let mut transport = TransportInfo {
            playing: true,
            beats: 3.3,
            beats_per_frame: 0.000_1,
            ..TransportInfo::default()
        };
        both.set_transport(&transport);
        for _ in 0..20_000 {
            let expected = [0.0, 0.3].map(|offset| lfo.value_at(shape, offset));
            lfo.advance(7.0, sync_beats(sync), &transport, RATE);
            transport = transport.advanced(1);
            assert_eq!(both.next([0.0, 0.3], 7.0, sync), expected);
        }
    }
}

/// A new wave comes in 10 ms and an edge takes its time: no step of the values is large.
#[test]
fn a_new_wave_and_an_edge_make_no_step() {
    let points = [[0.0, 1.0], [0.3, -1.0], [0.6, 0.5]];
    let drawn = LfoWave::Drawn(DrawnShape::new(points, LineKind::Steps));
    let mut lfo = SideLfo::new(3, fixed(LfoShape::Sine), 0.003, RATE);
    let mut last = lfo.next([0.0, 0.5], 5.0, 0.0);
    for (n, wave) in [
        drawn,
        fixed(LfoShape::Square),
        fixed(LfoShape::SampleHold),
        fixed(LfoShape::Triangle),
        drawn,
    ]
    .into_iter()
    .enumerate()
    {
        lfo.go_to(wave, 0.003);
        assert!(lfo.is_fading());
        for _ in 0..12_345 {
            let now = lfo.next([0.0, 0.5], 5.0, 0.0);
            let step = (now[0] - last[0]).abs().max((now[1] - last[1]).abs());
            assert!(step < 2.2 / (0.003 * RATE), "{n}: {step}");
            last = now;
        }
        assert!(!lfo.is_fading());
    }
    // The present wave is no change.
    lfo.go_to(drawn, 0.003);
    assert!(!lfo.is_fading());
    // A device of an old project jumps.
    lfo.set_soft(false);
    lfo.go_to(fixed(LfoShape::Square), 0.0);
    assert!(!lfo.is_fading());
}

#[test]
fn the_smoother_rounds_an_edge() {
    let mut lfo = SideLfo::new(3, fixed(LfoShape::Square), 0.0, RATE);
    lfo.set_softness(0.02);
    let values: Vec<f32> = (0..48_000)
        .map(|_| lfo.next([0.0, 0.0], 1.0, 0.0)[0])
        .collect();
    assert_eq!(values[0], 1.0);
    // 20 ms after the edge 1/e of the way is left.
    let left = values[24_000 + 960];
    assert!(
        (left - (-1.0 + 2.0 / std::f32::consts::E)).abs() < 0.01,
        "{left}"
    );
    lfo.set_softness(0.0);
    assert_eq!(lfo.next([0.0, 0.0], 1.0, 0.0)[0], 1.0);
}

/// The tap has a point only while a panel shows it, with the peak since the last point.
#[test]
fn the_tap_gives_the_peak_only_while_it_is_on() {
    let mut tap = Tap::default();
    tap.read(&[(1.0, 1.0)]);
    assert_eq!(tap.take(0.1, Movement::NONE), None);
    tap.set(true);
    tap.read(&[(0.1, -0.5), (0.2, 0.0)]);
    let point = tap.take(0.1, Movement::NONE).unwrap();
    assert!((point.level + 6.02).abs() < 0.01 && point.seconds == 0.1);
    assert_eq!(tap.take(0.1, Movement::NONE).unwrap().level, -120.0);
}

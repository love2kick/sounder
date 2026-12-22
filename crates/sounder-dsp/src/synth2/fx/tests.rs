use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// Give the default parameters of the synth with `changes`.
fn params(changes: &[(usize, f32)]) -> [f32; PARAM_COUNT] {
    let mut list: [f32; PARAM_COUNT] = defaults(&PARAMS).try_into().unwrap();
    for (index, value) in changes {
        list[*index] = *value;
    }
    list
}

/// Run a chain with `changes` over a sine at `hz` with the peak `level` and
/// give the output (left and right in turn).
fn render(changes: &[(usize, f32)], hz: f32, level: f32, frames: usize) -> Vec<f32> {
    let params = params(changes);
    let mut chain = Chain::new(RATE, &params);
    let mut out = Vec::with_capacity(2 * frames);
    for n in 0..frames {
        let x = level * (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
        let (l, r) = chain.process(x, x, &params);
        assert!(l.is_finite() && r.is_finite());
        out.extend([l, r]);
    }
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
}

#[test]
fn the_order_follows_the_places_and_keeps_each_effect_once() {
    assert_eq!(chain_order(&params(&[])), Fx::ALL);
    // Reverb first, then a repeated and a bad step: the others follow in their order.
    let order = chain_order(&params(&[
        (FX_SLOT1, 7.0),
        (FX_SLOT1 + 1, 7.0),
        (FX_SLOT1 + 2, 42.0),
        (FX_SLOT1 + 3, 1.0),
    ]));
    assert_eq!(order[0], Fx::Reverb);
    assert_eq!(
        order[1..5],
        [Fx::Distortion, Fx::Chorus, Fx::Delay, Fx::Compressor]
    );
    assert_eq!(order[7..], [Fx::Hyper, Fx::Flanger, Fx::Phaser]);
    let mut sorted = order;
    sorted.sort_by_key(|fx| *fx as usize);
    assert_eq!(sorted, Fx::ALL);
    // A short list (an older project) gives the default order.
    assert_eq!(chain_order(&[0.0; 10]), Fx::ALL);
}

#[test]
fn a_chain_with_no_effect_on_passes_the_signal() {
    let dry = render(&[], 220.0, 0.3, 2_000);
    for (n, sample) in dry.iter().enumerate() {
        let x = 0.3 * (std::f32::consts::TAU * 220.0 * (n / 2) as f32 / RATE).sin();
        assert_eq!(*sample, x);
    }
}

#[test]
fn the_soft_distortion_is_the_drive_of_the_older_synth() {
    let amount = 0.6;
    let out = render(&[(DRIVE_ON, 1.0), (DRIVE_AMOUNT, amount)], 110.0, 0.3, 500);
    let gain = 1.0 + 15.0 * amount;
    let makeup = 0.25 / approx::tanh(0.25 * gain);
    for (n, sample) in out.iter().step_by(2).enumerate() {
        let x = 0.3 * (std::f32::consts::TAU * 110.0 * n as f32 / RATE).sin();
        assert_eq!(*sample, approx::tanh(x * gain) * makeup);
    }
}

#[test]
fn each_effect_changes_the_sound_and_stays_finite() {
    let dry = render(&[], 330.0, 0.2, 24_000);
    for fx in Fx::ALL {
        let mut changes = vec![(fx.on_param(), 1.0)];
        // The EQ and the filter at their defaults are almost flat.
        changes.extend(match fx {
            Fx::Eq => vec![(EQ_HIGH_GAIN, -12.0), (EQ_HIGH_FREQ, 1_000.0)],
            Fx::Filter => vec![(FX_FILTER_CUTOFF, 200.0)],
            _ => Vec::new(),
        });
        let wet = render(&changes, 330.0, 0.2, 24_000);
        let difference = dry
            .iter()
            .zip(&wet)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(difference > 0.01, "{}: {difference}", fx.name());
        assert!(peak(&wet) < 2.0, "{}: {}", fx.name(), peak(&wet));
    }
    for mode in 1..DIST_MODES.len() {
        let changes = [(DRIVE_ON, 1.0), (DIST_MODE, mode as f32)];
        assert!(peak(&render(&changes, 110.0, 0.25, 4_800)) < 1.5, "{mode}");
    }
}

#[test]
fn the_order_changes_the_sound() {
    let on = [
        (DRIVE_ON, 1.0),
        (DRIVE_AMOUNT, 1.0),
        (FX_FILTER_ON, 1.0),
        (FX_FILTER_CUTOFF, 300.0),
    ];
    let filter_last = render(&on, 110.0, 0.3, 9_600);
    let mut changes = on.to_vec();
    // The filter in place 1, the distortion after it.
    changes.extend([(FX_SLOT1, 9.0), (FX_SLOT1 + 1, 1.0)]);
    let filter_first = render(&changes, 110.0, 0.3, 9_600);
    let difference = filter_first
        .iter()
        .zip(&filter_last)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(difference > 0.05, "{difference}");
}

#[test]
fn the_compressor_lifts_quiet_bands_and_pulls_loud_bands_down() {
    let on = [(COMP_ON, 1.0), (COMP_UP, 1.0), (COMP_DOWN, 1.0)];
    let quiet = render(&on, 1_000.0, 0.003, 48_000);
    assert!(
        peak(&quiet[48_000..]) > 3.0 * 0.003,
        "{}",
        peak(&quiet[48_000..])
    );
    let loud = render(&on, 1_000.0, 0.8, 48_000);
    assert!(peak(&loud[48_000..]) < 0.5, "{}", peak(&loud[48_000..]));
    // Silence stays silence.
    assert_eq!(peak(&render(&on, 1_000.0, 0.0, 4_800)), 0.0);
    // Depth 0 gives the bands as they are.
    let flat = render(&[(COMP_ON, 1.0), (COMP_DEPTH, 0.0)], 1_000.0, 0.003, 48_000);
    assert!((peak(&flat[48_000..]) - 0.003).abs() < 0.000_3);
}

#[test]
fn the_modulation_moves_a_knob_and_stops_cleanly() {
    let base = params(&[(FX_FILTER_ON, 1.0), (FX_FILTER_CUTOFF, 200.0)]);
    let spans: [f32; PARAM_COUNT] = std::array::from_fn(|i| {
        let info = &PARAMS[i];
        if info.log {
            (info.max / info.min).log2()
        } else {
            info.max - info.min
        }
    });
    let run = |mods: Option<f32>| {
        let mut chain = Chain::new(RATE, &base);
        if let Some(m) = mods {
            let mut list = [0.0; FX_TARGETS.len()];
            list[FX_TARGETS
                .iter()
                .position(|i| *i == FX_FILTER_CUTOFF)
                .unwrap()] = m;
            chain.set_mods(&list, &base, &spans);
        }
        let out: Vec<f32> = (0..9_600)
            .map(|n| chain.process((n as f32 * 0.4).sin() * 0.2, 0.0, &base).0)
            .collect();
        (peak(&out[4_800..]), chain)
    };
    let (closed, _) = run(None);
    let (open, mut chain) = run(Some(0.5));
    assert!(open > 3.0 * closed, "{open} {closed}");
    chain.clear_mods(&base);
    let out: Vec<f32> = (0..9_600)
        .map(|n| chain.process((n as f32 * 0.4).sin() * 0.2, 0.0, &base).0)
        .collect();
    assert!((peak(&out[4_800..]) - closed).abs() < 0.2 * closed);
}

#[test]
fn a_new_mode_or_amount_changes_the_kept_distortion() {
    let mut kept = Distortion::new(0.0, 0.0);
    for mode in 0..DIST_MODES.len() {
        for amount in [0.2, 0.9] {
            kept.set(mode as f32, amount);
            let fresh = Distortion::new(mode as f32, amount);
            assert_eq!(kept.process(0.7, 0.2, -0.1), fresh.process(0.7, 0.2, -0.1));
            // The makeup gain keeps the level of a full voice.
            let peak = fresh.process(1.0, 0.25, 0.25).0.abs();
            assert!((peak - 0.25).abs() < 0.13, "{mode} {amount}: {peak}");
        }
    }
}

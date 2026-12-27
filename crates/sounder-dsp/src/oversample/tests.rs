use super::*;

const RATE: f32 = 48_000.0;

/// Give the level of a sine through the oversampler with no part.
fn gain_at(frequency: f32) -> f32 {
    let mut over = Oversampler2x::new();
    let out: Vec<f32> = (0..4_800)
        .map(|i| over.process((2.0 * PI * frequency * i as f32 / RATE).sin(), |x| x))
        .collect();
    out[2_400..]
        .iter()
        .fold(0.0, |peak: f32, x| peak.max(x.abs()))
}

#[test]
fn low_frequencies_pass_with_unity_gain() {
    for frequency in [100.0, 1_000.0, 8_000.0] {
        let gain = gain_at(frequency);
        assert!((gain - 1.0).abs() < 0.03, "{frequency} Hz: {gain}");
    }
}

/// The direct form of the filter with all taps: the reference for the polyphase form.
fn direct(input: &[f32], part: impl Fn(f32) -> f32) -> Vec<f32> {
    direct_at(input, part, 1)
}

/// The direct form that gives sample 0 or 1 of each pair at the doubled rate.
fn direct_at(input: &[f32], part: impl Fn(f32) -> f32, sample: usize) -> Vec<f32> {
    let center = (TAPS / 2) as f32;
    let mut taps = [0.0_f64; TAPS];
    for (i, tap) in taps.iter_mut().enumerate() {
        let x = i as f64 - center as f64;
        let sinc = if x == 0.0 {
            0.5
        } else {
            (std::f64::consts::PI * x * 0.5).sin() / (std::f64::consts::PI * x)
        };
        let w = 2.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64;
        *tap = sinc * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos());
    }
    let sum: f64 = taps.iter().sum();
    let fir = |history: &[f64], m: usize| -> f64 {
        (0..TAPS)
            .filter(|k| *k <= m)
            .map(|k| taps[k] / sum * history[m - k])
            .sum()
    };
    let up: Vec<f64> = input
        .iter()
        .flat_map(|x| [2.0 * f64::from(*x), 0.0])
        .collect();
    let shaped: Vec<f64> = (0..up.len())
        .map(|m| f64::from(part(fir(&up, m) as f32)))
        .collect();
    (0..input.len())
        .map(|n| fir(&shaped, 2 * n + sample) as f32)
        .collect()
}

#[test]
fn polyphase_form_gives_the_direct_filter() {
    let input: Vec<f32> = (0..2_000)
        .map(|i| 0.8 * (2.0 * PI * 3_100.0 * i as f32 / RATE).sin())
        .collect();
    let clip = |x: f32| (4.0 * x).tanh();
    let mut over = Oversampler2x::new();
    let fast: Vec<f32> = input.iter().map(|x| over.process(*x, clip)).collect();
    let slow = direct(&input, clip);
    let error = fast
        .iter()
        .zip(&slow)
        .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(error < 2e-6, "{error}");
}

/// The part form has the filter of the direct form, half a frame later,
/// for each size of the parts.
#[test]
fn block_form_gives_the_direct_filter() {
    let input: Vec<f32> = (0..2_000)
        .map(|i| 0.8 * (2.0 * PI * 3_100.0 * i as f32 / RATE).sin())
        .collect();
    let clip = |x: f32| (4.0 * x).tanh();
    let run = |size: usize| {
        let mut over = BlockOversampler2x::new();
        let mut out = input.clone();
        for part in out.chunks_mut(size) {
            over.process(part, |a, b| {
                a.iter_mut().chain(b).for_each(|x| *x = clip(*x));
            });
        }
        out
    };
    let slow = direct_at(&input, clip, 0);
    let fast = run(PART);
    let error = (fast.iter().zip(&slow)).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(error < 2e-6, "{error}");
    for size in [1, 7, 31] {
        assert_eq!(run(size), fast, "{size}");
    }
}

/// The dry path is the input, and it is in phase with the oversampler: at
/// each frequency the two paths differ only in level.
#[test]
fn frame_delay_is_in_phase_with_the_block_form() {
    for hz in [100.0, 5_000.0, 15_000.0] {
        let input: Vec<f32> = (0..9_600)
            .map(|i| (2.0 * PI * hz * i as f32 / RATE).sin())
            .collect();
        let (mut over, mut delay) = (BlockOversampler2x::new(), FrameDelay::new());
        let mut wet = input.clone();
        let mut dry = vec![0.0; input.len()];
        for (wet, out) in wet.chunks_mut(7).zip(dry.chunks_mut(7)) {
            delay.process(wet, out);
            over.process(wet, |_, _| {});
        }
        assert_eq!(dry[LATENCY..], input[..input.len() - LATENCY]);
        let level = crate::analysis::rms(&wet[96..]) / crate::analysis::rms(&dry[96..]);
        for (wet, dry) in wet[96..].iter().zip(&dry[96..]) {
            assert!((wet - level * dry).abs() < 1e-3, "{hz} Hz: {wet} {dry}");
        }
        assert!(!over.is_clear() && !delay.is_clear());
        over.reset();
        delay.reset();
        assert!(over.is_clear() && delay.is_clear());
    }
}

#[test]
fn identity_part_delays_by_latency() {
    let mut over = Oversampler2x::new();
    let out: Vec<f32> = (0..40)
        .map(|i| over.process(if i == 0 { 1.0 } else { 0.0 }, |x| x))
        .collect();
    let peak = out
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i);
    assert_eq!(peak, Some(LATENCY));
}

/// A mix of the oversampler path and the dry path keeps the level of a
/// sine: no frequency cancels. With a dry delay of whole frames, 15 kHz
/// loses 1.1 dB at the mix 50 %.
#[test]
fn dry_delay_is_in_phase_with_the_oversampler() {
    for hz in [100.0, 1_000.0, 5_000.0, 9_000.0, 15_000.0] {
        let mut over = Oversampler2x::new();
        let mut dry = DryDelay::new();
        let mut last = 0.0_f32;
        let mut wet_peak = 0.0_f32;
        let mut dry_peak = 0.0_f32;
        for n in 0..9_600 {
            let x = (2.0 * PI * hz * n as f32 / RATE).sin();
            let wet = over.process(x, |x| x);
            let (d, right) = dry.process(x, x, 0.5);
            assert_eq!(d, right);
            if n > 100 {
                last = last.max((wet - d).abs());
                wet_peak = wet_peak.max(wet.abs());
                dry_peak = dry_peak.max(d.abs());
            }
        }
        // 15 kHz has few samples for each period: the peak is a little low.
        assert!((dry_peak - 1.0).abs() < 0.02, "{hz} Hz: {dry_peak}");
        // The rest is the level of the two paths: no phase error adds to it.
        let level = (dry_peak - wet_peak).abs();
        assert!(last < level + 0.02, "{hz} Hz: {last}, level {level}");
    }
}

#[test]
fn dry_delay_at_full_mix_is_a_delay_of_whole_frames() {
    let mut dry = DryDelay::new();
    for n in 0..100 {
        let out = dry.process(n as f32, -(n as f32), 1.0);
        let expected = n.max(LATENCY) - LATENCY;
        assert_eq!(out, (expected as f32, -(expected as f32)));
    }
    dry.reset();
    assert_eq!(dry.process(1.0, 1.0, 1.0), (0.0, 0.0));
}

#[test]
fn hard_clip_aliases_less_than_without_oversampling() {
    // A clipped 5 kHz sine has harmonics above 24 kHz that fold back.
    let frequency = 5_000.0;
    let clip = |x: f32| (3.0 * x).clamp(-1.0, 1.0);
    let input = |i: usize| (2.0 * PI * frequency * i as f32 / RATE).sin();
    let mut over = Oversampler2x::new();
    let oversampled: Vec<f32> = (0..9_600).map(|i| over.process(input(i), clip)).collect();
    let plain: Vec<f32> = (0..9_600).map(|i| clip(input(i))).collect();
    // The 7th harmonic (35 kHz) folds to 13 kHz at 48 kHz. At 96 kHz it stays
    // at 35 kHz, and the down filter removes it.
    let alias = |signal: &[f32]| crate::analysis::magnitude(&signal[4_800..], 13_000.0, RATE);
    assert!(alias(&oversampled) < 0.5 * alias(&plain));
}

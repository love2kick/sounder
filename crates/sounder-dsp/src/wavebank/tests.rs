use std::f32::consts::TAU;

use super::*;

const RATE: f32 = 48_000.0;

/// The FFT size of the aliasing test: the tones are exact bins of it.
const SIZE: usize = 1 << 15;

/// Give one cycle of `length` samples of a band-limited saw with harmonics up to `highest`.
fn saw_cycle(length: usize, highest: usize) -> Vec<f32> {
    (0..length)
        .map(|n| {
            let x = n as f32 / length as f32;
            (1..=highest)
                .map(|h| (TAU * h as f32 * x).sin() / h as f32)
                .sum::<f32>()
                * 0.55
        })
        .collect()
}

/// Give one cycle of a band-limited square.
fn square_cycle(length: usize, highest: usize) -> Vec<f32> {
    (0..length)
        .map(|n| {
            let x = n as f32 / length as f32;
            (1..=highest)
                .step_by(2)
                .map(|h| (TAU * h as f32 * x).sin() / h as f32)
                .sum::<f32>()
                * 0.8
        })
        .collect()
}

fn saw_square() -> TableData {
    let mut samples = saw_cycle(FRAME_SIZE, 1000);
    samples.extend(square_cycle(FRAME_SIZE, 1000));
    TableData::new("Saw square", samples).unwrap()
}

/// Give the magnitudes of the spectrum of `signal` (a rectangular window).
fn spectrum(signal: &[f32]) -> Vec<f32> {
    let mut bins: Vec<Complex32> = signal.iter().map(|s| Complex32::new(*s, 0.0)).collect();
    FftPlanner::new()
        .plan_fft_forward(bins.len())
        .process(&mut bins);
    bins[..bins.len() / 2].iter().map(|c| c.norm()).collect()
}

/// Give the level in dB of the loudest part of `signal` that is not a
/// harmonic of bin `k`, against the fundamental.
fn alias_db(signal: &[f32], k: usize) -> f32 {
    let bins = spectrum(signal);
    let fundamental = bins[k];
    let worst = bins
        .iter()
        .enumerate()
        .filter(|(bin, _)| *bin % k != 0)
        .fold(0.0_f32, |m, (_, v)| m.max(*v));
    20.0 * (worst / fundamental).max(1e-12).log10()
}

/// Render `SIZE` samples of `bank` at bin `k` (an exact phase increment).
fn render(bank: &WaveBank, k: usize, position: f32) -> Vec<f32> {
    let increment = k as f32 / SIZE as f32;
    let mut phase = 0.0;
    (0..SIZE)
        .map(|_| {
            let value = bank.sample(phase, position, increment);
            phase += increment;
            if phase >= 1.0 {
                phase -= 1.0;
            }
            value
        })
        .collect()
}

#[test]
fn a_sweep_to_10_khz_has_no_aliasing_above_minus_90_db() {
    let bank = WaveBank::new(&saw_square());
    let mut worst = f32::NEG_INFINITY;
    // Odd bins: a folded harmonic never falls on a harmonic. 30 Hz to 10 kHz.
    let low = (30.0 / RATE * SIZE as f32) as usize;
    let high = (10_000.0 / RATE * SIZE as f32) as usize;
    let mut k = low | 1;
    while k <= high {
        for position in [0.0, 0.37] {
            let db = alias_db(&render(&bank, k, position), k);
            worst = worst.max(db);
            assert!(
                db < -90.0,
                "{:.0} Hz at {position}: {db:.1} dB",
                k as f32 * RATE / SIZE as f32
            );
        }
        k = ((k as f32 * 1.3) as usize) | 1;
    }
    println!("worst aliasing {worst:.1} dB");
}

#[test]
fn copies_keep_the_wave_and_the_level() {
    let table = saw_square();
    let bank = WaveBank::new(&table);
    // The full copy at a low pitch gives the frame back (harmonics up to 512 of 1000).
    let mut error: f32 = 0.0;
    for (n, expected) in saw_cycle(FRAME_SIZE, 512).iter().enumerate() {
        let phase = n as f32 / FRAME_SIZE as f32;
        error = error.max((bank.sample(phase, 0.0, 1e-5) - expected).abs());
    }
    assert!(error < 1e-3, "{error}");
    // The square has no even harmonics, and the morph is between the two frames.
    let square = render(&bank, 101, 1.0);
    let bins = spectrum(&square);
    assert!(bins[202] < bins[101] * 1e-5);
    let middle = bank.sample(0.1, 0.5, 1e-4);
    let ends = 0.5 * (bank.sample(0.1, 0.0, 1e-4) + bank.sample(0.1, 1.0, 1e-4));
    assert!((middle - ends).abs() < 1e-5);
}

#[test]
fn sample_level_fades_the_harmonics_out() {
    let bank = WaveBank::new(&saw_square());
    let full = bank.sample_level(0.2, 0.0, 0.0);
    assert_eq!(full, bank.sample(0.2, 0.0, 1e-5));
    assert_eq!(bank.sample_level(0.2, 0.0, LEVELS as f32), 0.0);
    let half = bank.sample_level(0.2, 0.0, LEVELS as f32 - 0.5);
    let last = bank.sample_level(0.2, 0.0, (LEVELS - 1) as f32);
    assert!((half - 0.5 * last).abs() < 1e-6);
}

#[test]
fn a_bank_is_made_once_for_each_content() {
    let table = saw_square();
    let a = bank(&table);
    let b = bank(&table.clone());
    assert!(Arc::ptr_eq(&a, &b));
    let other = TableData::new("Other", saw_cycle(FRAME_SIZE, 10)).unwrap();
    assert!(!Arc::ptr_eq(&a, &bank(&other)));
}

/// Give the correlation of two signals (1 for the same shape).
fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot / (norm(a) * norm(b))
}

#[test]
fn frames_of_each_size_import() {
    // Four frames of 2048 samples (a wavetable file without a chunk).
    let mut audio = Vec::new();
    for _ in 0..4 {
        audio.extend(saw_cycle(FRAME_SIZE, 300));
    }
    let table = make_table("A", &audio, RATE, TableForm::Auto, None).unwrap();
    assert_eq!(table.frame_count(), 4);
    assert!(correlation(table.frame(3), &saw_cycle(FRAME_SIZE, 300)) > 0.9999);
    // Frames of 600 samples from the `clm` chunk.
    let mut audio = saw_cycle(600, 100);
    audio.extend(square_cycle(600, 100));
    audio.extend(saw_cycle(600, 100));
    let table = make_table("B", &audio, RATE, TableForm::Auto, Some(600)).unwrap();
    assert_eq!(table.frame_count(), 3);
    assert!(correlation(table.frame(1), &square_cycle(FRAME_SIZE, 100)) > 0.9999);
    let peak = table.samples().iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!((peak - 1.0).abs() < 1e-6);
    // One cycle of 1000 samples.
    let table = make_table("C", &saw_cycle(1000, 200), RATE, TableForm::Auto, None).unwrap();
    assert_eq!(table.frame_count(), 1);
    assert!(correlation(table.frame(0), &saw_cycle(FRAME_SIZE, 200)) > 0.9999);
    // A frame size out of range and silence give errors.
    assert!(make_table("D", &audio, RATE, TableForm::Frames(100), None).is_err());
    let silence = vec![0.0; FRAME_SIZE];
    assert!(make_table("E", &silence, RATE, TableForm::Auto, None).is_err());
}

#[test]
fn a_sample_is_cut_into_frames_at_its_pitch() {
    // One second of a saw at 220 Hz that gets brighter.
    let hz = 220.0;
    let audio: Vec<f32> = (0..RATE as usize)
        .map(|n| {
            let t = n as f32 / RATE;
            let bright = 1 + (t * 20.0) as usize;
            (1..=bright)
                .map(|h| (TAU * hz * h as f32 * t).sin() / h as f32)
                .sum::<f32>()
        })
        .collect();
    let table = make_table("Cut", &audio, RATE, TableForm::Auto, None).unwrap();
    assert_eq!(table.frame_count(), CUT_FRAMES);
    // Each frame is one cycle: the fundamental is the first harmonic.
    for frame in [0, CUT_FRAMES / 2, CUT_FRAMES - 1] {
        let bins = spectrum(table.frame(frame));
        let loudest = (1..bins.len()).max_by(|a, b| bins[*a].total_cmp(&bins[*b]));
        assert_eq!(loudest, Some(1), "frame {frame}");
    }
    // The last frame is brighter than the first.
    let second = |frame: usize| {
        let bins = spectrum(table.frame(frame));
        bins[5] / bins[1]
    };
    assert!(second(CUT_FRAMES - 1) > second(0) * 2.0);
    assert!(make_table("Short", &audio[..100], RATE, TableForm::Cut(8), None).is_err());
}

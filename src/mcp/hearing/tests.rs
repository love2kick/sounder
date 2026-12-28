use std::f32::consts::PI;

use sounder_core::time::TimeSignature;
use sounder_model::SongModel;

use super::plot::{Axis, LEGEND_WIDTH, STRIP_GAP, panel_columns, plot_frame};
use super::*;
use crate::mcp::pictures::{self, Canvas};
use sounder_dsp::spectrogram::{full_scale_db, place_of};
use sounder_model::Locator;

const RATE: u32 = 48_000;

fn clock(locators: &[Locator]) -> BarClock {
    let timeline = SongModel::default().timeline(f64::from(RATE), 120.0, TimeSignature::default());
    BarClock::new(timeline, f64::from(RATE), 0.0, locators)
}

fn tone(frequency: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|i| amplitude * (2.0 * PI * frequency * i as f32 / RATE as f32).sin())
        .collect()
}

#[test]
fn a_sine_lands_in_its_third_octave_at_its_level() {
    let s = tone(1_000.0, 0.5, 4.0);
    let hearing = listen(&AudioBuffer::new(RATE, vec![s.clone(), s]), clock(&[]));
    let d = &hearing.detail;
    let loudest = d
        .third_octaves
        .iter()
        .max_by(|a, b| a.db.total_cmp(&b.db))
        .unwrap();
    assert_eq!(loudest.hz, 1_000.0);
    assert!((loudest.db + 6.0).abs() < 0.5, "{loudest:?}");
    // 4 s at 120 BPM are 2 bars.
    assert_eq!(d.bars.len(), 2, "{:?}", d.bars);
    assert!(
        (d.bars[0].centroid_hz - 1_000.0).abs() < 30.0,
        "{:?}",
        d.bars[0]
    );
    // A sine has a crest of 3 dB.
    assert!((d.bars[0].crest_db - 3.0).abs() < 0.2, "{:?}", d.bars[0]);
    assert!(d.low_end.mono_safe || d.low_end.text.starts_with("No"));
    assert_eq!(d.stereo[1].correlation, 1.0);
    assert!(d.stereo[1].width_percent < 0.1);
}

#[test]
fn pink_noise_is_flat_in_third_octaves() {
    // Pink noise by the filter of Paul Kellet.
    let mut seed = 1_u32;
    let mut b = [0.0_f32; 3];
    let noise: Vec<f32> = (0..RATE as usize * 6)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0;
            b[0] = 0.99765 * b[0] + white * 0.099_046;
            b[1] = 0.963 * b[1] + white * 0.296_516_4;
            b[2] = 0.57 * b[2] + white * 1.052_691_3;
            0.05 * (b[0] + b[1] + b[2] + white * 0.1848)
        })
        .collect();
    let hearing = listen(&AudioBuffer::new(RATE, vec![noise]), clock(&[]));
    let mid: Vec<f64> = hearing
        .detail
        .third_octaves
        .iter()
        .filter(|t| (100.0..=10_000.0).contains(&t.hz))
        .map(|t| t.db)
        .collect();
    let (low, high) = mid
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(high - low < 4.0, "{mid:?}");
}

#[test]
fn clicks_give_onsets_in_their_bars_and_the_peak_place() {
    let mut signal = vec![0.0_f32; RATE as usize * 4];
    // One click on each beat of bar 2 (2 s to 4 s), the last one loudest.
    for (n, start) in [96_000, 120_000, 144_000, 168_000].into_iter().enumerate() {
        let gain = if n == 3 { 0.9 } else { 0.4 };
        for (i, x) in signal[start..start + 600].iter_mut().enumerate() {
            *x = gain * (1.0 - i as f32 / 600.0) * if i % 2 == 0 { 1.0 } else { -1.0 };
        }
    }
    let locators = [Locator {
        tick: 4.0 * 960.0,
        name: "Verse".into(),
    }];
    let hearing = listen(&AudioBuffer::new(RATE, vec![signal]), clock(&locators));
    let d = &hearing.detail;
    assert_eq!(d.bars[0].onsets, 0);
    assert_eq!(d.bars[1].onsets, 4, "{:?}", d.bars);
    assert_eq!(d.bars[1].section.as_deref(), Some("Verse"));
    assert_eq!(d.bars[0].section, None);
    assert_eq!(d.true_peaks[0].at, "2.4", "{:?}", d.true_peaks);
    assert_eq!(d.true_peaks.len(), 4);
}

#[test]
fn a_wide_bass_fails_the_mono_check() {
    let left = tone(60.0, 0.5, 2.0);
    let right: Vec<f32> = left.iter().map(|x| -x).collect();
    let hearing = listen(&AudioBuffer::new(RATE, vec![left, right]), clock(&[]));
    assert!(!hearing.detail.low_end.mono_safe);
    assert!(hearing.detail.low_end.correlation < -0.9);
    assert!(hearing.detail.stereo[0].width_percent > 90.0);
}

#[test]
fn pictures_have_the_size_and_show_the_sound() {
    let s = tone(1_000.0, 0.5, 4.0);
    let hearing = listen(&AudioBuffer::new(RATE, vec![s.clone(), s]), clock(&[]));
    let picture = hearing.spectrogram(800, 400, "Test");
    assert_eq!((picture.width(), picture.height()), (800, 400));
    // The 1 kHz row is bright, a row near 10 kHz is dark.
    let row_of = |hz: f64| {
        let top = 64.0;
        let height = 400.0 - 64.0 - 34.0;
        (top + height - place_of(hz) * height) as usize
    };
    let sum = |c: Rgb| c.iter().map(|v| u32::from(*v)).sum::<u32>();
    let row = row_of(1_000.0);
    let bright = (row - 3..=row + 3)
        .map(|y| sum(picture.get(400, y).unwrap()))
        .max()
        .unwrap();
    let dark = sum(picture.get(400, row_of(12_000.0)).unwrap());
    assert!(bright > 500 && dark < 150, "{bright} {dark}");
    let loudness = hearing.loudness_picture(800, 400, "Test");
    assert_eq!((loudness.width(), loudness.height()), (800, 400));
    assert!(loudness.png().is_ok());
}

/// Give the sum of the color values of a pixel.
fn brightness(picture: &Canvas, x: i64, y: i64) -> u32 {
    picture
        .get(x as usize, y as usize)
        .unwrap()
        .iter()
        .map(|v| u32::from(*v))
        .sum()
}

#[test]
fn the_spectrogram_has_a_color_scale_with_db_values() {
    // A sine on the center of an FFT bin.
    let s = tone(20.0 * RATE as f32 / FFT_SIZE as f32, 0.5, 2.0);
    let hearing = listen(&AudioBuffer::new(RATE, vec![s.clone(), s]), clock(&[]));
    let picture = hearing.spectrogram(800, 400, "Test");
    let frame = plot_frame(800, 400, Axis::Log);
    let x = 800 - LEGEND_WIDTH + 10 + 6;
    // The bar goes from the brightest color at the top to the darkest.
    assert_eq!(
        picture.get(x as usize, frame.top as usize),
        Some(pictures::heat(1.0))
    );
    let bottom = (frame.top + frame.height - 1) as usize;
    assert_eq!(picture.get(x as usize, bottom), Some(pictures::heat(0.0)));
    // A sine with a peak of -6 dBFS is -6 dB on the scale.
    let top_db = hearing.top_db() - full_scale_db(FFT_SIZE);
    assert!((top_db + 6.0).abs() < 0.5, "{top_db}");
    let difference = hearing.difference_picture(&hearing, 800, 400, "Test");
    assert_eq!(
        difference.get(x as usize, frame.top as usize),
        Some(pictures::diverging(1.0))
    );
}

#[test]
fn the_low_end_tells_a_kick_from_a_bass() {
    // A bass on A1 (55 Hz) all the time and a kick of 4 hits at 90 Hz.
    let mut signal = tone(55.0, 0.3, 2.0);
    for start in [0, 24_000, 48_000, 72_000] {
        for (i, x) in signal[start..start + 4_800].iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            *x += 0.6 * (1.0 - i as f32 / 4_800.0) * (2.0 * PI * 90.0 * t).sin();
        }
    }
    let buffer = AudioBuffer::new(RATE, vec![signal]);
    let hearing = listen(&buffer, clock(&[]));
    let picture = hearing.low_end_picture(&buffer, 800, 400, "Test");
    let frame = plot_frame(800, 400, Axis::Low);
    let y = |hz: f64| frame.top + frame.height - (Axis::Low.place(hz) * frame.height as f64) as i64;
    let x = |seconds: f64| frame.x(seconds, hearing.seconds);
    // The bass line is bright between the hits, the kick only on a hit.
    assert!(brightness(&picture, x(0.35), y(55.0)) > 450);
    assert!(brightness(&picture, x(0.05), y(90.0)) > 450);
    assert!(brightness(&picture, x(0.35), y(90.0)) < 250);
    // The steps are fine enough for a darker gap between 55 and 90 Hz.
    assert!(brightness(&picture, x(0.35), y(73.0)) < 350);
    assert!(picture.png().is_ok());
}

#[test]
fn the_stem_panel_shows_where_each_stem_plays() {
    let half = RATE as usize * 2;
    let low: Vec<f32> = tone(100.0, 0.5, 4.0)
        .into_iter()
        .enumerate()
        .map(|(i, x)| if i < half { x } else { 0.0 })
        .collect();
    let high: Vec<f32> = tone(5_000.0, 0.5, 4.0)
        .into_iter()
        .enumerate()
        .map(|(i, x)| if i >= half { x } else { 0.0 })
        .collect();
    let mix: Vec<f32> = low.iter().zip(&high).map(|(a, b)| a + b).collect();
    let hearing = listen(&AudioBuffer::new(RATE, vec![mix]), clock(&[]));
    let strips = [
        (
            "Bass".to_owned(),
            Strip::new(&AudioBuffer::new(RATE, vec![low]), 800, &hearing),
        ),
        (
            "Lead".to_owned(),
            Strip::new(&AudioBuffer::new(RATE, vec![high]), 800, &hearing),
        ),
    ];
    let picture = hearing.stem_panel(&strips, 800, 300, "Test");
    assert_eq!(picture.width(), 800);
    let strip_height = (300 - 64 - 34) / 2 - STRIP_GAP;
    assert_eq!(
        picture.height() as i64,
        64 + 2 * strip_height + STRIP_GAP + 34
    );
    let (left, width) = panel_columns(800);
    let y = |strip: i64, hz: f64| {
        64 + strip * (strip_height + STRIP_GAP) + strip_height
            - 1
            - (Axis::Log.place(hz) * strip_height as f64) as i64
    };
    let (first, second) = (left + width / 4, left + 3 * width / 4);
    assert!(brightness(&picture, first, y(0, 100.0)) > 450);
    assert!(brightness(&picture, second, y(0, 100.0)) < 100);
    assert!(brightness(&picture, second, y(1, 5_000.0)) > 450);
    assert!(brightness(&picture, first, y(1, 5_000.0)) < 100);

    // D100: a stem file that ends with its sound (half of the mix) stays
    // on the time axis of the mix.
    let short: Vec<f32> = tone(100.0, 0.5, 2.0);
    let strips = [(
        "Short".to_owned(),
        Strip::new(&AudioBuffer::new(RATE, vec![short]), 800, &hearing),
    )];
    let picture = hearing.stem_panel(&strips, 800, 300, "Test");
    let strip_height = (300 - 64 - 34) - STRIP_GAP;
    let y = 64 + strip_height - 1 - (Axis::Log.place(100.0) * strip_height as f64) as i64;
    assert!(brightness(&picture, first, y) > 450);
    assert!(brightness(&picture, second, y) < 100);
}

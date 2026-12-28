use super::compare::{Row, compare};
use super::measure::{Measured, classify, measure, reference_clock, runs};
use super::picture::{PANEL_HEIGHT, picture};
use super::store::{Profile, build, check_name};
use super::*;
use crate::mcp::hearing::BarClock;
use sounder_core::buffer::AudioBuffer;

const RATE: u32 = 48_000;

/// A song of 4/4 bars at 240 BPM (1 s each) with the level of each bar in
/// dB: a hit of noise on each beat over a pad.
fn song(levels: &[f64]) -> AudioBuffer {
    let rate = f64::from(RATE);
    let mut seed = 1_u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed >> 8) / f64::from(1_u32 << 24) * 2.0 - 1.0
    };
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for db in levels {
        let gain = 10f64.powf(db / 20.0);
        for i in 0..rate as usize {
            let t = i as f64 / rate;
            let beat = t % 0.25;
            let hit = (-beat * 40.0).exp() * noise();
            let pad = 0.3 * (std::f64::consts::TAU * 220.0 * t).sin();
            left.push((gain * (hit + pad)) as f32);
            right.push((gain * (hit + 0.8 * pad)) as f32);
        }
    }
    AudioBuffer::new(RATE, vec![left, right])
}

fn clock() -> BarClock {
    reference_clock(f64::from(RATE), Some(240.0))
}

#[test]
fn the_loudness_of_the_bars_gives_the_sections() {
    let mut levels = vec![-30.0; 8];
    levels.extend([-8.0; 16]);
    levels.extend([-16.0; 8]);
    levels.extend([-8.0; 16]);
    levels.extend([-25.0; 8]);
    // One quiet bar in a drop and two silent bars at the end.
    levels[40] = -20.0;
    levels.extend([-120.0; 2]);
    let kinds = classify(&levels);
    let names: Vec<(Option<Kind>, usize, usize)> = runs(&kinds)
        .into_iter()
        .map(|(start, length)| (kinds[start], start, length))
        .collect();
    assert_eq!(
        names,
        [
            (Some(Kind::Intro), 0, 8),
            (Some(Kind::Drop), 8, 16),
            (Some(Kind::Break), 24, 8),
            (Some(Kind::Drop), 32, 16),
            (Some(Kind::Outro), 48, 8),
            (None, 56, 2),
        ]
    );
    // A song with one level is one drop.
    assert_eq!(classify(&[-10.0; 6]), vec![Some(Kind::Drop); 6]);
    assert_eq!(classify(&[-120.0; 3]), vec![None; 3]);
}

#[test]
fn a_song_like_its_references_has_no_difference_and_a_quieter_one_has() {
    let levels = |drop: f64| {
        let mut l = vec![-24.0; 4];
        l.extend([drop; 8]);
        l.extend([-20.0; 4]);
        l.extend([drop; 8]);
        l
    };
    let reference = measure(&song(&levels(-6.0)), &clock());
    let kinds: Vec<Kind> = reference.runs.iter().map(|r| r.0).collect();
    assert_eq!(kinds, [Kind::Intro, Kind::Drop, Kind::Break, Kind::Drop]);
    let drop = reference.numbers(Kind::Drop).unwrap();
    assert!(drop.events_per_second > 3.0, "{drop:?}");
    assert!(drop.punch_db.unwrap() > 2.0, "{drop:?}");
    let files: Vec<(String, Option<f64>, Measured)> = (0..3)
        .map(|k| (format!("ref{k}.wav"), Some(240.0), reference.clone()))
        .collect();
    let profile = build("test", &files).unwrap();
    assert_eq!(profile.sections.len(), 3);
    // The profile is small and reads back.
    let text = serde_json::to_string_pretty(&profile).unwrap();
    assert!(text.len() < 32_000, "{}", text.len());
    assert_eq!(serde_json::from_str::<Profile>(&text).unwrap(), profile);
    let same = compare(&profile, &reference, 240.0);
    assert!(same.iter().all(|r| !r.differs), "{same:?}");
    // The drops 6 dB quieter: the drop loudness is the first difference.
    let quiet = measure(&song(&levels(-12.0)), &clock());
    let mut rows: Vec<Row> = compare(&profile, &quiet, 240.0)
        .into_iter()
        .filter(|r| r.differs)
        .collect();
    rows.sort_by(|a, b| b.score.total_cmp(&a.score));
    let first = &rows[0];
    assert_eq!(
        (first.section, first.measure.as_str()),
        (Some(Kind::Drop), "loudness")
    );
    assert!(
        first.text.starts_with("Drop: quieter by 6"),
        "{}",
        first.text
    );
    // A half tempo counts as the tempo of the references.
    assert!(
        !compare(&profile, &reference, 120.0)
            .iter()
            .any(|r| r.differs)
    );
    // The picture has the loudness panel and one panel for each kind.
    assert_eq!(picture(&profile, &quiet, 800).height(), 4 * PANEL_HEIGHT);
}

#[test]
fn a_song_without_a_break_gets_the_missing_section_first() {
    let mut with_break = vec![-24.0; 4];
    with_break.extend([-6.0; 8]);
    with_break.extend([-20.0; 4]);
    with_break.extend([-6.0; 8]);
    let reference = measure(&song(&with_break), &clock());
    let files: Vec<(String, Option<f64>, Measured)> = (0..3)
        .map(|k| (format!("ref{k}.wav"), None, reference.clone()))
        .collect();
    let profile = build("test", &files).unwrap();
    let mut plain = vec![-24.0; 4];
    plain.extend([-6.0; 20]);
    let rows = compare(&profile, &measure(&song(&plain), &clock()), 128.0);
    let best = rows
        .iter()
        .filter(|r| r.differs)
        .max_by(|a, b| a.score.total_cmp(&b.score))
        .unwrap();
    assert_eq!(best.section, Some(Kind::Break), "{best:?}");
    assert!(
        best.text.contains("the song has none, 3 of 3"),
        "{}",
        best.text
    );
    // No reference has a clear tempo: the tempo is not compared.
    assert!(!rows.iter().any(|r| r.measure == "tempo"));
}

#[test]
fn profile_names_are_checked() {
    assert_eq!(check_name(" Dark techno_2 "), Ok("Dark techno_2"));
    for name in ["", "../x", "a/b", &"x".repeat(65)] {
        assert!(check_name(name).is_err(), "{name}");
    }
}

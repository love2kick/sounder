use super::*;
use sounder_core::time::TempoTimeline;

const SAMPLE_RATE: f64 = 48_000.0;

fn transport(tempo: f64, numerator: u8) -> Transport {
    let signature = TimeSignature::new(numerator, 4).unwrap();
    let range = LoopRange::new(0.0, f64::from(signature.ticks_per_bar()) * 2.0).unwrap();
    Transport::new(TempoMap::new(SAMPLE_RATE, tempo), signature, range, false)
}

/// Run `samples` steps. Give the sample number and the beat of each beat.
fn run(transport: &mut Transport, samples: u64) -> Vec<(u64, Beat)> {
    (0..samples)
        .filter_map(|n| transport.step().map(|beat| (n, beat)))
        .collect()
}

#[test]
fn position_after_blocks_is_exact_for_each_tempo() {
    const BLOCK: u64 = 512;
    const BLOCKS: u64 = 1_000;
    for tempo in [60.0, 87.3, 120.0, 133.0, 174.5] {
        let mut t = transport(tempo, 4);
        t.play();
        run(&mut t, BLOCK * BLOCKS);
        let expected = TempoMap::new(SAMPLE_RATE, tempo).samples_to_ticks((BLOCK * BLOCKS) as f64);
        assert!((t.position() - expected).abs() < 1e-6, "tempo {tempo}");
    }
}

#[test]
fn beats_at_120_bpm_are_exact() {
    let mut t = transport(120.0, 4);
    t.play();
    let beats = run(&mut t, 24_000 * 8);
    let samples: Vec<u64> = beats.iter().map(|(n, _)| *n).collect();
    assert_eq!(samples, (0..8).map(|k| k * 24_000).collect::<Vec<_>>());
}

#[test]
fn beats_do_not_drift() {
    // 133 BPM: a beat is 21654.135... samples. Two minutes of beats.
    let mut t = transport(133.0, 4);
    t.play();
    let samples_per_beat = SAMPLE_RATE * 60.0 / 133.0;
    let beats = run(&mut t, (SAMPLE_RATE * 120.0) as u64);
    assert_eq!(beats.len(), 266);
    for (n, beat) in beats {
        let exact = beat.index as f64 * samples_per_beat;
        assert!(
            n as f64 >= exact - 1e-6 && (n as f64) < exact + 1.0,
            "beat {}",
            beat.index
        );
    }
}

#[test]
fn first_beat_of_bar_has_accent() {
    let mut t = transport(120.0, 3);
    t.play();
    let accents: Vec<bool> = run(&mut t, 24_000 * 7)
        .iter()
        .map(|(_, b)| b.is_bar_start)
        .collect();
    assert_eq!(accents, [true, false, false, true, false, false, true]);
}

#[test]
fn loop_wraps_without_lost_or_double_beats() {
    let mut t = transport(120.0, 4);
    t.set_loop_enabled(true);
    t.play();
    // The loop is two bars: 8 beats, 192000 samples.
    let beats = run(&mut t, 192_000 * 3);
    assert_eq!(beats.len(), 24);
    let indexes: Vec<u64> = beats.iter().map(|(_, b)| b.index).collect();
    assert_eq!(indexes[..9], [0, 1, 2, 3, 4, 5, 6, 7, 0]);
    assert_eq!(beats[8].0, 192_000);
    assert!(t.position().abs() < 1e-9);
}

#[test]
fn loop_does_not_wrap_after_loop_end() {
    let mut t = transport(120.0, 4);
    t.locate(3840.0 * 3.0);
    t.set_loop_enabled(true);
    t.play();
    run(&mut t, 48_000);
    assert!(t.position() > 3840.0 * 3.0);
}

#[test]
fn stop_pauses_and_second_stop_goes_to_start() {
    let mut t = transport(120.0, 4);
    t.play();
    run(&mut t, 1_000);
    t.stop();
    let paused = t.position();
    assert!(paused > 0.0);
    assert_eq!(t.step(), None);
    assert_eq!(t.position(), paused);
    t.stop();
    assert_eq!(t.position(), 0.0);
}

#[test]
fn tempo_change_keeps_position() {
    let mut t = transport(120.0, 4);
    t.play();
    run(&mut t, 30_000);
    let before = t.position();
    t.set_tempo(90.0);
    assert!((t.position() - before).abs() < 1e-9);
    assert_eq!(t.tempo(), 90.0);
}

#[test]
fn locate_on_beat_gives_beat_at_once() {
    let mut t = transport(120.0, 4);
    t.locate(960.0 * 5.0);
    t.play();
    let beat = t.step().unwrap();
    assert_eq!(beat.index, 5);
}

#[test]
fn locate_between_beats_gives_next_beat() {
    let mut t = transport(120.0, 4);
    t.locate(960.0 * 5.0 + 480.0);
    t.play();
    let beats = run(&mut t, 24_000);
    assert_eq!(beats.len(), 1);
    assert_eq!(
        beats[0],
        (
            12_000,
            Beat {
                index: 6,
                is_bar_start: false
            }
        )
    );
}

#[test]
fn play_after_pause_does_not_repeat_beat() {
    let mut t = transport(120.0, 4);
    t.play();
    assert!(t.step().is_some());
    t.stop();
    t.play();
    let beats = run(&mut t, 23_999);
    assert!(beats.is_empty());
}

fn timeline(tempos: &[(f64, f64)], signatures: &[(f64, TimeSignature)]) -> Vec<TempoChange> {
    sounder_core::time::TempoTimeline::new(
        SAMPLE_RATE,
        120.0,
        TimeSignature::default(),
        tempos,
        signatures,
    )
    .changes()
    .to_vec()
}

#[test]
fn tempo_change_applies_on_its_sample() {
    let mut t = transport(120.0, 4);
    t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
    t.play();
    // One bar at 120 BPM is 96000 samples. Then a beat at 90 BPM is 32000 samples.
    let beats = run(&mut t, 96_000 + 32_000 * 2);
    let samples: Vec<u64> = beats.iter().map(|(n, _)| *n).collect();
    assert_eq!(samples[..5], [0, 24_000, 48_000, 72_000, 96_000]);
    // A beat plays on the first sample at or after its exact time (float error: +1).
    assert!((128_000..=128_001).contains(&samples[5]), "{samples:?}");
    assert_eq!(t.tempo(), 90.0);
    assert!((t.position() - (3_840.0 + 1_920.0)).abs() < 1e-6);
}

#[test]
fn tempo_change_in_play_is_not_a_jump() {
    let mut t = transport(120.0, 4);
    t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
    t.play();
    let generation = t.generation();
    run(&mut t, 100_000);
    assert_eq!(t.tempo(), 90.0);
    assert_eq!(t.generation(), generation);
}

#[test]
fn locate_takes_the_tempo_of_the_map() {
    let mut t = transport(120.0, 4);
    t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
    t.locate(5_000.0);
    assert_eq!(t.tempo(), 90.0);
    t.locate(100.0);
    assert_eq!(t.tempo(), 120.0);
}

#[test]
fn signature_change_moves_the_bar_accents() {
    let mut t = transport(120.0, 4);
    let three = TimeSignature::new(3, 4).unwrap();
    t.set_changes(&timeline(&[], &[(3_840.0, three)]));
    t.play();
    let accents: Vec<bool> = run(&mut t, 24_000 * 10)
        .iter()
        .map(|(_, b)| b.is_bar_start)
        .collect();
    assert_eq!(
        accents,
        [
            true, false, false, false, true, false, false, true, false, false
        ]
    );
    assert_eq!(t.signature(), three);
}

#[test]
fn same_changes_do_not_move_the_anchor() {
    let mut t = transport(120.0, 4);
    let changes = timeline(&[(3_840.0, 90.0)], &[]);
    t.set_changes(&changes);
    let generation = t.generation();
    t.set_changes(&changes);
    assert_eq!(t.generation(), generation);
}

#[test]
fn invalid_loop_ranges() {
    assert!(LoopRange::new(-1.0, 100.0).is_none());
    assert!(LoopRange::new(100.0, 100.5).is_none());
    assert!(LoopRange::new(0.0, 1.0).is_some());
}

#[test]
fn set_tempo_after_a_map_change_keeps_the_part_tempo() {
    let mut t = Transport::new(
        TempoMap::new(48_000.0, 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, 3_840.0).unwrap(),
        false,
    );
    // 90 BPM from bar 2.
    let map = TempoTimeline::new(
        48_000.0,
        120.0,
        TimeSignature::default(),
        &[(3_840.0, 90.0)],
        &[],
    );
    t.set_changes(map.changes());
    t.locate(4_000.0);
    assert_eq!(t.tempo(), 90.0);
    // A new start tempo applies before bar 2 only.
    t.set_tempo(125.0);
    assert_eq!(t.tempo(), 90.0);
    t.locate(0.0);
    assert_eq!(t.tempo(), 125.0);
}

#[test]
fn tempo_and_signature_changes_keep_the_generation() {
    let mut t = Transport::new(
        TempoMap::new(48_000.0, 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, 3_840.0).unwrap(),
        false,
    );
    t.play();
    let generation = t.generation();
    let tempo_generation = t.tempo_generation();
    t.set_tempo(140.0);
    t.set_signature(TimeSignature::new(3, 4).unwrap());
    assert_eq!(t.generation(), generation);
    assert_eq!(t.tempo_generation(), tempo_generation + 2);
}

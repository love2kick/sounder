//! Tests of the oversampling of the warps with corners.

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;
use sounder_core::wave::WavePatch;

use super::super::*;
use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// The steps of the warps with corners.
const CORNERS: [usize; 5] = [4, 7, 8, 10, 14];

/// The FFT size of the aliasing measurement.
const SIZE: usize = 1 << 15;

/// Give the values of oscillator 1 alone (a saw) with an open filter and a fast attack.
fn plain(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for slot in 0..SLOTS {
        values[slot_param(slot, SOURCE)] = 0.0;
    }
    values[osc_param(1, LEVEL)] = 0.0;
    values[FILTER1 + FILTER_TYPE] = 0.0;
    values[FILTER1 + CUTOFF] = 20_000.0;
    values[FILTER1 + KEY_TRACK] = 0.0;
    values[FILTER1 + ENV_AMOUNT] = 0.0;
    values[FILTER1 + RESONANCE] = 0.0;
    values[AMP_ENV + ATTACK] = 0.001;
    values[AMP_ENV + SUSTAIN] = 1.0;
    values[AMP_ENV + VELOCITY] = 0.0;
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Give a synth with the switch at `over`, the changes and a remap curve on each oscillator.
fn synth(over: f32, changes: &[(usize, f32)]) -> Synth2 {
    let mut values = plain(changes);
    values[WARP_OVERSAMPLE] = over;
    let waves = WavePatch {
        remaps: std::array::from_fn(|_| vec![[0.0, 0.0], [0.3, 0.7], [1.0, 1.0]]),
        ..WavePatch::default()
    };
    Synth2::with_patch(RATE, &values, &ModPatch::default(), &waves)
}

fn left(synth: &mut Synth2, frames: usize) -> Vec<f32> {
    (0..frames).map(|_| synth.next_frame().0).collect()
}

/// Render `frames` frames of `note` with the switch off and on.
fn pair(note: u8, frames: usize, changes: &[(usize, f32)]) -> [Vec<f32>; 2] {
    [0.0, 1.0].map(|over| {
        let mut synth = synth(over, changes);
        synth.note_on(note, 100);
        left(&mut synth, frames)
    })
}

/// Give the level of `a - b` in dB against `a`.
fn null_db(a: &[f32], b: &[f32]) -> f32 {
    let energy: f32 = a.iter().map(|x| x * x).sum();
    let rest: f32 = a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum();
    10.0 * (rest / energy).max(1e-14).log10()
}

/// Give the changes for warp 1 of oscillator 1.
fn warp(step: usize, amount: f32) -> [(usize, f32); 2] {
    [
        (warp_param(0, WARP1_MODE), step as f32),
        (warp_param(0, WARP1_AMOUNT), amount),
    ]
}

/// Give the level of all parts under 20 kHz that are not a harmonic of
/// `note`, in dB against the harmonics.
fn alias_db(signal: &[f32], note: u8) -> f32 {
    let bin = 440.0 * 2.0_f32.powf((f32::from(note) - 69.0) / 12.0) * SIZE as f32 / RATE;
    let mut bins: Vec<Complex32> = signal[..SIZE]
        .iter()
        .enumerate()
        .map(|(n, s)| {
            // A Blackman-Harris window: its side lobes are under -92 dB.
            let x = std::f32::consts::TAU * n as f32 / SIZE as f32;
            let window =
                0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos();
            Complex32::new(s * window, 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(SIZE).process(&mut bins);
    let (mut harmonics, mut rest) = (0.0, 0.0);
    let top = (20_000.0 / RATE * SIZE as f32) as usize;
    for (index, value) in bins.iter().enumerate().take(top).skip(8) {
        let place = index as f32 / bin;
        if (place - place.round()).abs() * bin < 6.0 {
            harmonics += value.norm_sqr();
        } else {
            rest += value.norm_sqr();
        }
    }
    10.0 * (rest / harmonics).log10()
}

#[test]
fn the_half_band_filter_passes_20_khz_and_stops_28_khz() {
    let taps = taps();
    // The response at `hz` for the double rate.
    let response = |hz: f32| {
        let turn = std::f32::consts::TAU * hz / (2.0 * RATE);
        let pairs: f32 = (0..REACH)
            .map(|j| 2.0 * taps[j] * (turn * (2 * j + 1) as f32).cos())
            .sum();
        0.5 + pairs
    };
    for step in 0..=100 {
        let part = step as f32 / 100.0;
        assert!((response(20_000.0 * part) - 1.0).abs() < 3e-4);
        let stop = response(28_000.0 + 20_000.0 * part).abs();
        assert!(stop < 3e-4, "{stop}");
    }
}

#[test]
fn the_switch_takes_the_aliasing_of_high_notes_away() {
    for step in CORNERS {
        for note in [84, 96, 103] {
            let changes = warp(step, 0.5);
            let [off, on] = pair(note, SIZE + 4_800, &changes).map(|s| alias_db(&s[4_800..], note));
            println!(
                "{} note {note}: {off:.1} dB, 2x {on:.1} dB",
                WARP_NAMES[step]
            );
            assert!(on < off - 15.0, "{} {note}: {off} {on}", WARP_NAMES[step]);
            assert!(on < -58.0, "{} {note}: {on}", WARP_NAMES[step]);
        }
    }
}

#[test]
fn a_low_note_keeps_its_pitch_phase_and_level() {
    for step in CORNERS {
        let [off, on] = pair(33, 9_600, &warp(step, 0.5));
        let db = null_db(&off, &on);
        println!("{}: {db:.1} dB", WARP_NAMES[step]);
        assert!(db < -40.0, "{}: {db}", WARP_NAMES[step]);
    }
}

#[test]
fn unison_sync_fm_and_audio_rate_sources_keep_the_sound() {
    let osc2 = |step: usize, extra: &[(usize, f32)]| {
        let mut changes = vec![
            (osc_param(0, WAVE), 3.0),
            (osc_param(1, WAVE), 3.0),
            (osc_param(1, FINE), 0.0),
            (osc_param(1, LEVEL), 1.0),
            (warp_param(1, WARP1_MODE), step as f32),
            (warp_param(1, WARP1_AMOUNT), 0.5),
        ];
        changes.extend(extra);
        changes
    };
    let cases = [
        ("fm", osc2(4, &[(FM, 0.3)])),
        ("ring and sub", osc2(4, &[(RING, 1.0), (SUB_LEVEL, 0.7)])),
        (
            "am source",
            osc2(
                14,
                &[
                    (warp_param(1, WARP2_MODE), 12.0),
                    (warp_param(1, WARP2_AMOUNT), 1.0),
                ],
            ),
        ),
        (
            "fm warp",
            osc2(
                14,
                &[
                    (warp_param(1, WARP2_MODE), 11.0),
                    (warp_param(1, WARP2_AMOUNT), 0.2),
                ],
            ),
        ),
        (
            "source after the oscillator",
            osc2(
                4,
                &[
                    (warp_param(1, WARP2_MODE), 12.0),
                    (warp_param(1, WARP2_AMOUNT), 1.0),
                    (warp_param(1, WARP_SOURCE), 2.0),
                ],
            ),
        ),
        (
            "sync",
            osc2(
                4,
                &[
                    (HARD_SYNC, 1.0),
                    (osc_param(1, SEMI), 7.0),
                    (osc_param(0, LEVEL), 0.0),
                ],
            ),
        ),
        (
            "unison",
            osc2(
                8,
                &[
                    (UNISON_VOICES, 6.0),
                    (UNISON_WARP_SPREAD, 0.3),
                    (UNISON_SPREAD, 1.0),
                ],
            ),
        ),
    ];
    for (name, changes) in cases {
        let [off, on] = pair(33, 9_600, &changes);
        let db = null_db(&off, &on);
        println!("{name}: {db:.1} dB");
        assert!(
            db < if name == "sync" { -25.0 } else { -45.0 },
            "{name}: {db}"
        );
    }
}

#[test]
fn phase_links_of_a_drawn_route_keep_the_sound() {
    use sounder_core::route::{Link, Node, RoutePatch};
    let mut values = plain(&[
        (osc_param(0, WAVE), 3.0),
        (osc_param(1, WAVE), 3.0),
        (osc_param(1, LEVEL), 1.0),
        (SUB_LEVEL, 1.0),
        (warp_param(1, WARP1_MODE), 14.0),
        (warp_param(1, WARP1_AMOUNT), 0.5),
    ]);
    let link = |from, level| Link {
        level,
        ..Link::new(from, Node::Osc(1))
    };
    let route = RoutePatch {
        links: vec![
            link(Node::Osc(0), 0.1),
            link(Node::Sub, 0.1),
            Link::new(Node::Osc(1), Node::Out),
        ],
        ..RoutePatch::default()
    };
    let [off, on] = [0.0, 1.0].map(|over| {
        values[WARP_OVERSAMPLE] = over;
        let (mods, waves) = (ModPatch::default(), WavePatch::default());
        let mut synth = Synth2::with_route(RATE, &values, &mods, &waves, &route);
        synth.note_on(33, 100);
        left(&mut synth, 9_600)
    });
    let db = null_db(&off, &on);
    println!("phase links: {db:.1} dB");
    assert!(db < -45.0, "{db}");
}

#[test]
fn the_switch_changes_no_warp_without_corners() {
    for step in (0..WARP_NAMES.len()).filter(|step| !CORNERS.contains(step)) {
        let [off, on] = pair(96, 2_000, &warp(step, 0.6));
        assert_eq!(off, on, "{}", WARP_NAMES[step]);
    }
    // A warp with corners and the depth 0 does nothing, also with a spread.
    let mut changes = warp(4, 0.0).to_vec();
    changes.extend([(UNISON_VOICES, 3.0), (UNISON_WARP_SPREAD, 0.5)]);
    let [off, on] = pair(96, 2_000, &changes);
    assert_eq!(off, on);
}

#[test]
fn an_oscillator_without_corners_keeps_its_samples_next_to_one_with() {
    // Oscillator 3 has the warp and no level: the note runs ahead, and the
    // history gives the samples of oscillator 1 and the sub at their time.
    let changes = [
        (SUB_LEVEL, 0.5),
        (warp_param(2, WARP1_MODE), 4.0),
        (warp_param(2, WARP1_AMOUNT), 0.5),
    ];
    let [off, on] = pair(60, 4_000, &changes);
    assert_eq!(off, on);
}

#[test]
fn values_of_an_older_project_sound_the_same() {
    // An older file has no value for the switch.
    let mut values = plain(&warp(4, 0.5));
    assert_eq!(values[WARP_OVERSAMPLE], 0.0);
    let new = {
        let mut synth = Synth2::new(RATE, &values);
        synth.note_on(96, 100);
        left(&mut synth, 4_000)
    };
    values.truncate(WARP_OVERSAMPLE);
    let mut synth = Synth2::new(RATE, &values);
    synth.note_on(96, 100);
    assert_eq!(synth.params()[WARP_OVERSAMPLE], 0.0);
    assert_eq!(left(&mut synth, 4_000), new);
    // The index and the name are fixed: projects and automation keep them.
    assert_eq!(WARP_OVERSAMPLE, 266);
    assert_eq!(PARAMS[WARP_OVERSAMPLE].name, "Warp oversample");
    assert!(!is_mod_target(WARP_OVERSAMPLE));
}

/// The highest step between two samples.
fn highest_step(signal: &[f32]) -> f32 {
    signal
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_move_of_the_switch_waits_for_the_next_note_without_a_click() {
    // A sine with Phase dist in the mono mode has no steps: a jump of the phase shows.
    let mut changes = vec![(osc_param(0, WAVE), 3.0), (VOICE_MODE, 1.0)];
    changes.extend(warp(14, 0.5));
    for (from, to) in [(0.0, 1.0), (1.0, 0.0)] {
        let mut moved = synth(from, &changes);
        let mut same = synth(from, &changes);
        moved.note_on(60, 100);
        same.note_on(60, 100);
        left(&mut moved, 2_000);
        left(&mut same, 2_000);
        moved.set_param(WARP_OVERSAMPLE, to);
        let after = left(&mut moved, 2_000);
        assert_eq!(after, left(&mut same, 2_000));
        // The same key again: the voice goes on in the other mode.
        let limit = 1.05 * highest_step(&after);
        moved.note_on(60, 100);
        assert!(moved.voices[0].over_next != moved.voices[0].over);
        let next = left(&mut moved, 2_000);
        assert_eq!(moved.voices[0].over, to > 0.0);
        assert!((next[0] - after[1_999]).abs() < limit);
        assert!(
            highest_step(&next) < limit,
            "{} {limit}",
            highest_step(&next)
        );
    }
}

#[test]
fn glides_steals_and_depth_moves_stay_finite_and_smooth() {
    let mut changes = vec![
        (osc_param(0, WAVE), 3.0),
        (VOICE_MODE, 2.0),
        (GLIDE, 1.0),
        (GLIDE_TIME, 0.05),
    ];
    changes.extend(warp(14, 0.5));
    let mut synth = synth(1.0, &changes);
    synth.note_on(48, 100);
    left(&mut synth, 2_000);
    synth.note_on(84, 100);
    let glide = left(&mut synth, 9_600);
    // At the top the wave has 1 kHz: its steps are the highest.
    assert!(highest_step(&glide[..4_800]) < 1.1 * highest_step(&glide[4_800..]));
    // The depth to 0 and back: the note goes from the filter to the plain wave.
    for depth in [0.0, 0.5] {
        synth.set_param(warp_param(0, WARP1_AMOUNT), depth);
        let out = left(&mut synth, 4_800);
        assert!(
            highest_step(&out) < 1.1 * highest_step(&glide[4_800..]),
            "{depth}"
        );
    }
    synth.set_param(VOICE_MODE, 0.0);
    synth.set_param(POLYPHONY, 1.0);
    for note in 60..90 {
        synth.note_on(note, 100);
        assert!(left(&mut synth, 300).iter().all(|s| s.abs() < 1.5));
    }
}

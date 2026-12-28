use super::describe_sound::describe;
use super::heard::detector_slip;
use super::masking::StemBands;
use super::notes::compare_notes;
use super::reference::audio_key;
use super::*;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_frequency;
use sounder_model::Note;

const RATE: u32 = 48_000;

fn tone(hz: f32, seconds: f32, decay: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            (2.0 * std::f32::consts::PI * hz * t).sin() * 0.5 * (-t * decay).exp()
        })
        .collect()
}

#[test]
fn a_note_an_octave_up_is_an_octave_error() {
    let q = f64::from(TICKS_PER_QUARTER);
    // Two notes of A3 (220 Hz) at 120 BPM: the sound is A4.
    let mut signal = tone(440.0, 0.5, 0.0);
    signal.extend(vec![0.0; RATE as usize / 2]);
    signal.extend(tone(440.0, 0.5, 0.0));
    let notes = vec![Note::new(0.0, q, 57, 100), Note::new(2.0 * q, q, 57, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |tick: f64| format!("1.{}", (tick / q) as u64 + 1);
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["octave_errors"], 2, "{v}");
    assert!(v["findings"][0]["text"].as_str().unwrap().contains("A4"));
}

#[test]
fn notes_that_sound_as_written_give_no_findings() {
    let q = f64::from(TICKS_PER_QUARTER);
    let mut signal = tone(220.0, 0.5, 0.0);
    signal.extend(vec![0.0; RATE as usize / 2]);
    let notes = vec![Note::new(0.0, q, 57, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |_: f64| "1.1".to_owned();
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["checked"], 1);
    assert_eq!(v["octave_errors"], 0);
    assert_eq!(v["off_pitch"], 0);
}

/// A note of C#2 through a formant at 550 Hz: harmonic 8 is the loudest,
/// the fundamental is weak. The pitch detector hears C#5.
fn formant_bass(seconds: f64) -> Vec<f32> {
    let rate = f64::from(RATE);
    let f0 = f64::from(note_frequency(37.0));
    (0..(seconds * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            (1..60)
                .map(|h| {
                    let hz = f0 * f64::from(h);
                    let level = if h == 1 {
                        0.05
                    } else {
                        (-((hz - 550.0) / 80.0).powi(2)).exp() + 0.02 / f64::from(h)
                    };
                    level * (std::f64::consts::TAU * hz * t + f64::from(h) * 0.7).sin()
                })
                .sum::<f64>() as f32
                * 0.2
        })
        .collect()
}

#[test]
fn a_formant_bass_sounds_as_written() {
    let q = f64::from(TICKS_PER_QUARTER);
    let mut signal = formant_bass(0.5);
    signal.extend(vec![0.0; RATE as usize / 2]);
    let notes = vec![Note::new(0.0, q, 37, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |_: f64| "1.1".to_owned();
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["checked"], 1, "{v}");
    assert_eq!(v["formant_notes"], 1, "{v}");
    assert_eq!(v["octave_errors"], 0, "{v}");
    assert_eq!(v["off_pitch"], 0, "{v}");
    assert_eq!(v["moving_pitch"], 0, "{v}");
}

#[test]
fn a_noise_note_has_no_clear_pitch_to_judge() {
    let q = f64::from(TICKS_PER_QUARTER);
    // White noise from a small linear congruential generator.
    let mut state = 1_u32;
    let mut signal: Vec<f32> = (0..RATE as usize / 2)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32 - 0.5
        })
        .collect();
    signal.extend(vec![0.0; RATE as usize / 2]);
    let notes = vec![Note::new(0.0, q, 57, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |_: f64| "1.1".to_owned();
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["unclear_notes"], 1, "{v}");
    assert_eq!(v["checked"], 0, "{v}");
    assert_eq!(v["off_pitch"], 0, "{v}");
}

/// D102: seven saws, detuned by up to 50 cents, have no single period.
fn supersaw(hz: f64, seconds: f64) -> Vec<f32> {
    let rate = f64::from(RATE);
    let detunes = [-50.0, -33.0, -17.0, 0.0, 17.0, 33.0, 50.0];
    (0..(seconds * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            let sum: f64 = (detunes.iter().enumerate())
                .map(|(v, cents)| {
                    let f = hz * 2f64.powf(cents / 1_200.0);
                    (1..(18_000.0 / f) as usize)
                        .map(|h| {
                            let phase = std::f64::consts::TAU * f * h as f64 * t;
                            (phase + v as f64 * 1.3 * h as f64).sin() / h as f64
                        })
                        .sum::<f64>()
                })
                .sum();
            (sum * 0.05) as f32
        })
        .collect()
}

#[test]
fn a_supersaw_note_counts_by_its_pitch_class() {
    let q = f64::from(TICKS_PER_QUARTER);
    let mut signal = supersaw(440.0, 0.5);
    signal.extend(vec![0.0; RATE as usize / 2]);
    let notes = vec![Note::new(0.0, q, 69, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |_: f64| "1.1".to_owned();
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["checked"], 1, "{v}");
    assert_eq!(v["pitch_class_notes"], 1, "{v}");
    assert_eq!(v["off_pitch"], 0, "{v}");
    assert_eq!(v["octave_errors"], 0, "{v}");
}

/// D102: the peaks of a C#6 note of a formant lead (from the J-Core demo
/// song) with the tails of F#5 and A5 before it. The detector hears
/// F#4, a subharmonic.
#[test]
fn a_subharmonic_from_the_tails_of_the_last_notes_is_a_slip() {
    let peaks = [
        (1108.0, 79.0),
        (5543.0, 67.0),
        (4435.0, 46.1),
        (740.0, 28.7),
        (876.0, 18.1),
    ];
    let c6 = f64::from(note_frequency(85.0));
    let tails = [
        f64::from(note_frequency(78.0)),
        f64::from(note_frequency(81.0)),
    ];
    assert!(detector_slip(&peaks, 369.5, c6, &tails));
    assert!(!detector_slip(&peaks, 369.5, c6, &[]));
    // A saw that really plays an octave lower has its loud fundamental.
    let lower = [
        (554.0, 100.0),
        (1108.0, 50.0),
        (1662.0, 33.0),
        (2217.0, 25.0),
    ];
    assert!(!detector_slip(&lower, 554.0, c6, &tails));
    // No related ratio: no slip.
    assert!(!detector_slip(&peaks, 1_000.0, c6, &tails));
}

#[test]
fn a_long_release_that_fills_the_rest_is_found() {
    let q = f64::from(TICKS_PER_QUARTER);
    // The note is 1 beat, the sound rings 2 beats, the next note comes at beat 3.
    let mut signal = tone(220.0, 1.0, 0.2);
    signal.extend(vec![0.0; RATE as usize / 2]);
    signal.extend(tone(220.0, 0.5, 0.0));
    let notes = vec![Note::new(0.0, q, 57, 100), Note::new(3.0 * q, q, 57, 100)];
    let seconds = |tick: f64| tick / q * 0.5;
    let place = |_: f64| "1.1".to_owned();
    let v = compare_notes(&notes, false, &signal, f64::from(RATE), &seconds, &place);
    assert_eq!(v["long_releases"], 1, "{v}");
}

#[test]
fn the_words_of_a_plucked_bright_tone_and_a_pad() {
    let pluck = AudioBuffer::new(RATE, vec![tone(880.0, 1.5, 8.0), tone(880.0, 1.5, 8.0)]);
    let d = describe(&pluck, 81, 0.5).unwrap();
    assert_eq!(d.pitch.as_deref(), Some("A5"));
    assert!(d.attack_ms <= 15.0, "{d:?}");
    assert!(d.words.contains("short like a pluck"), "{}", d.words);
    assert!(d.words.contains("tonal"), "{}", d.words);
    assert!(d.words.contains("mono"), "{}", d.words);
    let mut pad = tone(110.0, 3.0, 0.0);
    for (i, x) in pad.iter_mut().enumerate() {
        *x *= (i as f32 / RATE as f32).min(1.0);
    }
    let d = describe(&AudioBuffer::new(RATE, vec![pad.clone(), pad]), 45, 2.0).unwrap();
    assert!(d.attack_ms > 300.0, "{d:?}");
    assert!(d.words.contains("holds"), "{}", d.words);
}

#[test]
fn the_key_of_an_a_minor_chord_sound_is_found() {
    let mut signal = vec![0.0_f32; RATE as usize * 2];
    for hz in [220.0, 261.63, 329.63, 110.0] {
        for (x, y) in signal.iter_mut().zip(tone(hz, 2.0, 0.0)) {
            *x += y;
        }
    }
    let (key, _) = audio_key(&signal, f64::from(RATE)).unwrap();
    assert!(key == "A minor" || key == "C major", "{key}");
}

#[test]
fn two_parts_in_the_same_band_mask_each_other() {
    let a = StemBands::new(
        "Kick".into(),
        &AudioBuffer::new(RATE, vec![tone(80.0, 2.0, 0.0)]),
    );
    let b = StemBands::new(
        "Bass".into(),
        &AudioBuffer::new(RATE, vec![tone(90.0, 2.0, 0.0)]),
    );
    assert!(a.share[1] > 0.5 && b.share[1] > 0.5);
    let both = a
        .active
        .iter()
        .zip(&b.active)
        .filter(|(x, y)| x[1] && y[1])
        .count();
    assert!(both as f64 > 0.9 * a.active.len() as f64);
}

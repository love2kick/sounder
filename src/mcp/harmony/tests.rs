use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_frequency;
use sounder_engine::TrackId;
use sounder_model::Note;

use super::*;

const RATE: f64 = 48_000.0;
const Q: f64 = TICKS_PER_QUARTER as f64;

/// A bright tone of `seconds` with 12 harmonics of falling level (like a filtered saw).
fn rich(pitch: u8, seconds: f64) -> Vec<f32> {
    let hz = f64::from(note_frequency(f32::from(pitch)));
    (0..(seconds * RATE) as usize)
        .map(|i| {
            let t = i as f64 / RATE;
            (1..=12)
                .map(|h| (std::f64::consts::TAU * hz * f64::from(h) * t).sin() / f64::from(h))
                .sum::<f64>() as f32
                * 0.1
        })
        .collect()
}

/// The sum of the tones of `pitches`, each `seconds` long.
fn chord(pitches: &[u8], seconds: f64) -> Vec<f32> {
    let mut sum = vec![0.0_f32; (seconds * RATE) as usize];
    for p in pitches {
        for (x, y) in sum.iter_mut().zip(rich(*p, seconds)) {
            *x += y;
        }
    }
    sum
}

/// A part with one chord of `pitches` in each of `bars` bars of 4 beats.
fn part(pitches: &[u8], bars: usize) -> Part {
    let notes = (0..bars)
        .flat_map(|b| {
            pitches
                .iter()
                .map(move |p| Note::new(b as f64 * 4.0 * Q, 4.0 * Q, *p, 100))
        })
        .collect();
    Part {
        track: TrackId(1),
        name: "Keys".into(),
        drums: false,
        notes,
    }
}

/// The bars of 4 beats at 120 BPM: 2 seconds each.
fn bars(count: usize) -> (Vec<Bar>, impl Fn(f64) -> f64) {
    let bars = (0..count)
        .map(|b| (b as u64 + 1, b as f64 * 4.0 * Q, (b + 1) as f64 * 4.0 * Q))
        .collect();
    (bars, |tick: f64| tick / Q * 0.5)
}

#[test]
fn a_bright_single_note_is_one_pitch_class_not_a_chord() {
    let c = chroma(&rich(48, 2.0), RATE);
    let total: f64 = c.iter().sum();
    assert!(c[0] / total > 0.8, "{c:?}");
    assert_eq!(music::find_chord(&c, Some(0)), None, "{c:?}");
}

#[test]
fn the_harmonics_of_the_pitch_explain_a_tone_and_a_wrong_pitch_does_not() {
    let tone = rich(37, 0.2);
    let peaks = Spectra::new().peaks(&tone, 0, RATE);
    let hz = f64::from(note_frequency(37.0));
    assert!(harmonic_fit(&peaks, hz) > 0.9);
    assert!(harmonic_fit(&peaks, hz * 2f64.powf(2.4 / 12.0)) < 0.6);
}

#[test]
fn audio_chords_that_differ_from_the_notes_are_found() {
    // The notes are C major in both bars, the sound of bar 2 is D major.
    let mut signal = chord(&[60, 64, 67], 2.0);
    signal.extend(chord(&[62, 66, 69], 2.0));
    let (bars, seconds) = bars(2);
    let sounds = [PartSound {
        part: part(&[60, 64, 67], 2),
        signal,
    }];
    let v = audio_check(&sounds, RATE, &bars, &seconds, None);
    assert_eq!(v["bars"][0]["audio"], "C major", "{v}");
    assert_eq!(v["bars"][0]["agree"], true, "{v}");
    assert_eq!(v["bars"][1]["audio"], "D major", "{v}");
    assert_eq!(v["differing_bars"], 1, "{v}");
    assert!(
        v["summary"]
            .as_str()
            .unwrap()
            .contains("bar 2: the MIDI says C major, the audio sounds like D major"),
        "{v}"
    );
}

/// D102: the notes play A major with a short F# in the melody. The
/// audio has a loud F# and sounds like F# m7: the same notes.
#[test]
fn a_relative_seventh_chord_of_the_same_notes_agrees() {
    let weights = |list: &[(usize, f64)]| {
        let mut w = [0.0; 12];
        for (pc, x) in list {
            w[*pc] = *x;
        }
        w
    };
    let notes = weights(&[(9, 1.0), (1, 1.0), (4, 1.0), (6, 0.1)]);
    let sound = weights(&[(9, 1.0), (1, 1.0), (4, 1.0), (6, 1.5)]);
    let midi = music::find_chord(&notes, Some(9)).unwrap();
    let audio = music::find_chord(&sound, Some(6)).unwrap();
    assert_eq!(
        (midi.name().as_str(), audio.name().as_str()),
        ("A major", "F# m7")
    );
    assert!(agrees(midi, audio, &notes, &sound));
    // The F# is not in the notes: the audio plays another chord.
    let without = weights(&[(9, 1.0), (1, 1.0), (4, 1.0)]);
    assert!(!agrees(midi, audio, &without, &sound));
    // C major notes against a D major sound: two different chords.
    let c = weights(&[(0, 1.0), (4, 1.0), (7, 1.0), (2, 0.1)]);
    let d = weights(&[(2, 1.0), (6, 1.0), (9, 1.0)]);
    let (c_chord, d_chord) = (
        music::find_chord(&c, Some(0)).unwrap(),
        music::find_chord(&d, Some(2)).unwrap(),
    );
    assert!(!agrees(c_chord, d_chord, &c, &d));
}

#[test]
fn a_part_that_sounds_higher_than_its_notes_is_named() {
    // A minor in the notes, B minor in the sound: a preset 2 semitones up.
    let mut signal = chord(&[57, 60, 64], 2.0);
    signal.extend(chord(&[57, 60, 64], 2.0));
    let shifted: Vec<f32> = chord(&[59, 62, 66], 4.0);
    let (bars, seconds) = bars(2);
    let as_written = audio_check(
        &[PartSound {
            part: part(&[57, 60, 64], 2),
            signal,
        }],
        RATE,
        &bars,
        &seconds,
        None,
    );
    assert_eq!(as_written["parts"][0]["shift_semitones"], 0, "{as_written}");
    assert_eq!(as_written["differing_bars"], 0, "{as_written}");
    let v = audio_check(
        &[PartSound {
            part: part(&[57, 60, 64], 2),
            signal: shifted,
        }],
        RATE,
        &bars,
        &seconds,
        None,
    );
    assert_eq!(v["parts"][0]["shift_semitones"], 2, "{v}");
    assert_eq!(v["differing_bars"], 2, "{v}");
    assert!(
        v["summary"]
            .as_str()
            .unwrap()
            .contains("Keys sounds 2 semitones higher than its notes"),
        "{v}"
    );
}

#[test]
fn a_silent_part_is_a_difference() {
    let (bars, seconds) = bars(1);
    let v = audio_check(
        &[PartSound {
            part: part(&[60, 64, 67], 1),
            signal: vec![0.0; 2 * RATE as usize],
        }],
        RATE,
        &bars,
        &seconds,
        None,
    );
    assert_eq!(
        v["differences"][0]["text"], "bar 1: the MIDI says C major, the audio is silent",
        "{v}"
    );
}

#[test]
fn a_noise_part_has_no_clear_pitch_and_a_tone_has() {
    // D124: speech or noise shots on C4 notes. Their notes only trigger them.
    let mut seed = 1_u32;
    let noise: Vec<f32> = (0..(4.0 * RATE) as usize)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * 0.4 - 0.2
        })
        .collect();
    let mut vox = part(&[60], 2);
    vox.name = "Vox".into();
    let (bars, seconds) = bars(2);
    let v = audio_check(
        &[
            PartSound {
                part: part(&[57, 60, 64], 2),
                signal: chord(&[57, 60, 64], 4.0),
            },
            PartSound {
                part: vox,
                signal: noise,
            },
        ],
        RATE,
        &bars,
        &seconds,
        None,
    );
    assert_eq!(unpitched_parts(&v), ["Vox"], "{v}");
}

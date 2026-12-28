use super::*;

const Q: f64 = TICKS_PER_QUARTER as f64;

fn note(pitch: u8, start: f64, length: f64) -> Note {
    Note::new(start * Q, length * Q, pitch, 100)
}

fn place(tick: f64) -> String {
    format!(
        "{}.{}",
        (tick / (4.0 * Q)) as u64 + 1,
        ((tick % (4.0 * Q)) / Q) as u64 + 1
    )
}

fn check(parts: &[Part], scale: Option<ProjectScale>) -> Value {
    music_check(parts, &[(1, 0.0, 4.0 * Q)], scale, &place)
}

fn part(name: &str, notes: Vec<Note>) -> Part {
    Part {
        track: TrackId(1),
        name: name.into(),
        drums: false,
        notes,
    }
}

#[test]
fn the_mono_sequencer_gives_the_notes_of_its_steps() {
    // D116: one held C3 plays the steps, not one long note.
    use sounder_modkit::{LaneSettings, Step};
    let q = f64::from(TICKS_PER_QUARTER);
    let lane = |retrigger| LaneDef {
        settings: LaneSettings {
            length: 4,
            sync: 0.25,
            retrigger,
            mode: LaneMode::Notes,
            ..LaneSettings::default()
        },
        steps: vec![
            Step::note(0, 0.5, false, false),
            Step::note(12, 1.0, true, false),
            Step::note(7, 0.5, false, false),
            Step::new(0.0),
        ],
    };
    let held = [Note::new(0.0, 2.0 * q, 48, 100)];
    let (notes, slides) = sequencer_notes(&held, &lane(true), 0.0, 4.0 * q, 120.0, false);
    let pitches: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [48, 60, 55, 48, 60, 55]);
    assert!((notes[0].length - q / 8.0).abs() < 1e-9);
    // The slide holds step 2 to the start of step 3.
    assert!((notes[1].length - q / 4.0).abs() < 1e-9);
    assert!((notes[2].start - q / 2.0).abs() < 1e-9);
    assert_eq!(slides, [q / 2.0, 3.0 * q / 2.0]);
    // Without retrigger the lane follows the song: the range starts at step 2.
    let (notes, _) = sequencer_notes(&held, &lane(false), q / 4.0, 4.0 * q, 120.0, false);
    assert_eq!(notes[0].pitch, 60);
    // `hold` plays on after the key to the range end.
    let short = [Note::new(0.0, q / 4.0, 48, 100)];
    assert_eq!(
        sequencer_notes(&short, &lane(true), 0.0, q, 120.0, true)
            .0
            .len(),
        3
    );
    assert_eq!(
        sequencer_notes(&short, &lane(true), 0.0, q, 120.0, false)
            .0
            .len(),
        1
    );
}

/// Two parts have one name: the lower one is the bass, also as the second.
#[test]
fn the_bass_is_the_lowest_part_and_not_the_first_of_its_name() {
    let chord = |octave: u8| {
        vec![
            note(48 + octave, 0.0, 4.0),
            note(52 + octave, 0.0, 4.0),
            note(55 + octave, 0.0, 4.0),
        ]
    };
    let mut low = part("Synth", vec![note(37, 0.0, 1.0)]);
    low.track = TrackId(2);
    let answer = check(&[part("Synth", chord(12)), low], None);
    assert_eq!(answer["bass_part"], "Synth");
    assert_eq!(answer["bass_outside_chord"]["count"], 1, "{answer}");
    assert_eq!(answer["bass_outside_chord"]["examples"][0]["note"], "C#2");
}

#[test]
fn a_c_major_triad_is_c_major_without_clashes() {
    let chords = part(
        "Keys",
        vec![note(60, 0.0, 4.0), note(64, 0.0, 4.0), note(67, 0.0, 4.0)],
    );
    let bass = part("Bass", vec![note(36, 0.0, 1.0), note(43, 2.0, 1.0)]);
    let c_major = ProjectScale {
        root: 0,
        scale: Scale::Major,
    };
    let answer = check(&[chords, bass], Some(c_major));
    assert_eq!(answer["bars"][0]["chord"], "C major");
    assert_eq!(answer["clashes"]["count"], 0);
    assert_eq!(answer["bass_outside_chord"]["count"], 0);
    assert_eq!(answer["out_of_scale"]["count"], 0);
    assert_eq!(answer["bass_part"], "Bass");
}

#[test]
fn a_minor_second_between_two_parts_is_a_clash() {
    let keys = part(
        "Keys",
        vec![note(60, 0.0, 4.0), note(64, 0.0, 4.0), note(67, 0.0, 4.0)],
    );
    let lead = part("Lead", vec![note(73, 1.0, 1.0), note(72, 2.0, 1.0)]);
    let answer = check(&[keys, lead], None);
    assert!(answer["clashes"]["count"].as_u64().unwrap() >= 1);
    let first = &answer["clashes"]["examples"][0];
    assert_eq!(first["kind"], "minor ninth");
    assert_eq!(first["at"], "1.2");
}

#[test]
fn a_bass_a_semitone_off_is_outside_the_chord_and_out_of_the_scale() {
    let keys = part(
        "Keys",
        vec![note(65, 0.0, 4.0), note(68, 0.0, 4.0), note(72, 0.0, 4.0)],
    );
    // F minor chord, the bass plays E instead of F.
    let bass = part("Bass", vec![note(40, 0.0, 1.0), note(40, 1.0, 1.0)]);
    let f_minor = ProjectScale {
        root: 5,
        scale: Scale::Minor,
    };
    let answer = check(&[keys, bass], Some(f_minor));
    assert_eq!(answer["bars"][0]["chord"], "F minor");
    assert_eq!(answer["bass_outside_chord"]["count"], 2);
    assert_eq!(answer["out_of_scale"]["count"], 2);
    assert_eq!(answer["out_of_scale"]["examples"][0]["note"], "E2");
}

#[test]
fn the_key_of_a_minor_scale_run_is_found() {
    let run = [57u8, 59, 60, 62, 64, 65, 67, 69, 57, 60, 64, 69];
    let notes = run
        .iter()
        .enumerate()
        .map(|(i, p)| note(*p, i as f64 * 0.5, 0.5))
        .collect();
    let (key, _) = find_key(&{
        let mut w = [0.0; 12];
        for n in &part("x", notes).notes {
            w[usize::from(n.pitch % 12)] += n.length;
        }
        w
    })
    .unwrap();
    assert_eq!(key.name(), "A minor");
}

/// D102: the chords D, E, C# m and F# m (bars 25-40 of the J-Core demo
/// song) in A major.
#[test]
fn the_project_scale_wins_a_close_key() {
    let mut w = [0.0; 12];
    for chord in [[2u8, 6, 9], [4, 8, 11], [1, 4, 8], [6, 9, 1]] {
        for pc in chord {
            w[usize::from(pc)] += 1.0;
        }
    }
    // The melody stays on C# and G#.
    w[1] += 1.5;
    w[8] += 1.0;
    let (best, r) = find_key(&w).unwrap();
    let a_major = ProjectScale {
        root: 9,
        scale: Scale::Major,
    };
    assert_ne!(best, a_major);
    let near = find_key_near(&w, Some(a_major)).unwrap();
    let (key, own, other) = (near.key, near.correlation, near.best);
    assert_eq!(key, a_major);
    assert!(own >= r - KEY_MARGIN && own < r);
    assert_eq!(other, Some((best, r)));
    assert!(near.text().contains("the project scale"), "{}", near.text());
    // A project scale that does not hold the notes loses.
    let c_minor = ProjectScale {
        root: 0,
        scale: Scale::Minor,
    };
    assert_eq!(find_key_near(&w, Some(c_minor)).unwrap().key, best);
    let g_major = ProjectScale {
        root: 7,
        scale: Scale::Major,
    };
    assert_eq!(find_key_near(&w, Some(g_major)).unwrap().key, best);
}

#[test]
fn a_synth_kick_is_a_drum_part() {
    assert!(is_drum_name("Kick"));
    assert!(is_drum_name("Hi-hats 2"));
    assert!(!is_drum_name("Bass"));
}

#[test]
fn the_same_pitch_in_two_parts_is_a_unison() {
    let a = part("Lead", vec![note(65, 0.0, 2.0)]);
    let b = part("Pad", vec![note(65, 1.0, 2.0)]);
    assert_eq!(check(&[a, b], None)["unisons"]["count"], 1);
}

#[test]
fn a_drum_grid_shows_the_hits_with_their_velocity() {
    let mut notes = Vec::new();
    for beat in 0..4 {
        notes.push(Note::new(f64::from(beat) * Q, Q / 4.0, 36, 127));
    }
    notes.push(Note::new(Q, Q / 4.0, 38, 64));
    notes.push(Note::new(3.0 * Q, Q / 4.0, 38, 64));
    let text = grid(&notes, true, 4.0 * Q, 4.0 * Q, Q / 4.0);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0].trim(), "|1");
    assert!(lines[1].ends_with("|....5.......5..."), "{text}");
    assert!(lines[1].starts_with("38 snare"), "{text}");
    assert!(lines[2].ends_with("|9...9...9...9..."), "{text}");
}

#[test]
fn a_piano_roll_shows_held_notes() {
    let notes = vec![
        Note::new(0.0, Q, 60, 100),
        Note::new(2.0 * Q, Q / 2.0, 64, 50),
    ];
    let text = grid(&notes, false, 4.0 * Q, 4.0 * Q, Q / 4.0);
    assert!(text.contains("E4 |........4-......"), "{text}");
    assert!(text.contains("C4 |8---............"), "{text}");
}

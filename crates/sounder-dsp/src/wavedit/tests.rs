use super::*;

/// Give one frame of a sine of harmonic `h` with the peak `level`.
fn sine_frame(h: usize, level: f32) -> Vec<f32> {
    (0..FRAME_SIZE)
        .map(|n| level * (TAU * (h * n) as f32 / FRAME_SIZE as f32).sin())
        .collect()
}

fn table_of(frames: &[Vec<f32>]) -> TableData {
    TableData::new("Test", frames.concat()).unwrap()
}

#[test]
fn a_formula_fills_one_frame_or_a_new_table() {
    let edit = WaveEdit::Formula {
        text: "sin(2*pi*x) * (1 - y) + (2*x - 1) * y".into(),
        frames: FormulaFrames::Table(5),
    };
    let table = apply(None, &edit).unwrap();
    assert_eq!((table.name.as_str(), table.frame_count()), ("Formula", 5));
    assert!((table.frame(0)[512] - 1.0).abs() < 1e-6);
    assert!((table.frame(4)[1536] - 0.5).abs() < 1e-6);
    // One frame: `y` is the place of that frame in the table.
    let one = WaveEdit::Formula {
        text: "y".into(),
        frames: FormulaFrames::One(2),
    };
    let changed = apply(Some(&table), &one).unwrap();
    assert_eq!(changed.frame(2)[7], 0.5);
    assert_eq!(changed.frame(1), table.frame(1));
    // `rand` is random but the same in each run, and values that are not finite become 0.
    let noise = WaveEdit::Formula {
        text: "x == 0 ? 1 / 0 : rand".into(),
        frames: FormulaFrames::Table(1),
    };
    let a = apply(None, &noise).unwrap();
    assert_eq!(a, apply(None, &noise).unwrap());
    assert_eq!(a.frame(0)[0], 0.0);
    assert!(a.frame(0)[1..].iter().all(|s| s.abs() <= 1.0));
    assert_ne!(a.frame(0)[1], a.frame(0)[2]);
    // Errors.
    let wrong = WaveEdit::Formula {
        text: "sin(".into(),
        frames: FormulaFrames::Table(4),
    };
    assert!(
        apply(None, &wrong)
            .unwrap_err()
            .contains("formula has an error")
    );
    let empty = WaveEdit::Formula {
        text: "x".into(),
        frames: FormulaFrames::Table(0),
    };
    assert!(apply(None, &empty).is_err());
}

#[test]
fn morph_fills_the_frames_between_the_keys() {
    let source = table_of(&[sine_frame(1, 1.0), sine_frame(3, 1.0)]);
    let crossfade = apply(
        Some(&source),
        &WaveEdit::Morph {
            keys: vec![0, 1],
            frames: 5,
            mode: MorphMode::Crossfade,
        },
    )
    .unwrap();
    assert_eq!(crossfade.frame_count(), 5);
    assert_eq!(crossfade.frame(0), source.frame(0));
    assert_eq!(crossfade.frame(4), source.frame(1));
    // The middle frame has half of each harmonic.
    let middle = harmonics(crossfade.frame(2), 3);
    assert!((middle[0][0] - 0.5).abs() < 1e-3 && (middle[2][0] - 0.5).abs() < 1e-3);
    // The spectral morph turns the phase of each harmonic without a dip.
    let a = sine_frame(1, 1.0);
    let b: Vec<f32> = (0..FRAME_SIZE)
        .map(|n| (TAU * n as f32 / FRAME_SIZE as f32).cos())
        .collect();
    let turned = table_of(&[a.clone(), b.clone()]);
    for (mode, level) in [(MorphMode::Crossfade, 0.707), (MorphMode::Spectral, 1.0)] {
        let table = apply(
            Some(&turned),
            &WaveEdit::Morph {
                keys: vec![0, 1],
                frames: 3,
                mode,
            },
        )
        .unwrap();
        let middle = harmonics(table.frame(1), 1)[0];
        assert!((middle[0] - level).abs() < 1e-3, "{mode:?}: {middle:?}");
        assert!((middle[1] - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
    }
    // Frames outside the keys copy the nearest key. One key fills all.
    let three = table_of(&[sine_frame(1, 1.0), sine_frame(2, 1.0), sine_frame(3, 1.0)]);
    let one_key = apply(
        Some(&three),
        &WaveEdit::Morph {
            keys: vec![1],
            frames: 3,
            mode: MorphMode::Spectral,
        },
    )
    .unwrap();
    assert!((0..3).all(|f| one_key.frame(f) == three.frame(1)));
    assert!(
        apply(
            Some(&three),
            &WaveEdit::Morph {
                keys: Vec::new(),
                frames: 3,
                mode: MorphMode::Crossfade
            }
        )
        .is_err()
    );
    assert!(
        apply(
            Some(&three),
            &WaveEdit::Morph {
                keys: vec![5],
                frames: 3,
                mode: MorphMode::Crossfade
            }
        )
        .is_err()
    );
}

#[test]
fn normalize_and_remove_dc_work_on_each_frame() {
    let offset: Vec<f32> = sine_frame(1, 0.25).iter().map(|s| s + 0.5).collect();
    let table = table_of(&[offset, sine_frame(2, 2.0)]);
    let clean = apply(Some(&table), &WaveEdit::RemoveDc).unwrap();
    let mean = clean.frame(0).iter().sum::<f32>() / FRAME_SIZE as f32;
    assert!(mean.abs() < 1e-5);
    let normal = apply(Some(&clean), &WaveEdit::Normalize).unwrap();
    for frame in 0..2 {
        let peak = normal
            .frame(frame)
            .iter()
            .fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((peak - 1.0).abs() < 1e-5);
    }
    // A silent frame stays silent.
    let silent = table_of(&[vec![0.0; FRAME_SIZE]]);
    assert_eq!(apply(Some(&silent), &WaveEdit::Normalize).unwrap(), silent);
}

#[test]
fn frames_are_added_duplicated_and_removed() {
    let table = table_of(&[sine_frame(2, 1.0), sine_frame(3, 1.0)]);
    let added = apply(Some(&table), &WaveEdit::AddFrame(0)).unwrap();
    assert_eq!(added.frame_count(), 3);
    assert_eq!(added.frame(1), sine_frame(1, 1.0));
    assert_eq!(added.frame(2), table.frame(1));
    let copy = apply(Some(&table), &WaveEdit::DuplicateFrame(1)).unwrap();
    assert_eq!(copy.frame(2), table.frame(1));
    let removed = apply(Some(&table), &WaveEdit::RemoveFrame(0)).unwrap();
    assert_eq!(removed.frame_count(), 1);
    assert_eq!(removed.frame(0), table.frame(1));
    assert!(apply(Some(&removed), &WaveEdit::RemoveFrame(0)).is_err());
    assert!(apply(Some(&table), &WaveEdit::AddFrame(2)).is_err());
    let full = TableData::new("Full", vec![0.0; FRAME_SIZE * MAX_FRAMES]).unwrap();
    assert!(apply(Some(&full), &WaveEdit::DuplicateFrame(0)).is_err());
}

#[test]
fn drawing_and_harmonics_change_one_frame() {
    let mut frame = vec![0.0; FRAME_SIZE];
    draw_line(&mut frame, [0.5, 1.0], [0.0, -1.0]);
    assert_eq!(frame[0], -1.0);
    assert!((frame[FRAME_SIZE / 4] + 0.0).abs() < 0.01);
    assert_eq!(frame[FRAME_SIZE - 1], 0.0);
    let mut curve = vec![0.0; FRAME_SIZE];
    draw_curve(&mut curve, [0.0, 0.0], [1.0, 1.0], 1.0);
    // A bend above 0 rises slowly at the start.
    assert!(curve[FRAME_SIZE / 2] < 0.1 && (curve[FRAME_SIZE - 1] - 1.0).abs() < 1e-6);
    let mut wave = sine_frame(1, 1.0);
    set_harmonic(&mut wave, 3, 0.5, 1.0);
    let found = harmonics(&wave, 4);
    assert!((found[0][0] - 1.0).abs() < 1e-4 && found[0][1].abs() < 1e-3);
    assert!((found[2][0] - 0.5).abs() < 1e-4 && (found[2][1] - 1.0).abs() < 1e-3);
    assert!(found[3][0] < 1e-4);
    set_harmonic(&mut wave, 1, 0.0, 0.0);
    assert!(harmonics(&wave, 1)[0][0] < 1e-4);
    let set = WaveEdit::SetFrame {
        frame: 0,
        samples: wave.clone(),
    };
    let table = apply(None, &set).unwrap();
    assert_eq!(table.frame(0), wave);
    let short = WaveEdit::SetFrame {
        frame: 0,
        samples: vec![0.0; 10],
    };
    assert!(apply(None, &short).is_err());
}

#[test]
fn the_harmonic_stretch_moves_harmonics_over_the_table() {
    let saw: Vec<f32> = (0..FRAME_SIZE)
        .map(|n| 1.0 - 2.0 * n as f32 / FRAME_SIZE as f32)
        .collect();
    let table = apply(Some(&table_of(&[saw])), &WaveEdit::Stretch(1.0)).unwrap();
    assert_eq!(table.frame_count(), STRETCH_FRAMES);
    // The first frame keeps the saw. On the last frame harmonic 2 moved to 3.
    let first = harmonics(table.frame(0), 3);
    assert!(first[1][0] > 0.2);
    let last = harmonics(table.frame(STRETCH_FRAMES - 1), 4);
    assert!(last[1][0] < 1e-3 && last[3][0] < 1e-3, "{last:?}");
    assert!((last[2][0] - first[1][0]).abs() < 1e-3);
}

#[test]
fn shape_tables_keep_their_shape() {
    let basic = sounder_core::wavefactory::table("Basic Shapes").unwrap();
    // The first frame is a sine: harmonic 1 only.
    let first = harmonics(basic.frame(0), 4);
    assert!(first[1][0] < 1e-3 && first[0][0] > 0.5, "{first:?}");
    // The last frame is a square: odd harmonics at 1 / h.
    let last = harmonics(basic.frame(sounder_core::wavefactory::FRAMES - 1), 5);
    assert!(last[1][0] < 1e-3);
    assert!(
        (last[2][0] / last[0][0] - 1.0 / 3.0).abs() < 0.01,
        "{last:?}"
    );
}

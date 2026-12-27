//! Window tests of the vocoder (phase 177): the modulator and the carrier, the bands that the user
//! draws, the handles and the keys.

use sounder_dsp::effects::vocoder::{
    BANDS, CARRIER, CONSONANT_FREQ, CONSONANT_TYPE, CONSONANTS, FIRST_GAIN, FORMANT, FREEZE, GAIN,
    GAIN_POINTS, GATE, HIGH, LOW, MAX_GAIN_DB, PARAMS, SILENT_DB, SPREAD, WIDTH, band_gains_db,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{BANK_BANDS, BankLevels, SmallLevel, SoundParts, TracePoint};
use sounder_model::{DeviceKind, Sidechain, Tap};

use super::filter_panel::report_point;
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

const PICTURE: &str = "Vocoder bands picture";

const FIXED: [&str; 27] = [
    PICTURE,
    "Side-chain",
    "Noise",
    "Pitch",
    "Choose a track…",
    "8",
    "16",
    "24",
    "32",
    "+Noise",
    "+Voice",
    "Freeze",
    "Large",
    "Low",
    "High",
    "Width",
    "Formant",
    "Spread",
    "Conson.",
    "C. freq",
    "Gate",
    "Attack",
    "Release",
    "Gain",
    "Mix",
    "Bands",
    "Consonants",
];

const HANDLES: [&str; 5] = [
    "Vocoder low handle",
    "Vocoder high handle",
    "Vocoder formant handle",
    "Vocoder gate handle",
    "Vocoder consonants handle",
];

fn open() -> (Window, DeviceId) {
    let track = NewTrack::Audio;
    device_window(DeviceKind::Vocoder, PICTURE, super::SIZE, track, |_| {})
}

/// The gain of each of the 16 bands.
fn gains(h: &Window, id: DeviceId) -> Vec<f32> {
    let points = values(h, id)[FIRST_GAIN..].try_into().unwrap();
    band_gains_db(&points, 16)[..16].to_vec()
}

/// Give the place of band `n` of 16 at the part `up` of the height of the picture.
fn band_place(h: &Window, n: usize, up: f32) -> Pos2 {
    let area = control(h, PICTURE);
    // The bands go from 100 Hz to 10 kHz on an axis from 20 Hz to 20 kHz.
    let octaves = |hz: f32| (hz / 20.0).log2() / 1_000.0_f32.log2();
    let part = octaves(100.0) + (octaves(10_000.0) - octaves(100.0)) * n as f32 / 15.0;
    Pos2::new(
        area.left() + area.width() * part,
        area.bottom() - area.height() * up,
    )
}

/// A point of the engine with levels in dB.
fn point(modulator: f32, carrier: f32) -> TracePoint {
    let small = |db: f32| SmallLevel::of_peak(10.0_f32.powf(db / 20.0));
    TracePoint {
        seconds: 1.0,
        level: modulator,
        output: carrier,
        parts: SoundParts::Bank(BankLevels {
            modulator: [small(modulator); BANK_BANDS],
            output: [small(carrier); BANK_BANDS],
            consonant: 0.5,
        }),
        ..TracePoint::SILENCE
    }
}

/// The number of filled bars of the bands in the picture.
fn bars(h: &Window) -> usize {
    let area = control(h, PICTURE);
    let shapes = h.output().shapes.iter();
    let bars = shapes.filter(|clipped| match &clipped.shape {
        egui::Shape::Rect(shape) => {
            area.expand(1.0).contains_rect(clipped.clip_rect)
                && shape.fill != egui::Color32::TRANSPARENT
                && shape.corner_radius == egui::CornerRadius::ZERO
                && (6.0..60.0).contains(&shape.rect.width())
                && shape.rect.height() > 30.0
        }
        _ => false,
    });
    bars.count()
}

#[test]
fn each_button_is_one_undo_step() {
    let (mut harness, id) = open();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    for (name, wanted) in [
        ("Noise", &[(CARRIER, 1.0)][..]),
        ("Pitch", &[(CARRIER, 2.0)]),
        ("Side-chain", &[(CARRIER, 0.0)]),
        ("8", &[(BANDS, 0.0)]),
        ("32", &[(BANDS, 3.0)]),
        ("Freeze", &[(FREEZE, 1.0)]),
        ("Freeze", &[(FREEZE, 0.0)]),
        // The first click on a type also turns the consonants up. The next one is off.
        ("+Voice", &[(CONSONANT_TYPE, 1.0), (CONSONANTS, 0.5)]),
        ("+Noise", &[(CONSONANT_TYPE, 0.0), (CONSONANTS, 0.5)]),
        ("+Noise", &[(CONSONANT_TYPE, 0.0), (CONSONANTS, 0.0)]),
    ] {
        let steps = depth(&harness);
        click(&mut harness, name);
        for (index, wanted) in wanted {
            assert_eq!(value(&harness, id, *index), *wanted, "{name}");
        }
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
}

/// One drag over the bands draws their gains: one undo step, and no band is left out.
#[test]
fn one_drag_draws_the_gains_of_many_bands() {
    let (mut harness, id) = open();
    let steps = depth(&harness);
    let (from, to) = (band_place(&harness, 3, 0.8), band_place(&harness, 12, 0.25));
    drag(&mut harness, from, to);
    let drawn = gains(&harness, id);
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!((&drawn[..3], &drawn[13..]), (&[0.0; 3][..], &[0.0; 3][..]));
    // A line down from the first band to the last one.
    assert!(drawn[3] > 0.0 && drawn[12] < -15.0, "{drawn:?}");
    assert!(
        drawn[3..=12].windows(2).all(|two| two[0] > two[1]),
        "{drawn:?}"
    );
    // The other values stay.
    assert_eq!(
        values(&harness, id)[..FIRST_GAIN],
        defaults(&PARAMS)[..FIRST_GAIN]
    );
    // The form stays with another number of bands.
    let before = values(&harness, id);
    click(&mut harness, "32");
    click(&mut harness, "16");
    assert_eq!(values(&harness, id), before);

    // A double-click gives one band 0 dB.
    let at = band_place(&harness, 12, 0.5);
    super::space::double_click(&mut harness, at);
    frames(&mut harness, 2);
    let now = gains(&harness, id);
    assert_eq!((now[12], now[11]), (0.0, drawn[11]));
    undo(&mut harness);
    assert_eq!(gains(&harness, id), drawn);

    // The bottom is silence, the top the highest gain. Out of the picture is its edge.
    for (up, wanted) in [(-0.5, SILENT_DB), (1.5, MAX_GAIN_DB)] {
        let (from, to) = (band_place(&harness, 7, 0.5), band_place(&harness, 7, up));
        drag(&mut harness, from, to);
        assert_eq!(gains(&harness, id)[7], wanted);
    }
}

/// Shift makes the gain fine: the pointer still selects the band.
#[test]
fn shift_draws_fine_steps() {
    let (mut harness, id) = open();
    let from = band_place(&harness, 7, 0.7);
    let plain = {
        let to = from + Vec2::new(0.0, 30.0);
        drag(&mut harness, from, to);
        gains(&harness, id)[7]
    };
    let (mut harness, id) = open();
    drag(&mut harness, from, from + Vec2::new(0.0, 1.0));
    let start = gains(&harness, id)[7];
    let events = ui_driver::drag_events(from, from + Vec2::new(0.0, 30.0), Modifiers::SHIFT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    let fine = gains(&harness, id)[7];
    assert!(
        (fine - start).abs() < 0.3 * (plain - start).abs(),
        "{start} {plain} {fine}"
    );
}

/// Each handle changes its values in one undo step, and a double-click gives the defaults back.
#[test]
fn the_handles_change_the_values() {
    for (name, by, changed) in [
        (HANDLES[0], Vec2::new(40.0, 0.0), &[LOW][..]),
        (HANDLES[1], Vec2::new(-40.0, 0.0), &[HIGH]),
        (HANDLES[2], Vec2::new(30.0, 0.0), &[FORMANT]),
        (HANDLES[3], Vec2::new(0.0, -30.0), &[GATE]),
        (
            HANDLES[4],
            Vec2::new(20.0, -30.0),
            &[CONSONANT_FREQ, CONSONANTS],
        ),
    ] {
        let (mut harness, id) = open();
        let start = values(&harness, id);
        let steps = depth(&harness);
        let from = drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        let at = center(&harness, name);
        assert!(at.distance(from + by) < 2.0, "{name}: {at:?} {from:?}");
        let now = values(&harness, id);
        for index in 0..PARAMS.len() {
            let is_changed = now[index] != start[index];
            assert_eq!(is_changed, changed.contains(&index), "{name} {index}");
        }
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), start, "{name}");
        undo(&mut harness);
        assert_eq!(values(&harness, id), now, "{name}");
    }
}

#[test]
fn the_wheel_the_menu_and_the_keys_change_the_values() {
    let (mut harness, id) = open();
    let at = band_place(&harness, 15, 0.6) + Vec2::new(25.0, 0.0);
    wheel(&mut harness, at);
    assert!(value(&harness, id, WIDTH) > 0.5);
    let all: Vec<(usize, f32)> = (WIDTH..PARAMS.len())
        .filter(|n| ![GAIN, FREEZE].contains(n))
        .map(|n| (n, PARAMS[n].max))
        .chain([(LOW, 200.0), (HIGH, 9_000.0)])
        .collect();
    edit(&mut harness, id, &all);
    for (name, indices) in [
        (
            "Reset band gains",
            &[FIRST_GAIN, FIRST_GAIN + GAIN_POINTS - 1][..],
        ),
        ("Reset range and width", &[LOW, HIGH, WIDTH]),
        ("Reset formant and spread", &[FORMANT, SPREAD]),
        (
            "Reset consonants",
            &[CONSONANTS, CONSONANT_TYPE, CONSONANT_FREQ],
        ),
    ] {
        menu(&mut harness, at, name);
        for index in indices {
            assert_eq!(
                value(&harness, id, *index),
                PARAMS[*index].default,
                "{name}"
            );
        }
    }

    hover(&mut harness, at);
    for (key, keys, index, wanted) in [
        (Key::ArrowRight, Modifiers::NONE, FORMANT, 1.0),
        (Key::ArrowLeft, Modifiers::SHIFT, FORMANT, 0.9),
        (Key::ArrowUp, Modifiers::NONE, GAIN, 13.0),
        (Key::PageDown, Modifiers::NONE, WIDTH, 0.45),
        (Key::Enter, Modifiers::NONE, FREEZE, 1.0),
        (Key::Enter, Modifiers::NONE, FREEZE, 0.0),
    ] {
        harness.key_press_modifiers(keys, key);
        frames(&mut harness, 3);
        let now = value(&harness, id, index);
        assert!((now - wanted).abs() < 1e-3, "{key:?}: {now}, not {wanted}");
    }
}

/// A new vocoder says that it has no carrier. The button under it has the tracks.
#[test]
fn the_card_tells_what_is_missing_and_sets_the_source() {
    let (mut harness, id) = open();
    let source = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(None), None)
        .unwrap();
    controller_mut(&mut harness)
        .rename_track(source, "Pad")
        .unwrap();
    // The window goes to the new track first.
    frames(&mut harness, 3);
    let channel = controller(&harness).project().device_channel(id).unwrap();
    harness.state_mut().devices.select_device(channel, id);
    frames(&mut harness, 4);
    let says = |h: &Window, text: &str| {
        let texts = texts_in(h, panel(h));
        assert!(texts.iter().any(|(t, _)| t.starts_with(text)), "{texts:?}");
    };
    says(&harness, "No carrier: you hear nothing");
    let button = center(&harness, "Choose a track…");
    click_at(&mut harness, button, Modifiers::NONE);
    frames(&mut harness, 4);
    // The menu and its submenu: the names are also in the headers and in the mixer.
    let nearest = |h: &Window, name: &str, at: Pos2| {
        let labels = labels_with(h, name);
        let rects = labels.iter().flat_map(|label| rects_of(h, label));
        let far = |rect: &Rect| rect.center().distance(at);
        rects
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap_or_else(|| panic!("no {name}"))
            .center()
    };
    let item = nearest(&harness, &format!("{source} Pad"), button);
    hover(&mut harness, item);
    click_at(&mut harness, item, Modifiers::NONE);
    frames(&mut harness, 6);
    let tap = nearest(&harness, "Post FX", item);
    click_at(&mut harness, tap, Modifiers::NONE);
    frames(&mut harness, 3);
    let sidechain = |h: &Window| controller(h).project().device(id).unwrap().sidechain;
    let wanted = |tap| Some(Sidechain { track: source, tap });
    assert_eq!(sidechain(&harness), wanted(Tap::PostFx));
    says(&harness, "The modulator shapes the carrier");
    undo(&mut harness);
    assert_eq!(sidechain(&harness), None);

    let c = controller_mut(&mut harness);
    c.set_sidechain(id, wanted(Tap::PostMixer)).unwrap();
    frames(&mut harness, 2);
    report_point(&mut harness, id, point(-90.0, -10.0));
    says(&harness, "The modulator is silent");
    // The own carriers need no track.
    click(&mut harness, "Noise");
    report_point(&mut harness, id, point(-10.0, -90.0));
    says(&harness, "The modulator opens the bands");
}

/// The picture has a bar for each band while the engine sends levels.
#[test]
fn the_picture_shows_the_levels_of_the_bands() {
    let (mut harness, id) = open();
    assert_eq!(bars(&harness), 0);
    report_point(&mut harness, id, point(-10.0, -30.0));
    assert_eq!(bars(&harness), 16);
    click(&mut harness, "8");
    report_point(&mut harness, id, point(-10.0, -30.0));
    assert_eq!(bars(&harness), 8);
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = open();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, PICTURE).len() == 2
    });
    frames(&mut harness, 3);
    let panel = panel(&harness);
    let pictures = rects_of(&harness, PICTURE);
    let picture = pictures.iter().find(|r| !panel.contains(r.center()));
    let picture = *picture.unwrap();
    let at = picture.center();
    drag(&mut harness, at, at + Vec2::new(80.0, 60.0));
    assert!(gains(&harness, id).iter().filter(|db| **db != 0.0).count() > 2);
}

/// No control moves while the values and the state change, and none covers another one.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = open();
    let places = |h: &Window| FIXED.map(|name| control(h, name));
    let before = places(&harness);
    for (n, a) in before.iter().enumerate() {
        for (m, b) in before.iter().enumerate().skip(n + 1) {
            let is_over = a.shrink(1.0).intersects(b.shrink(1.0));
            assert!(!is_over, "{} {}", FIXED[n], FIXED[m]);
        }
    }
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        report_point(&mut harness, id, point(0.0, 0.0));
        assert_eq!(places(&harness), before);
    }
}

/// The panel fits into the device area of a small window, also with large text, and paints in
/// each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ] {
        let size = Vec2::new(1100.0, 700.0);
        let track = NewTrack::Audio;
        let (harness, _) = device_window(DeviceKind::Vocoder, PICTURE, size, track, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED.iter().chain(&HANDLES) {
            let rect = control(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
        // The last line of the card has room for two rows of text.
        let status = control(
            &harness,
            "No carrier: you hear nothing. Choose the track of a synth above.",
        );
        assert!(status.height() > 22.0, "{zoom}: {status:?}");
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_vocoder_panel() {
    let (mut harness, id) = open();
    edit(&mut harness, id, &[(BANDS, 3.0), (FORMANT, 5.0)]);
    report_point(&mut harness, id, point(-10.0, -30.0));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Vocoder: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}

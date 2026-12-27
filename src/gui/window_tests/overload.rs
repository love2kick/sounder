//! The warning and the popup of an engine with too much load.

use super::*;

/// A1: a high load and an overload show in the reserved cell, in the three
/// themes, and no control moves. The warning stays for its hold time.
#[test]
fn the_overload_warning_shows_and_moves_nothing() {
    use crate::settings::Theme;
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let mut harness = window();
        // The test window starts with the theme of the harness.
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 3);
        assert_eq!(theme::Palette::of_ctx(&harness.ctx).theme, theme);
        assert!(labels_with(&harness, "Overloaded").is_empty());
        let (area, before) = below_the_menu(&harness);
        load_engine(&mut harness, 0.85);
        frames(&mut harness, 2);
        let high = rects_of(&harness, "CPU 85 %");
        assert!(!high.is_empty(), "{:?}", labels_with(&harness, "CPU"));
        assert_same_rects(&harness, area, &before, "a high load");
        *controller_mut(&mut harness).cpu_load_mut() = Default::default();
        load_engine(&mut harness, 1.26);
        // One light block: the warning does not blink.
        controller_mut(&mut harness).cpu_load_mut().add_block(
            0.2,
            0.0,
            true,
            std::time::Instant::now(),
        );
        frames(&mut harness, 2);
        let over = rects_of(&harness, "Overloaded 126 % · Fix…")[0];
        assert!(over.right() <= SIZE.x && over.width() >= high[0].width());
        assert_same_rects(&harness, area, &before, "an overload");
        let all = Rect::from_min_size(Pos2::ZERO, SIZE);
        assert_eq!(overlaps(&texts_in(&harness, all)), []);
    }
}

/// A1: "Fix…" opens the popup, and its worker threads, block size and "Stop
/// all sound" work.
#[test]
fn the_fix_popup_changes_the_engine() {
    let suggested = crate::settings::suggested_threads().max(1);
    let mut harness = window_with(|s| s.threads = 0);
    assert_eq!(controller(&harness).threads(), 0);
    let open = |harness: &mut Harness<'static, SounderApp>| {
        load_engine(harness, 1.26);
        frames(harness, 2);
        click_label(harness, "Overloaded 126 %");
        frames(harness, 3);
    };
    if crate::settings::suggested_threads() > 0 {
        open(&mut harness);
        click_exact(&mut harness, &format!("Use {suggested} worker threads"));
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).threads(), suggested);
        assert_eq!(harness.state().settings.saved().threads, suggested);
        assert!(!harness.state().engine_load.open, "a fix closes the popup");
    }
    open(&mut harness);
    click_exact(&mut harness, "Larger block size: 1024 frames");
    frames(&mut harness, 2);
    assert_eq!(harness.state().settings.saved().block_size, Some(1_024));
    assert_eq!(controller(&harness).block_size(), Some(1_024));
    open(&mut harness);
    controller_mut(&mut harness).wait_for_output();
    controller_mut(&mut harness).play();
    click_exact(&mut harness, "■ Stop all sound");
    frames(&mut harness, 2);
    assert!(!controller(&harness).wants_play());
    // A click outside closes the popup.
    open(&mut harness);
    assert!(harness.state().engine_load.open);
    click_at(&mut harness, Pos2::new(300.0, 500.0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!harness.state().engine_load.open);
}

/// A1: the popup names the heaviest tracks, keeps their order while it is
/// open, and "Freeze" renders a MIDI track.
#[test]
fn the_fix_popup_freezes_a_heavy_track() {
    let mut harness = window();
    let project = controller(&harness).project();
    let midi = (project.tracks().iter())
        .find(|t| t.is_midi() && (!t.clips.is_empty() || t.slots.iter().flatten().count() > 0))
        .expect("the demo has a MIDI track with clips");
    let audio = (project.tracks().iter())
        .find(|t| !t.is_midi())
        .expect("the demo has an audio track");
    let ((midi, midi_name), (audio, audio_name)) = (
        (midi.id, format!("{} {}", midi.id, midi.name)),
        (audio.id, format!("{} {}", audio.id, audio.name)),
    );
    let now = std::time::Instant::now();
    let load = controller_mut(&mut harness).cpu_load_mut();
    load.add_track(midi, 0.6, now);
    load.add_track(audio, 0.3, now);
    load_engine(&mut harness, 1.26);
    frames(&mut harness, 2);
    click_label(&mut harness, "Overloaded 126 %");
    frames(&mut harness, 3);
    let popup = |h: &Harness<'static, SounderApp>, name: &str| {
        let area = Rect::from_min_max(Pos2::new(SIZE.x - 720.0, 30.0), Pos2::new(SIZE.x, 300.0));
        let texts = texts_in(h, area);
        texts
            .into_iter()
            .find(|(text, _)| text == name)
            .unwrap_or_else(|| panic!("no row {name}"))
            .1
            .center()
            .y
    };
    let first = popup(&harness, &midi_name);
    let second = popup(&harness, &audio_name);
    assert!(first < second, "the heaviest track is the first");
    let load = controller_mut(&mut harness).cpu_load_mut();
    for ms in [600, 1_200] {
        load.add_track(audio, 0.9, now + Duration::from_millis(ms));
    }
    frames(&mut harness, 2);
    assert_eq!(
        popup(&harness, &midi_name),
        first,
        "the rows keep their order"
    );
    let freeze = |h: &Harness<'static, SounderApp>, y: f32| {
        *(rects_of(h, "Freeze").iter())
            .find(|rect| rect.y_range().contains(y))
            .expect("each row has Freeze")
    };
    // An audio track has no instrument to freeze: its button is off.
    let button = freeze(&harness, second);
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!controller(&harness).is_rendering());
    let button = freeze(&harness, first);
    click_at(&mut harness, button.center(), Modifiers::NONE);
    wait_for(&mut harness, "the frozen track", |h| {
        let project = controller(h).project();
        (project.tracks().iter()).any(|t| controller(h).is_frozen(t.id))
    });
}

/// A1: an underrun lights the counter up, and a click on it opens the popup.
#[test]
fn a_click_on_the_underruns_opens_the_popup() {
    let mut harness = window();
    frames(&mut harness, 2);
    let color = |h: &Harness<'static, SounderApp>, text: &str| {
        h.output()
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(shape) if shape.galley.text() == text => {
                    Some(shape.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no text {text}"))
    };
    let palette = theme::Palette::of_ctx(&harness.ctx);
    assert_eq!(color(&harness, "Underruns: 0"), palette.text);
    controller_mut(&mut harness).add_test_underrun();
    frames(&mut harness, 2);
    assert_eq!(color(&harness, "Underruns: 1"), palette.error);
    click_exact(&mut harness, "Underruns: 1");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Make the song lighter"));
}

/// A9: the header of a heavy track shows its CPU load in the reserved cell
/// and freezes the track from the menu of the cell.
#[test]
fn a_heavy_track_shows_its_load_in_the_arrangement_header() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    let track = plugin_track(&mut harness, sounder_mono::ID);
    controller_mut(&mut harness)
        .insert_timeline_midi_clip(track, 0.0, 3_840.0)
        .expect("the clip comes");
    // The new track is the last one: give it the first place.
    controller_mut(&mut harness)
        .move_track(track, 0)
        .expect("the track moves");
    frames(&mut harness, 3);
    let (view, _) = harness.state().layout_rects;
    let before = control_rects(&harness, view);
    let load = controller_mut(&mut harness).cpu_load_mut();
    load.add_track(track, 0.08, std::time::Instant::now());
    frames(&mut harness, 2);
    assert!(rects_of(&harness, "CPU 8 %").is_empty(), "under 10 %");
    let load = controller_mut(&mut harness).cpu_load_mut();
    let later = std::time::Instant::now() + Duration::from_secs(1);
    load.add_track(track, 0.16, later);
    frames(&mut harness, 2);
    let cell = rects_of(&harness, "CPU 12 %")[0];
    let after = control_rects(&harness, view);
    let kept: Vec<_> = after.into_iter().filter(|(_, r)| *r != cell).collect();
    assert_eq!(kept, before, "only the cell is new");
    assert_eq!(overlaps(&texts_in(&harness, view)), []);
    click_at(&mut harness, cell.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    click_exact(&mut harness, "Freeze to audio");
    frames(&mut harness, 2);
    assert!(controller(&harness).is_rendering());
}

//! No text over text, no control that moves, and the frame budget.

use super::*;

/// Give the rectangle of the top bar of the view (the view tabs and the
/// toolbar rows): the controls there do not scroll.
fn view_bar(harness: &Harness<'static, SounderApp>, rows: f32) -> Rect {
    let (view, _) = harness.state().layout_rects;
    Rect::from_min_max(view.min, egui::pos2(view.right(), view.top() + rows))
}

/// W-027: the transport, the view tabs, the toolbars and the status bar of
/// each view fit a 1400 × 860 window: no control is cut by the window edge.
#[test]
fn the_bars_of_each_view_fit_the_window() {
    let mut harness = window();
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        // The transport row and the status bar: nothing goes out of the window.
        let transport = Rect::from_min_max(Pos2::ZERO, egui::pos2(SIZE.x, 60.0));
        let status = Rect::from_min_max(egui::pos2(0.0, SIZE.y - 30.0), SIZE.to_pos2());
        for bar in [transport, status, view_bar(&harness, 60.0)] {
            let outside: Vec<_> = controls(&harness)
                .into_iter()
                .filter(|(_, _, rect)| bar.intersects(*rect) && !all.contains_rect(*rect))
                .map(|(label, _, rect)| format!("'{label}' at {rect:?}"))
                .collect();
            assert_eq!(outside, Vec::<String>::new(), "{view:?}");
        }
        assert_eq!(overlaps(&texts_in(&harness, all)), [], "{view:?}");
    }
}

/// Measure the frames of a big project (phase 83): the Arrangement still,
/// scrolled and zoomed, and the Session grid. Run with
/// `SOUNDER_STRESS=<project file> cargo test --release -p sounder big_project_frames -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn big_project_frames() {
    use std::time::Instant;
    let Some(path) = std::env::var_os("SOUNDER_STRESS").map(std::path::PathBuf::from) else {
        return;
    };
    let mut controller = offline_controller();
    controller.open_project(&path).expect("the project opens");
    controller.stop_autosave();
    controller.start_waiting_imports(48_000);
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_max_steps(WAIT_FRAMES as u64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| {
            settings::apply_theme(&cc.egui_ctx, saved.theme);
            settings::apply_interface(&cc.egui_ctx, &saved);
            let mut app = SounderApp::new(controller, SettingsUi::new(saved, None));
            app.view = View::Arrangement;
            app
        });
    // Wait for the audio, the warp renders and the overviews.
    for _ in 0..600 {
        frames(&mut harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    let measure = |harness: &mut Harness<'static, SounderApp>,
                   name: &str,
                   change: &dyn Fn(&mut SounderApp, usize)| {
        let mut times = Vec::new();
        for frame in 0..60 {
            change(harness.state_mut(), frame);
            let t = Instant::now();
            frames(harness, 1);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        println!(
            "{name}: mean {mean:.2} ms, median {:.2}, p95 {:.2}, max {:.2}",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1]
        );
    };
    // Fit the song in the view: all clips of the rows in view show.
    // The audio tracks are the second half: scroll them into view.
    harness.state_mut().arrangement.view.zoom = 4.0;
    harness.state_mut().arrangement.view.track_scroll = 1_792.0;
    for _ in 0..200 {
        frames(&mut harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    measure(&mut harness, "arrangement still", &|_, _| {});
    measure(&mut harness, "arrangement scroll", &|app, frame| {
        app.arrangement.view.scroll = (frame % 30) as f64 * 240.0;
    });
    measure(&mut harness, "arrangement track scroll", &|app, frame| {
        app.arrangement.view.track_scroll = 1_792.0 + (frame % 30) as f32 * 7.0;
    });
    measure(&mut harness, "arrangement zoom", &|app, frame| {
        app.arrangement.view.zoom = 4.0 * 1.1_f32.powi((frame % 16) as i32 - 8);
    });
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    measure(&mut harness, "session still", &|_, _| {});
}

/// W-055: the Session header shows the full track name on its own line:
/// the instrument, its badge and the arm button are on the line under it.
#[test]
fn the_session_header_shows_the_full_track_name() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    controller_mut(&mut harness)
        .rename_track(track, "Supernova")
        .unwrap();
    frames(&mut harness, 4);
    let name = format!("{track} Supernova");
    let texts = texts_in(&harness, harness.state().layout_rects.0);
    let header = texts
        .iter()
        .find(|(text, _)| *text == name)
        .map(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("the full name {name}"));
    let badge = texts
        .iter()
        .find(|(text, rect)| text == "SN" && rect.top() >= header.bottom() - 1.0)
        .expect("the badge under the name");
    assert!(badge.1.left() > header.left());
}

/// U-1: the interface size 150 % makes the Session header 1.5 times higher on
/// the screen, and the tab bar still fits a window of 1400 screen points.
#[test]
fn interface_size_150_makes_the_session_header_larger_and_the_tabs_fit() {
    let normal = window();
    let height = normal.state().session.header_height();
    assert!(height > 0.0);
    drop(normal);
    let mut harness = window_with(|s| s.zoom = 1.5);
    // The window keeps its size on the screen: it has fewer points.
    harness.set_size(SIZE / 1.5);
    frames(&mut harness, 3);
    let zoom = harness.ctx.zoom_factor();
    assert!((zoom - 1.5).abs() < 1e-6, "zoom {zoom}");
    let zoomed = harness.state().session.header_height() * harness.ctx.pixels_per_point();
    assert!(
        (zoomed / height - 1.5).abs() < 0.05,
        "header {height} → {zoomed} screen points"
    );
    assert!(rects_of(&harness, "»").is_empty(), "no overflow menu");
    let all = Rect::from_min_size(Pos2::ZERO, SIZE / 1.5);
    let tabs: Vec<Rect> = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .map(|node| node.rect())
        .collect();
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|tab| all.contains_rect(*tab)), "{tabs:?}");
}

/// The tracks of [`many_tracks_window`].
const MANY_TRACKS: usize = 64;

/// Make a window of the Arrangement view with [`MANY_TRACKS`] tracks, so high
/// that each track header shows. Each track is heavy: the headers show their load.
fn many_tracks_window() -> Harness<'static, SounderApp> {
    let mut harness = window();
    let live = controller_mut(&mut harness);
    while live.project().tracks().len() < MANY_TRACKS {
        live.add_track(crate::controller::NewTrack::Midi(None), None)
            .expect("the track comes");
    }
    let ids: Vec<TrackId> = live.project().tracks().iter().map(|t| t.id).collect();
    let later = std::time::Instant::now() + Duration::from_secs(60);
    for id in ids {
        live.cpu_load_mut().add_track(id, 0.2, later);
    }
    harness.state_mut().view = View::Arrangement;
    harness.set_size(Vec2::new(1920.0, 5000.0));
    frames(&mut harness, 5);
    assert_eq!(rects_of(&harness, "CPU 20 %").len(), MANY_TRACKS);
    harness
}

/// P-4: the mean `ui` time of the demo in each view (budget 1.5 ms) and with
/// each synth window in the device area (budget 2.5 ms). Prints a table.
/// A timing test: run it with `cargo test --release -- --ignored frame_budget`.
#[test]
#[ignore = "a timing test: cargo test --release -- --ignored frame_budget"]
fn frame_budget() {
    const VIEW_BUDGET: f64 = 1.5;
    const SYNTH_BUDGET: f64 = 2.5;
    /// All headers show, in a window that no screen has: the worst case.
    const MANY_TRACKS_BUDGET: f64 = 2.5;
    let mut harness = window();
    let mut rows = Vec::new();
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        rows.push((
            format!("View {view:?}"),
            mean_ui_ms(&mut harness),
            VIEW_BUDGET,
        ));
    }
    harness.state_mut().view = View::Session;
    each_synth(&mut harness, |harness, _, synth| {
        rows.push((format!("Synth {synth}"), mean_ui_ms(harness), SYNTH_BUDGET));
    });
    let mut harness = many_tracks_window();
    rows.push((
        format!("View Arrangement, {MANY_TRACKS} tracks"),
        mean_ui_ms(&mut harness),
        MANY_TRACKS_BUDGET,
    ));
    let (mut harness, ..) = space::step_window();
    rows.push((
        "Step view, 8 bars".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    let mut harness = space::jcore_mixer(Vec2::new(1900.0, 1000.0));
    rows.push((
        "Mixer, 22 channels".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    click_exact(&mut harness, "Fit all");
    rows.push((
        "Mixer, 22 channels, Fit all".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    let modes = [
        LightMode::Off,
        LightMode::Pulse,
        LightMode::Breathing,
        LightMode::Strobe,
    ];
    let source = sounder_engine::Source::Arrangement;
    controller_mut(&mut harness).report_source_for_tests(source, true, 0.0);
    for mode in modes {
        (harness.state_mut()).update_settings(|saved| saved.line_light.set_mode(mode));
        rows.push((
            format!("Mixer that plays, lines {mode:?}"),
            mean_ui_ms(&mut harness),
            VIEW_BUDGET,
        ));
    }
    println!("| Window | Mean ui (ms) | Budget (ms) |\n|---|---|---|");
    for (name, mean, budget) in &rows {
        let mark = if mean > budget { " OVER" } else { "" };
        println!("| {name} | {mean:.2}{mark} | {budget} |");
    }
    let over: Vec<&String> = (rows.iter())
        .filter(|(_, mean, budget)| mean > budget)
        .map(|(name, ..)| name)
        .collect();
    assert!(over.is_empty(), "over the budget: {over:?}");
}

/// Phase 129 (S-10): a synth panel draws at the rate of the voice dots only
/// while its synth sounds. A note and its release ask for frames, a silent
/// synth waits for the idle frame of the window.
#[test]
fn a_synth_panel_draws_frames_only_while_its_synth_sounds() {
    use sounder_engine::InstrumentStatus;
    let delay = |harness: &Harness<'static, SounderApp>| {
        harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    let idle = Duration::from_secs(1);
    let quiet = InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let note = InstrumentStatus {
        voices: 1,
        notes: true,
        held: 1 << 60,
        started: 1 << 60,
        ..quiet
    };
    let release = InstrumentStatus { peak: 0.2, ..quiet };
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        // Synth (classic) has no voice dots.
        if synth == "Synth" {
            return;
        }
        wait_for(harness, &format!("{synth}: an idle panel"), |h| {
            delay(h) > idle
        });
        controller_mut(harness).report_instrument(track, note);
        frames(harness, 2);
        assert!(
            delay(harness) < Duration::from_millis(40),
            "{synth}: a note"
        );
        // The release sounds: the dots of the ended note still move.
        controller_mut(harness).report_instrument(track, release);
        frames(harness, 2);
        assert!(
            delay(harness) < Duration::from_millis(40),
            "{synth}: a release"
        );
        controller_mut(harness).report_instrument(track, quiet);
        // A background thread can ask for one more frame: a few frames, but
        // far fewer than the 12 s that an ended note keeps at most.
        let rests = (0..10).any(|_| {
            frames(harness, 1);
            delay(harness) > idle
        });
        assert!(rests, "{synth}: silent after the note");
    });
}

/// Phase 125 (L-0 to L-7): the controls of the device panel and of the
/// mixer keep their rectangles while values change: a note on and off with
/// the keys (voices, CPU load and peak change), a knob drag, a drag of a
/// route amount, of a pan slider and of a send to `-inf`.
#[test]
fn controls_keep_their_rects_while_values_change() {
    use crate::controller::mods::ModOwner;
    use sounder_engine::InstrumentStatus;
    use sounder_modkit::Route;

    let quiet = InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let busy = InstrumentStatus {
        peak: 0.9,
        voices: 12,
        notes: true,
        load: 0.234,
        held: 1 << 60,
        started: 1 << 60,
        ..quiet
    };
    let key = |pressed| Event::Key {
        key: Key::A,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 4);
    let view = harness.state().layout_rects.0;
    let before = control_rects(&harness, view);
    let left = |list: Vec<Rect>| {
        let first = list
            .into_iter()
            .min_by(|a, b| a.left().total_cmp(&b.left()));
        first.expect("the first strip")
    };
    let ret = controller(&harness).project().returns()[0].name.clone();
    let send = left(rects_of(&harness, &format!("Send to {ret}")));
    let pan = left(rects_of(&harness, "Pan"));
    let full = egui::vec2(view.width() * 0.2, 0.0);
    drag(&mut harness, pan.center(), pan.center() - full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "pan drag");
    // The first track has no send: up to the top first, then down to `-inf`.
    drag(&mut harness, send.center(), send.center() + full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "send drag up");
    let level = |h: &Harness<'static, SounderApp>| {
        let first = &controller(h).project().tracks()[0];
        first.sends.first().map(|send| send.level)
    };
    assert!(level(&harness).is_some_and(|level| level > 1.0));
    drag(&mut harness, send.center(), send.center() - full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "send drag to -inf");
    assert_eq!(level(&harness), Some(0.0));
    assert_eq!(controller(&harness).project().tracks()[0].channel.pan, -1.0);
    // The volume, the meters and the held peak of a loud channel.
    let first = ChannelTarget::Track(controller(&harness).project().tracks()[0].id);
    for db in [-59.9, 12.0] {
        let volume = sounder_engine::ChannelParam::Volume(sounder_ui::level::fader_to_gain(db));
        let live = controller_mut(&mut harness);
        live.set_channel(first, volume).unwrap();
        live.report_peak(first, [2.5, 0.1]);
        frames(&mut harness, 3);
        assert_same_rects(&harness, view, &before, "volume and peak");
    }
    harness.state_mut().view = View::Session;
    let mut tracks = Vec::new();
    for (id, cutoff) in [
        (sounder_supernova::ID, sounder_supernova::index::CUTOFF),
        (sounder_mono::ID, sounder_mono::index::CUTOFF),
    ] {
        let track = plugin_track(&mut harness, id);
        tracks.push(track);
        controller_mut(&mut harness)
            .add_mod_route(
                ModOwner::Track(track),
                Route::new(Source::Lfo(0), cutoff as u16, 0.05),
            )
            .unwrap();
        frames(&mut harness, 3);
        let panel = harness.state().layout_rects.1;
        let before = control_rects(&harness, panel);
        assert!(before.len() > 20, "{id}: {before:?}");

        harness.input_mut().events.push(key(true));
        controller_mut(&mut harness).report_instrument(track, busy);
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: note on"));
        harness.input_mut().events.push(key(false));
        controller_mut(&mut harness).report_instrument(track, quiet);
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: note off"));

        let knob = controls(&harness)
            .into_iter()
            .find(|(_, role, rect)| {
                *role == egui::Role::Slider && rect.height() > 50.0 && panel.contains_rect(*rect)
            })
            .map(|(_, _, rect)| rect)
            .expect("a knob");
        drag(
            &mut harness,
            knob.center(),
            knob.center() - egui::vec2(0.0, 40.0),
        );
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: knob drag"));
    }

    // The route list of the Mod page of Supernova.
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(tracks[0]));
    frames(&mut harness, 3);
    let mod_tab = *rects_of(&harness, "Mod").last().expect("the Mod tab");
    click_at(&mut harness, mod_tab.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let panel = harness.state().layout_rects.1;
    let before = control_rects(&harness, panel);
    let amount = *plain_sliders(&harness, panel)
        .last()
        .expect("the route amount");
    drag(
        &mut harness,
        amount.center(),
        amount.right_center() + egui::vec2(40.0, 0.0),
    );
    frames(&mut harness, 3);
    assert_same_rects(&harness, panel, &before, "route amount drag");
    let nova = ModOwner::Track(tracks[0]);
    let routes = controller(&harness)
        .mods(nova)
        .unwrap()
        .mods
        .into_owned()
        .routes;
    assert_eq!(routes[0].amount, 1.0);
}

/// F-4: the note counter of the clip editor never covers the toolbar. At 125 %
/// in a window of 1400 points it is short.
#[test]
fn the_note_counter_does_not_cover_the_clip_toolbar() {
    for (theme, zoom, full) in [
        (Theme::Dark, 1.0, true),
        (Theme::Light, 1.25, false),
        (Theme::HighContrast, 1.25, false),
        (Theme::Dark, 1.5, false),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 3);
        let id = controller(&harness).project().track(a).unwrap().clips[0].id;
        harness.state_mut().editor.open(ClipRef::Timeline(id));
        harness.state_mut().show_detail(DetailTab::Clip);
        frames(&mut harness, 3);
        let row = rects_of(&harness, "Transform")[0];
        let screen = harness.ctx.content_rect();
        // The last button is in the row, or in a second row of a narrow editor.
        let more = *rects_of(&harness, "…")
            .iter()
            .find(|rect| (-4.0..40.0).contains(&(rect.center().y - row.center().y)))
            .expect("the last button shows");
        assert!(screen.contains_rect(more), "{zoom}: {more:?}");
        let last = (controls(&harness).into_iter())
            .filter(|(_, role, rect)| {
                *role == egui::Role::Button && (rect.center().y - row.center().y).abs() < 4.0
            })
            .map(|(.., rect)| rect.right())
            .fold(row.right(), f32::max);
        let line = Rect::from_x_y_ranges(screen.x_range(), row.y_range());
        let texts = texts_in(&harness, line);
        assert_eq!(overlaps(&texts), [], "{zoom}");
        let counter: Vec<_> = texts
            .iter()
            .filter(|(text, _)| text.ends_with(" selected") || text.contains(" / "))
            .collect();
        if full {
            assert!(counter[0].0.ends_with(" selected"), "{counter:?}");
        }
        for (text, rect) in counter {
            assert!(rect.left() > last, "{zoom}: {text} {rect:?} {last}");
        }
    }
}

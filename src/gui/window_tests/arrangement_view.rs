//! The Arrangement view: toolbar, overview, track heights, freeze and the view of each project.

use super::*;

/// Phase 71: a drag in the frame of the overview strip moves the view.
#[test]
fn a_drag_on_the_overview_moves_the_arrangement_view() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (strip, scroll) = harness.state().arrangement.overview_state();
    assert!(strip.is_positive(), "the overview shows");
    assert_eq!(scroll, 0.0);
    // The frame of the view starts at the left end: press inside it.
    let from = Pos2::new(strip.left() + 30.0, strip.center().y);
    drag(&mut harness, from, from + egui::vec2(150.0, 0.0));
    let (_, scroll) = harness.state().arrangement.overview_state();
    assert!(scroll > 960.0, "the view moved to tick {scroll}");
    assert!(!harness.state().arrangement.follow());
}

/// W-027: with a clip selected, the toolbar of the Arrangement view is one
/// row at 1400 points: the clip menu and the warp line are next to "Fit".
#[test]
fn the_arrangement_toolbar_is_one_row_with_a_selected_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(15));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    let fit = rects_of(&harness, "Fit")[0];
    let menu: Vec<String> = labels_with(&harness, "c15 ")
        .into_iter()
        .filter(|label| label.ends_with('▾'))
        .collect();
    assert_eq!(menu.len(), 1, "the clip menu shows: {menu:?}");
    let menu = rects_of(&harness, &menu[0])[0];
    let warp = labels_with(&harness, "W 120");
    assert!(!warp.is_empty(), "the warp line shows");
    let warp = rects_of(&harness, &warp[0])[0];
    for rect in [menu, warp] {
        assert!(
            (rect.center().y - fit.center().y).abs() < 4.0,
            "{rect:?} {fit:?}"
        );
        assert!(rect.right() <= SIZE.x, "{rect:?}");
    }
}

/// The warp line of a narrow window has a shorter text on the same row, and
/// its hint keeps the mode.
#[test]
fn a_narrow_arrangement_toolbar_keeps_the_warp_line_on_its_row() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    harness
        .state_mut()
        .update_settings(|s| s.show_browser = false);
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(11));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "W 120.0 Beats"));
    for width in [1130.0, 1160.0, 1200.0] {
        harness.set_size(egui::Vec2::new(width, SIZE.y));
        frames(&mut harness, 3);
        let fit = rects_of(&harness, "Fit")[0];
        let label = ["W 120.0 Beats", "W 120.0", "W"]
            .into_iter()
            .find(|label| shows_text(&harness, label))
            .expect("the warp line shows");
        let warp = rects_of(&harness, label)[0];
        assert!(warp.height() < 1.5 * fit.height(), "{width}: {warp:?}");
        let offset = (warp.center().y - fit.center().y).abs();
        assert!(offset < 4.0, "{width}: {warp:?} {fit:?}");
        assert!(warp.right() <= width, "{width}: {warp:?}");
        if width == 1130.0 {
            assert_eq!(label, "W 120.0");
            harness.hover_at(warp.center());
            wait_for(&mut harness, "the hint has the full text", |h| {
                let texts = texts_in(h, Rect::from_min_size(Pos2::ZERO, SIZE));
                texts
                    .iter()
                    .any(|(text, _)| text.starts_with("Warp 120.0 BPM, Beats"))
            });
        }
    }
}

/// Phase 77: "Envelope" in the Clip tab of a timeline clip shows the clip
/// envelopes under the warp view.
#[test]
fn a_timeline_clip_shows_its_clip_envelopes() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(11));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::W, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Clip envelope"));
    click_envelope(&mut harness);
    frames(&mut harness, 2);
    assert!(
        shows_text(&harness, "Clip envelope"),
        "the envelope editor shows"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);
}

/// D92: the track menu of the Arrangement view freezes one MIDI track: the
/// item is in the menu itself, not in a submenu of the routing.
#[test]
fn the_arrangement_track_menu_freezes_one_midi_track() {
    let (mut harness, [a, b]) = midi_window();
    let track = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze to audio");
    wait_renders(&mut harness);
    assert!(controller(&harness).is_frozen(a), "the track is frozen");
    assert!(!controller(&harness).is_frozen(b), "only that track");
}

/// Phase 93: the menu of a MIDI clip freezes its track: the clip becomes an
/// audio clip in the same place. "Back to MIDI…" in the track menu asks and
/// gives the MIDI clip back.
#[test]
fn the_clip_menu_freezes_the_track_and_back_to_midi_restores_it() {
    let (mut harness, [a, _]) = midi_window();
    let (clip_name, clip_start) = {
        let clip = &controller(&harness).project().track(a).unwrap().clips[0];
        (clip.name.clone(), clip.start())
    };
    let clip_text = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| text.contains(&clip_name))
        .expect("the clip shows its name");
    play(
        &mut harness,
        ui_driver::click_events(
            clip_text.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze track to audio");
    wait_renders(&mut harness);
    frames(&mut harness, 2);
    let track = controller(&harness).project().track(a).unwrap().clone();
    assert!(controller(&harness).is_frozen(a));
    assert_eq!(track.clips.len(), 1);
    assert_eq!(track.clips[0].start(), clip_start, "the same place");
    assert!(matches!(
        track.clips[0].content,
        sounder_model::TimelineContent::Audio(_)
    ));
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Back to MIDI…");
    click_exact(&mut harness, "Back to MIDI");
    frames(&mut harness, 2);
    assert!(!controller(&harness).is_frozen(a));
    let track = controller(&harness).project().track(a).unwrap();
    assert!(track.is_midi());
    assert!(matches!(
        track.clips[0].content,
        sounder_model::TimelineContent::Midi(_)
    ));
}

/// D94: a frozen clip draws its waveform in the Arrangement view, and so
/// does a clip that streams from disk: no "streams from disk" on the clip.
#[test]
fn frozen_and_streamed_clips_draw_a_waveform() {
    let (mut harness, [a, _]) = midi_window();
    let track = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze to audio");
    wait_renders(&mut harness);
    let frozen = controller(&harness).project().track(a).unwrap().clips[0].clone();
    wait_for(&mut harness, "the waveform of the frozen clip", |h| {
        h.state().arrangement.has_wave(frozen.id)
    });

    // The same audio as a long file: it streams from disk.
    let file = frozen.file.clone().expect("the frozen clip has a file");
    controller_mut(&mut harness).set_stream_threshold(0.0);
    controller_mut(&mut harness).load(file).unwrap();
    wait_for(&mut harness, "the streamed clip", |h| {
        let tracks = controller(h).project().tracks();
        tracks.len() == 3
            && tracks[2].clips.first().is_some_and(|c| {
                matches!(&c.content, sounder_model::TimelineContent::Audio(audio)
                    if matches!(audio.clip.source, sounder_model::ClipSource::Stream(_)))
            })
    });
    let streamed = controller(&harness).project().tracks()[2].clips[0].id;
    wait_for(&mut harness, "the waveform of the streamed clip", |h| {
        h.state().arrangement.has_wave(streamed)
    });
    let everywhere = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, everywhere)
            .iter()
            .all(|(text, _)| text != "streams from disk"),
        "the clip has no stream text: {:?}",
        texts_in(&harness, everywhere)
            .into_iter()
            .filter(|(t, _)| t.contains("streams"))
            .collect::<Vec<_>>()
    );
}

/// D91: Edit → "Freeze all MIDI tracks" freezes each MIDI track, and the
/// status bar tells the progress while the renders run.
#[test]
fn the_edit_menu_freezes_all_midi_tracks_and_shows_the_progress() {
    let (mut harness, [a, b]) = midi_window();
    click_exact(&mut harness, "Edit");
    click_exact(&mut harness, "Freeze all MIDI tracks");
    frames(&mut harness, 1);
    assert!(
        shows_text(&harness, "Freezing"),
        "the status bar tells the progress"
    );
    wait_renders(&mut harness);
    assert!(controller(&harness).is_frozen(a) && controller(&harness).is_frozen(b));
    assert!(!shows_text(&harness, "Freezing"));
}

/// Phase 121 (U-7): a drag on the bottom edge of a track header changes the
/// height of the track, the project keeps it and the next track moves down.
#[test]
fn a_drag_on_the_bottom_edge_of_a_track_header_changes_its_height() {
    let (mut harness, tracks) = midi_window();
    let rect = |h: &Harness<'static, SounderApp>, track| {
        h.state()
            .arrangement
            .row_rect(track)
            .expect("the row shows")
    };
    let (first, second) = (rect(&harness, tracks[0]), rect(&harness, tracks[1]));
    let edge = Pos2::new(first.left() + 60.0, first.bottom() - 2.0);
    drag(&mut harness, edge, edge + Vec2::new(0.0, 30.0));
    frames(&mut harness, 1);
    let height = first.height() + 30.0;
    assert_eq!(rect(&harness, tracks[0]).height(), height);
    assert_eq!(rect(&harness, tracks[1]).top(), second.top() + 30.0);
    let project = controller(&harness).project();
    assert_eq!(project.track(tracks[0]).unwrap().height, Some(height));
    assert_eq!(project.track(tracks[1]).unwrap().height, None);
}

/// Phase 121 (U-7): "Fit tracks" with 12 tracks fills the timeline height,
/// and a low track shows only its name.
#[test]
fn fit_tracks_with_12_tracks_fills_the_timeline_height() {
    let (mut harness, mut tracks) = {
        let (harness, tracks) = midi_window();
        (harness, tracks.to_vec())
    };
    for _ in 0..10 {
        let controller = controller_mut(&mut harness);
        let track = controller
            .add_track(crate::controller::NewTrack::Midi(None), None)
            .unwrap();
        tracks.push(track);
    }
    // A low detail area: the 12 tracks need 288 points at the smallest height.
    let ctx = harness.ctx.clone();
    harness.state_mut().set_panel_height(&ctx, 120.0);
    frames(&mut harness, 2);
    click_exact(&mut harness, "↕ Fit");
    frames(&mut harness, 1);
    let arrangement = &harness.state().arrangement;
    let rows: Vec<Rect> = tracks
        .iter()
        .map(|t| arrangement.row_rect(*t).expect("the row shows"))
        .collect();
    let total: f32 = rows.iter().map(Rect::height).sum();
    let timeline = arrangement.view.timeline;
    assert!(
        (total - timeline.height()).abs() < 1.0,
        "{total} {timeline:?}"
    );
    assert!((rows[0].top() - timeline.top()).abs() < 1.0);
    // Each track is lower than the 48 points of the buttons: no "A" button shows.
    assert!(rows[0].height() < 48.0, "{rows:?}");
    assert!(rects_of(&harness, "A").is_empty());
}

/// A6: Z zooms to the time selection when the piano is off.
#[test]
fn z_zooms_to_the_time_selection() {
    let (mut harness, [a, _]) = midi_window();
    let (from, to) = (
        row_point(&harness, a, 2.0 * BAR),
        row_point(&harness, a, 4.0 * BAR),
    );
    drag(&mut harness, from, to);
    let before = harness.state().arrangement.view_place();
    harness.state_mut().keyboard.enabled = true;
    press_key(&mut harness, Key::Z, Modifiers::NONE);
    assert_eq!(harness.state().arrangement.view_place(), before);
    harness.state_mut().keyboard.enabled = false;
    press_key(&mut harness, Key::Z, Modifiers::NONE);
    let (zoom, scroll, _) = harness.state().arrangement.view_place();
    assert_eq!(scroll, 2.0 * BAR);
    let shown = f64::from(harness.state().arrangement.view.timeline.width() / zoom) * 960.0;
    assert!((2.0 * BAR..2.2 * BAR).contains(&shown), "{shown} ticks");
}

/// A6: the view of each project comes back. A project with no saved view shows
/// the full song, and a view with wrong values or lost tracks is harmless.
#[test]
fn the_view_of_each_project_comes_back() {
    use crate::project_views::{ProjectView, ProjectViews};
    let dir = sounder_test_dir::TestDir::new("view");
    let mut source = offline_controller();
    source.stop_autosave();
    let mut tracks = Vec::new();
    for _ in 0..3 {
        tracks.push(source.add_track(NewTrack::Midi(None), None).unwrap());
    }
    source
        .insert_timeline_midi_clip(tracks[0], 60.0 * BAR, BAR)
        .unwrap();
    let paths = ["one.sounder", "two.sounder"].map(|name| dir.join(name));
    for path in &paths {
        source.save_project(Some(path.clone())).unwrap();
    }
    drop(source);

    let mut harness = window();
    let views = || ProjectViews::at(dir.join("views.ron"));
    harness.state_mut().shown_project.set_views(views());
    let open = |harness: &mut Harness<'static, SounderApp>, path: &std::path::Path| {
        controller_mut(harness).open_project(path).unwrap();
        frames(harness, 3);
    };
    open(&mut harness, &paths[0]);
    assert_eq!(harness.state().selection.track(), None);
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let full = harness.state().arrangement.view_place();
    let shown = f64::from(harness.state().arrangement.view.timeline.width() / full.0) * 960.0;
    assert!(
        (61.0 * BAR..70.0 * BAR).contains(&shown),
        "Fit: {shown} ticks"
    );
    assert!(harness.state().arrangement.follow(), "Follow stays on");

    let place = (80.0, 12.0 * BAR, 0.0);
    harness.state_mut().arrangement.set_view_place(place);
    let header = harness.state().arrangement.row_rect(tracks[1]).unwrap();
    click_at(
        &mut harness,
        header.left_top() + Vec2::new(60.0, 8.0),
        Modifiers::NONE,
    );
    harness.state_mut().show_detail(DetailTab::Clip);
    let ctx = harness.ctx.clone();
    harness.state_mut().set_panel_height(&ctx, 240.0);
    frames(&mut harness, 2);

    open(&mut harness, &paths[1]);
    assert_eq!(harness.state().selection.track(), None);
    harness.state_mut().view = View::Mixer;
    harness.state_mut().show_detail(DetailTab::Devices);
    harness.state_mut().set_panel_height(&ctx, 520.0);
    frames(&mut harness, 2);

    open(&mut harness, &paths[0]);
    let state = harness.state();
    assert_eq!(state.view, View::Arrangement);
    assert_eq!(state.arrangement.view_place(), place);
    assert_eq!(state.selection.track(), Some(tracks[1]));
    assert_eq!(state.settings.saved().detail_tab, DetailTab::Clip);
    assert_eq!(state.detail_state().height, 240.0);
    assert!((state.layout_rects.1.height() - 240.0).abs() < 2.0);

    // The end of the window saves the view too.
    harness
        .state_mut()
        .arrangement
        .set_view_place((40.0, BAR, 0.0));
    eframe::App::on_exit(harness.state_mut());
    assert_eq!(views().get(&paths[0]).unwrap().zoom, 40.0);

    let mut harness = window();
    harness.state_mut().shown_project.set_views(views());
    let broken = ProjectView {
        zoom: f32::NAN,
        scroll: f64::INFINITY,
        track_scroll: f32::NAN,
        tab: Some(ViewTab::TimelineClip(ClipId(999))),
        track: Some(TrackId(999)),
        detail_height: f32::NAN,
        ..ProjectView::default()
    };
    views().set(&paths[1], broken);
    open(&mut harness, &paths[1]);
    let state = harness.state();
    assert_eq!((state.view, state.selection.track()), (View::Session, None));
    assert_eq!(state.active_tab(), ViewTab::Session);
    let (zoom, scroll, tracks) = state.arrangement.view_place();
    assert!(zoom.is_finite() && scroll.is_finite() && tracks.is_finite());
}

//! The pictures of the sections "First start" and "The window".

use sounder_model::{LearnTarget, MidiSource, ProgramButton};

use super::*;

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-start-demo",
        Song::Demo,
        (1360.0, 800.0),
        1.25,
        View::Arrangement,
        |w| {
            select(w, "Chords");
            play_from(w, 13, 3.0);
            full(w)
        },
    ),
    Picture::new(
        "guide-window-parts",
        Song::Demo,
        (1360.0, 800.0),
        1.25,
        View::Session,
        |w| {
            select(w, "Chords");
            play_scene(w, 1, 4.0);
            let all = full(w);
            let (view, detail) = w.state().layout_rects;
            let info = text_rect(w, "48 kHz").top() - 26.0;
            number(
                w,
                vec![
                    Pos2::new(all.center().x + 200.0, 14.0),
                    Pos2::new(view.left() - 24.0, 330.0),
                    Pos2::new(view.left() + 22.0, view.bottom() - 60.0),
                    Pos2::new(view.center().x + 60.0, detail.top() + 14.0),
                    Pos2::new(all.right() - 200.0, info + 8.0),
                    Pos2::new(all.center().x + 170.0, all.bottom() - 12.0),
                ],
            );
            all
        },
    ),
    Picture::new(
        "guide-window-transport",
        Song::Demo,
        (1130.0, 640.0),
        1.5,
        View::Session,
        |w| {
            play_scene(w, 1, 4.0);
            top(full(w), item(w, "Session").top() - 8.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-tabs",
        Song::Demo,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Bass");
            open_clip(w, "Chords", "Chords");
            play_from(w, 9, 2.0);
            let tabs = item(w, "Session");
            Rect::from_min_max(
                Pos2::new(0.0, tabs.top() - 6.0),
                Pos2::new(760.0, tabs.bottom() + 90.0),
            )
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-again",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            click_clip(w, "Kick", "kick outro");
            press_key(w, Key::D, Modifiers::COMMAND);
            live(w, 0.3);
            click_exact(w, "Edit");
            live(w, 0.3);
            pick(w, "What F4 repeats");
            let menu = popups(w);
            Rect::from_min_max(Pos2::ZERO, menu.max + vec2(14.0, 14.0))
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-toast",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_clip(w, "Hook", "hook A");
            pick(w, "Quantize");
            let toast = text_rect(w, "Quantize: ");
            let bar = text_rect(w, "Grid Auto");
            around(&[toast, bar.with_max_x(toast.right() + 90.0)], 16.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-status",
        Song::Neon,
        (1500.0, 640.0),
        2.0,
        View::Arrangement,
        |w| {
            select(w, "Bass");
            play_from(w, 25, 3.0);
            let left = full(w).with_max_x(770.0);
            left.with_min_y(text_rect(w, "Messages").top() - 34.0)
        },
    )
    .with(with_info),
    Picture::new(
        "guide-window-whats-new",
        Song::Demo,
        VIEW,
        1.5,
        View::Session,
        |w| {
            w.state_mut().whats_new.open = true;
            live(w, 0.4);
            window_area(w, "What's new")
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-new-version",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            offer_new_version(w, true);
            wait_for(w, "the line", |w| shows_text(w, "Version 9.9.0"));
            live(w, 0.4);
            let line = text_rect(w, "Version 9.9.0");
            let close = nearest_rect(w, "×", line.right_center());
            around(&[line, close], 24.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-info",
        Song::Neon,
        VIEW,
        1.5,
        View::Mixer,
        |w| {
            open_devices(w, "Saw layer");
            let knob = rects_of(w, "Shape")[1].center();
            point_at(w, knob, 1.5);
            let bar = view_area(w);
            let all = full(w);
            Rect::from_min_max(Pos2::new(0.0, bar.top()), all.right_bottom()).with_max_x(820.0)
        },
    )
    .with(with_info)
    .with_pointer(),
    Picture::new(
        "guide-window-history",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            let bass = track(w, "Bass");
            add_effect(
                w,
                ChannelTarget::Track(bass),
                DeviceKind::Eq,
                "Vocal presence",
            );
            click_clip(w, "Kick", "kick outro");
            press_key(w, Key::D, Modifiers::COMMAND);
            controller_mut(w).add_locator(118.0 * 3840.0, "Last hit");
            controller_mut(w).set_tempo(176.0);
            controller_mut(w).undo().unwrap();
            press_key(w, Key::H, Modifiers::COMMAND);
            live(w, 0.4);
            window_area(w, "Undo history")
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-mappings",
        Song::Neon,
        VIEW,
        1.75,
        View::Mixer,
        |w| {
            let hook = ChannelTarget::Track(track(w, "Hook"));
            for (key, target) in [
                (Key::F9, LearnTarget::Program(ProgramButton::Record)),
                (Key::F6, LearnTarget::LaunchScene(2)),
                (Key::F7, LearnTarget::LaunchScene(5)),
                (Key::F8, LearnTarget::Mute(hook)),
            ] {
                controller_mut(w).start_key_learn(target);
                press_key(w, key, Modifiers::NONE);
            }
            for (command, button) in [(2, ProgramButton::Play), (1, ProgramButton::Stop)] {
                controller_mut(w).start_learn(LearnTarget::Program(button));
                controller_mut(w).receive_for_tests(MidiSource::Machine(command), 127);
                frames(w, 2);
            }
            controller_mut(w).start_learn(LearnTarget::Volume(hook));
            press_key(w, Key::M, Modifiers::COMMAND | Modifiers::SHIFT);
            live(w, 0.4);
            window_area(w, "Mappings")
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-track-menu",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let row = w.state().arrangement.row_rect(track(w, "Kick")).unwrap();
            open_menu(w, row.left_top() + vec2(14.0, row.height() - 8.0), &[]);
            let menu = popups(w);
            around(&[menu, row.with_max_x(460.0)], 14.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-add-instrument",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            select(w, "Bass");
            press_key(w, Key::I, Modifiers::COMMAND | Modifiers::ALT);
            live(w, 0.3);
            type_text(w, "pad");
            press_key(w, Key::ArrowDown, Modifiers::NONE);
            press_key(w, Key::ArrowDown, Modifiers::NONE);
            press_space(w);
            live(w, 1.0);
            super::super::super::add_instrument::window_rect(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-window-candidates",
        Song::Demo,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            w.state_mut().browser.set_search("kicks");
            live(w, 0.6);
            for row in [2, 4, 5] {
                let rows = sample_rows(w);
                click_at(w, rows[row], Modifiers::NONE);
                live(w, 0.2);
                press_key(w, Key::ArrowRight, Modifiers::NONE);
                live(w, 0.2);
            }
            press_key(w, Key::ArrowRight, Modifiers::SHIFT);
            live(w, 0.8);
            top(w.state().browser.rect().unwrap().expand(6.0), 200.0)
        },
    ),
    Picture::new(
        "guide-window-hot-swap",
        Song::Demo,
        (1240.0, 760.0),
        1.5,
        View::Arrangement,
        |w| {
            let id = select(w, "Drum machine");
            let pad = drums::pad_rect(&w.ctx, id, 0).unwrap().center();
            open_menu(w, pad, &["Hot-swap sample"]);
            press_key(w, Key::ArrowDown, Modifiers::NONE);
            press_space(w);
            live(w, 1.0);
            let list = w.state().browser.rect().unwrap();
            let panel = w.state().layout_rects.1;
            Rect::from_min_max(
                list.min - vec2(6.0, 6.0),
                Pos2::new(980.0, panel.bottom().min(list.bottom())),
            )
        },
    ),
];

/// The centers of the rows of audio files in the browser, from the top.
fn sample_rows(harness: &Window) -> Vec<Pos2> {
    let list = harness.state().browser.rect().expect("the browser shows");
    let badges = texts_in(harness, list).into_iter();
    let mut rows: Vec<_> = badges.filter(|(text, _)| text == "WAV").collect();
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows.iter()
        .map(|(_, r)| r.center() + vec2(60.0, 0.0))
        .collect()
}

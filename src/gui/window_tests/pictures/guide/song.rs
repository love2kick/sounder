//! The pictures of the sections "Session view", "Arrangement view" and "Mixer".

use sounder_model::Quantization;

use super::*;

const BAR: f64 = 3840.0;

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-session-slots",
        Song::Neon,
        VIEW,
        2.0,
        View::Session,
        |w| {
            play_scene(w, 2, 3.5);
            // The next step of the grid is some seconds away: the slots wait for it.
            controller_mut(w).set_launch_quantization(Quantization::FourBars);
            let hats = track(w, "Hats");
            controller_mut(w).press_slot(hats, 3);
            let launch = slot_of(w, "Amen", 2).left_center() + vec2(8.0, 0.0);
            click_at(w, launch, Modifiers::NONE);
            live(w, 1.0);
            let (a, b) = (scene_cell(w, "Drum bus", 0), slot_of(w, "FX hits", 5));
            around(&[a, b], 8.0).with_min_y(a.top() - 86.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-slot-menu",
        Song::Neon,
        VIEW,
        1.5,
        View::Session,
        |w| {
            let slot = slot_of(w, "Hats", 1);
            open_menu(w, slot.center(), &["More"]);
            let menu = popups(w);
            around(&[menu, slot], 24.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-select",
        Song::Neon,
        VIEW,
        1.75,
        View::Session,
        |w| {
            let (from, to) = (slot_of(w, "Kick", 1), slot_of(w, "Amen", 3));
            hold_drag(w, from.center(), to.center(), Modifiers::SHIFT);
            let first = slot_of(w, "Kick", 0);
            around(&[first, slot_of(w, "FX hits", 4)], 10.0).with_min_y(first.top() - 86.0)
        },
    )
    .with(wide)
    .with_pointer(),
    Picture::new(
        "guide-session-launch-settings",
        Song::Neon,
        VIEW,
        1.75,
        View::Session,
        |w| {
            let slot = slot_of(w, "Hats", 1).center();
            open_menu(w, slot, &["More", "Launch settings…"]);
            settings_window(w, "Launch settings: hats build")
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-scene-menu",
        Song::Neon,
        VIEW,
        1.5,
        View::Session,
        |w| {
            let cell = scene_cell(w, "Drum bus", 1);
            open_menu(
                w,
                cell.center_top() + vec2(0.0, 8.0),
                &["Length and repeats"],
            );
            let menu = popups(w);
            around(&[menu, cell], 20.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-in-order",
        Song::Demo,
        VIEW,
        1.75,
        View::Session,
        |w| {
            let cell = scene_cell(w, "Drums", 0);
            open_menu(
                w,
                cell.center_top() + vec2(0.0, 8.0),
                &["Length and repeats", "×2"],
            );
            pick(w, "▶ In order");
            live(w, 4.0);
            top(view_area(w), 330.0).with_max_x(720.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-make-song",
        Song::Neon,
        VIEW,
        1.75,
        View::Session,
        |w| {
            pick(w, "Make song");
            let title = text_rect(w, "Make the song from the lines");
            let end = rects_of(w, "Cancel")[0];
            around(&[title, end, text_rect(w, "Replace removes")], 18.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-follow",
        Song::Neon,
        VIEW,
        1.75,
        View::Session,
        |w| {
            let cell = scene_cell(w, "Drum bus", 1);
            let at = cell.center_top() + vec2(0.0, 8.0);
            let path = ["More", "Tempo, time signature and follow action…"];
            open_menu(w, at, &path);
            pick(w, "Follow action");
            settings_window(w, "Scene 2 Build")
        },
    )
    .with(wide),
    Picture::new(
        "guide-session-grid-plays",
        Song::Neon,
        VIEW,
        1.5,
        View::Session,
        |w| {
            play_scene(w, 2, 3.0);
            w.state_mut().view = View::Arrangement;
            live(w, 0.5);
            full(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-range",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let from = row_point(w, track(w, "Kick"), 57.0 * BAR);
            let to = row_point(w, track(w, "Hats"), 70.0 * BAR);
            play(w, ui_driver::drag_events(from, to, Modifiers::SHIFT));
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-start-marker",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            play_from(w, 30, 2.0);
            controller_mut(w).stop();
            live(w, 0.3);
            // The marker is at the stop now. A click on bar 25 moves it.
            w.state_mut().arrangement.set_start_marker(24.0 * BAR);
            live(w, 0.1);
            top(view_area(w), 260.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-stretch",
        Song::Demo,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            let bass = track(w, "Bass");
            let clip = controller(w).project().track(bass).unwrap().clips[0].id;
            let rect = timeline_clip(w, clip);
            let from = Pos2::new(rect.right() - 2.0, rect.center().y);
            let to = from - vec2(rect.width() / 2.0 - 3.0, 0.0);
            hold_drag(w, from, to, Modifiers::ALT);
            view_area(w)
        },
    )
    .with(wide)
    .with_pointer(),
    Picture::new(
        "guide-arrangement-sections",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let sections = controller(w).sections();
            let block = |w: &Window, i: usize| w.state().arrangement.section_rect(&sections[i]);
            let (from, to) = (block(w, 4), block(w, 2));
            let to = Pos2::new(to.left() + 4.0, to.center().y);
            hold_drag(w, from.center(), to, Modifiers::NONE);
            top(view_area(w), 330.0)
        },
    )
    .with(wide)
    .with_pointer(),
    Picture::new(
        "guide-arrangement-locators",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            let block = w
                .state()
                .arrangement
                .section_rect(&controller(w).sections()[3]);
            let ruler = Pos2::new(block.center().x, block.bottom() + 24.0);
            open_menu(w, ruler, &[]);
            let menu = popups(w);
            around(&[menu, block], 14.0).with_min_x(100.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-tempo",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let live_song = controller_mut(w);
            live_song.add_tempo_point(0.0, 160.0, false).unwrap();
            live_song.add_tempo_point(16.0 * BAR, 160.0, true).unwrap();
            live_song.add_tempo_point(24.0 * BAR, 180.0, false).unwrap();
            live(w, 0.4);
            top(view_area(w), 330.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-capture",
        Song::Demo,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            select(w, "Chords");
            controller_mut(w).locate_bar(3);
            controller_mut(w).play();
            for pitch in [57, 60, 64, 67, 64, 60, 57, 55] {
                controller_mut(w).play_note(pitch, 100);
                live(w, 0.35);
                controller_mut(w).release_note(pitch);
                live(w, 0.1);
            }
            press_key(w, Key::C, Modifiers::COMMAND | Modifiers::SHIFT);
            click_exact(w, "↕ Fit");
            live(w, 0.4);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-groove",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            click_clip(w, "Hats", "hats A");
            pick(w, "Groove");
            pick(w, "Add a factory groove");
            let button = item(w, "Groove");
            around(&[popups(w), button], 14.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-clip-panel",
        Song::Demo,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_clip(w, "Bass", "bass_sounder_120.wav");
            play_from(w, 9, 1.5);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-arrangement-record-menu",
        Song::Demo,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            pick(w, "Record ⏷");
            around(&[popups(w), Rect::ZERO], 14.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-mixer-strips",
        Song::Neon,
        VIEW,
        1.75,
        View::Mixer,
        |w| {
            play_from(w, 30, 4.0);
            view_area(w).with_max_x(620.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-mixer-routing",
        Song::Neon,
        (1130.0, 760.0),
        1.5,
        View::Mixer,
        |w| {
            pick(w, "Routing");
            play_from(w, 30, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-mixer-group-drag",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let handle = |w: &Window, name: &str| {
                let header = w.state().arrangement.row_rect(track(w, name)).unwrap();
                let grip = rects_of(w, "⠿").into_iter();
                let mut grip = grip.filter(|r| header.y_range().contains(r.center().y));
                grip.next()
                    .map_or(header.left_top() + vec2(92.0, 8.0), |r| r.center())
            };
            click_exact(w, "↕ Fit");
            live(w, 0.2);
            let from = handle(w, "Bass");
            let to = handle(w, "Hats") + vec2(0.0, 26.0);
            hold_drag(w, from, to, Modifiers::NONE);
            view_area(w)
        },
    )
    .with(wide)
    .with_pointer(),
    Picture::new(
        "guide-arrangement-takes",
        Song::Demo,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let drums = track(w, "Drums");
            for _ in 0..3 {
                controller_mut(w).add_take_for_tests(drums);
            }
            live(w, 0.3);
            view_area(w)
        },
    )
    .with(wide),
];

/// The small window of the launch settings with the title `title`.
fn settings_window(harness: &Window, title: &str) -> Rect {
    let title = text_rect(harness, title);
    let last = text_rect(harness, "Linked");
    let left = Pos2::new(title.center().x - 175.0, title.top() - 10.0);
    Rect::from_min_max(
        left,
        Pos2::new(title.center().x + 175.0, last.bottom() + 10.0),
    )
}

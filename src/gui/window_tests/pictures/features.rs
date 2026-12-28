//! The pictures of `README.md` and `docs/features.md`.

use sounder_model::{AutomationOwner, AutomationTarget};
use sounder_modkit::Source;

use super::*;
use crate::controller::PatchOwner;
use crate::controller::mods::ModOwner;

/// The size of the main window in the README.
const MAIN: (f32, f32) = (1440.0, 860.0);

/// The size of the pictures of one view or of one device panel.
const VIEW: (f32, f32) = (1200.0, 680.0);

/// The browser, the info view and the detail area are closed: the view has the
/// full window.
pub(super) fn wide(settings: &mut Settings) {
    use crate::settings::{DetailState, TabKind};
    settings.show_browser = false;
    settings.show_info = false;
    let hidden = DetailState {
        hidden: true,
        height: 300.0,
    };
    for kind in [
        TabKind::Session,
        TabKind::Arrangement,
        TabKind::Mixer,
        TabKind::Clip,
        TabKind::Devices,
        TabKind::Patch,
    ] {
        settings.set_detail_state(kind, hidden);
    }
}

/// One view in the three themes, side by side.
pub(super) fn themes() -> Pixels {
    let settings: [fn(&mut Settings); 3] = [
        wide,
        |s| {
            wide(s);
            s.theme = Theme::Light;
        },
        |s| {
            wide(s);
            s.theme = Theme::HighContrast;
        },
    ];
    let parts = settings.map(|settings| {
        let picture = Picture::new(
            "features-themes",
            Song::Demo,
            (720.0, 480.0),
            1.25,
            View::Session,
            |w| {
                controller_mut(w).launch_scene(2).unwrap();
                live(w, 3.0);
                full(w)
            },
        );
        picture.with(settings).take()
    });
    Pixels::side_by_side(&parts, 10)
}

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "readme-main",
        Song::Neon,
        MAIN,
        1.5,
        View::Arrangement,
        |w| {
            select(w, "Hook");
            click_exact(w, "↕ Fit");
            play_from(w, 32, 4.0);
            full(w)
        },
    ),
    Picture::new(
        "features-session",
        Song::Neon,
        VIEW,
        1.5,
        View::Session,
        |w| {
            controller_mut(w).launch_scene(2).unwrap();
            live(w, 4.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-arrangement",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            play_from(w, 32, 3.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-piano-roll",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_clip(w, "Hook", "hook A");
            w.state_mut().editor.set_time_view((60.0, 0.0));
            play_from(w, 25, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-step-view",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_clip(w, "Hats", "hats A");
            click_exact(w, "Used rows");
            click_exact(w, "7 hat_closed_metal");
            play_from(w, 25, 2.0);
            content(w, view_area(w))
        },
    )
    .with(wide),
    Picture::new(
        "features-drum-machine",
        Song::Neon,
        (1130.0, 780.0),
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Snare");
            play_from(w, 25, 3.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-synth-v2",
        Song::Neon,
        (1160.0, 570.0),
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Saw layer");
            play_from(w, 25, 3.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-supernova",
        Song::Neon,
        (1120.0, 570.0),
        1.5,
        View::Arrangement,
        |w| {
            let id = open_devices(w, "Hook");
            load_preset(w, Owner::Instrument(id), "Kit Trance Pluck");
            source_rail::arm(&w.ctx, ModOwner::Track(id), Source::parse("LFO 1").unwrap());
            play_from(w, 25, 3.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-patch",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let id = track(w, "Cloud");
            let owner = PatchOwner::Track(id);
            patch_editor::set_view(&w.ctx, owner, patch_editor::View::Graph);
            let tab = ViewTab::Patch(crate::settings::PatchTab::Track(id));
            w.state_mut().tabs.set_active(tab, false);
            play_from(w, 57, 3.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new("features-eq", Song::Neon, VIEW, 1.5, View::Mixer, |w| {
        let id = add_effect(w, ChannelTarget::Master, DeviceKind::Eq, "Vocal presence");
        large(w, id)
    })
    .with(wide),
    Picture::new(
        "features-distortion",
        Song::Neon,
        VIEW,
        1.5,
        View::Mixer,
        |w| {
            let bass = ChannelTarget::Track(track(w, "Bass"));
            let id = add_effect(w, bass, DeviceKind::Distortion, "Bass growl");
            large(w, id)
        },
    )
    .with(wide),
    Picture::new("features-reverb", Song::Neon, VIEW, 1.5, View::Mixer, |w| {
        let hook = ChannelTarget::Track(track(w, "Hook"));
        let id = add_effect(w, hook, DeviceKind::Reverb, "Pad cathedral");
        large(w, id)
    })
    .with(wide),
    Picture::new("features-delay", Song::Neon, VIEW, 1.5, View::Mixer, |w| {
        let hook = ChannelTarget::Track(track(w, "Hook"));
        let id = add_effect(w, hook, DeviceKind::Delay, "Wide ping-pong");
        large(w, id)
    })
    .with(wide),
    Picture::new(
        "features-racks",
        Song::Demo,
        (1240.0, 520.0),
        1.5,
        View::Arrangement,
        |w| {
            let drums = ChannelTarget::Track(track(w, "Drums"));
            add_effect(w, drums, DeviceKind::AudioRack, "Parallel compression");
            open_devices(w, "Drums");
            click_exact(w, "Squash");
            play_from(w, 9, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-mixer",
        Song::Neon,
        (1700.0, 860.0),
        1.3,
        View::Mixer,
        |w| {
            play_from(w, 30, 4.0);
            view_area(w)
        },
    )
    .with(|s| {
        wide(s);
        s.mixer_fit_all = true;
    }),
    Picture::new(
        "features-automation",
        Song::Neon,
        (1130.0, 600.0),
        1.5,
        View::Arrangement,
        |w| {
            let owner = AutomationOwner::Track(track(w, "Amen"));
            w.state_mut()
                .arrangement
                .reveal_lane(owner, AutomationTarget::Volume);
            play_from(w, 33, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-warp",
        Song::Demo,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_clip(w, "Drums", "drums_main_120.wav");
            play_from(w, 9, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "features-export",
        Song::Neon,
        VIEW,
        2.0,
        View::Arrangement,
        |w| {
            w.state_mut().file.export.open = true;
            w.state_mut().file.export.to_target = true;
            live(w, 0.5);
            window_area(w, "Export")
        },
    )
    .with(wide),
    Picture::new(
        "features-browser",
        Song::Neon,
        VIEW,
        2.0,
        View::Arrangement,
        |w| {
            w.state_mut().browser.set_search("pad");
            w.state_mut().browser.select_first();
            live(w, 1.0);
            // The panel is at the left of the view, from its tabs to the status bar.
            let (left, top) = (view_area(w).left(), w.get_by_label("Browser").rect().top());
            Rect::from_min_max(Pos2::new(0.0, top - 4.0), Pos2::new(left - 8.0, 590.0))
        },
    ),
    Picture::new(
        "features-palette",
        Song::Neon,
        VIEW,
        2.0,
        View::Arrangement,
        |w| {
            press_key(w, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
            type_text(w, "add track");
            live(w, 0.5);
            window_area(w, "Commands")
        },
    )
    .with(wide),
    Picture::new(
        "features-notes",
        Song::Neon,
        VIEW,
        2.0,
        View::Arrangement,
        |w| {
            let place = |bar: f64, track| NotePlace {
                position: Some((bar - 1.0) * 3840.0),
                track,
            };
            let [hook, bass, snare] = ["Hook", "Bass", "Snare"].map(|name| track(w, name));
            let live_song = controller_mut(w);
            for (text, place) in [
                (
                    "The hook needs an octave jump in the last bar",
                    place(56.0, Some(hook)),
                ),
                (
                    "Try a shorter release for the bass",
                    place(25.0, Some(bass)),
                ),
                ("Listen to the drop on small speakers", place(81.0, None)),
                ("The snare roll is too loud", place(17.0, Some(snare))),
                ("Another name for the song?", NotePlace::default()),
            ] {
                live_song.add_note(text, place).unwrap();
            }
            w.state_mut().notes.open = true;
            live(w, 0.5);
            window_area(w, "Notes")
        },
    )
    .with(wide),
    Picture::new(
        "features-monitor",
        Song::Demo,
        VIEW,
        2.0,
        View::Arrangement,
        |w| {
            let demo = crate::demo::find_dir().unwrap();
            let live_song = controller_mut(w);
            live_song.choose_reference(demo.join("audio/beat_funky_120.wav"));
            w.state_mut().monitor.open = true;
            play_from(w, 9, 3.0);
            window_area(w, "Reference")
        },
    )
    .with(wide),
];

/// Open the large view of a device while the song plays, and give its window.
fn large(harness: &mut Window, id: DeviceId) -> Rect {
    panel_window::open_device(&harness.ctx, id);
    play_from(harness, 25, 4.0);
    let area = harness
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique(("large device view", id.0))));
    area.expect("the large view is open")
}

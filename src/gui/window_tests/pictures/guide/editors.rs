//! The pictures of the sections "Clip editor" and "MIDI, instruments and recording".

use sounder_core::midi::Scale;
use sounder_model::ProjectScale;

use super::*;
use crate::gui::window_tests::midi_ports::plug_in_keyboard;

/// The size of a picture of the panel of one synth.
const SYNTH: (f32, f32) = (1160.0, 570.0);

/// Open the notes of the hook of "Neon Sakura Overdrive" with the bars of the first pass.
fn open_hook(harness: &mut Window) {
    open_clip(harness, "Hook", "hook A");
    harness.state_mut().editor.set_time_view((60.0, 0.0));
    live(harness, 0.3);
}

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-clip-transform",
        Song::Neon,
        (1130.0, 720.0),
        1.5,
        View::Arrangement,
        |w| {
            open_hook(w);
            pick(w, "Transform");
            menu_of(w, "Transform")
        },
    )
    .with(wide),
    Picture::new(
        "guide-clip-generate",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_hook(w);
            pick(w, "Generate…");
            pick(w, "Melody");
            window_area(w, "Generate notes")
        },
    )
    .with(wide),
    Picture::new(
        "guide-clip-step-input",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_hook(w);
            pick(w, "Step");
            top(view_area(w), 330.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-clip-operations",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_hook(w);
            pick(w, "…");
            menu_of(w, "…")
        },
    )
    .with(wide),
    Picture::new(
        "guide-clip-scale",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_hook(w);
            pick(w, "Scale: A Major");
            menu_of(w, "Scale: A Major")
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-routes",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            open_devices(w, "Bass");
            pick(w, "In:");
            let menu = popups(w);
            around(&[menu, menu.translate(vec2(-420.0, -50.0))], 14.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-keys",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            controller_mut(w).set_project_scale(Some(ProjectScale {
                root: 9,
                scale: Scale::Minor,
            }));
            open_devices(w, "Bass");
            let keys = labels_with(w, "Keys: ").remove(0);
            let at = rects_of(w, &keys)[0].center();
            open_menu(w, at, &["Keys in scale"]);
            let chip = labels_with(w, "Keys: ").remove(0);
            around(&[rects_of(w, &chip)[0], at_left(full(w))], 5.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-inputs",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            let midi = plug_in_keyboard(w);
            w.state_mut().settings.open = true;
            w.state_mut().settings.tab = settings::Tab::Midi;
            // The light goes out by real time: a knob moves until the picture is there.
            std::thread::spawn(move || {
                for value in 0..400_u16 {
                    midi.send("24:0", &[0xB0, 1, (value % 128) as u8]);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            });
            live(w, 0.5);
            top(window_area(w, "Settings"), 188.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-surfaces",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            plug_in_keyboard(w);
            w.state_mut().settings.open = true;
            w.state_mut().settings.tab = settings::Tab::Midi;
            live(w, 0.3);
            pick(w, "+ Add a controller");
            top(window_area(w, "Settings"), 310.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-record-slot",
        Song::Neon,
        VIEW,
        1.75,
        View::Session,
        |w| {
            let empty = slot_of(w, "Kick", 3);
            click_at(w, empty.left_center() + vec2(46.0, 0.0), Modifiers::NONE);
            press_key(w, Key::R, Modifiers::COMMAND);
            live(w, 3.0);
            controller_mut(w).play_note(36, 100);
            live(w, 0.5);
            controller_mut(w).release_note(36);
            live(w, 1.2);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-presets",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Saw layer");
            pick(w, "Presets ⏷");
            live(w, 0.4);
            around(&[popups(w), rects_of(w, "Presets ⏷")[0]], 12.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-card",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Hook");
            pick(w, "Filter");
            let lfo = item(w, "LFO 1").center();
            let knob = item(w, "Cutoff").center();
            drag(w, lfo, knob);
            live(w, 0.3);
            let card = popups(w);
            around(&[card, card.translate(vec2(-150.0, 90.0))], 20.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-waves",
        Song::Demo,
        (1160.0, 760.0),
        1.5,
        View::Arrangement,
        |w| {
            let id = new_instrument(w, InstrumentKind::Synth2);
            synth_panel::set_page(&w.ctx, id, 9);
            live(w, 0.4);
            pick(w, "Edit…");
            pick(w, "New table");
            live(w, 0.6);
            let title = text_rect(w, "Wavetable editor");
            let end = text_rect(w, "Stretch");
            let left = Pos2::new(title.center().x - 402.0, title.top() - 10.0);
            Rect::from_min_max(
                left,
                Pos2::new(title.center().x + 402.0, end.bottom() + 12.0),
            )
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-route",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            let id = open_devices(w, "Bass");
            synth_panel::set_page(&w.ctx, id, synth_panel::ROUTE_PAGE);
            play_from(w, 25, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-classic",
        Song::Demo,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            let id = new_instrument(w, InstrumentKind::Synth);
            play_notes(w, id);
            content(w, view_area(w))
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-external",
        Song::Demo,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            new_instrument(w, InstrumentKind::External);
            top(view_area(w), 290.0).with_max_x(760.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-sampler",
        Song::Demo,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            let id = new_instrument(w, InstrumentKind::Sampler);
            let file = crate::demo::find_dir()
                .unwrap()
                .join("audio/vocal_word_up.wav");
            controller_mut(w).load_sample(id, 0, file).unwrap();
            live(w, 0.6);
            top(view_area(w), 392.0).with_max_x(760.0)
        },
    )
    .with(wide),
];

/// The open menu with its button and the bars around them.
fn menu_of(harness: &Window, button: &str) -> Rect {
    let button = rects_of(harness, button)[0];
    let row = Rect::from_x_y_ranges(
        button.center().x - 380.0..=button.center().x,
        button.y_range(),
    );
    around(&[popups(harness), button, row], 14.0)
}

/// The lower left corner of `area`.
fn at_left(area: Rect) -> Rect {
    Rect::from_min_max(area.left_bottom(), area.left_bottom())
}

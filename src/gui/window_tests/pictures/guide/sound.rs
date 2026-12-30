//! The pictures of the sections from "Effects and plugins" to the end of the guide.

use sounder_model::AutomationTarget;

use super::*;

const SYNTH: (f32, f32) = (1160.0, 570.0);

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-effects-chain",
        Song::Neon,
        (1300.0, 700.0),
        1.25,
        View::Arrangement,
        |w| {
            show_master(w);
            play_from(w, 25, 2.0);
            content(w, view_area(w))
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-modulator",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Amen");
            // The button of the device in the overview goes to its box.
            go_to_box(w, "● Filter");
            let knob = text_rect(w, "Cutoff").center_bottom() + vec2(0.0, 22.0);
            open_menu(w, knob, &["New LFO on this knob"]);
            play_from(w, 57, 1.0);
            let card = popups(w);
            let end = text_rect(w, "Resonance").bottom() + 60.0;
            view_area(w).with_min_x(card.left() - 20.0).with_max_y(end)
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-loudness",
        Song::Neon,
        VIEW,
        1.5,
        View::Mixer,
        |w| {
            add_effect(
                w,
                ChannelTarget::Master,
                DeviceKind::Loudness,
                "Streaming -14",
            );
            show_master(w);
            play_from(w, 30, 6.0);
            go_to_box(w, "● Loudness meter");
            tool_box(w, "Loudness meter")
        },
    )
    .with(wide),
    Picture::new("guide-utility", Song::Neon, SYNTH, 1.5, View::Mixer, |w| {
        level_panel(w, ChannelTarget::Master, DeviceKind::Utility, "Mono bass");
        tool_box(w, "Utility")
    })
    .with(wide),
    Picture::new(
        "guide-spectrum",
        Song::Neon,
        (1200.0, 760.0),
        1.25,
        View::Mixer,
        |w| {
            use sounder_dsp::effects::tools::{CHANNELS, HOLD, TILT, VIEW};

            level_panel(w, ChannelTarget::Master, DeviceKind::Spectrum, "Init");
            let changes = [(VIEW, 2.0), (CHANNELS, 2.0), (HOLD, 1.0), (TILT, 3.0)];
            let device = edit_first(w, ChannelTarget::Master, &changes);
            panel_window::open_device(&w.ctx, device);
            play_from(w, 57, 10.0);
            let window = egui::Id::unique(("large device view", device.0));
            w.ctx.memory(|memory| memory.area_rect(window)).unwrap()
        },
    )
    .with(wide),
    Picture::new("guide-tuner", Song::Neon, SYNTH, 1.5, View::Mixer, |w| {
        let channel = ChannelTarget::Track(track(w, "Drum bus"));
        level_panel(w, channel, DeviceKind::Tuner, "Init");
        controller_mut(w).stop();
        live(w, 0.5);
        // A string that goes slowly to its pitch.
        let mut phase = 0.0_f32;
        for step in 0..300 {
            let cents = -12.0 - 25.0 * (-(step as f32) / 60.0).exp();
            let hz = 110.0 * (cents / 1_200.0).exp2();
            let block: Vec<[f32; 2]> = (0..1_440)
                .map(|_| {
                    phase = (phase + hz / 48_000.0).fract();
                    [0.4 * (std::f32::consts::TAU * phase).sin(); 2]
                })
                .collect();
            controller_mut(w).report_scope(&block);
        }
        w.step();
        tool_box(w, "Tuner")
    })
    .with(wide),
    Picture::new(
        "guide-effects-convolution",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let reverb = controller(w).project().returns()[0].id;
            let channel = ChannelTarget::Return(reverb);
            let choice = DeviceChoice::Builtin(DeviceKind::Convolution);
            let live_song = controller_mut(w);
            live_song.insert_device(channel, Some(0), &choice).unwrap();
            show_channel(w, channel);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-compressor",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let choice = DeviceChoice::Builtin(DeviceKind::Compressor);
            let master = ChannelTarget::Master;
            let id = controller_mut(w).insert_device(master, Some(0), &choice);
            load_preset(w, Owner::Device(id.unwrap()), "Bass-safe bus");
            show_master(w);
            play_from(w, 57, 6.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-multiband",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let choice = DeviceChoice::Builtin(DeviceKind::Multiband);
            let master = ChannelTarget::Master;
            let id = controller_mut(w).insert_device(master, Some(0), &choice);
            load_preset(w, Owner::Device(id.unwrap()), "Dense and loud");
            show_master(w);
            play_from(w, 57, 6.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-gate",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Gate, "Snare without kick")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-limiter",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| level_panel(w, ChannelTarget::Master, DeviceKind::Limiter, "Loud"),
    )
    .with(wide),
    Picture::new(
        "guide-effects-clipper",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| level_panel(w, ChannelTarget::Master, DeviceKind::Clipper, "Drum bus"),
    )
    .with(wide),
    Picture::new(
        "guide-effects-filter",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Filter, "Vowel O")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-autofilter",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::AutoFilter, "Wobble")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-chorus",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Chorus, "String machine")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-phaser",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Phaser, "Slow phase")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-autopan",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::AutoPan, "Trance gate")
        },
    )
    .with(wide),
    Picture::new(
        "guide-midi-arpeggiator",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::Arpeggiator, "Bass groove 16ths"),
    )
    .with(wide),
    Picture::new(
        "guide-midi-chord",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::Chord, "Minor 9 strum"),
    )
    .with(wide),
    Picture::new(
        "guide-midi-scale",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::Scale, "C minor pentatonic"),
    )
    .with(wide),
    Picture::new(
        "guide-midi-length",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::NoteLength, "Eighth"),
    )
    .with(wide),
    Picture::new(
        "guide-midi-velocity",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::Velocity, "Soft start"),
    )
    .with(wide),
    Picture::new(
        "guide-midi-random",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| midi_panel(w, DeviceKind::Random, "Fifths and ninths up"),
    )
    .with(wide),
    Picture::new(
        "guide-modulator-lfo",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Lfo, "Drawn rhythm")
        },
    )
    .with(wide),
    Picture::new(
        "guide-modulator-follower",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::EnvelopeFollower, "Loud hits")
        },
    )
    .with(wide),
    Picture::new(
        "guide-modulator-steps",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::StepModulator, "Two bar build")
        },
    )
    .with(wide),
    Picture::new(
        "guide-modulator-random",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::RandomModulator, "Rare jumps")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-graindelay",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::GrainDelay, "Scattered pitches")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-filterdelay",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::FilterDelay, "Dark to bright")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-beatrepeat",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::BeatRepeat, "Dark fall")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-timeshaper",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            let area = level_panel(w, channel, DeviceKind::TimeShaper, "Rewind");
            let device = controller(w).project().devices(channel).unwrap()[0].id;
            let volume = sounder_dsp::effects::time_shaper::VOLUME_ON;
            controller_mut(w)
                .set_device_param(device, volume, 1.0)
                .unwrap();
            live(w, 0.4);
            area
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-vocoder",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        vocoder,
    )
    .with(wide),
    Picture::new(
        "guide-effects-saturator",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Saturator, "Drawn edge")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-redux",
        Song::Neon,
        SYNTH,
        1.5,
        View::Mixer,
        |w| {
            let channel = ChannelTarget::Track(track(w, "Drum bus"));
            level_panel(w, channel, DeviceKind::Redux, "Smooth 8-bit")
        },
    )
    .with(wide),
    Picture::new(
        "guide-effects-play",
        Song::Neon,
        SYNTH,
        1.75,
        View::Arrangement,
        |w| {
            let id = open_devices(w, "Bass");
            play_notes(w, id);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-plugins-folders",
        Song::Demo,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            w.state_mut().settings.open = true;
            w.state_mut().settings.tab = settings::Tab::Plugins;
            live(w, 0.6);
            top(window_area(w, "Settings"), 270.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-mono",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Mono arp");
            play_from(w, 25, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-fm6",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "FM bells");
            play_from(w, 57, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-workstation",
        Song::Neon,
        SYNTH,
        1.5,
        View::Arrangement,
        |w| {
            open_devices(w, "Piano");
            play_from(w, 57, 2.0);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-automation-add",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            select(w, "Hook");
            press_key(w, Key::A, Modifiers::COMMAND | Modifiers::ALT);
            live(w, 0.3);
            type_text(w, "cut");
            live(w, 0.3);
            automation_chooser::chooser(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-automation-shape",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            let id = track(w, "Hats");
            let owner = sounder_model::AutomationOwner::Track(id);
            controller_mut(w)
                .add_automation_lane(owner, AutomationTarget::Volume)
                .unwrap();
            w.state_mut()
                .arrangement
                .reveal_lane(owner, AutomationTarget::Volume);
            live(w, 0.4);
            let id = track(w, "Hats");
            for (bar, level) in [(57.0, -7.0), (65.0, -16.0), (73.0, -2.0), (89.0, -7.0)] {
                let target = AutomationTarget::Volume;
                controller_mut(w)
                    .add_automation_point(owner, target, (bar - 1.0) * 3840.0, level)
                    .unwrap();
            }
            live(w, 0.2);
            let (from, to) = (lane_place(w, id, 57.0), lane_place(w, id, 73.0));
            play(w, ui_driver::drag_events(from, to, Modifiers::SHIFT));
            open_menu(w, from.lerp(to, 0.4), &["Shape"]);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-automation-envelope",
        Song::Demo,
        VIEW,
        1.5,
        View::Session,
        |w| {
            let clip = ClipRef::Slot(select(w, "Chords"), 2);
            w.state_mut().editor.open(clip);
            w.state_mut().tabs.set_active(tabs::clip_tab(clip), false);
            live(w, 0.3);
            pick(w, "Envelope");
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-project-file-menu",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            click_exact(w, "File");
            live(w, 0.3);
            around(&[popups(w), rects_of(w, "View")[0]], 12.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-packed-project",
        Song::Neon,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            click_exact(w, "File");
            live(w, 0.3);
            click_label(w, "Pack into one file…");
            live(w, 1.0);
            window_area(w, "Packed project")
        },
    )
    .with(wide),
    Picture::new(
        "guide-settings-appearance",
        Song::Demo,
        VIEW,
        1.5,
        View::Session,
        |w| {
            w.state_mut().settings.open = true;
            w.state_mut().settings.tab = settings::Tab::Appearance;
            live(w, 0.5);
            window_area(w, "Settings")
        },
    )
    .with(wide),
    Picture::new(
        "guide-settings-cpu",
        Song::Neon,
        VIEW,
        1.75,
        View::Arrangement,
        |w| {
            load_engine(w, 1.26);
            let now = Instant::now();
            for (name, load) in [("Hook", 0.42), ("Saw layer", 0.31), ("Piano", 0.18)] {
                let id = track(w, name);
                for ms in [0, 500, 1_000, 1_500, 2_000] {
                    let time = now + Duration::from_millis(ms);
                    controller_mut(w).cpu_load_mut().add_track(id, load, time);
                }
            }
            frames(w, 2);
            click_label(w, "Overloaded 126 %");
            frames(w, 3);
            let title =
                Rect::from_center_size(popups(w).center_top() - vec2(0.0, 20.0), vec2(60.0, 20.0));
            let last = text_rect(w, "■ Stop all sound").bottom() + 12.0;
            around(&[popups(w), title], 14.0).with_max_y(last)
        },
    )
    .with(wide),
    Picture::new(
        "guide-shortcuts-sheet",
        Song::Neon,
        (1366.0, 768.0),
        1.25,
        View::Arrangement,
        |w| {
            open_sheet(w);
            live(w, 0.3);
            window_area(w, "Keyboard shortcuts")
        },
    )
    .with(wide),
    Picture::new(
        "guide-help",
        Song::Neon,
        (1300.0, 760.0),
        1.25,
        View::Arrangement,
        |w| {
            offer_new_version(w, false);
            press_key(w, Key::F1, Modifiers::NONE);
            live(w, 0.3);
            window_area(w, "Help")
        },
    )
    .with(wide),
    Picture::new(
        "guide-trouble-missing",
        Song::Empty,
        VIEW,
        1.5,
        View::Arrangement,
        |w| {
            open_with_missing_file(w);
            let clip = text_rect(w, "file is missing");
            around(&[window_area(w, "Missing files"), clip], 40.0)
        },
    )
    .with(wide),
    Picture::new(
        "guide-agent-ask",
        Song::Neon,
        (1500.0, 840.0),
        1.5,
        View::Arrangement,
        |w| {
            press_key(w, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
            live(w, 0.3);
            let field = text_rect(w, "For example: master");
            click_at(w, field.center(), Modifiers::NONE);
            type_text(w, "Make the bass 2 dB quieter in the breakdown");
            live(w, 0.3);
            let title = text_rect(w, "Ask the agent");
            let right = full(w).right();
            Rect::from_x_y_ranges(
                title.left() - 14.0..=right,
                title.top() - 14.0..=title.top() + 162.0,
            )
        },
    )
    .with(wide),
];

/// Show a new device with a preset at the end of `channel`, and play.
fn level_panel(
    harness: &mut Window,
    channel: ChannelTarget,
    kind: DeviceKind,
    preset: &str,
) -> Rect {
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(harness).insert_device(channel, Some(0), &choice);
    load_preset(harness, Owner::Device(id.unwrap()), preset);
    show_channel(harness, channel);
    play_from(harness, 57, 6.0);
    view_area(harness)
}

/// Change values of the first device of a channel. Give its ID.
fn edit_first(
    harness: &mut Window,
    channel: ChannelTarget,
    changes: &[(usize, f32)],
) -> sounder_model::DeviceId {
    let id = controller(harness).project().devices(channel).unwrap()[0].id;
    (controller_mut(harness).edit_device(id, "Edit", changes)).unwrap();
    id
}

/// The area of the box of a tool with the title `name`.
fn tool_box(harness: &Window, name: &str) -> Rect {
    let title = text_rect(harness, name).left_top();
    let area = view_area(harness);
    let start = title - vec2(62.0, 16.0);
    Rect::from_min_max(
        start,
        Pos2::new((start.x + 582.0).min(area.right()), area.bottom()),
    )
}

/// Show a vocoder on the drums with a synth as its carrier and with drawn gains.
fn vocoder(harness: &mut Window) -> Rect {
    use sounder_dsp::effects::vocoder::{
        BANDS, CARRIER, CONSONANTS, FIRST_GAIN, FORMANT, GAIN_POINTS,
    };

    let channel = ChannelTarget::Track(track(harness, "Drum bus"));
    level_panel(harness, channel, DeviceKind::Vocoder, "Clear words");
    let device = controller(harness).project().devices(channel).unwrap()[0].id;
    let source = sounder_model::Sidechain {
        track: track(harness, "Hook"),
        tap: sounder_model::Tap::PostFx,
    };
    let mut changes = vec![
        (CARRIER, 0.0),
        (BANDS, 2.0),
        (FORMANT, 5.0),
        (CONSONANTS, 0.6),
    ];
    changes.extend((0..GAIN_POINTS).map(|n| {
        let place = n as f32 / GAIN_POINTS as f32;
        (
            FIRST_GAIN + n,
            6.0 * (place * 9.0).sin() - 8.0 * (1.0 - place),
        )
    }));
    let c = controller_mut(harness);
    c.set_sidechain(device, Some(source)).unwrap();
    c.edit_device(device, "Edit", &changes).unwrap();
    play_from(harness, 83, 6.0);
    view_area(harness)
}

/// Show a new MIDI effect with a preset on a track with chords or with a melody, and play.
/// The picture ends at the box of the effect.
fn midi_panel(harness: &mut Window, kind: DeviceKind, preset: &str) -> Rect {
    let (name, bar) = match kind {
        DeviceKind::Arpeggiator => ("Pad", 41),
        _ => ("Hook", 25),
    };
    let channel = ChannelTarget::Track(track(harness, name));
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(harness).insert_device(channel, Some(0), &choice);
    load_preset(harness, Owner::Device(id.unwrap()), preset);
    show_channel(harness, channel);
    play_from(harness, bar, 5.0);
    let area = view_area(harness);
    let large = text_rect(harness, "Large");
    // The header has the preset, five buttons and the CPU load.
    let header = text_rect(harness, "Save…").right() + 134.0;
    area.with_max_x(header.max(large.right() + 14.0))
        .with_max_y(large.top() + 262.0)
}

/// Show the device chain of `channel` as a tab.
fn show_channel(harness: &mut Window, channel: ChannelTarget) {
    let app = harness.state_mut();
    app.devices.show_channel(channel);
    app.tabs.set_active(ViewTab::Devices(channel), false);
    live(harness, 0.4);
}

fn show_master(harness: &mut Window) {
    show_channel(harness, ChannelTarget::Master);
}

/// Open a copy of the demo with a sample on a disk that is not there.
fn open_with_missing_file(harness: &mut Window) {
    let demo = crate::demo::find_dir().unwrap();
    let text = std::fs::read_to_string(demo.join(crate::demo::PROJECT_FILE)).unwrap();
    let text = text
        .replace(
            "audio/drums_main_120.wav",
            "/media/samples/drums_main_120.wav",
        )
        .replace("\"audio/", &format!("\"{}/audio/", demo.display()));
    let folder = sounder_test_dir::TestDir::new("missing_picture");
    let file = folder.join("Song.sounder");
    std::fs::write(&file, text).unwrap();
    controller_mut(harness)
        .open_template(&file, "Song")
        .unwrap();
    live(harness, 1.5);
}

/// The place of the bar `bar` in the automation lane under the track `id`.
fn lane_place(harness: &Window, id: TrackId, bar: f64) -> Pos2 {
    let row = harness
        .state()
        .arrangement
        .row_rect(id)
        .expect("the track shows");
    let x = row_point(harness, id, (bar - 1.0) * 3840.0).x;
    Pos2::new(x, row.bottom() + 20.0)
}

/// Click a device in the overview over the chain: the chain scrolls to its box.
fn go_to_box(harness: &mut Window, name: &str) {
    let chip = text_rect(harness, name).center();
    click_at(harness, chip, Modifiers::NONE);
    live(harness, 0.5);
}

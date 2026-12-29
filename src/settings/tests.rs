use sounder_model::{LearnTarget, MidiSource, ProgramButton};

use super::*;

fn temp_file(name: &str) -> PathBuf {
    let dir = sounder_test_dir::process_dir().join("settings");
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn missing_file_gives_defaults() {
    let path = temp_file("missing.ron");
    let _ = fs::remove_file(&path);
    assert_eq!(Settings::load(&path), Ok(Settings::default()));
}

#[test]
fn save_and_load_round_trip() {
    let path = temp_file("round-trip.ron");
    let settings = Settings {
        output_device: Some("alsa:default".into()),
        block_size: Some(256),
        sample_rate: Some(44_100),
        input_device: Some("alsa:hw:1".into()),
        midi_inputs: vec!["in-1".into(), "in-2".into()],
        midi_choices: MidiChoices {
            connect_new: false,
            opened: vec!["Keys".into()],
            closed: vec!["Pads".into()],
            adopted: true,
        },
        midi_outputs: vec!["out-1".into()],
        clock_outputs: vec!["Synth".into()],
        clock_follow: Some("Drum machine".into()),
        program_midi: vec![MidiMapping {
            source: MidiSource::Machine(2),
            target: LearnTarget::Program(ProgramButton::Play),
        }],
        program_keys: vec![KeyMapping {
            key: "F9".into(),
            target: LearnTarget::Program(ProgramButton::Record),
        }],
        theme: Theme::Light,
        line_light: LineLight {
            mode: LightMode::Strobe,
            last_mode: LightMode::Strobe,
            strength: 0.8,
            speed: LightSpeed::HalfBeat,
            two_bars: true,
            color: LightColor::EachBar,
            follow_loudness: true,
            strobe_allowed: true,
        },
        space_starts_at: SpaceStart::Marker,
        threads: 3,
        stream_threshold: 30.0,
        warp_new_loops: false,
        cue_output: true,
        cue_volume: -6.0,
        cache_dir: Some("/tmp/cache".into()),
        show_browser: false,
        browser_window: true,
        session_mixer_row: true,
        keys_in_scale: true,
        eq_start_points: 3,
        mixer_routing: true,
        mixer_strip_width: 151.5,
        mixer_fit_all: true,
        show_info: false,
        show_frame_times: true,
        detail_tab: DetailTab::Clip,
        side_by_side: true,
        open_recorded_clip: false,
        play_frame_rate: 60,
        play_steps: false,
        updates: UpdateChoices {
            allowed: Some(false),
            last_day: 20_815,
            skipped: "0.6.3".into(),
        },
        user_folders: vec!["/music/samples".into()],
        favorites: vec!["effect:eq".into()],
        recent: vec!["instrument:synth".into()],
        browser_sort: SortOrder::LastUsed,
        browser_uses: Some(Uses::from_recent(&["effect:eq".into()])),
        view_tabs: vec![
            ViewTab::Mixer,
            ViewTab::Session,
            ViewTab::SlotClip(sounder_model::TrackId(2), 1),
            ViewTab::Arrangement,
            ViewTab::Devices(sounder_model::ChannelTarget::Master),
        ],
        view_tabs_project: Some("/music/song.sounder".into()),
        ..Settings::default()
    };
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path), Ok(settings));
    assert!(!path.with_extension("ron.tmp").exists());
}

/// The pause is the default also for a file with the old start marker.
#[test]
fn an_old_file_gets_the_pause_and_a_new_choice_stays() {
    let path = temp_file("space.ron");
    for old in ["Marker", "PlayPosition"] {
        fs::write(&path, format!("(space_start: {old}, threads: 2)")).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.space_starts_at, SpaceStart::PlayPosition);
        assert_eq!(settings.threads, 2);
    }
    fs::write(&path, "(space_starts_at: Marker)").unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!(settings.space_starts_at, SpaceStart::Marker);
}

#[test]
fn missing_values_get_defaults_and_bad_values_are_fixed() {
    let path = temp_file("partial.ron");
    fs::write(
        &path,
        "(theme: Light, threads: 999, stream_threshold: -5.0)",
    )
    .unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!(settings.theme, Theme::Light);
    assert_eq!(settings.threads, MAX_THREADS);
    assert_eq!(settings.stream_threshold, DEFAULT_STREAM_THRESHOLD);
    assert_eq!(settings.output_device, None);
    assert_eq!(settings.eq_start_points, 5);
}

/// Phase 240: an old file has no answer about new versions, so the question shows one time.
#[test]
fn an_old_file_has_no_answer_about_new_versions() {
    let path = temp_file("no-updates.ron");
    fs::write(&path, "(theme: Light, whats_new_seen: \"Sounder 0.6.0\")").unwrap();
    assert_eq!(Settings::load(&path).unwrap().updates.allowed, None);
}

/// Phase 143: `mixer_narrow` of an old file has no use now. The file loads.
#[test]
fn an_old_file_with_narrow_mixer_strips_loads() {
    let path = temp_file("old-mixer.ron");
    fs::write(&path, "(theme: Light, mixer_narrow: true, threads: 2)").unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!((settings.theme, settings.threads), (Theme::Light, 2));
    assert!(!settings.mixer_routing, "the routing starts closed");
    assert!(!settings.session_mixer_row);
    assert!(!settings.keys_in_scale, "the keys start as a piano");
    assert_eq!(settings.mixer_strip_width, DEFAULT_STRIP_WIDTH);
    assert!(!settings.mixer_fit_all);
    let text = ron::to_string(&settings).unwrap();
    assert!(!text.contains("mixer_narrow"), "{text}");
}

/// W-2: a width from a text editor stays in the range of the slider.
#[test]
fn a_bad_strip_width_is_fixed() {
    let path = temp_file("strip-width.ron");
    for (text, width) in [
        ("20", MIN_STRIP_WIDTH),
        ("9000.0", MAX_STRIP_WIDTH),
        ("NaN", DEFAULT_STRIP_WIDTH),
        ("96.0", 96.0),
    ] {
        fs::write(&path, format!("(mixer_strip_width: {text})")).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.mixer_strip_width, width, "{text}");
    }
}

/// G-3: an old file gets the default light. A file from a text editor
/// starts no strobe without the warning and has no strength out of the range.
#[test]
fn an_old_file_gets_the_quiet_light_and_a_strobe_needs_its_warning() {
    let path = temp_file("old-light.ron");
    fs::write(&path, "(theme: Light, threads: 2)").unwrap();
    let light = Settings::load(&path).unwrap().line_light;
    assert_eq!(light, LineLight::default());
    assert_eq!(light.mode, LightMode::Pulse);
    assert!(light.strength <= 0.5, "low");
    fs::write(&path, "(line_light: (mode: Strobe, strength: 9.0))").unwrap();
    let light = Settings::load(&path).unwrap().line_light;
    assert_eq!((light.mode, light.strength), (LightMode::Pulse, 1.0));
    fs::write(&path, "(line_light: (mode: Off, last_mode: Strobe))").unwrap();
    let mut light = Settings::load(&path).unwrap().line_light;
    light.toggle();
    assert_eq!(light.mode, LightMode::Pulse);
}

#[test]
fn the_light_comes_back_with_its_last_mode() {
    let mut light = LineLight::default();
    light.set_mode(LightMode::Breathing);
    light.set_mode(LightMode::Off);
    light.set_mode(LightMode::Off);
    light.toggle();
    assert_eq!(light.mode, LightMode::Breathing);
    light.toggle();
    assert_eq!(light.mode, LightMode::Off);
}

#[test]
fn recent_list_keeps_the_newest_items_once() {
    let mut settings = Settings::default();
    for index in 0..MAX_RECENT + 3 {
        settings.add_recent(format!("item {index}"));
    }
    settings.add_recent("item 5".into());
    assert_eq!(settings.recent.len(), MAX_RECENT);
    assert_eq!(settings.recent[0], "item 5");
    assert_eq!(settings.recent.iter().filter(|k| *k == "item 5").count(), 1);
    // The use counts know more items than the recent list.
    let uses = settings.browser_uses.as_ref().unwrap();
    assert_eq!(uses.len(), MAX_RECENT + 3);
    assert_eq!(uses.by_key()["item 5"].count, 2);
    settings.toggle_favorite("effect:eq".into());
    settings.toggle_favorite("effect:delay".into());
    settings.toggle_favorite("effect:eq".into());
    assert_eq!(settings.favorites, ["effect:delay"]);
}

#[test]
fn old_single_ports_move_to_the_lists() {
    let path = temp_file("old-ports.ron");
    fs::write(
        &path,
        "(midi_input: Some(\"in-1\"), midi_output: Some(\"out-1\"))",
    )
    .unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!(settings.midi_inputs, ["in-1"]);
    assert_eq!(settings.midi_outputs, ["out-1"]);
    let text = ron::to_string(&settings).unwrap();
    assert!(!text.contains("midi_input:"), "{text}");
}

#[test]
fn surfaces_round_trip_and_old_files_have_none() {
    let path = temp_file("surfaces.ron");
    let settings = Settings {
        surfaces: vec![SurfaceSetting {
            kind: SurfaceKind::LaunchpadMiniMk3,
            input: "in-9".into(),
            output: "out-9".into(),
        }],
        ..Settings::default()
    };
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    fs::write(&path, "(theme: Light)").unwrap();
    assert!(Settings::load(&path).unwrap().surfaces.is_empty());
    let _ = fs::remove_file(&path);
}

#[test]
fn window_and_interface_settings_round_trip_and_old_files_get_defaults() {
    let path = temp_file("window.ron");
    let settings = Settings {
        zoom: 1.3,
        larger_text: true,
        window: Some(WindowState {
            position: Some([10.0, 20.0]),
            size: [1200.0, 800.0],
            maximized: true,
            fullscreen: false,
            monitor: Some([1920.0, 1080.0]),
        }),
        start_with: StartWith::Demo,
        ..Settings::default()
    };
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    fs::write(&path, "(theme: Light, zoom: 7.0)").unwrap();
    let old = Settings::load(&path).unwrap();
    assert_eq!(old.zoom, MAX_ZOOM);
    assert_eq!(old.window, None);
    assert_eq!(old.start_with, StartWith::LastProject);
    assert!(!old.larger_text);
    let _ = fs::remove_file(&path);
}

/// Phase 142: the plugin folders and the look round-trip. An old file has
/// only the standard folders, the blue accent and the own look of each synth.
#[test]
fn plugin_folders_and_looks_round_trip_and_old_files_get_defaults() {
    let path = temp_file("plugin-folders.ron");
    let mut settings = Settings {
        accent: Accent::Amber,
        synth_looks: SynthLooks {
            window: true,
            changed: vec![("FM6".into(), "Mono".into())],
        },
        ..Settings::default()
    };
    settings.plugin_folders.vst3.own = vec!["/plugins/vst3 with space".into()];
    settings.plugin_folders.clap.off = vec!["/usr/lib/clap".into()];
    settings.open_plugin_windows = false;
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    fs::write(&path, "(theme: Light)").unwrap();
    let old = Settings::load(&path).unwrap();
    assert_eq!(old.plugin_folders, PluginFolders::default());
    assert!(old.open_plugin_windows);
    assert_eq!(old.accent, Accent::Blue);
    assert_eq!(old.synth_looks, SynthLooks::default());
    let _ = fs::remove_file(&path);
}

#[test]
fn zoom_is_clamped_to_steps() {
    assert_eq!(clamp_zoom(1.0), 1.0);
    assert_eq!(clamp_zoom(0.5), MIN_ZOOM);
    assert_eq!(clamp_zoom(f32::NAN), 1.0);
    assert!((clamp_zoom(1.34) - 1.3).abs() < 1e-6);
}

#[test]
fn start_choice_falls_back_from_last_project_to_template_demo_and_empty() {
    let last = Some(PathBuf::from("/music/last.sounder"));
    let template = Some(PathBuf::from("/templates/Default.sounder"));
    let resolve = |choice: StartWith, last: &Option<PathBuf>, template: &Option<PathBuf>, demo| {
        choice.resolve(last.clone(), template.clone(), demo)
    };
    use StartProject as P;
    use StartWith as W;
    assert_eq!(
        resolve(W::LastProject, &last, &template, true),
        P::Project("/music/last.sounder".into())
    );
    assert_eq!(
        resolve(W::LastProject, &None, &template, true),
        P::Template("/templates/Default.sounder".into())
    );
    assert_eq!(resolve(W::LastProject, &None, &None, true), P::Demo);
    assert_eq!(resolve(W::LastProject, &None, &None, false), P::Empty);
    assert_eq!(
        resolve(W::Template, &last, &template, true),
        P::Template("/templates/Default.sounder".into())
    );
    assert_eq!(resolve(W::Template, &last, &None, true), P::Demo);
    assert_eq!(resolve(W::Demo, &last, &template, true), P::Demo);
    assert_eq!(resolve(W::Demo, &last, &template, false), P::Empty);
    assert_eq!(resolve(W::Empty, &last, &template, true), P::Empty);
}

#[test]
fn broken_file_gives_error() {
    let path = temp_file("broken.ron");
    fs::write(&path, "(theme: ").unwrap();
    assert!(Settings::load(&path).is_err());
}

#[test]
fn suggested_threads_is_in_range() {
    let threads = suggested_threads();
    assert!(threads <= MAX_THREADS);
    let cores = sounder_io::realtime::physical_core_count();
    if let Some(cores) = cores {
        assert_eq!(threads, (cores - 1).min(MAX_THREADS));
    }
    assert_eq!(Settings::default().threads, threads);
}

#[test]
fn detail_states_are_apart_and_old_files_have_the_defaults() {
    let old: Settings = ron::from_str("(device_panel_height: 240.0)").unwrap();
    for (kind, hidden) in [
        (TabKind::Session, false),
        (TabKind::Arrangement, false),
        (TabKind::Mixer, true),
        (TabKind::Clip, true),
    ] {
        let state = old.detail_state(kind);
        assert_eq!((state.hidden, state.height), (hidden, 240.0), "{kind:?}");
    }
    let mut new = old;
    let state = DetailState {
        hidden: false,
        height: 400.0,
    };
    new.set_detail_state(TabKind::Mixer, state);
    new.set_detail_state(TabKind::Mixer, state);
    let text = ron::to_string(&new).unwrap();
    let read: Settings = ron::from_str(&text).unwrap();
    assert_eq!(read.detail_states, [(TabKind::Mixer, state)]);
    assert!(read.detail_state(TabKind::Clip).hidden);
}

/// The first start after an update counts the recent items. A reset stays a reset.
#[test]
fn the_use_counts_start_with_the_recent_items() {
    let dir = sounder_test_dir::TestDir::new("uses");
    let path = dir.join(FILE_NAME);
    fs::write(&path, r#"(recent: ["effect:eq", "effect:delay"])"#).unwrap();
    let mut settings = Settings::load(&path).unwrap();
    let used = settings.browser_uses.clone().unwrap();
    assert_eq!(used.by_key()["effect:eq"].age, 0);
    assert_eq!(used.by_key()["effect:delay"].count, 1);
    settings.browser_uses = Some(Uses::default());
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
}

/// Phase 191: the state of the browser and its two switches.
#[test]
fn the_browser_state_round_trips_and_old_files_get_defaults() {
    let dir = sounder_test_dir::TestDir::new("browser");
    let path = dir.join(FILE_NAME);
    let settings = Settings {
        browser_search: "kick".into(),
        browser_selected: Some("sample:/kicks/a.wav".into()),
        browser_preview: true,
        preview_loudness: false,
        heard_marks: false,
        show_last_work: false,
        wheel_knobs: false,
        knob_marks: false,
        dim_level: -20.0,
        reference_files: vec!["/songs/a b.flac".into()],
        reference_match: false,
        listening_time_after: None,
        candidates: vec!["sample:/kicks/a.wav".into(), "effect:eq".into()],
        ..Settings::default()
    };
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    fs::write(&path, "(show_browser: true)").unwrap();
    let old = Settings::load(&path).unwrap();
    assert!(old.preview_loudness && old.heard_marks && old.show_last_work && old.wheel_knobs);
    assert!(old.knob_marks);
    assert!(!old.browser_preview);
    assert_eq!(
        (old.browser_sort, &old.browser_uses),
        (SortOrder::Name, &None)
    );
    assert!(old.candidates.is_empty());
    assert_eq!(old.monitor_choices(), MonitorChoices::default());
    assert_eq!(old.listening_time_after, Some(60));
    assert_eq!(
        (old.browser_search.as_str(), old.browser_selected),
        ("", None)
    );
}

/// Phase 236: a file of a newer version loses only the mappings that this version does not know.
#[test]
fn an_unknown_program_mapping_does_not_lose_the_other_settings() {
    let dir = sounder_test_dir::TestDir::new("unknown-mapping");
    let path = dir.join(FILE_NAME);
    let text = r#"(
        block_size: Some(256),
        program_midi: [
            (source: Machine(2), target: Program(Play)),
            (source: Machine(3), target: Program(Teleport)),
            (source: Gesture(finger: 1, name: "up"), target: Program(Loop)),
            (source: Control(0, 20), target: Program(Stop)),
        ],
        program_keys: [
            (key: "F8", target: Program(Undo)),
            (key: "F9", target: Program(Teleport(3, "x"))), // not known
            (key: "F10", target: Program(Record)),
        ],
        theme: Light,
    )"#;
    fs::write(&path, text).unwrap();
    let read = Settings::load(&path).unwrap();
    assert_eq!((read.block_size, read.theme), (Some(256), Theme::Light));
    let program = LearnTarget::Program;
    let midi: Vec<_> = read
        .program_midi
        .iter()
        .map(|m| (m.source, m.target))
        .collect();
    assert_eq!(
        midi,
        [
            (MidiSource::Machine(2), program(ProgramButton::Play)),
            (MidiSource::Control(0, 20), program(ProgramButton::Stop)),
        ]
    );
    let keys: Vec<_> = read
        .program_keys
        .iter()
        .map(|m| (m.key.as_str(), m.target))
        .collect();
    assert_eq!(
        keys,
        [
            ("F8", program(ProgramButton::Undo)),
            ("F10", program(ProgramButton::Record)),
        ]
    );
}

#[test]
fn an_older_file_keeps_its_midi_ports_and_connects_new_devices() {
    let path = temp_file("midi-before-239.ron");
    fs::write(&path, "(midi_inputs: [\"24:0\"], midi_outputs: [\"24:0\"])").unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!(settings.midi_inputs, ["24:0"]);
    assert_eq!(settings.midi_choices, MidiChoices::default());
    assert!(settings.midi_choices.connect_new && !settings.midi_choices.adopted);
}

//! A project is the same after a save and a load.

use super::*;

/// Make a project with each part of the model.
fn full_project(base: &Path) -> Project {
    let mut project = Project::new();
    let fx = project.add_return("FX");
    project.add_device(
        ChannelTarget::Return(fx),
        DeviceKind::Reverb,
        vec![0.1, 0.2],
    );
    project.add_device(ChannelTarget::Master, DeviceKind::Eq, vec![1.0; 3]);
    project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.7;
    project.add_scene("Intro");
    project.add_scene("Full");
    {
        let full = project.scene_mut(1).unwrap();
        full.color = Some(4);
        full.tempo = Some(128.0);
        full.signature = Some((7, 8));
        full.follow = Some(FollowAction {
            linked: true,
            ..FollowAction::default()
        });
    }

    let drums = project.add_audio_track(
        "Drums",
        Some(base.join("audio/drums.wav")),
        audio_clip(1_000, 0.0),
    );
    project.set_send(drums, fx, 0.25, true);
    let eq = project
        .add_device(ChannelTarget::Track(drums), DeviceKind::Eq, vec![0.5; 4])
        .unwrap();
    project.device_mut(eq).unwrap().bypass = true;
    {
        let track = project.track_mut(drums).unwrap();
        track.channel.pan = -0.4;
        track.channel.mute = true;
        track.armed = true;
    }
    let lanes = project.lanes_mut(AutomationOwner::Track(drums)).unwrap();
    let mut lane = AutomationLane::new(AutomationTarget::Device(eq, 1));
    lane.envelope = Envelope::new(vec![
        AutomationPoint {
            tick: 0.0,
            value: 0.1,
            curve: 0.4,
        },
        AutomationPoint::new(960.0, 0.9),
    ]);
    lanes.push(lane);
    let mut master_lane = AutomationLane::new(AutomationTarget::Crossfader);
    master_lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, -1.0)]);
    project
        .lanes_mut(AutomationOwner::Master)
        .unwrap()
        .push(master_lane);
    project
        .lanes_mut(AutomationOwner::Return(fx))
        .unwrap()
        .push(AutomationLane::new(AutomationTarget::Pan));
    {
        let song = project.song_mut();
        song.locators.push(crate::Locator {
            tick: 3_840.0,
            name: "Verse".into(),
        });
        song.tempo.push(crate::TempoPoint {
            tick: 7_680.0,
            tempo: 90.0,
            ramp: true,
        });
        song.signatures.push(crate::SignatureChange {
            tick: 15_360.0,
            numerator: 3,
            denominator: 4,
        });
        song.grooves.push(crate::Groove::swing("Swing", 240.0, 0.6));
        song.scale = Some(crate::ProjectScale {
            root: 9,
            scale: sounder_core::midi::Scale::Minor,
        });
    }
    let slot = SlotModel {
        color: None,
        line: None,
        name: "loop".into(),
        file: Some(PathBuf::from("/elsewhere/loop.wav")),
        clip: SlotClip::Audio(audio_clip(500, 0.0).into()),
        mode: LaunchMode::Gate,
        envelopes: vec![AutomationLane::new(AutomationTarget::Volume)],
        launch: ClipLaunch {
            quantization: Some(Quantization::Quarter),
            legato: true,
            velocity: 0.5,
            follow: Some(FollowAction {
                a: FollowKind::Other,
                b: FollowKind::Stop,
                chance_a: 0.75,
                time: 1_920.0,
                linked: false,
            }),
        },
    };
    project.set_slot(drums, 1, Some(slot));

    let synth = project.add_midi_track(
        "Synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: vec![1.0, 2.0],
            samples: vec![Some(SamplerSample {
                buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 10]])),
                file: Some(base.join("samples/hit.wav")),
                warp: None,
                render: None,
            })],
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    let id = project.new_clip_id();
    project.insert_clip(
        synth,
        TimelineClip {
            color: None,
            id,
            name: "Chords".into(),
            file: None,
            content: TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(midi_clip()),
                start: 3_840.0,
                length: 7_680.0,
                offset: 240.0,
            }),
            envelopes: Vec::new(),
        },
    );
    project.set_slot(
        synth,
        0,
        Some(SlotModel::new(
            "stab",
            None,
            SlotClip::Midi(Arc::new(midi_clip())),
        )),
    );
    project
}

#[test]
fn full_project_round_trip_keeps_all_parts() {
    let base = Path::new("/projects/song");
    let project = full_project(base);
    let (file, warnings) = ProjectFile::new(&project, transport(), Some(base));
    assert!(warnings.is_empty(), "{warnings:?}");
    let text = file.to_text().unwrap();

    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read, file);
    let loaded = read.into_project(Some(base));
    assert_eq!(loaded.transport, transport());
    assert_eq!(
        loaded.files,
        [
            base.join("audio/drums.wav"),
            absolute("/elsewhere/loop.wav")
        ]
    );
    assert_eq!(
        loaded.samples,
        [(TrackId(2), 0, base.join("samples/hit.wav"))]
    );

    // The loaded project gives the same file again.
    let (again, _) = ProjectFile::new(&loaded.project, transport(), Some(base));
    assert_eq!(again, file);

    let project = loaded.project;
    assert_eq!(project.song().locators[0].name, "Verse");
    assert!(project.song().tempo[0].ramp);
    assert_eq!(project.song().signatures[0].numerator, 3);
    assert_eq!(project.song().grooves.len(), 1);
    assert_eq!(project.song().scale.unwrap().name(), "A minor");
    let midi = project
        .slot(TrackId(2), 0)
        .and_then(|s| s.clip.midi())
        .unwrap();
    assert_eq!(midi.loop_start(), 960.0);
    assert!(midi.notes()[2].muted);
    assert_eq!(midi.notes()[2].velocity_range, -20);
    assert_eq!(midi.notes()[2].release_velocity, 30);
    assert_eq!(
        midi.control_kinds(),
        [
            sounder_core::midi::ControlKind::NoteBend(60),
            sounder_core::midi::ControlKind::NoteSlide(64)
        ]
    );
    assert_eq!(project.song().master_automation.len(), 1);
    assert_eq!(project.returns()[0].automation.len(), 1);
    let drums = project.track(TrackId(1)).unwrap();
    assert_eq!(drums.automation[0].envelope.points()[0].curve, 0.4);
    let TimelineContent::Audio(audio) = &drums.clips[0].content else {
        panic!()
    };
    assert!(audio.clip.source.is_placeholder());
    assert_eq!(audio.clip.params.loop_offset, 7);
    assert!(drums.devices[0].bypass);
    assert_eq!(drums.sends[0].target, ReturnId(1));
    assert!(drums.armed);
    let slot = project.slot(TrackId(1), 1).unwrap();
    assert_eq!(slot.mode, LaunchMode::Gate);
    assert!(slot.launch.legato);
    assert_eq!(slot.launch.follow.unwrap().a, FollowKind::Other);
    assert_eq!(project.scenes().len(), 2);
    assert_eq!(project.scenes()[1].tempo, Some(128.0));
    assert_eq!(project.scenes()[1].signature, Some((7, 8)));
    assert!(project.scenes()[1].follow.unwrap().linked);
    assert_eq!(project.scenes()[0], SceneModel::new("Intro"));
    assert_eq!(project.master().volume, 0.7);
    // New IDs continue after the loaded IDs.
    let mut project = project;
    assert_eq!(project.add_track("new"), TrackId(3));
    assert_eq!(project.new_clip_id(), crate::timeline::ClipId(3));
    let device = project.add_device(ChannelTarget::Master, DeviceKind::Filter, vec![]);
    assert_eq!(device, Some(DeviceId(4)));
}

#[test]
fn plugin_devices_and_instruments_keep_reference_and_state() {
    let plugin = PluginRef {
        id: "org.example.verb".into(),
        name: "Verb".into(),
        vendor: "Example".into(),
        version: "2.1".into(),
        params: vec![crate::PluginParam {
            id: 12,
            name: "Size".into(),
            min: 0.0,
            max: 1.0,
            default: 0.5,
            stepped: false,
            steps: Vec::new(),
            unit: String::new(),
            module: String::new(),
        }],
        state: Some(vec![9, 8, 7, 0, 255]),
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    };
    let mut project = Project::new();
    let track = project.add_midi_track(
        "Plugin synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Plugin,
            params: vec![0.25],
            samples: Vec::new(),
            plugin: Some(plugin.clone()),
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    let device = project
        .add_plugin_device(ChannelTarget::Track(track), plugin.clone(), vec![0.75])
        .unwrap();
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    // The state is Base64 text in the file.
    assert!(text.contains("CQgHAP8="), "{text}");

    let loaded = ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None)
        .project;
    let read = loaded.device(device).unwrap();
    assert_eq!(read.kind, DeviceKind::Plugin);
    assert_eq!(read.plugin.as_ref(), Some(&plugin));
    assert_eq!(read.params, [0.75]);
    let instrument = loaded.track(track).unwrap().instrument.as_ref().unwrap();
    assert_eq!(instrument.kind, InstrumentKind::Plugin);
    assert_eq!(instrument.plugin.as_ref(), Some(&plugin));
    assert_eq!(instrument.name(), "Verb");
}

#[test]
fn a_frozen_track_keeps_its_original_over_a_save_and_a_load() {
    let mut project = Project::new();
    let id = project.add_midi_track("Lead", None);
    let device = project
        .add_device(ChannelTarget::Track(id), DeviceKind::Eq, Vec::new())
        .unwrap();
    let original = project.track(id).unwrap().clone();
    // The frozen track: an audio track with the ID of the original.
    let mut frozen = original.clone();
    frozen.instrument = None;
    frozen.midi = false;
    frozen.devices.clear();
    frozen.clips.clear();
    project.replace_track(frozen);
    project.set_frozen_original(original);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    assert_eq!(file.tracks.len(), 1);
    assert_eq!(file.frozen.len(), 1);
    let text = file.to_text().unwrap();
    let mut loaded = ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None)
        .project;
    assert!(!loaded.track(id).unwrap().is_midi());
    let original = loaded.frozen_original(id).expect("the original");
    assert!(original.is_midi());
    assert_eq!(original.devices[0].id, device);
    // The next device ID comes after the devices of the original.
    let new = loaded
        .add_device(ChannelTarget::Track(id), DeviceKind::Eq, Vec::new())
        .unwrap();
    assert_ne!(new, device);
    // A version 15 file has no frozen tracks.
    let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 15");
    assert_eq!(
        ProjectFile::from_text(&old).unwrap().version,
        FORMAT_VERSION
    );
}

/// Older builds left the original behind when the scenes changed: its number of slots is then
/// wrong. No clip may get lost without a sign.
#[test]
fn a_frozen_original_with_a_wrong_number_of_slots_keeps_its_clips() {
    let mut project = Project::new();
    let id = project.add_midi_track("Lead", None);
    for name in ["A", "B", "C"] {
        let scene = project.add_scene(name);
        let clip = SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), 960.0, true)));
        project.set_slot(id, scene, Some(SlotModel::new(name, None, clip)));
    }
    let original = project.track(id).unwrap().clone();
    let load = |slots: Vec<Option<SlotModel>>| {
        let mut project = project.clone();
        project.set_frozen_original(TrackModel {
            slots,
            ..original.clone()
        });
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        (ProjectFile::from_text(&text).unwrap()).into_project(None)
    };
    let names = |loaded: &LoadedProject| -> Vec<String> {
        let slots = &loaded.project.frozen_original(id).unwrap().slots;
        (slots.iter())
            .map(|slot| slot.as_ref().map_or_else(String::new, |s| s.name.clone()))
            .collect()
    };
    let slots = &original.slots;

    let short = load(slots[..2].to_vec());
    assert_eq!(
        (names(&short), short.added_scenes),
        (vec!["A".into(), "B".into(), String::new()], 0)
    );

    // Empty slots after the last scene hold nothing.
    let empty = load([slots.clone(), vec![None, None]].concat());
    assert_eq!((names(&empty).len(), empty.added_scenes), (3, 0));

    let long = load([slots.clone(), vec![None, slots[0].clone()]].concat());
    assert_eq!(names(&long), ["A", "B", "C", "", "A"]);
    assert_eq!(long.added_scenes, 2);
    let mut project = long.project;
    let scenes: Vec<&str> = project.scenes().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(scenes, ["A", "B", "C", "Recovered", "Recovered 2"]);
    assert_eq!(project.track(id).unwrap().slots.len(), 5);
    let original = project.take_frozen_original(id).unwrap();
    project.replace_track(original);
    assert_eq!(project.duplicate_scene(4), Some(5));
}

#[test]
fn built_in_devices_write_no_plugin_field() {
    let mut project = Project::new();
    project.add_device(ChannelTarget::Master, DeviceKind::Eq, vec![0.0]);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    assert!(!file.to_text().unwrap().contains("plugin"));
}

#[test]
fn audio_edits_and_takes_round_trip() {
    let mut project = Project::new();
    let track = project.add_track("t");
    let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
    audio.warp = Some(100.0);
    audio.warp_mode = WarpMode::Complex;
    audio.markers = vec![WarpMarker {
        frame: 24_000,
        tick: 960.0,
    }];
    audio.transpose = -3.0;
    audio.clip.params.reverse = true;
    let clip = TimelineClip {
        color: None,
        id: project.new_clip_id(),
        name: "a".into(),
        file: Some(PathBuf::from("/a.wav")),
        content: TimelineContent::Audio(audio),
        envelopes: Vec::new(),
    };
    project
        .add_take(track, std::slice::from_ref(&clip))
        .unwrap();
    project.insert_clip(track, clip);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let model = loaded.project.track(track).unwrap();
    let TimelineContent::Audio(read) = &model.clips[0].content else {
        panic!()
    };
    assert_eq!(read.warp_mode, WarpMode::Complex);
    assert_eq!(read.markers.len(), 1);
    assert_eq!(read.transpose, -3.0);
    assert!(read.clip.params.reverse);
    assert_eq!(model.takes.len(), 1);
    assert_eq!(model.takes[0].clips.len(), 1);
    // A new clip ID is after the take clips.
    let mut copy = loaded.project.clone();
    assert!(copy.new_clip_id().0 > model.takes[0].clips[0].id.0);
}

#[test]
fn newer_version_and_other_format_give_errors() {
    let (file, _) = ProjectFile::new(&Project::new(), transport(), None);
    let text = file.to_text().unwrap();
    let newer = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 99");
    assert!(matches!(
        ProjectFile::from_text(&newer),
        Err(ProjectFileError::Version { found: 99, .. })
    ));
    let other = text.replace(FORMAT_NAME, "other");
    assert!(matches!(
        ProjectFile::from_text(&other),
        Err(ProjectFileError::Format)
    ));
    assert!(matches!(
        ProjectFile::from_text("not ron"),
        Err(ProjectFileError::Parse(_))
    ));
}

#[test]
fn unknown_fields_are_ignored_and_missing_fields_get_defaults() {
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 1, future_field: 3,
                transport: (tempo: 90.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: true, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [(id: 5, name: "a", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false))])"#
    );
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert_eq!(loaded.transport.tempo, 90.0);
    assert_eq!(loaded.project.tracks()[0].id, TrackId(5));
    assert!(loaded.files.is_empty());
}

#[test]
fn routes_and_midi_map_round_trip() {
    let mut project = Project::new();
    let id = project.add_midi_track("keys", None);
    let track = project.track_mut(id).unwrap();
    track.midi_input = MidiInputRoute {
        port: Some("Keyboard".into()),
        channel: Some(9),
        mpe: false,
        track: None,
    };
    track.monitor = Monitor::In;
    track.midi_output = Some(MidiOutputRoute {
        port: Some("Synth".into()),
        channel: 3,
        mpe: false,
    });
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::LaunchScene(2),
    }];
    file.key_map = vec![KeyMapping {
        key: "Q".into(),
        target: crate::LearnTarget::LaunchSlot(id, 1),
    }];
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let track = loaded.project.track(id).unwrap();
    assert_eq!(track.midi_input.channel, Some(9));
    assert_eq!(track.monitor, Monitor::In);
    assert_eq!(track.midi_output.as_ref().unwrap().channel, 3);
    assert_eq!(loaded.midi_map, file.midi_map);
    assert_eq!(loaded.key_map, file.key_map);
}

#[test]
fn record_settings_of_the_song_are_saved() {
    let mut project = Project::new();
    project.song_mut().last_pass_only = true;
    project.song_mut().captures = 7;
    project.song_mut().collapsed = vec![
        crate::song::CollapsedBox::Device(DeviceId(4)),
        crate::song::CollapsedBox::Instrument(TrackId(2)),
    ];
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert!(loaded.project.song().last_pass_only);
    assert_eq!(loaded.project.song().captures, 7);
    assert_eq!(loaded.project.song().collapsed, project.song().collapsed);
    // The defaults are not written.
    let (file, _) = ProjectFile::new(&Project::new(), transport(), None);
    let text = file.to_text().unwrap();
    assert!(!text.contains("last_pass_only") && !text.contains("captures"));
    assert!(!text.contains("collapsed"));
}

#[test]
fn midi_track_without_instrument_and_color_survive_save_and_load() {
    let mut project = Project::new();
    let track = project.add_midi_track("notes", None);
    project.track_mut(track).unwrap().color = Some(3);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let track = loaded.project.track(track).unwrap();
    assert!(track.is_midi());
    assert!(track.instrument.is_none());
    assert_eq!(track.color, Some(3));
}

#[test]
fn racks_and_pad_chains_survive_save_and_load() {
    use crate::rack::{ChainInstrument, MacroMap, MacroTarget, RackChain, RackModel, Zone};
    let mut project = Project::new();
    let track = project.add_audio_track(
        "audio",
        None,
        ClipModel {
            source: ClipSource::placeholder(48_000),
            sample_rate: 48_000,
            params: ClipParams::full(48_000, 0.0, 48_000.0),
        },
    );
    let rack = project
        .add_device(
            ChannelTarget::Track(track),
            DeviceKind::AudioRack,
            vec![0.5],
        )
        .unwrap();
    let eq = project
        .insert_device_model(
            crate::ChainRef::Channel(ChannelTarget::Track(track)),
            None,
            DeviceModel {
                old_ranges: false,
                modulation: Vec::new(),
                modulator: None,
                sidechain: None,
                id: DeviceId(0),
                kind: DeviceKind::Eq,
                params: vec![1.0],
                bypass: true,
                plugin: None,
                rack: None,
                impulse: None,
                patch: None,
            },
        )
        .unwrap();
    // Move the EQ into a chain of the rack.
    let eq_model = project.remove_device(eq).unwrap();
    project
        .device_mut(rack)
        .unwrap()
        .rack
        .as_mut()
        .unwrap()
        .chains = vec![RackChain::new("a")];
    let inner = project
        .insert_device_model(crate::ChainRef::Rack(rack, 0), None, eq_model)
        .unwrap();
    project
        .rack_mut(crate::RackOwner::Device(rack))
        .unwrap()
        .maps
        .push(MacroMap {
            index: 1,
            target: MacroTarget::Device(inner, 0),
            min: 2.0,
            max: 3.0,
        });
    let mut chain = RackChain::new("synth");
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Synth,
        params: vec![0.1, 0.2],
        plugin: None,
        id: Some(DeviceId(77)),
        sample: Some(3),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    });
    chain.keys = Zone { low: 10, high: 20 };
    let synth = project.add_midi_track(
        "rack",
        Some(InstrumentModel {
            kind: InstrumentKind::Rack,
            params: vec![0.0; 10],
            samples: Vec::new(),
            plugin: None,
            rack: Some(Box::new(RackModel {
                chains: vec![chain],
                ..RackModel::default()
            })),
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None)
        .project;
    assert_eq!(
        loaded.device(rack).unwrap().rack,
        project.device(rack).unwrap().rack
    );
    assert!(loaded.device(inner).unwrap().bypass);
    assert_eq!(
        loaded
            .track(synth)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .rack,
        project
            .track(synth)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .rack
    );
    // A new device gets an ID after the IDs in the racks.
    let mut loaded = loaded;
    let next = loaded
        .add_device(ChannelTarget::Master, DeviceKind::Eq, vec![])
        .unwrap();
    assert!(next.0 > inner.0);
    // D34: the ID of a chain plugin instrument counts too.
    assert!(next.0 > 77, "{next} takes the ID of a chain instrument");
}

#[test]
fn write_atomic_replaces_file_and_leaves_no_temp_file() {
    let dir = sounder_test_dir::TestDir::new("atomic");
    let path = dir.join("song.sounder");
    write_atomic(&path, "one").unwrap();
    write_atomic(&path, "two").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "two");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert!(write_atomic(&dir.join("missing/x.sounder"), "x").is_err());
}

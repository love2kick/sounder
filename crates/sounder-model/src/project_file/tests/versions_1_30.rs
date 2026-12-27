//! Files of the format versions 1 to 30.

use super::*;

#[test]
fn slot_warp_round_trips_and_version_10_slots_have_no_warp() {
    let mut project = Project::new();
    let track = project.add_track("t");
    project.add_scene("one");
    let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
    audio.warp = Some(100.0);
    audio.warp_mode = WarpMode::Complex;
    audio.markers = vec![WarpMarker {
        frame: 24_000,
        tick: 960.0,
    }];
    audio.transpose = 2.0;
    let slot = SlotModel::new(
        "loop",
        Some(PathBuf::from("/a.wav")),
        SlotClip::Audio(audio),
    );
    project.set_slot(track, 0, Some(slot)).unwrap();
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let read = loaded
        .project
        .slot(track, 0)
        .and_then(|s| s.clip.audio())
        .unwrap();
    assert_eq!(
        (read.warp, read.warp_mode),
        (Some(100.0), WarpMode::Complex)
    );
    assert_eq!((read.markers.len(), read.transpose), (1, 2.0));

    // A slot of a version 10 file has no warp fields: it gets no warp.
    let mut plain = Project::new();
    let track = plain.add_track("t");
    plain.add_scene("one");
    let slot = SlotModel::new(
        "loop",
        Some(PathBuf::from("/a.wav")),
        SlotClip::Audio(audio_clip(48_000, 0.0).into()),
    );
    plain.set_slot(track, 0, Some(slot)).unwrap();
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 10");
    assert!(!text.contains("warp"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    let audio = loaded
        .project
        .slot(track, 0)
        .and_then(|s| s.clip.audio())
        .unwrap();
    assert_eq!(audio.warp, None);
}

#[test]
fn solo_safe_round_trips_and_version_12_channels_are_not_solo_safe() {
    let mut project = Project::new();
    let ret = project.add_return("A");
    project
        .channel_mut(ChannelTarget::Return(ret))
        .unwrap()
        .solo_safe = true;
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert!(loaded.project.returns()[0].channel.solo_safe);

    // A version 12 file has no solo safe field.
    let plain = Project::new();
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 12");
    assert!(!text.contains("solo_safe"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    assert!(!read.into_project(None).project.master().solo_safe);
}

#[test]
fn sample_warps_and_clip_envelopes_round_trip_and_version_14_files_have_none() {
    let mut project = Project::new();
    let warp = SampleWarp {
        tempo: 92.0,
        mode: WarpMode::Beats,
    };
    let sampler = project.add_midi_track(
        "loop",
        Some(InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: Vec::new(),
            samples: vec![Some(SamplerSample {
                warp: Some(warp),
                ..SamplerSample::new(
                    Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]])),
                    Some(PathBuf::from("/loops/break_92.wav")),
                )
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
    let clip = project
        .add_clip(
            sampler,
            "notes",
            None,
            TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(midi_clip()),
                start: 0.0,
                length: 3_840.0,
                offset: 0.0,
            }),
        )
        .unwrap();
    let mut lane = AutomationLane::new(crate::automation::AutomationTarget::Volume);
    lane.envelope
        .insert(crate::automation::AutomationPoint::new(0.0, 0.5));
    project.change_clip(clip, |clip| clip.envelopes = vec![lane.clone()]);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let track = loaded.project.track(sampler).unwrap();
    assert_eq!(
        track.instrument.as_ref().unwrap().sample(0).unwrap().warp,
        Some(warp)
    );
    assert_eq!(loaded.project.clip(clip).unwrap().1.envelopes, vec![lane]);

    // A version 14 file has none of the new fields.
    let mut plain = Project::new();
    plain.add_midi_track("keys", None);
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 14");
    assert!(
        !text.contains("sample_warps") && !text.contains("envelopes"),
        "{text}"
    );
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    assert!(loaded.project.tracks()[0].clips.is_empty());
}

#[test]
fn zones_routes_and_impulses_round_trip_and_version_13_files_have_none() {
    let mut project = Project::new();
    let source = project.add_midi_track("keys", None);
    let sampler = project.add_midi_track(
        "piano",
        Some(InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: Vec::new(),
            samples: vec![Some(SamplerSample {
                buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]])),
                file: Some(PathBuf::from("/samples/C3.wav")),
                warp: None,
                render: None,
            })],
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: vec![SampleZone {
                sample: 0,
                keys: (0, 72),
                root: 60,
                velocities: (1, 100),
                group: 2,
            }],
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    project.set_midi_input_track(sampler, Some(source)).unwrap();
    let reverb = project
        .add_device(
            ChannelTarget::Track(sampler),
            DeviceKind::Convolution,
            Vec::new(),
        )
        .unwrap();
    project.device_mut(reverb).unwrap().impulse = Some(PathBuf::from("/ir/hall.wav"));
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let track = loaded.project.track(sampler).unwrap();
    assert_eq!(track.instrument.as_ref().unwrap().zones[0].keys, (0, 72));
    assert_eq!(track.instrument.as_ref().unwrap().zones[0].group, 2);
    assert_eq!(track.midi_input.track, Some(source));
    assert_eq!(
        loaded.project.device(reverb).unwrap().impulse,
        Some(PathBuf::from("/ir/hall.wav"))
    );

    // A version 13 file has none of the new fields.
    let mut plain = Project::new();
    plain.add_midi_track("keys", None);
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 13");
    assert!(
        !text.contains("zones") && !text.contains("impulse"),
        "{text}"
    );
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    assert_eq!(loaded.project.tracks()[0].midi_input.track, None);
}

#[test]
fn patches_round_trip_and_version_20_files_have_none() {
    let mut project = Project::new();
    let track = project.add_midi_track(
        "modular",
        Some(InstrumentModel {
            kind: InstrumentKind::Patch,
            params: vec![0.25; 16],
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: Some(Box::new(sounder_patch::factory::subtractive())),
            compare: None,
        }),
    );
    let effect = project
        .add_device(
            ChannelTarget::Track(track),
            DeviceKind::Patch,
            vec![0.5; 16],
        )
        .unwrap();
    project.device_mut(effect).unwrap().patch = Some(Box::new(sounder_patch::factory::dub_delay()));
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let instrument = loaded
        .project
        .track(track)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap();
    assert_eq!(instrument.kind, InstrumentKind::Patch);
    assert_eq!(
        instrument.patch.as_deref(),
        Some(&sounder_patch::factory::subtractive())
    );
    assert_eq!(
        loaded.project.device(effect).unwrap().patch.as_deref(),
        Some(&sounder_patch::factory::dub_delay())
    );

    // A version 20 file has no patches.
    let mut plain = Project::new();
    plain.add_midi_track("keys", None);
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 20");
    assert!(!text.contains("patch"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
}

#[test]
fn track_heights_round_trip_and_version_21_files_have_the_default() {
    let mut project = Project::new();
    let tall = project.add_track("tall");
    let plain = project.add_track("plain");
    let wrong = project.add_track("wrong");
    project.track_mut(tall).unwrap().height = Some(120.0);
    project.track_mut(wrong).unwrap().height = Some(900.0);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let height = |id| loaded.project.track(id).unwrap().height;
    assert_eq!(height(tall), Some(120.0));
    assert_eq!(height(plain), None);
    // A height out of the limits loads at the limit.
    assert_eq!(height(wrong), Some(crate::MAX_TRACK_HEIGHT));

    // A version 21 file has no heights.
    let mut plain = Project::new();
    plain.add_track("audio");
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 21");
    assert!(!text.contains("height"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    assert_eq!(read.into_project(None).project.tracks()[0].height, None);
}

#[test]
fn folded_lanes_round_trip_and_version_29_files_show_their_lanes() {
    use crate::automation::AutomationLane;
    let lane = || vec![AutomationLane::new(AutomationTarget::Volume)];
    let mut project = Project::new();
    let track = project.add_track("track");
    let ret = project.add_return("return");
    let owners = [
        AutomationOwner::Track(track),
        AutomationOwner::Return(ret),
        AutomationOwner::Master,
    ];
    for owner in owners {
        *project.lanes_mut(owner).unwrap() = lane();
    }
    let text = |project: &Project| {
        let (file, _) = ProjectFile::new(project, transport(), None);
        file.to_text().unwrap()
    };
    let load = |text: &str| {
        let read = ProjectFile::from_text(text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        read.into_project(None).project
    };

    // A version 29 file has no folds: all lanes show.
    let old = text(&project).replace(&format!("version: {FORMAT_VERSION}"), "version: 29");
    assert!(!old.contains("lanes_folded"), "{old}");
    let old = load(&old);
    for owner in owners {
        assert!(!old.lanes_folded(owner), "{owner}");
        assert_eq!(old.lanes(owner).unwrap().len(), 1, "{owner}");
    }

    // Each channel keeps its own fold, and its lanes.
    for owner in owners {
        let mut folded = project.clone();
        assert!(folded.set_lanes_folded(owner, true));
        let read = load(&text(&folded));
        for other in owners {
            assert_eq!(read.lanes_folded(other), other == owner, "{owner} {other}");
            assert_eq!(read.lanes(other), project.lanes(other), "{other}");
        }
    }
    assert!(!project.set_lanes_folded(AutomationOwner::Slot(track, 0), true));

    // A copy of the track keeps the fold with the lanes. A preset has no lanes.
    project.set_lanes_folded(owners[0], true);
    let copy = project.duplicate_track(track).unwrap();
    assert!(project.lanes_folded(AutomationOwner::Track(copy)));
    let preset = project.track_preset(track).unwrap();
    assert!(!preset.tracks()[0].lanes_folded);
}

#[test]
fn scene_lengths_round_trip_and_version_26_files_have_the_longest_clip() {
    let mut project = Project::new();
    project.add_scene("set");
    project.add_scene("auto");
    project.scene_mut(0).unwrap().bars = Some(8);
    let track = project.add_midi_track("bass", None);
    let clip = |bars: f64| SlotClip::Midi(Arc::new(MidiClip::new(vec![], bars * 3_840.0, true)));
    for (scene, bars) in [(0, 2.0), (1, 2.0)] {
        let slot = SlotModel {
            mode: LaunchMode::Trigger,
            ..SlotModel::new("loop", None, clip(bars))
        };
        project.set_slot(track, scene, Some(slot)).unwrap();
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let bars = |p: &Project| -> Vec<_> { p.scenes().iter().map(|s| s.bars).collect() };
    assert_eq!(bars(&loaded.project), [Some(8), None]);

    // A version 26 file has no lengths, and its clips keep their launch mode.
    project.scene_mut(0).unwrap().bars = None;
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 26");
    assert!(!text.contains("bars"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let old = read.into_project(None).project;
    assert_eq!(bars(&old), [None, None]);
    let length = |scene: usize| {
        let clip = old.slot(track, scene).unwrap().clip.midi().unwrap();
        old.scenes()[scene].length_bars(std::iter::once(clip.length() / 3_840.0))
    };
    assert_eq!((length(0), length(1)), (2, 2));
    assert_eq!(old.slot(track, 0).unwrap().mode, LaunchMode::Trigger);
}

/// Phase 143: a MIDI connection and a key mapping of a send. A version 28
/// file has none and keeps its other connections.
#[test]
fn send_mappings_round_trip_and_version_28_files_keep_their_mappings() {
    let mut project = Project::new();
    let track = project.add_track("keys");
    let ret = project.add_return("Reverb");
    let mapping = |controller, target| MidiMapping {
        channel: 0,
        controller,
        target,
    };
    let volume = mapping(7, crate::LearnTarget::Volume(ChannelTarget::Track(track)));
    let send = crate::LearnTarget::Send(track, ret);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![volume, mapping(20, send)];
    file.key_map = vec![KeyMapping {
        key: "Q".into(),
        target: send,
    }];
    let loaded = ProjectFile::from_text(&file.to_text().unwrap()).unwrap();
    assert_eq!(loaded.midi_map, file.midi_map);
    assert_eq!(loaded.key_map, file.key_map);

    (file.midi_map, file.key_map) = (vec![volume], Vec::new());
    let old =
        (file.to_text().unwrap()).replace(&format!("version: {FORMAT_VERSION}"), "version: 28");
    assert!(old.contains("version: 28"), "{old}");
    let loaded = ProjectFile::from_text(&old).unwrap();
    assert_eq!(loaded.version, FORMAT_VERSION);
    assert_eq!(loaded.midi_map, [volume]);
}

#[test]
fn scene_repeats_round_trip_and_version_27_files_play_each_line_one_time() {
    let mut project = Project::new();
    project.add_scene("Verse");
    project.add_scene("Outro");
    project.scene_mut(0).unwrap().repeats = 2;
    let repeats = |p: &Project| -> Vec<_> { p.scenes().iter().map(|s| s.repeats).collect() };
    let text = |p: &Project| {
        let (file, _) = ProjectFile::new(p, transport(), None);
        file.to_text().unwrap()
    };
    let load = |text: &str| {
        let read = ProjectFile::from_text(text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        read.into_project(None).project
    };
    assert_eq!(repeats(&load(&text(&project))), [2, 1]);

    project.scene_mut(0).unwrap().repeats = 1;
    let old = text(&project).replace(&format!("version: {FORMAT_VERSION}"), "version: 27");
    assert!(!old.contains("repeats"), "{old}");
    assert_eq!(repeats(&load(&old)), [1, 1]);

    // An edited file with a wrong value.
    project.scene_mut(0).unwrap().repeats = 0;
    assert_eq!(load(&text(&project)).scenes()[0].repeat_count(), 1);
    project.scene_mut(0).unwrap().repeats = 9_999;
    let most = load(&text(&project)).scenes()[0].repeat_count();
    assert_eq!(most, crate::session::MAX_LINE_REPEATS);
}

#[test]
fn version_24_keeps_the_new_effects_and_version_23_files_open() {
    let mut project = Project::new();
    let track = project.add_track("drums");
    let target = ChannelTarget::Track(track);
    for kind in [DeviceKind::Clipper, DeviceKind::TimeShaper] {
        project.add_device(target, kind, vec![0.5, 1.0]).unwrap();
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    assert!(
        text.contains(&format!("version: {FORMAT_VERSION}")),
        "{text}"
    );
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let devices = |project: &Project| project.devices(target).unwrap().to_vec();
    assert_eq!(devices(&loaded.project), devices(&project));

    // A version 23 file has none of them and opens without a change.
    let mut old = Project::new();
    let track = old.add_track("drums");
    let target = ChannelTarget::Track(track);
    old.add_device(target, DeviceKind::Saturator, vec![6.0]);
    let (file, _) = ProjectFile::new(&old, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 23");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None).project;
    assert_eq!(loaded.devices(target), old.devices(target));
}

#[test]
fn note_offsets_round_trip_and_version_24_notes_have_none() {
    use sounder_core::midi::NoteOffsets;
    let plain = Note::new(0.0, 240.0, 36, 100);
    let changed = Note {
        start: 480.0,
        offsets: NoteOffsets {
            pitch: -12,
            pan: 0,
            decay: 50,
        },
        ..plain
    };
    let project = |notes: Vec<Note>| {
        let mut project = Project::new();
        let track = project.add_midi_track("drums", None);
        let clip = Arc::new(MidiClip::new(notes, 960.0, true));
        let id = project.new_clip_id();
        project.insert_clip(
            track,
            TimelineClip {
                color: None,
                id,
                name: "beat".into(),
                file: None,
                content: TimelineContent::Midi(MidiArrangementClip {
                    clip,
                    start: 0.0,
                    length: 960.0,
                    offset: 0.0,
                }),
                envelopes: Vec::new(),
            },
        );
        project
    };
    let notes = |project: &Project| match &project.tracks()[0].clips[0].content {
        TimelineContent::Midi(clip) => clip.clip.notes().to_vec(),
        TimelineContent::Audio(_) => Vec::new(),
    };
    let (file, _) = ProjectFile::new(&project(vec![plain, changed]), transport(), None);
    let text = file.to_text().unwrap();
    assert_eq!(text.matches("offsets").count(), 1, "{text}");
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert_eq!(notes(&loaded.project), [plain, changed]);

    // A version 24 file has no offsets: each note plays as its pad.
    let (file, _) = ProjectFile::new(&project(vec![plain]), transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 24");
    assert!(!text.contains("offsets"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    assert_eq!(notes(&read.into_project(None).project), [plain]);
}

#[test]
fn pad_mutes_round_trip_and_version_25_pads_all_play() {
    let project = |params: Vec<f32>| {
        let mut project = Project::new();
        let instrument = InstrumentModel {
            kind: InstrumentKind::Drums,
            params,
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        };
        let track = project.add_midi_track("drums", Some(instrument));
        // The original of a frozen track gets the new values too.
        let original = project.track(track).unwrap().clone();
        project.set_frozen_original(original);
        project
    };
    let load = |params: Vec<f32>, version: u32| {
        let (file, _) = ProjectFile::new(&project(params), transport(), None);
        let text = file.to_text().unwrap().replace(
            &format!("version: {FORMAT_VERSION}"),
            &format!("version: {version}"),
        );
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let of = |t: &TrackModel| t.instrument.as_ref().unwrap().params.clone();
        let track = of(&loaded.project.tracks()[0]);
        assert_eq!(track, of(&loaded.project.frozen_originals()[0]));
        track
    };
    let mut values = vec![0.5; DRUM_PARAMS_25];
    let mut expected = values.clone();
    expected.extend([0.0; 32]);
    expected.extend([1.0, 0.0, 0.1].repeat(16));
    assert_eq!(load(values.clone(), 25), expected);
    // Version 26 and later keep the mute of pad 1 and the solo of pad 16.
    values.extend([0.0; 32]);
    values[DRUM_PARAMS_25] = 1.0;
    values[DRUM_PARAMS_25 + 31] = 1.0;
    // Phase 163: a version 30 file plays each sample to its end, with no
    // pitch envelope.
    let mut expected = values.clone();
    expected.extend([1.0, 0.0, 0.1].repeat(16));
    assert_eq!(load(values, 30), expected);
    // The new version keeps the end of pad 1.
    expected[DRUM_PARAMS_30] = 0.25;
    assert_eq!(load(expected.clone(), FORMAT_VERSION), expected);
}

/// F-2: the selection of a MIDI track armed it before phase 130.
#[test]
fn a_version_24_file_drops_the_arm_of_its_midi_tracks() {
    let mut project = Project::new();
    let midi = project.add_midi_track("Chords", None);
    let audio = project.add_track("Vocal");
    for id in [midi, audio] {
        project.track_mut(id).unwrap().armed = true;
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let armed = |text: &str| -> Vec<bool> {
        let project = ProjectFile::from_text(text)
            .unwrap()
            .into_project(None)
            .project;
        project.tracks().iter().map(|t| t.armed).collect()
    };
    assert_eq!(armed(&text), [true, true], "a new file keeps each arm");
    let version = |n: u32| {
        text.replace(
            &format!("version: {FORMAT_VERSION}"),
            &format!("version: {n}"),
        )
    };
    assert_eq!(armed(&version(24)), [false, true]);
    assert_eq!(armed(&version(3)), [false, true]);
}

#[test]
fn recipe_tables_keep_the_recipe_and_version_22_tables_keep_their_samples() {
    use sounder_core::wave::{Recipe, TableData, WavePatch};
    let recipe = Recipe::Formula {
        text: "sin(2*pi*x) * (1 - y) + (2*x - 1) * y".into(),
        frames: 64,
    };
    let made = Arc::new(TableData::from_recipe("Growl", recipe).unwrap());
    let own = Arc::new(TableData::new("Own", made.samples().to_vec()).unwrap());
    let synth = |table: &Arc<TableData>| InstrumentModel {
        kind: InstrumentKind::Synth2,
        params: Vec::new(),
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: WavePatch {
            tables: [Some(Arc::clone(table)), None, None],
            ..WavePatch::default()
        },
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let mut project = Project::new();
    let ids = [
        project.add_midi_track("a", Some(synth(&made))),
        project.add_midi_track("b", Some(synth(&made))),
        project.add_midi_track("c", Some(synth(&own))),
    ];
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    // Two recipes and one table of 64 frames as Base64 text.
    assert!(text.len() < 750_000, "{} bytes", text.len());
    assert_eq!(text.matches("recipe: Some((").count(), 2, "{text:.2000}");
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let table = |id| {
        let track = loaded.project.track(id).unwrap();
        Arc::clone(
            track.instrument.as_ref().unwrap().waves.tables[0]
                .as_ref()
                .unwrap(),
        )
    };
    assert_eq!(*table(ids[0]), *made);
    assert_eq!(table(ids[0]).samples(), made.samples());
    // Equal tables of the file share one copy after the load.
    assert!(Arc::ptr_eq(&table(ids[0]), &table(ids[1])));
    assert_eq!(*table(ids[2]), *own);

    // A version 22 file has tables with samples: they load as before.
    let mut old = Project::new();
    let id = old.add_midi_track("old", Some(synth(&own)));
    let (file, _) = ProjectFile::new(&old, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 22");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    let track = loaded.project.track(id).unwrap();
    let table = track.instrument.as_ref().unwrap().waves.tables[0]
        .as_ref()
        .unwrap();
    assert_eq!(**table, *own);
    assert!(table.recipe().is_none());
}

#[test]
fn modulator_targets_round_trip_and_version_11_devices_have_none() {
    let mut project = Project::new();
    let track = project.add_track("t");
    let eq = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0; 4])
        .unwrap();
    let lfo = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Lfo, vec![0.0; 5])
        .unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Device(eq, 1), Some(0.25))
        .unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Volume, Some(-3.0))
        .unwrap();
    assert!(
        project
            .set_modulation(eq, AutomationTarget::Volume, Some(0.5))
            .is_err(),
        "an EQ is not a modulator"
    );
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let read = ProjectFile::from_text(&text).unwrap().into_project(None);
    let model = read.project.device(lfo).unwrap();
    assert_eq!(
        model.modulation,
        vec![
            crate::device::ModulationTarget::new(AutomationTarget::Device(eq, 1), 0.25),
            crate::device::ModulationTarget::new(AutomationTarget::Volume, -1.0),
        ]
    );

    // A version 11 file has no modulation fields: the devices get no targets.
    let mut plain = Project::new();
    let track = plain.add_track("t");
    plain.add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0; 4]);
    let (file, _) = ProjectFile::new(&plain, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 11");
    assert!(!text.contains("modulation"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    let devices = &loaded.project.tracks()[0].devices;
    assert!(devices[0].modulation.is_empty());
}

#[test]
fn version_7_audio_clips_get_seam_fade_and_tones() {
    let mut project = Project::new();
    let track = project.add_track("t");
    let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
    audio.warp = Some(100.0);
    audio.clip.params.seam_fade = 0;
    let clip = TimelineClip {
        color: None,
        id: project.new_clip_id(),
        name: "a".into(),
        file: Some(PathBuf::from("/a.wav")),
        content: TimelineContent::Audio(audio),
        envelopes: Vec::new(),
    };
    project.insert_clip(track, clip);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 7");
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let TimelineContent::Audio(read) = &loaded.project.track(track).unwrap().clips[0].content
    else {
        panic!()
    };
    assert_eq!(read.warp_mode, WarpMode::Tones);
    assert_eq!(read.clip.params.seam_fade, 176);
}

#[test]
fn version_9_file_gets_version_10_defaults() {
    let mut project = Project::new();
    let track = project.add_midi_track("keys", None);
    project.add_scene("one");
    project.set_slot(
        track,
        0,
        Some(SlotModel::new(
            "clip",
            None,
            SlotClip::Midi(Arc::new(midi_clip())),
        )),
    );
    let (file, _) = ProjectFile::new(&project, transport(), None);
    // A file of version 9 has none of the new fields.
    let text = file
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 9")
        .replace(", muted: true", "")
        .replace(", velocity_range: -20", "")
        .replace(", release_velocity: 30", "")
        .replace(", loop_start: 960.0)", ")");
    assert!(!text.contains("muted"), "{text}");
    let read = ProjectFile::from_text(&text).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    let midi = loaded
        .project
        .slot(track, 0)
        .and_then(|s| s.clip.midi())
        .unwrap();
    assert_eq!(midi.loop_start(), 0.0);
    assert!(
        midi.notes()
            .iter()
            .all(|n| !n.muted && n.velocity_range == 0)
    );
    assert!(
        midi.notes()
            .iter()
            .all(|n| n.release_velocity == crate::DEFAULT_RELEASE)
    );
    assert_eq!(loaded.project.song().scale, None);
}

#[test]
fn version_3_midi_out_becomes_output_route() {
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 3,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 1, name: "out", midi: true, midi_out: true,
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                    (id: 2, name: "quiet", midi: true,
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
    );
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    let project = loaded.project;
    assert_eq!(
        project.track(TrackId(1)).unwrap().midi_output,
        Some(MidiOutputRoute::default())
    );
    assert_eq!(project.track(TrackId(2)).unwrap().midi_output, None);
    assert_eq!(project.track(TrackId(2)).unwrap().monitor, Monitor::Auto);
    assert!(loaded.midi_map.is_empty());
}

#[test]
fn version_1_track_with_instrument_becomes_midi_track() {
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 1,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 1, name: "audio", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                    (id: 2, name: "synth", instrument: Some((kind: Synth, params: [])),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
    );
    let file = ProjectFile::from_text(&text).unwrap();
    assert_eq!(file.version, FORMAT_VERSION);
    let project = file.into_project(None).project;
    assert!(!project.track(TrackId(1)).unwrap().is_midi());
    assert!(project.track(TrackId(2)).unwrap().is_midi());
    let zero = text.replace("version: 1", "version: 0");
    assert!(matches!(
        ProjectFile::from_text(&zero),
        Err(ProjectFileError::Version { found: 0, .. })
    ));
}

#[test]
fn version_4_sampler_sample_moves_to_sample_list() {
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 4,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 2, name: "sampler", midi: true,
                        instrument: Some((kind: Sampler, params: [], sample: Some("/s/hit.wav"))),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
    );
    let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
    assert_eq!(
        loaded.samples,
        [(TrackId(2), 0, PathBuf::from("/s/hit.wav"))]
    );
    let instrument = loaded
        .project
        .track(TrackId(2))
        .unwrap()
        .instrument
        .clone()
        .unwrap();
    assert_eq!(
        instrument.sample(0).and_then(|s| s.file.clone()),
        Some(PathBuf::from("/s/hit.wav"))
    );
}

#[test]
fn version_5_pad_output_to_return_becomes_pad_chain() {
    // Pad 2 (index 1) played to return track 1, which has an EQ (device 4).
    let mut params = vec![0.0; 16 * PAD_PARAMS + 1];
    params[PAD_PARAMS + PAD_OUTPUT] = 1.0;
    let params: Vec<String> = params.iter().map(|v| format!("{v:?}")).collect();
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 5,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                returns: [(id: 1, name: "FX", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                    devices: [(id: 4, kind: Eq, params: [], bypass: false)])],
                tracks: [
                    (id: 2, name: "drums", midi: true,
                        instrument: Some((kind: Drums, params: [{}])),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#,
        params.join(", ")
    );
    let project = ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None)
        .project;
    let instrument = project
        .track(TrackId(2))
        .unwrap()
        .instrument
        .as_ref()
        .unwrap();
    assert_eq!(instrument.params[PAD_PARAMS + PAD_OUTPUT], 1.0);
    let chain = instrument.pad_chain(1);
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].kind, DeviceKind::Eq);
    // The copy has a new ID, and the return track keeps its EQ.
    assert_eq!(chain[0].id, DeviceId(5));
    assert_eq!(project.device(DeviceId(4)).unwrap().kind, DeviceKind::Eq);
    assert!(instrument.pad_chain(0).is_empty());
}

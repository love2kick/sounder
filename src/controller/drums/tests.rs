use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

/// D-3: the use of the pads comes from all clips of the track, only from
/// the part of a clip that plays, and only for a drum machine.
#[test]
fn pad_use_reads_the_clips_of_the_track() {
    let mut controller = crate::controller::offline_controller();
    let kind = |kind| NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
    let track = controller
        .add_track(kind(InstrumentKind::Drums), None)
        .unwrap();
    let synth = controller
        .add_track(kind(InstrumentKind::Synth), None)
        .unwrap();
    controller.add_scene("one");
    controller.insert_midi_clip(track, 0, Some(1)).unwrap();
    let slot = ClipRef::Slot(track, 0);
    let hit = |start: f64, pad: u8| Note::new(start, 120.0, drums::FIRST_NOTE + pad, 100);
    let notes = vec![hit(0.0, 0), hit(960.0, 1), hit(0.0, 40)];
    controller.set_notes(slot, notes, "Notes").unwrap();
    let song = controller
        .insert_timeline_midi_clip(track, 0.0, 3_840.0)
        .unwrap();
    let clip = ClipRef::Timeline(song);
    let notes = vec![hit(0.0, 0), hit(2_880.0, 2)];
    controller.set_notes(clip, notes, "Notes").unwrap();

    let used = |controller: &Controller, open| controller.pad_use(track, open)[..4].to_vec();
    use PadUse::{None as No, Open, Other};
    assert_eq!(used(&controller, Some(slot)), [Open, Open, Other, No]);
    assert_eq!(used(&controller, Some(clip)), [Open, Other, Open, No]);
    assert_eq!(used(&controller, None), [Other, Other, Other, No]);
    let gone = ClipRef::Slot(synth, 0);
    assert_eq!(used(&controller, Some(gone)), [Other, Other, Other, No]);
    controller.trim_clip_end(song, 1_920.0).unwrap();
    assert_eq!(used(&controller, None), [Other, Other, No, No]);
    assert_eq!(controller.pad_use(synth, None), [No; PADS]);
    assert_eq!(controller.pad_lights(synth).lit, [false; PADS]);
}

/// D-2: the clip that a track plays, for the line of the clip editor.
#[test]
fn the_playing_clip_is_of_the_grid_or_of_the_arrangement() {
    use sounder_engine::{LaneStatus, Source};
    let mut controller = crate::controller::offline_controller();
    let drums = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums)));
    let track = controller.add_track(drums, None).unwrap();
    controller.add_scene("one");
    controller.insert_midi_clip(track, 0, Some(1)).unwrap();
    let song = controller
        .insert_timeline_midi_clip(track, 3_840.0, 3_840.0)
        .unwrap();
    assert_eq!(controller.playing_midi_clip(track), None, "nothing plays");
    let lane = |playing: Option<usize>, arrangement| LaneStatus {
        playing,
        arrangement,
        ..LaneStatus::default()
    };
    controller.report_lane_for_tests(track, lane(None, true));
    for (position, clip) in [(0.0, None), (4_000.0, Some(ClipRef::Timeline(song)))] {
        controller.settings.position = position;
        controller.report_source_for_tests(Source::Arrangement, true, position);
        assert_eq!(controller.playing_midi_clip(track), clip);
    }
    controller.report_lane_for_tests(track, lane(Some(0), false));
    controller.report_source_for_tests(Source::Grid, true, 4_000.0);
    let slot = Some(ClipRef::Slot(track, 0));
    assert_eq!(controller.playing_midi_clip(track), slot);
    controller.report_lane_for_tests(track, lane(None, false));
    assert_eq!(controller.playing_midi_clip(track), None);
}

#[test]
fn drum_track_has_pad_notes_and_steps_edit_clip() {
    let mut controller = crate::controller::offline_controller();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    let notes = controller.pad_notes(track).unwrap();
    assert_eq!(notes[0], 36);
    assert_eq!(notes[15], 51);
    controller.add_scene("one");
    controller.insert_midi_clip(track, 0, Some(1)).unwrap();
    let clip = ClipRef::Slot(track, 0);
    let (_, midi) = controller.midi_clip(clip).unwrap();
    assert_eq!(midi.steps().map(|s| s.count(midi.length())), Some(16));
    let settings = StepSettings::new(240.0);
    let step = sounder_model::Step::default();
    let written = settings.write(&[], 36, 2, Some(step), 3_840.0);
    controller
        .set_steps(clip, written, 3_840.0, settings.clone(), "Set step")
        .unwrap();
    let (_, midi) = controller.midi_clip(clip).unwrap();
    assert_eq!(midi.steps(), Some(&settings));
    assert_eq!(midi.notes()[0].start, 480.0);
    controller.undo().unwrap();
    let (_, midi) = controller.midi_clip(clip).unwrap();
    assert!(midi.notes().is_empty());
    assert!(
        controller
            .load_kit(track, Path::new("/no/such.sounderkit"))
            .is_err()
    );
}

#[test]
fn factory_kit_presets_load_the_kit_samples_and_a_saved_preset_keeps_them() {
    let mut controller = crate::controller::offline_controller();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    let owner = sounder_plugin::Owner::Instrument(track);
    let root = crate::presets::factory_root().unwrap();
    for name in ["Industrial", "Hardcore", "Electro", "Acoustic-ish"] {
        let preset = root.join(format!("builtin.drums/{name} kit.sounderpreset"));
        controller.load_preset(owner, &preset).unwrap();
        let kit = kit::read_kit(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("demo/kits/{}.sounderkit", name.to_lowercase())),
        )
        .unwrap();
        let samples = controller.pad_samples(track).unwrap();
        assert_eq!(samples, kit.samples, "{name}");
        assert!(samples.iter().flatten().all(|f| f.is_file()), "{name}");
        let instrument = controller.project.track(track).unwrap().instrument.as_ref();
        assert_eq!(instrument.unwrap().params[..PADS], kit.params[..PADS]);
    }
    // A preset state keeps the samples with paths relative to the preset folder.
    let state = controller.preset_state(owner).unwrap();
    let user = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/test-drum-preset-{}", std::process::id()));
    let preset = sounder_model::PluginPreset {
        plugin_id: "builtin.drums".into(),
        name: "Mine".into(),
        state: Some(state),
        rack: None,
        tags: Vec::new(),
    };
    let path = crate::presets::save(&user, &preset).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let saved = sounder_model::PluginPreset::from_ron(&text).unwrap();
    let saved = String::from_utf8(saved.state.unwrap()).unwrap();
    assert!(
        saved.contains("padsample 1 ../../../demo/audio/drums/"),
        "{saved}"
    );
    let kept = controller.pad_samples(track);
    controller.undo().unwrap();
    assert_ne!(controller.pad_samples(track), kept);
    controller.load_preset(owner, &path).unwrap();
    assert_eq!(controller.pad_samples(track), kept);
    std::fs::remove_dir_all(user).unwrap();
}

#[test]
fn note_repeat_is_on_for_one_midi_track() {
    let mut controller = crate::controller::offline_controller();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let first = controller
        .add_track(NewTrack::Midi(Some(drums.clone())), None)
        .unwrap();
    let second = controller
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    assert!(controller.set_note_repeat(audio, Some(240.0)).is_err());
    controller.set_note_repeat(first, Some(240.0)).unwrap();
    assert_eq!(controller.note_repeat(first), Some(240.0));
    controller.set_note_repeat(second, Some(120.0)).unwrap();
    assert_eq!(controller.note_repeat(first), None);
    assert_eq!(controller.note_repeat(second), Some(120.0));
    controller.set_note_repeat(second, None).unwrap();
    assert_eq!(controller.note_repeat(second), None);
}

fn drum_controller() -> (Controller, TrackId) {
    let mut controller = crate::controller::offline_controller();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    (controller, track)
}

/// D-1, D-3: a mute, a solo and "Clear all" are one undo step each, and no
/// one builds the graph again.
#[test]
fn pad_mutes_are_one_undo_step_each_without_a_new_graph() {
    let (mut c, track) = drum_controller();
    let depth = c.history_depth();
    c.sent.clear();
    c.set_pad_mute(track, 2, true).unwrap();
    c.set_pad_solo(track, 4, true).unwrap();
    c.set_pad_solo(track, 5, true).unwrap();
    c.set_pad_solo(track, 5, true).unwrap();
    assert_eq!(c.history_depth(), depth + 3, "the same state is no step");
    assert_eq!(c.sent.len(), 3, "{:?}", c.sent);
    assert!(c.sent.iter().all(|s| s.starts_with("SetInstrumentParam")));
    let mutes = c.pad_mutes(track).unwrap();
    assert!(mutes.muted[2] && mutes.soloed[4] && mutes.soloed[5]);
    c.clear_pad_mutes(track).unwrap();
    assert!(!c.pad_mutes(track).unwrap().any());
    assert_eq!(c.undo().unwrap(), "Clear pad mutes");
    assert_eq!(c.pad_mutes(track), Some(mutes));
    assert_eq!(c.undo().unwrap(), "Solo pad");
    assert!(!c.pad_mutes(track).unwrap().soloed[5]);
    assert!(c.set_pad_mute(track, PADS, true).is_err());
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    assert!(c.set_pad_mute(audio, 0, true).is_err());
    assert!(c.clear_pad_mutes(audio).is_err());
    assert_eq!(c.pad_mutes(audio), None);
}

/// D-4: a copied pad and a track preset keep the mutes. A kit, a preset
/// and a new instrument start with all pads on.
#[test]
fn pad_mutes_go_with_the_pad_and_not_with_a_kit() {
    let (mut c, track) = drum_controller();
    c.set_pad_mute(track, 1, true).unwrap();
    c.set_pad_solo(track, 1, true).unwrap();
    c.copy_pad((track, 1), (track, 7)).unwrap();
    let mutes = c.pad_mutes(track).unwrap();
    assert!(mutes.muted[7] && mutes.soloed[7]);
    assert_eq!(c.pad_notes(track).unwrap()[7], 43, "the note stays");
    let preset = c.project().track_preset(track).unwrap();
    let instrument = preset.tracks()[0].instrument.as_ref().unwrap();
    assert_eq!(PadMutes::of(&instrument.params), mutes);

    let folder = sounder_test_dir::TestDir::new("mutes");
    let path = folder.join("mine.sounderkit");
    c.save_kit(track, &path).unwrap();
    let saved = kit::read_kit(&path).unwrap().params;
    assert!(!PadMutes::of(&saved).any(), "a kit has no mutes");
    c.load_kit(track, &path).unwrap();
    assert!(!c.pad_mutes(track).unwrap().any());
    c.undo().unwrap();
    assert_eq!(c.pad_mutes(track), Some(mutes));
    let state = c
        .preset_state(sounder_plugin::Owner::Instrument(track))
        .unwrap();
    let state = String::from_utf8(state).unwrap();
    assert!(state.contains("Pad 2 Tune = ") && state.contains("Volume = "));
    assert!(!state.contains("Mute") && !state.contains("Solo"));
}

/// Phase 163: a kit, a preset, a copied pad, MIDI learn, automation and
/// undo have the end and the pitch envelope of a pad.
#[test]
fn the_end_and_the_pitch_envelope_are_everywhere() {
    use sounder_dsp::drums::{END, PITCH_AMOUNT, PITCH_TIME, VOLUME};
    use sounder_model::{AutomationTarget, LearnTarget};
    let (mut c, track) = drum_controller();
    let new = [(END, 0.5), (PITCH_AMOUNT, -12.0), (PITCH_TIME, 0.25)];
    let read = |c: &Controller, pad: usize| {
        let instrument = c.project().track(track).unwrap().instrument.as_ref();
        new.map(|(param, _)| instrument.unwrap().params[pad_param(pad, param)])
    };
    for (param, value) in new {
        c.set_instrument_param(track, pad_param(2, param), value)
            .unwrap();
    }
    c.copy_pad((track, 2), (track, 9)).unwrap();
    assert_eq!(read(&c, 9), [0.5, -12.0, 0.25]);
    c.undo().unwrap();
    assert_eq!(read(&c, 9), [1.0, 0.0, 0.1]);

    let folder = sounder_test_dir::TestDir::new("ends");
    let path = folder.join("mine.sounderkit");
    c.save_kit(track, &path).unwrap();
    let state = c
        .preset_state(sounder_plugin::Owner::Instrument(track))
        .unwrap();
    let state = String::from_utf8(state).unwrap();
    assert!(state.contains("Pad 3 End = 0.5"), "{state}");
    assert!(state.contains("Pad 3 Pitch envelope = -12"));
    for (param, _) in new {
        let default = drums::params()[pad_param(2, param)].default;
        c.set_instrument_param(track, pad_param(2, param), default)
            .unwrap();
    }
    c.load_kit(track, &path).unwrap();
    assert_eq!(read(&c, 2), [0.5, -12.0, 0.25]);
    // A kit of an older version has none of them.
    let mut kit = kit::read_kit(&path).unwrap();
    kit.params.truncate(VOLUME + 1);
    kit::write_kit(&path, &kit).unwrap();
    c.load_kit(track, &path).unwrap();
    assert_eq!(read(&c, 2), [1.0, 0.0, 0.1]);

    let end = pad_param(2, END);
    c.apply_control(LearnTarget::Instrument(track, end), 0);
    assert_eq!(read(&c, 2)[0], 0.0);
    let info = c
        .target_info(track, AutomationTarget::Instrument(end))
        .unwrap();
    assert!(info.label.param.ends_with("Pad 3 End"), "{info:?}");
    assert_eq!(info.scale.format(1.0), "100 %");
}

/// D-4: the mutes are parameters, so MIDI learn, a computer key and
/// automation work, and a lane shows On and Off.
#[test]
fn midi_learn_and_automation_reach_a_pad_mute() {
    use sounder_model::{AutomationTarget, LearnTarget};
    let (mut c, track) = drum_controller();
    let target = LearnTarget::Instrument(track, mute_param(3));
    for (value, on) in [(127, true), (0, false), (64, true)] {
        c.apply_control(target, value);
        assert_eq!(c.pad_mutes(track).unwrap().muted[3], on, "{value}");
    }
    let info = c
        .target_info(track, AutomationTarget::Instrument(mute_param(3)))
        .unwrap();
    assert!(info.label.param.ends_with("Pad 4 Mute"), "{info:?}");
    assert_eq!(info.scale.format(1.0), "On");
    assert_eq!(info.scale.format(0.0), "Off");
}

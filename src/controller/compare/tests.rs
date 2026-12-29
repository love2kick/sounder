//! Tests of the A/B compare and of "Mutate".

use std::path::{Path, PathBuf};

use sounder_dsp::param::Unit;
use sounder_engine::{Engine, InstrumentKind, TrackId};
use sounder_model::RackOwner;
use sounder_test_dir::TestDir;
use sounder_test_plugins::SINE_ID;

use super::super::mods::ModOwner;
use super::super::save_drift_tests::controller;
use super::super::{InstrumentChoice, NewTrack, NoticeKind};
use super::*;

/// The sample rate of the plugins that the tests start.
const RATE: u32 = 48_000;

fn infos() -> Vec<ParamInfo> {
    vec![
        ParamInfo::linear("Cutoff", 0.0, 100.0, 50.0, Unit::None),
        ParamInfo::linear("Volume", -48.0, 6.0, 0.0, Unit::Decibels),
        ParamInfo::stepped("Wave", &["Saw", "Square"], 0),
        ParamInfo::linear("Osc 2 coarse", -24.0, 24.0, 0.0, Unit::None),
    ]
}

#[test]
fn mutate_moves_only_free_continuous_values_within_the_amount() {
    let infos = infos();
    let values = [50.0, 0.0, 1.0, 7.0];
    for seed in 1..50 {
        let changes = mutation(&infos, &values, 0.1, seed);
        assert!(changes.iter().all(|(index, _)| *index == 0), "{changes:?}");
        for (_, value) in changes {
            assert!((value - 50.0).abs() <= 10.0 + 1e-4, "{value}");
        }
    }
    // The same seed gives the same steps, another seed other steps.
    assert_eq!(
        mutation(&infos, &values, 0.5, 7),
        mutation(&infos, &values, 0.5, 7)
    );
    assert_ne!(
        mutation(&infos, &values, 0.5, 7),
        mutation(&infos, &values, 0.5, 8)
    );
    // No amount, no change.
    assert!(mutation(&infos, &values, 0.0, 3).is_empty());
}

/// Play the project for some blocks without an audio device: the plugins start
/// and take the values of the project.
fn start(c: &mut Controller) {
    let (mut engine, _handle) = Engine::new(RATE as f32, &c.settings);
    engine.set_graph(c.compile_graph(RATE));
    let mut block = vec![0.0; 512 * 2];
    for _ in 0..4 {
        engine.process(&mut block, 2);
        c.handle_plugins();
    }
}

/// Add a MIDI track with `choice` and start its plugin.
fn track(c: &mut Controller, choice: InstrumentChoice) -> TrackId {
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    start(c);
    track
}

/// Add an instrument rack with a Sounder Patch in its first chain. Give the owner of the patch.
fn chain_patch(c: &mut Controller) -> Owner {
    let track = track(c, InstrumentChoice::Builtin(InstrumentKind::Rack));
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Patch))
        .unwrap();
    let rack = c.project.rack(RackOwner::Instrument(track)).unwrap();
    Owner::Chain(rack.chain_patch_id(0).unwrap())
}

/// One project for each owner that can have an A/B compare: the synths of
/// Sounder, a patch on a track and in a chain, the synth plugins and a foreign plugin.
fn all_owners() -> Vec<(Controller, Owner)> {
    let builtin = [
        InstrumentKind::Synth,
        InstrumentKind::Synth2,
        InstrumentKind::Patch,
    ]
    .map(InstrumentChoice::Builtin);
    let plugins = [
        sounder_supernova::ID,
        sounder_mono::ID,
        sounder_mdrc::ID,
        sounder_fm6::ID,
        sounder_workstation::ID,
        SINE_ID,
    ]
    .map(|id| InstrumentChoice::Plugin(id.into()));
    let mut all: Vec<_> = (builtin.into_iter().chain(plugins))
        .map(|choice| {
            let mut c = controller();
            c.stop_autosave();
            let track = track(&mut c, choice);
            (c, Owner::Instrument(track))
        })
        .collect();
    let mut c = controller();
    c.stop_autosave();
    let owner = chain_patch(&mut c);
    all.push((c, owner));
    all
}

/// Give the index and the description of the first knob of `owner`.
fn knob(c: &Controller, owner: Owner) -> (usize, ParamInfo) {
    let infos = match owner {
        Owner::Instrument(track) => {
            instrument_model_params(c.project.track(track).unwrap().instrument.as_ref().unwrap())
        }
        Owner::Chain(id) | Owner::Device(id) => {
            instrument_params(c.project.chain_instrument(id).unwrap().kind)
        }
    };
    let index = infos.iter().position(|i| i.steps.is_empty()).unwrap();
    (index, infos[index])
}

/// Turn the first knob of `owner` to `position` (0 to 1).
fn turn(c: &mut Controller, owner: Owner, position: f32) {
    let (index, info) = knob(c, owner);
    let value = info.from_normalized(position);
    match owner {
        Owner::Instrument(track) => c.set_instrument_param(track, index, value).unwrap(),
        Owner::Chain(id) | Owner::Device(id) => c.set_device_param(id, index, value).unwrap(),
    };
    start(c);
}

/// Give the position of the first knob of `owner` in percent.
fn at(c: &Controller, owner: Owner) -> i32 {
    let (index, info) = knob(c, owner);
    let value = c.plugin_params(owner).unwrap()[index];
    (info.to_normalized(value) * 100.0).round() as i32
}

/// A plays 80 % and B plays 20 %, which plays now.
fn two_sides(c: &mut Controller, owner: Owner) {
    turn(c, owner, 0.8);
    c.compare_select(owner, true).unwrap();
    turn(c, owner, 0.2);
}

/// Open the project file `path` in another Sounder.
fn open(path: &Path) -> Controller {
    let mut c = controller();
    c.stop_autosave();
    c.open_project(path).unwrap();
    start(&mut c);
    c
}

/// Save the project as `name` in `folder`.
fn save(c: &mut Controller, folder: &TestDir, name: &str) -> PathBuf {
    c.save_project(Some(folder.join(name))).unwrap()
}

#[test]
fn both_sides_and_the_letter_survive_the_file_for_each_owner() {
    let folder = TestDir::new("compare-file");
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        let path = save(&mut c, &folder, "song");
        assert!(!c.is_dirty(), "{owner:?}");
        let mut opened = open(&path);
        assert!(!opened.is_dirty(), "{owner:?}");
        assert!(opened.compare_b(owner), "{owner:?}");
        assert_eq!(at(&opened, owner), 20, "{owner:?}");
        opened.compare_select(owner, false).unwrap();
        assert_eq!((at(&opened, owner), opened.compare_b(owner)), (80, false));
        assert!(opened.is_dirty());
        // The way back gives the saved project again.
        opened.compare_select(owner, true).unwrap();
        assert_eq!(at(&opened, owner), 20);
        opened.store_plugin_states();
        // Else the check keeps its last answer for 500 ms.
        opened.forget_dirty_check();
        assert!(!opened.is_dirty(), "{owner:?}");
    }
}

#[test]
fn equal_sides_write_nothing_and_are_no_change() {
    let folder = TestDir::new("compare-equal");
    for (mut c, owner) in all_owners() {
        turn(&mut c, owner, 0.8);
        let path = save(&mut c, &folder, "song");
        let text = std::fs::read_to_string(&path).unwrap();
        for mut c in [c, open(&path)] {
            let step = c.undo_label().map(str::to_owned);
            c.compare_select(owner, true).unwrap();
            assert!(c.compare_b(owner));
            assert!(!c.is_dirty(), "{owner:?}");
            c.compare_select(owner, false).unwrap();
            assert!(!c.is_dirty(), "{owner:?}");
            assert_eq!(c.undo_label(), step.as_deref());
            c.compare_select(owner, true).unwrap();
            c.save_project(None).unwrap();
            let again = std::fs::read_to_string(&path).unwrap();
            assert_eq!(again, text, "{owner:?}");
        }
    }
}

/// Undo and redo take the letter and the other side along.
#[test]
fn undo_and_redo_change_the_sound_and_the_letter_together() {
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        c.compare_select(owner, false).unwrap();
        assert_eq!(c.undo_label(), Some("A/B compare: A"));
        c.undo().unwrap();
        start(&mut c);
        assert_eq!((at(&c, owner), c.compare_b(owner)), (20, true), "{owner:?}");
        c.redo().unwrap();
        start(&mut c);
        assert_eq!((at(&c, owner), c.compare_b(owner)), (80, false));
        c.compare_select(owner, true).unwrap();
        assert_eq!(at(&c, owner), 20, "{owner:?}");
    }
}

#[test]
fn a_copy_to_the_other_side_is_one_undo_step() {
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        c.compare_copy(owner).unwrap();
        assert_eq!(c.undo_label(), Some("Copy B to A"));
        c.compare_copy(owner).unwrap();
        turn(&mut c, owner, 0.5);
        c.compare_select(owner, false).unwrap();
        assert_eq!(at(&c, owner), 20, "{owner:?}");
        c.undo().unwrap();
        c.undo().unwrap();
        // The second copy changed nothing: this step is the first one.
        assert_eq!(c.undo().unwrap(), "Copy B to A");
        start(&mut c);
        c.compare_select(owner, false).unwrap();
        assert_eq!(at(&c, owner), 80, "{owner:?}");
    }
}

#[test]
fn a_copy_of_a_track_has_its_own_sides_and_a_move_keeps_them() {
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        let first = c.project.tracks()[0].id;
        let copy = c.duplicate_track(first).unwrap();
        start(&mut c);
        let of_copy = match owner {
            Owner::Instrument(_) => Owner::Instrument(copy),
            _ => {
                let rack = c.project.rack(RackOwner::Instrument(copy)).unwrap();
                Owner::Chain(rack.chain_patch_id(0).unwrap())
            }
        };
        c.project.move_track(copy, 0);
        assert!(c.compare_b(of_copy));
        c.compare_select(of_copy, false).unwrap();
        turn(&mut c, of_copy, 0.5);
        assert_eq!((at(&c, of_copy), at(&c, owner)), (50, 20), "{owner:?}");
        c.compare_select(owner, false).unwrap();
        assert_eq!(at(&c, owner), 80, "{owner:?}");
        // "Copy instrument" takes both sides too.
        let to = track(&mut c, InstrumentChoice::Builtin(InstrumentKind::Synth));
        c.copy_instrument(copy, to).unwrap();
        let count = |c: &Controller| format!("{:?}", c.project).matches("Compare {").count();
        assert_eq!(count(&c), 3);
    }
}

#[test]
fn another_instrument_has_no_side_of_the_old_one() {
    let mut c = controller();
    let synth = track(&mut c, InstrumentChoice::Builtin(InstrumentKind::Synth));
    let owner = Owner::Instrument(synth);
    two_sides(&mut c, owner);
    // A new synth, no instrument, the change into Synth v2, a removed track.
    let new = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    c.set_instrument(synth, Some(new)).unwrap();
    assert!(c.compare(owner).is_none());
    c.undo().unwrap();
    assert!(c.compare_b(owner));
    c.set_instrument(synth, None).unwrap();
    assert!(c.compare_select(owner, false).is_ok() && !c.compare_b(owner));
    assert!(c.compare_select(owner, true).is_err());
    c.undo().unwrap();
    c.convert_synth(synth).unwrap();
    assert!(c.compare(owner).is_none());
    c.undo().unwrap();
    c.remove_track(synth).unwrap();
    assert!(!c.compare_b(owner));
    c.undo().unwrap();
    c.compare_select(owner, false).unwrap();
    assert_eq!(at(&c, owner), 80);
    // The instrument of a chain.
    let owner = chain_patch(&mut c);
    two_sides(&mut c, owner);
    let rack = c.project.tracks()[1].id;
    c.set_chain_instrument(rack, 0, Some(InstrumentKind::Synth))
        .unwrap();
    assert!(c.compare(owner).is_none());
    c.undo().unwrap();
    c.compare_select(owner, false).unwrap();
    assert_eq!(at(&c, owner), 80);
    // An effect has no A/B compare.
    let effect = Owner::Device(DeviceId(1));
    assert!(c.compare_select(effect, true).is_err());
    assert!(c.compare_copy(effect).is_err());
}

/// A preset goes into the side that plays. A preset file has no other side.
#[test]
fn presets_change_one_side_and_keep_none() {
    let folder = TestDir::new("compare-preset");
    for (mut c, owner) in all_owners() {
        turn(&mut c, owner, 0.5);
        let preset = sounder_model::PluginPreset {
            plugin_id: c.preset_id(owner).unwrap(),
            name: "Half".into(),
            state: Some(c.preset_state(owner).unwrap()),
            rack: None,
            tags: Vec::new(),
        };
        let path = crate::presets::save(&folder, &preset).unwrap();
        two_sides(&mut c, owner);
        c.load_preset(owner, &path).unwrap();
        start(&mut c);
        assert_eq!((at(&c, owner), c.compare_b(owner)), (50, true), "{owner:?}");
        let first = c.project.tracks()[0].id;
        let track = c.write_track_preset(first, "Track", &folder).unwrap();
        let text = std::fs::read_to_string(track).unwrap();
        assert!(!text.contains("compare: "), "{owner:?}");
        c.compare_select(owner, false).unwrap();
        assert_eq!(at(&c, owner), 80, "{owner:?}");
    }
}

#[test]
fn an_autosave_gives_back_both_sides() {
    let folder = TestDir::new("compare-autosave");
    for (mut c, owner) in all_owners() {
        let path = save(&mut c, &folder, "song");
        two_sides(&mut c, owner);
        c.autosave_now();
        let autosave = crate::project_io::autosave_path(Some(&path));
        assert!(autosave.exists());
        let mut recovered = controller();
        recovered.stop_autosave();
        recovered.set_recovery(Some(autosave));
        recovered.recover().unwrap();
        start(&mut recovered);
        assert!(recovered.compare_b(owner), "{owner:?}");
        recovered.compare_select(owner, false).unwrap();
        assert_eq!(at(&recovered, owner), 80, "{owner:?}");
        c.remove_autosave();
    }
}

/// A Sounder synth with an old state in the project: the text of the check
/// for changes has the other side before a save asks the plugin for its state.
#[test]
fn an_edit_makes_the_sides_different_before_the_plugin_gives_its_state() {
    let mut c = controller();
    let track = track(&mut c, InstrumentChoice::Plugin(sounder_mono::ID.into()));
    two_sides(&mut c, Owner::Instrument(track));
    assert!(c.project_file_text().contains("compare: "));
}

#[test]
fn a_missing_plugin_keeps_both_sides() {
    let folder = TestDir::new("compare-missing");
    let mut c = controller();
    let track = track(&mut c, InstrumentChoice::Plugin(SINE_ID.into()));
    let owner = Owner::Instrument(track);
    two_sides(&mut c, owner);
    let path = save(&mut c, &folder, "song");
    let text = std::fs::read_to_string(&path).unwrap();
    // This Sounder does not know the plugin.
    let mut other = crate::controller::offline_controller();
    other.stop_autosave();
    other.open_project(&path).unwrap();
    start(&mut other);
    assert!(other.compare_select(owner, false).is_err());
    assert!(other.compare_copy(owner).is_err());
    assert!(other.compare_b(owner) && !other.is_dirty());
    other.save_project(None).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

/// Give the length of the bracket at the start of the RON text `text`.
fn bracket_length(text: &str) -> usize {
    let (mut depth, mut in_string, mut escape) = (0, false, false);
    for (index, c) in text.char_indices() {
        match c {
            _ if escape => escape = false,
            '\\' => escape = true,
            '"' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return index + 1;
                }
            }
            _ => {}
        }
    }
    panic!("no end of the bracket")
}

/// A state that the synth cannot read goes away with a message. The project
/// opens with the sound that plays.
#[test]
fn a_damaged_side_opens_without_it_and_tells_it() {
    let folder = TestDir::new("compare-damaged");
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        let path = save(&mut c, &folder, "song");
        let text = std::fs::read_to_string(&path).unwrap();
        let part = "compare: ";
        let start_of = text.find("compare: (").unwrap() + part.len();
        let end = start_of + bracket_length(&text[start_of..]);
        // A part of a wrong form, and a text that is no state of a synth.
        for damage in ["(b: \"yes\")", "(text: Some(\"Cutoff is high\"))"] {
            let damaged = format!("{}{damage}{}", &text[..start_of], &text[end..]);
            std::fs::write(&path, damaged).unwrap();
            let mut opened = open(&path);
            let foreign = (opened.plugin_ref(owner)).is_some_and(|p| p.id == SINE_ID)
                && damage.contains("high");
            let told = opened.notices.iter().any(|n| {
                n.kind == NoticeKind::Error
                    && n.text.contains("A/B compare")
                    && n.text.contains("damaged")
            });
            assert_eq!(told, !foreign, "{owner:?} {damage}");
            assert_eq!(opened.compare(owner).is_none(), !foreign, "{owner:?}");
            assert_eq!(at(&opened, owner), 20, "{owner:?}");
            assert!(!opened.compare_b(owner) && !opened.is_dirty());
        }
    }
}

/// A file from before the A/B part opens without a compare, and its text
/// stays the same.
#[test]
fn an_old_file_has_no_compare() {
    let folder = TestDir::new("compare-old");
    for (mut c, owner) in all_owners() {
        turn(&mut c, owner, 0.8);
        let path = save(&mut c, &folder, "song");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("compare: "));
        let mut opened = open(&path);
        assert!(
            opened.compare(owner).is_none()
                && opened.notices.iter().all(|n| n.kind != NoticeKind::Error)
        );
        opened.save_project(None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

/// The project file with both sides and without the other side: the lengths in bytes.
fn lengths(c: &mut Controller) -> (usize, usize) {
    c.store_plugin_states();
    let with = c.project_file_text().len();
    c.project.retain_compares(|_, _, _| false);
    (with, c.project_file_text().len())
}

/// The wavetable that only the hidden side uses survives the file and
/// "Collect". The file grows by the text of the other side only.
#[test]
fn a_hidden_wavetable_survives_collect() {
    let folder = TestDir::new("compare-table");
    let mut c = controller();
    c.stop_autosave();
    let track = track(&mut c, InstrumentChoice::Builtin(InstrumentKind::Synth2));
    let (owner, place) = (Owner::Instrument(track), ModOwner::Track(track));
    let samples = (0..2_048 * 16).map(|i| (i as f32 * 0.37).sin()).collect();
    let table = sounder_core::wave::TableData::new("Mine", samples).unwrap();
    c.set_wavetable(place, 0, Some(table)).unwrap();
    let table = c.waves(place).unwrap().into_owned();
    c.compare_select(owner, true).unwrap();
    c.set_wavetable(place, 0, None).unwrap();
    let path = c.collect_and_save(folder.join("copy/song")).unwrap();
    let mut opened = open(&path);
    assert!(opened.waves(place).unwrap().is_empty());
    opened.compare_select(owner, false).unwrap();
    assert_eq!(*opened.waves(place).unwrap(), table);
    opened.undo().unwrap();
    let state = opened.compare(owner).unwrap().other.as_ref().unwrap().len();
    let (with, without) = lengths(&mut opened);
    // Each line end and each quote needs one more byte in the file.
    assert!(
        with - without < state + state / 20 + 200,
        "{with} {without}"
    );
}

/// The samples in the state of a sample synth, and the values of each other
/// synth: the file grows by the text of one state.
#[test]
fn the_file_grows_by_one_state() {
    use sounder_core::zones::{EmbeddedSample, ZoneDef, ZoneMap};
    for (mut c, owner) in all_owners() {
        two_sides(&mut c, owner);
        let state = c.compare(owner).unwrap().other.as_ref().unwrap().len();
        let (with, without) = lengths(&mut c);
        assert!(with - without < state * 3 / 2 + 200, "{with} {without}");
    }
    let mut c = controller();
    let track = track(
        &mut c,
        InstrumentChoice::Plugin(sounder_workstation::ID.into()),
    );
    let owner = Owner::Instrument(track);
    let map = ZoneMap {
        zones: vec![ZoneDef {
            data: Some(EmbeddedSample {
                rate: 48_000.0,
                frames: vec![1_234; 500_000],
            }),
            ..ZoneDef::default()
        }],
    };
    c.set_zones(ModOwner::Track(track), map.clone()).unwrap();
    two_sides(&mut c, owner);
    let state = c.compare(owner).unwrap().other.as_ref().unwrap().len();
    assert!(state > 1_000_000);
    c.compare_select(owner, false).unwrap();
    assert_eq!(c.zones(ModOwner::Track(track)).unwrap(), map.normalized());
    let (with, without) = lengths(&mut c);
    assert!(with - without < state + state / 20, "{with} {without}");
}

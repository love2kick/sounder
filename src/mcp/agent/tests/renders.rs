//! Renders, stems, variants and exports.

use super::*;
use crate::console::{self, ConsoleCommand, ProjectCommand};
use crate::mcp::ears::files::{AGENT_FOLDER, FRESH, RENDER_FOLDER, remove_old_files};
use crate::mcp::paths::agent_dir;
use sounder_engine::{ChannelParam, ChannelTarget};
use std::path::Path;
use std::time::SystemTime;

/// D104: a console `export` answers when the file is done.
#[test]
fn console_export_answers_when_the_file_is_done() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let name = format!("console-export-{}.wav", std::process::id());
    let answer = json_of(call(
        &mut agent,
        &mut c,
        "console",
        json!({ "line": format!("export {name}") }),
    ));
    let file = agent_dir().join(&name);
    assert!(answer.as_str().unwrap().starts_with("Exported"), "{answer}");
    assert!(file.is_file(), "{}", file.display());
    let temporary = std::fs::read_dir(agent_dir()).unwrap().flatten().any(|e| {
        e.file_name()
            .to_string_lossy()
            .contains(&format!("{name}."))
    });
    assert!(!temporary);
    std::fs::remove_file(file).unwrap();
    assert!(c.export_progress().is_none());

    // The console of a person: the export runs in the background, and
    // Sounder waits for its end before it stops.
    let dir = sounder_test_dir::TestDir::new("wait-export");
    let file = dir.join("song.wav");
    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        console::parse(&format!("export {}", file.display()))
    else {
        panic!("export parses");
    };
    c.start_export(request).unwrap();
    c.wait_export(false);
    assert!(c.export_progress().is_none());
    assert!(file.is_file());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn render_diff_of_a_bypassed_device_gives_its_change_and_keeps_the_project() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let added = json_of(call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:eq", "track": 1 }),
    ));
    let eq = added["new_devices"][0]["device"].as_u64().unwrap();
    for (param, value) in [("Low freq", "500 Hz"), ("Low gain", "12 dB")] {
        call(
            &mut agent,
            &mut c,
            "param_set",
            json!({ "device": eq, "param": param, "value": value }),
        );
    }
    let depth = c.history_depth();
    let answer = call(
        &mut agent,
        &mut c,
        "render_diff",
        json!({ "range": "1-1", "bypass_device": eq }),
    );
    assert!(
        matches!(&answer, Answer::Pictures(_, pictures) if pictures.len() == 1),
        "{answer:?}"
    );
    let diff = json_of(answer);
    let bands = diff["difference"]["bands_db"].as_array().unwrap();
    let bass = bands
        .iter()
        .find(|b| b["band"] == "bass 60-250 Hz")
        .unwrap();
    // The A notes (110 Hz to 440 Hz) get the low shelf of the EQ.
    assert!(bass["db"].as_f64().unwrap() > 3.0, "{diff}");
    assert!(
        diff["difference"]["loudness_lu"].as_f64().unwrap() > 0.5,
        "{diff}"
    );
    assert!(
        diff["summary"].as_str().unwrap().starts_with("Louder"),
        "{diff}"
    );
    // The copy had the bypass: the project of the person did not change.
    assert_eq!(c.history_depth(), depth);
    assert!(!c.project().device(DeviceId(eq as u32)).unwrap().bypass);
    let undo = json_of(call(
        &mut agent,
        &mut c,
        "render_diff",
        json!({ "range": "1-1", "undo_steps": 1 }),
    ));
    assert!(
        undo["compared"]
            .as_str()
            .unwrap()
            .contains("Agent: param_set"),
        "{undo}"
    );
    let none = call(&mut agent, &mut c, "render_diff", json!({ "range": "1-1" }));
    assert!(matches!(none, Answer::Error(_)), "{none:?}");
}

/// Phase 95: three values of an EQ gain in one call, on copies.
#[test]
fn render_variants_compares_values_without_a_change() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let added = json_of(call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:eq", "track": 1 }),
    ));
    let eq = added["new_devices"][0]["device"].as_u64().unwrap();
    call(
        &mut agent,
        &mut c,
        "param_set",
        json!({ "device": eq, "param": "Low freq", "value": "500 Hz" }),
    );
    let depth = c.history_depth();
    let before = c
        .project()
        .device(DeviceId(eq as u32))
        .unwrap()
        .params
        .clone();
    let answer = call(
        &mut agent,
        &mut c,
        "render_variants",
        json!({ "range": "1-2", "change": "param", "device": eq, "param": "Low gain",
                "values": ["0 dB", "6 dB", "12 dB"] }),
    );
    let Answer::Pictures(value, pictures) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(pictures.len(), 1);
    let variants = value["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 3, "{value}");
    let lu = |i: usize| variants[i]["vs_now"]["loudness_lu"].as_f64().unwrap();
    // The EQ is flat now: 0 dB is the current state.
    assert!(lu(0).abs() < 0.1, "{value}");
    assert!(lu(1) > 0.5 && lu(2) > lu(1), "{value}");
    // The old name in the call finds the parameter; the answer has its name.
    assert!(
        variants[0]["label"]
            .as_str()
            .unwrap()
            .contains("Point 1 gain")
    );
    assert!(variants[2]["track_audible_percent"].as_f64().unwrap() > 0.0);
    assert!(
        value["summary"]
            .as_str()
            .unwrap()
            .contains("did not change")
    );
    assert_eq!(c.history_depth(), depth);
    assert_eq!(
        c.project().device(DeviceId(eq as u32)).unwrap().params,
        before
    );
    // A volume change, and an incorrect input.
    let volume = json_of(call(
        &mut agent,
        &mut c,
        "render_variants",
        json!({ "range": "1-2", "change": "volume", "track": 2,
                "values": [-12, "0 dB"], "images": false }),
    ));
    let quieter = volume["variants"][0]["vs_now"]["loudness_lu"]
        .as_f64()
        .unwrap();
    assert!(quieter < -1.0, "{volume}");
    assert_eq!(c.project().track(TrackId(2)).unwrap().channel.volume, 1.0);
    let one = call(
        &mut agent,
        &mut c,
        "render_variants",
        json!({ "change": "volume", "track": 2, "values": [0] }),
    );
    assert!(matches!(one, Answer::Error(_)), "{one:?}");
}

/// D99: a volume variant moves the volume automation, and a change
/// without an effect gives a note.
#[test]
fn render_variants_moves_volume_automation_and_tells_about_no_effect() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    call(
        &mut agent,
        &mut c,
        "automation_write",
        json!({ "owner": "2", "target": "volume",
                "points": [{ "beat": 0.0, "value": 1.0 }, { "beat": 8.0, "value": 1.0 }] }),
    );
    let volume = json_of(call(
        &mut agent,
        &mut c,
        "render_variants",
        json!({ "range": "1-2", "change": "volume", "track": 2,
                "values": [-12, "0 dB"], "images": false }),
    ));
    let lu = |i: usize| {
        volume["variants"][i]["vs_now"]["loudness_lu"]
            .as_f64()
            .unwrap()
    };
    assert!(lu(0) < -1.0, "{volume}");
    assert!(lu(1).abs() < 0.1, "{volume}");
    assert!(
        volume["note"]
            .as_str()
            .unwrap()
            .contains("automation points"),
        "{volume}"
    );
    let lane = &c.project().track(TrackId(2)).unwrap().automation[0];
    assert_eq!(lane.envelope.points()[0].value, 1.0);

    // A bypassed EQ: no gain value changes the sound.
    let added = json_of(call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:eq", "track": 1 }),
    ));
    let eq = added["new_devices"][0]["device"].as_u64().unwrap();
    call(
        &mut agent,
        &mut c,
        "device_bypass",
        json!({ "device": eq, "bypass": true }),
    );
    let none = json_of(call(
        &mut agent,
        &mut c,
        "render_variants",
        json!({ "range": "1-2", "change": "param", "device": eq, "param": "Low gain",
                "values": ["6 dB", "12 dB"], "images": false }),
    ));
    assert!(
        none["note"].as_str().unwrap().contains("no effect"),
        "{none}"
    );
    assert!(
        !volume["note"].as_str().unwrap().contains("no effect"),
        "{volume}"
    );
}

/// Phase 95: a stem whose tracks did not change comes from the cache.
#[test]
fn stems_of_unchanged_tracks_come_from_the_render_cache() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let files = |agent: &mut Agent, c: &mut Controller| -> Vec<String> {
        let render = json_of(call(
            agent,
            c,
            "render",
            json!({ "range": "1-2", "stems": "leaf" }),
        ));
        render["stems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["file"].as_str().unwrap().to_owned())
            .collect()
    };
    let first = files(&mut agent, &mut c);
    assert_eq!(first, files(&mut agent, &mut c));
    call(
        &mut agent,
        &mut c,
        "track_set",
        json!({ "track": 2, "volume_db": -6 }),
    );
    let changed = files(&mut agent, &mut c);
    assert_eq!(changed[0], first[0]);
    assert_ne!(changed[1], first[1]);
}

#[test]
fn stems_add_up_and_a_track_render_plays_only_that_track() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let solo_before = c.project().tracks()[0].channel.solo;
    let answer = json_of(call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "1-2", "tail_seconds": 0, "stems": true }),
    ));
    let stems = answer["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 2, "{answer}");
    // The first track plays in bar 1 only, the second in bar 2 only:
    // both have about the same share.
    for stem in stems {
        let share = stem["share_percent"].as_f64().unwrap();
        assert!((20.0..80.0).contains(&share), "{answer}");
    }
    assert_eq!(c.project().tracks()[0].channel.solo, solo_before);
    let one = json_of(call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "2-2", "tail_seconds": 0, "track": 1 }),
    ));
    // Track 1 has no note in bar 2.
    let peak = one["files"][0]["analysis"]["peak_dbfs"].as_f64().unwrap();
    assert!(peak < -60.0, "{one}");
    let bad = call(&mut agent, &mut c, "render", json!({ "track": 99 }));
    assert!(matches!(bad, Answer::Error(_)), "{bad:?}");
}

#[test]
fn an_agent_render_goes_to_the_agent_folder_and_changes_nothing_in_the_window() {
    let dir = sounder_test_dir::TestDir::new("agent-folder");
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let track = c.project().tracks()[0].id;
    c.set_channel(ChannelTarget::Track(track), ChannelParam::Solo(true))
        .unwrap();
    c.save_project(Some(dir.join("song.sounder"))).unwrap();
    let depth = c.history_depth();
    let position = c.settings().position;
    let answer = call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "1-1", "tail_seconds": 0 }),
    );
    let Answer::Json(value) = answer else {
        panic!("{answer:?}");
    };
    let file = value["files"][0]["file"].as_str().unwrap().to_owned();
    assert!(
        Path::new(&file).starts_with(dir.join(AGENT_FOLDER).join(RENDER_FOLDER)),
        "{file}"
    );
    // The render works on a copy: no undo step, the solo and the play
    // position of the person stay.
    assert_eq!(c.history_depth(), depth);
    assert!(c.project().track(track).unwrap().channel.solo);
    assert_eq!(c.settings().position, position);
    assert_eq!(agent.renders_running(), 0);
}

#[test]
fn old_renders_are_removed_and_other_files_stay() {
    let dir = sounder_test_dir::TestDir::new("agent-renders");
    for n in 0..25 {
        std::fs::write(dir.join(format!("render-100-{n:02}.wav")), b"").unwrap();
    }
    std::fs::write(dir.join("my mix.wav"), b"").unwrap();
    // Another render can read its new files now.
    remove_old_files(&dir, "render-", ".wav", 19);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 26);
    let old = SystemTime::now() - 2 * FRESH;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let file = std::fs::File::options()
            .write(true)
            .open(entry.unwrap().path())
            .unwrap();
        file.set_modified(old).unwrap();
    }
    remove_old_files(&dir, "render-", ".wav", 19);
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 20);
    assert!(names.contains(&"my mix.wav".to_owned()));
    assert!(names.contains(&"render-100-24.wav".to_owned()));
    assert!(!names.contains(&"render-100-05.wav".to_owned()));
}

/// D242: a render of a bar in the middle of a long note was silent.
#[test]
fn a_render_of_a_bar_inside_a_long_note_plays_the_note() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let track = json_of(call(
        &mut agent,
        &mut c,
        "track_add",
        json!({ "kind": "midi" }),
    ));
    let clip = json_of(call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track["track"], "bar": 1, "bars": 4 }),
    ));
    let notes = json!([{ "pitch": 57, "start": 0, "length": 16 }]);
    let args = json!({ "clip": clip["clip"], "notes": notes });
    json_of(call(&mut agent, &mut c, "notes_write", args));
    let range = json!({ "range": "3-3", "tail_seconds": 0 });
    let answer = json_of(call(&mut agent, &mut c, "render", range));
    let peak = answer["files"][0]["analysis"]["peak_dbfs"]
        .as_f64()
        .unwrap();
    assert!(peak > -40.0, "{answer}");
    assert_eq!(answer["seconds"], 2.0, "{answer}");
}

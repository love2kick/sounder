//! Tracks, scenes, sections and modulators.

use super::*;

#[tokio::test(flavor = "current_thread")]
async fn a_midi_track_plays_another_track_and_new_kinds_add() {
    let home = home("hardware");
    let client = start(&home).await;

    let keys = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let keys = keys["track"].as_u64().unwrap();
    let layer = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "external" }),
    )
    .await;
    let layer = layer["track"].as_u64().unwrap();
    ok(
        &client,
        "track_input",
        json!({ "track": layer, "midi_from_track": keys }),
    )
    .await;
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"][1]["midi_from_track"], json!(keys), "{info}");
    assert_eq!(
        info["tracks"][1]["instrument"],
        json!("External instrument")
    );
    // A cycle is refused.
    let wrong = fails(
        &client,
        "track_input",
        json!({ "track": keys, "midi_from_track": layer }),
    )
    .await;
    assert!(wrong.contains("cycle"), "{wrong}");
    ok(
        &client,
        "track_input",
        json!({ "track": layer, "midi_from_track": 0 }),
    )
    .await;
    let info = ok(&client, "project_info", json!({})).await;
    assert!(info["tracks"][1].get("midi_from_track").is_none(), "{info}");

    let added = ok(
        &client,
        "device_add",
        json!({ "key": "effect:convolution", "track": keys }),
    )
    .await;
    assert_eq!(
        added["new_devices"][0]["name"],
        json!("Convolution reverb"),
        "{added}"
    );

    client.cancel().await.unwrap();
}

/// Phase 152: a track next to a member of a group is in the group, or with
/// `in_group: false` after the group.
#[tokio::test]
async fn track_add_puts_the_track_into_the_group_of_its_neighbour() {
    let home = home("group");
    let client = start(&home).await;
    for _ in 0..2 {
        let added = ok(&client, "track_add", json!({ "kind": "midi" })).await;
        assert_eq!(added["group"], Value::Null, "{added}");
    }
    ok(&client, "console", json!({ "line": "grouptracks 1 2" })).await;
    let member = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "drums", "after": 1 }),
    )
    .await;
    assert_eq!(member["group"], json!(3), "{member}");
    let outside = ok(
        &client,
        "track_add",
        json!({ "kind": "audio", "after": 1, "in_group": false }),
    )
    .await;
    assert_eq!(outside["group"], Value::Null, "{outside}");
    let info = ok(&client, "project_info", json!({})).await;
    let order: Vec<&Value> = info["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| &t["track"])
        .collect();
    let new = |added: &Value| added["track"].clone();
    assert_eq!(
        order,
        [
            &json!(3),
            &json!(1),
            &new(&member),
            &json!(2),
            &new(&outside)
        ],
        "{info}"
    );
    let gone = fails(
        &client,
        "track_add",
        json!({ "kind": "audio", "after": 99 }),
    )
    .await;
    assert!(gone.contains("99"), "{gone}");

    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn modulators_move_parameters_of_their_track() {
    let home = home("modulation");
    let client = start(&home).await;

    let track = ok(&client, "track_add", json!({ "kind": "audio" })).await;
    let track = track["track"].as_u64().unwrap();
    let add = |key: &'static str| {
        let client = &client;
        async move {
            let added = ok(client, "device_add", json!({ "key": key, "track": track })).await;
            added["new_devices"][0]["device"].as_u64().unwrap()
        }
    };
    let filter = add("effect:filter").await;
    let lfo = add("effect:lfo").await;
    for key in ["effect:follower", "effect:steps", "effect:randommod"] {
        add(key).await;
    }

    let set = ok(
        &client,
        "modulation_set",
        json!({ "device": lfo, "target": format!("d{filter}:1"), "amount": 0.4 }),
    )
    .await;
    assert!(set.as_str().unwrap().contains("40 %"), "{set}");
    ok(
        &client,
        "modulation_set",
        json!({ "device": lfo, "target": "volume", "amount": -0.25 }),
    )
    .await;
    let info = ok(&client, "project_info", json!({})).await;
    let devices = info["tracks"][0]["devices"].as_array().unwrap();
    let targets = devices[1]["modulation"].as_array().unwrap();
    assert_eq!(targets.len(), 2, "{info}");
    assert_eq!(targets[0]["target"], json!(format!("d{filter}:1")));
    assert_eq!(targets[1]["amount"], json!(-0.25));
    assert!(
        devices[0].get("modulation").is_none(),
        "a filter has no targets"
    );

    let wrong = fails(
        &client,
        "modulation_set",
        json!({ "device": filter, "target": "volume", "amount": 0.5 }),
    )
    .await;
    assert!(wrong.contains("not a modulator"), "{wrong}");
    let wrong = fails(
        &client,
        "modulation_set",
        json!({ "device": lfo, "target": "volume", "amount": 3.0 }),
    )
    .await;
    assert!(wrong.contains("-1 to 1"), "{wrong}");
    fails(
        &client,
        "modulation_set",
        json!({ "device": lfo, "target": "mute", "amount": 0.5 }),
    )
    .await;

    ok(
        &client,
        "modulation_set",
        json!({ "device": lfo, "target": "volume" }),
    )
    .await;
    let info = ok(&client, "project_info", json!({})).await;
    let targets = info["tracks"][0]["devices"][1]["modulation"]
        .as_array()
        .unwrap();
    assert_eq!(targets.len(), 1);

    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn scenes_set_their_tempo_and_samplers_need_a_sample_for_warp() {
    let home = home("loop-user");
    let client = start(&home).await;

    let tools = client.list_all_tools().await.unwrap();
    for name in ["scene_set", "sampler_warp"] {
        assert!(tools.iter().any(|t| t.name == name), "{name}");
    }
    ok(&client, "console", json!({ "line": "addscene" })).await;
    let scene = ok(
        &client,
        "scene_set",
        json!({ "scene": 1, "name": "Drop", "tempo": 140.0, "signature": "7/8" }),
    )
    .await;
    assert_eq!(scene["name"], json!("Drop"), "{scene}");
    assert_eq!(scene["tempo"], json!(140.0), "{scene}");
    assert_eq!(scene["signature"], json!("7/8"), "{scene}");
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["scenes"][0]["tempo"], json!(140.0), "{info}");

    let sampler = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "sampler" }),
    )
    .await;
    let sampler = sampler["track"].as_u64().unwrap();
    let wrong = fails(
        &client,
        "sampler_warp",
        json!({ "track": sampler, "on": true }),
    )
    .await;
    assert!(wrong.contains("no sample"), "{wrong}");

    client.cancel().await.unwrap();
}

#[tokio::test]
async fn an_agent_freezes_and_unfreezes_a_midi_track() {
    let home = home("freeze");
    let client = start(&home).await;

    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    // A clip at bar 3: the frozen audio clip starts there too, with no
    // audio over bars 1 and 2.
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 3 })).await;
    ok(
        &client,
        "notes_write",
        json!({ "track": track, "clip": clip["clip"], "notes": notes(&[(60, 0.0, 2.0)]) }),
    )
    .await;
    ok(&client, "track_freeze", json!({ "track": track })).await;
    let mut info = ok(&client, "project_info", json!({})).await;
    for _ in 0..600 {
        if info["rendering"] == json!(false) && info["tracks"][0]["kind"] == json!("audio") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        info = ok(&client, "project_info", json!({})).await;
    }
    assert_eq!(info["tracks"][0]["frozen"], json!(true), "{info}");
    assert_eq!(info["tracks"][0]["kind"], json!("audio"), "{info}");
    let clips = info["tracks"][0]["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 1, "{info}");
    assert_eq!(clips[0]["start_beat"], json!(8.0), "{info}");
    let length = clips[0]["length_beats"].as_f64().unwrap();
    assert!(
        (4.0..12.0).contains(&length),
        "the clip and its tail: {length}"
    );
    ok(&client, "track_unfreeze", json!({ "track": track })).await;
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"][0]["frozen"], json!(false), "{info}");
    assert_eq!(info["tracks"][0]["kind"], json!("midi"), "{info}");
    // "freeze_all" freezes each MIDI track with clips.
    ok(&client, "freeze_all", json!({})).await;
    let mut info = ok(&client, "project_info", json!({})).await;
    for _ in 0..600 {
        if info["rendering"] == json!(false) && info["tracks"][0]["kind"] == json!("audio") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        info = ok(&client, "project_info", json!({})).await;
    }
    assert_eq!(info["tracks"][0]["frozen"], json!(true), "{info}");
    ok(&client, "track_unfreeze", json!({ "track": track })).await;
    // "bounce_range" puts bar 3 on an audio track below, and one undo takes it back.
    let wrong = fails(
        &client,
        "bounce_range",
        json!({ "tracks": [track], "range": "9-9" }),
    )
    .await;
    assert!(wrong.contains("nothing to render"), "{wrong}");
    ok(
        &client,
        "bounce_range",
        json!({ "tracks": [track], "range": "3-3", "in_place": true, "tail": false }),
    )
    .await;
    let mut info = ok(&client, "project_info", json!({})).await;
    for _ in 0..600 {
        if info["rendering"] == json!(false) && info["tracks"][1]["kind"] == json!("audio") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        info = ok(&client, "project_info", json!({})).await;
    }
    assert_eq!(info["tracks"][0]["clips"], json!([]), "{info}");
    let clip = &info["tracks"][1]["clips"][0];
    assert_eq!(clip["start_beat"], json!(8.0), "{info}");
    assert!((clip["length_beats"].as_f64().unwrap() - 4.0).abs() < 0.01);
    ok(&client, "undo", json!({})).await;

    // A track preset comes back through its browser key.
    let saved = ok(
        &client,
        "track_preset_save",
        json!({ "track": track, "name": "Agent track" }),
    )
    .await;
    let loaded = ok(
        &client,
        "track_preset_load",
        json!({ "key": saved["key"], "after": track }),
    )
    .await;
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"][1]["track"], loaded["track"], "{info}");
    assert_eq!(info["tracks"][1]["name"], json!("Agent track"), "{info}");
    let found = ok(
        &client,
        "browser_search",
        json!({ "query": "", "category": "tracks" }),
    )
    .await;
    assert!(found.as_array().unwrap().len() >= 7, "{found}");
    let wrong = fails(&client, "track_preset_load", json!({ "key": "track:/x" })).await;
    assert!(wrong.contains("not a track preset"), "{wrong}");
    // A track without clips has nothing to freeze.
    let empty = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let wrong = fails(&client, "track_freeze", json!({ "track": empty["track"] })).await;
    assert!(wrong.contains("no clips"), "{wrong}");

    client.cancel().await.unwrap();
}

/// Phase 134: the shapes, the clip stretch and the sections.
#[tokio::test(flavor = "current_thread")]
async fn an_agent_shapes_stretches_and_moves_sections() {
    let home = home("sections");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await["track"].clone();
    let clip = ok(
        &client,
        "clip_create",
        json!({ "track": track, "bar": 1, "bars": 1 }),
    )
    .await["clip"]
        .clone();
    ok(
        &client,
        "notes_write",
        json!({ "clip": clip, "notes": notes(&[(60, 0.0, 1.0)]) }),
    )
    .await;

    let stretched = ok(
        &client,
        "clip_stretch",
        json!({ "clip": clip, "factor": 2.0 }),
    )
    .await;
    assert_eq!(stretched["end_beat"], json!(8.0), "{stretched}");
    assert_eq!(stretched["warp_turned_on"], json!(false));
    let read = ok(&client, "notes_read", json!({ "clip": clip })).await;
    assert_eq!(read["notes"][0]["length"], json!(2.0), "{read}");
    let wrong = fails(
        &client,
        "clip_stretch",
        json!({ "clip": clip, "factor": 0.0 }),
    )
    .await;
    assert!(wrong.contains("above 0"), "{wrong}");

    let shape = json!({ "kind": "pump", "from": 4, "to": 8, "low": "-12 db", "high": 1.0 });
    let args = json!({ "owner": "master", "target": "volume", "shape": shape });
    let lane = ok(&client, "automation_write", args).await;
    let points = lane["points"].as_array().unwrap();
    assert!(points.len() >= 12, "{lane}");
    let both = json!({ "owner": "master", "target": "volume", "shape": shape,
        "points": [{ "beat": 0, "value": 1 }] });
    assert!(
        fails(&client, "automation_write", both)
            .await
            .contains("not both")
    );

    let none = fails(&client, "section_delete", json!({ "section": 1 })).await;
    assert!(none.contains("locator"), "{none}");
    for (bar, name) in [(1, "Verse"), (3, "Drop")] {
        let command = format!("loc {bar} {name}");
        ok(&client, "console", json!({ "line": command })).await;
    }
    let names = |answer: &Value| -> Vec<String> {
        let sections = answer["sections"].as_array().unwrap();
        sections
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(names(&info), ["Verse", "Drop"]);
    let moved = ok(&client, "section_move", json!({ "section": 1 })).await;
    assert_eq!(names(&moved), ["Drop", "Verse"]);
    assert_eq!(moved["sections"][1]["start_beat"], json!(4.0), "{moved}");
    let copy = ok(&client, "section_duplicate", json!({ "section": 2 })).await;
    assert_eq!(names(&copy), ["Drop", "Verse", "Verse"]);
    let less = ok(&client, "section_delete", json!({ "section": 1 })).await;
    assert_eq!(names(&less), ["Verse", "Verse"]);
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"][0]["clips"].as_array().unwrap().len(), 2);

    client.cancel().await.unwrap();
}

/// LS-14: an agent puts files aside for the person. The list is in the settings file, so
/// the next run has it. A path outside the allowed folders is an error.
#[tokio::test(flavor = "current_thread")]
async fn an_agent_puts_candidates_aside() {
    let home = home("candidates");
    let folder = data_dir(&home).join("kicks");
    std::fs::create_dir_all(&folder).unwrap();
    let files = ["kick a.wav", "kick b.wav"].map(|name| folder.join(name));
    for file in &files {
        std::fs::write(file, "RIFF").unwrap();
    }
    std::fs::write(folder.join("notes.txt"), "text").unwrap();
    let outside = home.join("outside.wav");
    std::fs::write(&outside, "RIFF").unwrap();

    let client = start(&home).await;
    let added = ok(
        &client,
        "candidates",
        json!({ "action": "add", "paths": files }),
    )
    .await;
    assert_eq!(added["items"].as_array().unwrap().len(), 2, "{added}");
    let list = ok(&client, "candidates", json!({ "action": "list" })).await;
    assert_eq!(list["items"][0]["name"], "kick a", "{list}");
    assert_eq!(
        list["items"][1]["key"],
        json!(format!("sample:{}", files[1].display()))
    );
    // The folder is not a folder of the browser: the agent can tell the person.
    assert_eq!(list["items"][0]["in_browser"], false, "{list}");
    for (args, reason) in [
        (
            json!({ "action": "add", "paths": [outside] }),
            "does not let agents",
        ),
        (
            json!({ "action": "add", "keys": [format!("sample:{}", outside.display())] }),
            "does not let agents",
        ),
        (
            json!({ "action": "add", "paths": [folder.join("gone.wav")] }),
            "no file",
        ),
        (
            json!({ "action": "add", "paths": [folder.join("notes.txt")] }),
            "not an audio",
        ),
        (
            json!({ "action": "add", "keys": ["effect:nothing"] }),
            "browser_search",
        ),
        (json!({ "action": "add" }), "Give `paths` or `keys`"),
        (
            json!({ "action": "clear", "paths": files }),
            "only with `add`",
        ),
        (
            json!({ "action": "remove", "keys": ["effect:eq"] }),
            "not a candidate",
        ),
    ] {
        let error = fails(&client, "candidates", args.clone()).await;
        assert!(error.contains(reason), "{args}: {error}");
    }
    let eq = ok(
        &client,
        "candidates",
        json!({ "action": "add", "keys": ["effect:eq"] }),
    )
    .await;
    assert_eq!(eq["items"][2]["in_browser"], true, "{eq}");
    // The file is gone: its candidate can still go.
    std::fs::remove_file(&files[0]).unwrap();
    let left = ok(
        &client,
        "candidates",
        json!({ "action": "remove", "paths": [files[0]] }),
    )
    .await;
    assert_eq!(left["items"].as_array().unwrap().len(), 2, "{left}");
    let info = ok(&client, "project_info", json!({})).await;
    assert!(!info["undo"].to_string().contains("candidates"), "{info}");
    client.cancel().await.unwrap();

    let client = start(&home).await;
    let list = ok(&client, "candidates", json!({ "action": "list" })).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 2, "{list}");
    let empty = ok(&client, "candidates", json!({ "action": "clear" })).await;
    assert_eq!(empty["items"], json!([]), "{empty}");
    client.cancel().await.unwrap();
}

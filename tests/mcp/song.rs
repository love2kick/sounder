//! An agent makes a song, renders it and works with the person.

use super::*;

/// A client that keeps the progress values of the server messages.
#[derive(Clone, Default)]
struct ProgressLog(Arc<Mutex<Vec<f64>>>);

impl ClientHandler for ProgressLog {
    fn on_progress(
        &self,
        params: ProgressNotificationParam,
        _context: NotificationContext<RoleClient>,
    ) -> impl Future<Output = ()> + Send + '_ {
        self.0
            .lock()
            .expect("the progress log")
            .push(params.progress);
        std::future::ready(())
    }
}

impl ProgressLog {
    fn values(&self) -> Vec<f64> {
        self.0.lock().expect("the progress log").clone()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn agent_makes_renders_and_hears_a_song() {
    let home = home("song");
    let client = start(&home).await;

    let tools = client.list_all_tools().await.unwrap();
    for name in [
        "project_info",
        "notes_write",
        "render",
        "console",
        "screenshot",
        "ui_find",
        "ui_click",
        "ui_drag",
        "ui_key",
    ] {
        assert!(tools.iter().any(|t| t.name == name), "{name}");
    }

    ok(&client, "transport", json!({ "tempo": 120.0 })).await;
    let drums = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "drums", "name": "Beat" }),
    )
    .await;
    let drums = drums["track"].as_u64().unwrap();
    let clip = ok(
        &client,
        "clip_create",
        json!({ "track": drums, "bar": 1, "bars": 1 }),
    )
    .await;
    let beat: Vec<(u8, f64, f64)> = (0..4).map(|b| (36, f64::from(b), 0.25)).collect();
    ok(
        &client,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": notes(&beat) }),
    )
    .await;

    let synth = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "synth" }),
    )
    .await;
    let synth = synth["track"].as_u64().unwrap();
    let lead = ok(
        &client,
        "clip_create",
        json!({ "track": synth, "bar": 1, "bars": 1, "name": "Lead" }),
    )
    .await;
    ok(
        &client,
        "notes_write",
        json!({ "clip": lead["clip"], "notes": notes(&[(57, 0.0, 4.0)]) }),
    )
    .await;
    let set = ok(
        &client,
        "param_set",
        json!({ "track": synth, "param": "Volume", "value": "-6 dB" }),
    )
    .await;
    assert!(set["text"].as_str().unwrap().contains("dB"), "{set}");

    let read = ok(&client, "notes_read", json!({ "clip": clip["clip"] })).await;
    assert_eq!(read["notes"].as_array().unwrap().len(), 4);
    assert_eq!(read["notes"][1]["start"], json!(1.0));

    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(info["undo"][0], json!("Agent: param_set"));
    // A console run opens no control surface.
    assert_eq!(info["surfaces"], json!([]));

    let render = ok(
        &client,
        "render",
        json!({ "range": "1-1", "tail_seconds": 1.0 }),
    )
    .await;
    let analysis = &render["files"][0]["analysis"];
    assert!(analysis["peak_dbfs"].as_f64().unwrap() > -40.0, "{render}");
    assert!(analysis["peak_dbfs"].as_f64().unwrap() <= 0.0, "{render}");
    // The true peak is at or above the sample peak.
    assert!(
        analysis["true_peak_dbtp"].as_f64().unwrap()
            >= analysis["peak_dbfs"].as_f64().unwrap() - 0.1,
        "{render}"
    );
    assert!(analysis["onset_count"].as_u64().unwrap() >= 3, "{render}");
    assert!(
        (analysis["seconds"].as_f64().unwrap() - 3.0).abs() < 0.1,
        "{render}"
    );
    let file = PathBuf::from(render["files"][0]["file"].as_str().unwrap());
    assert!(file.starts_with(data_dir(&home)), "{}", file.display());

    // The hearing aids: numbers over time, stems and two PNG pictures.
    let result = call(
        &client,
        "render",
        json!({ "range": "1-1", "tail_seconds": 0, "detail": true, "images": true,
                "stems": true, "image_width": 800, "image_height": 400 }),
    )
    .await;
    assert_ne!(result.is_error, Some(true), "{}", text(&result));
    let pictures: Vec<Vec<u8>> = result
        .content
        .iter()
        .filter_map(|c| c.as_image())
        .map(|image| {
            assert_eq!(image.mime_type, "image/png");
            base64::engine::general_purpose::STANDARD
                .decode(&image.data)
                .expect("base64 data")
        })
        .collect();
    assert_eq!(pictures.len(), 2);
    for png in &pictures {
        let reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .expect("a PNG file");
        assert_eq!((reader.info().width, reader.info().height), (800, 400));
    }
    let hearing: Value = serde_json::from_str::<Value>(&text(&result)).unwrap()["result"].clone();
    assert_eq!(hearing["detail"]["bars"][0]["bar"], json!(1), "{hearing}");
    assert_eq!(
        hearing["detail"]["third_octaves"].as_array().unwrap().len(),
        31
    );
    assert_eq!(hearing["pictures"].as_array().unwrap().len(), 2);
    let stems = hearing["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 2, "{hearing}");
    let shares: f64 = stems
        .iter()
        .map(|s| s["share_percent"].as_f64().unwrap())
        .sum();
    assert!((shares - 100.0).abs() < 0.5, "{hearing}");

    // The low end and the stem panel: the panel renders the stems by itself.
    let views = ok(
        &client,
        "render",
        json!({ "range": "1-1", "tail_seconds": 0, "views": ["low_end", "stem_panel"],
                "image_width": 800 }),
    )
    .await;
    let names: Vec<&str> = views["pictures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["low_end", "stem_panel"], "{views}");
    assert_eq!(views["stems"].as_array().unwrap().len(), 2, "{views}");

    // The song map and an A/B of the last edit.
    let map = call(&client, "arrangement_map", json!({ "range": "1-1" })).await;
    assert_ne!(map.is_error, Some(true), "{}", text(&map));
    assert_eq!(
        map.content
            .iter()
            .filter(|c| c.as_image().is_some())
            .count(),
        1
    );
    let table: Value = serde_json::from_str::<Value>(&text(&map)).unwrap()["result"].clone();
    assert_eq!(table["bars"][0]["bar"], json!(1), "{table}");
    let diff = ok(
        &client,
        "render_diff",
        json!({ "range": "1-1", "undo_steps": 1 }),
    )
    .await;
    assert!(diff["difference"]["loudness_lu"].is_number(), "{diff}");
    assert!(diff["summary"].is_string(), "{diff}");

    // The musical check, the text grid and the preset facts.
    let check = ok(&client, "music_check", json!({ "range": "1-1" })).await;
    assert!(check["summary"].is_string(), "{check}");
    assert!(check["bars"][0]["notes"].is_array(), "{check}");
    let view = ok(
        &client,
        "pattern_view",
        json!({ "track": 1, "range": "1-1" }),
    )
    .await;
    assert!(view["grid"].as_str().unwrap().contains('|'), "{view}");
    let presets = ok(
        &client,
        "browser_search",
        json!({ "query": "pluck", "category": "presets", "limit": 200 }),
    )
    .await;
    let pluck = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"].as_str().unwrap().contains("builtin.synth2"))
        .expect("a pluck preset of the synth");
    assert!(pluck["description"].is_string(), "{pluck}");
    let info = ok(&client, "preset_info", json!({ "preset": pluck["key"] })).await;
    assert!(info["tags"].as_array().unwrap().len() >= 2, "{info}");
    let preview = ok(&client, "preset_preview", json!({ "preset": pluck["key"] })).await;
    assert!(preview["sound"]["words"].is_string(), "{preview}");

    // The console gives its printed answer.
    let tracks = ok(&client, "console", json!({ "line": "tracks" })).await;
    assert!(tracks.as_str().unwrap().contains("Beat"), "{tracks}");

    // Undo takes back one whole tool call.
    ok(&client, "undo", json!({})).await;
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["undo"][0], json!("Agent: notes_write"));

    // A new EQ has 5 points. An agent adds the next one, and the old names work.
    let added = ok(
        &client,
        "device_add",
        json!({ "key": "effect:eq", "track": synth }),
    )
    .await;
    let eq = added["new_devices"][0]["device"].as_u64().unwrap();
    for (param, value, name) in [
        ("Point 6 freq", "2 kHz", "Point 6 freq"),
        ("Point 6 gain", "4 dB", "Point 6 gain"),
        ("Point 6 state", "On", "Point 6 state"),
        ("Low gain", "-3 dB", "Point 1 gain"),
    ] {
        let set = json!({ "device": eq, "param": param, "value": value });
        assert_eq!(ok(&client, "param_set", set).await["name"], json!(name));
    }
    let params = ok(&client, "params_read", json!({ "device": eq })).await;
    let shown = |name: &str| {
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap()["text"].as_str().unwrap().to_owned()
    };
    assert_eq!(shown("Point 6 state"), "On");
    assert_eq!(shown("Point 7 state"), "None");
    assert_eq!(shown("Point 1 gain"), "-3.0 dB");

    // A distortion with 3 bands. One call is one undo step.
    let added = ok(
        &client,
        "device_add",
        json!({ "key": "effect:distortion", "track": synth }),
    )
    .await;
    let distortion = added["new_devices"][0]["device"].as_u64().unwrap();
    for (param, value) in [
        ("Bands", "3"),
        ("Split 2", "2 kHz"),
        ("Band 2 type", "Tube"),
        ("Band 3 type", "Crush"),
        ("Band 2 feedback", "60 %"),
        ("Band 2 feedback freq", "220 Hz"),
        ("Band 3 gate", "-30 dB"),
        ("Band 3 drive", "9 dB"),
    ] {
        let set = json!({ "device": distortion, "param": param, "value": value });
        assert_eq!(ok(&client, "param_set", set).await["name"], json!(param));
    }
    ok(&client, "undo", json!({})).await;
    let params = ok(&client, "params_read", json!({ "device": distortion })).await;
    let shown = |name: &str| {
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap()["text"].as_str().unwrap().to_owned()
    };
    assert_eq!(shown("Bands"), "3");
    assert_eq!(shown("Split 2"), "2.00 kHz");
    assert_eq!(shown("Band 2 type"), "Tube");
    assert_eq!(shown("Band 3 type"), "Crush");
    assert_eq!(shown("Band 2 feedback"), "60 %");
    assert_eq!(shown("Band 2 feedback freq"), "220 Hz");
    assert_eq!(shown("Band 3 gate"), "-30.0 dB");
    assert_eq!(
        shown("Band 3 drive"),
        "12.0 dB",
        "the undo took back one call"
    );

    // A new reverb is a hall. One call is one undo step.
    let added = ok(
        &client,
        "device_add",
        json!({ "key": "effect:reverb", "track": synth }),
    )
    .await;
    let reverb = added["new_devices"][0]["device"].as_u64().unwrap();
    let read = json!({ "device": reverb });
    let shown = |params: &Value, name: &str| {
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap()["text"].as_str().unwrap().to_owned()
    };
    let params = ok(&client, "params_read", read.clone()).await;
    assert_eq!(shown(&params, "Type"), "Hall");
    for (param, value) in [
        ("Type", "Plate"),
        ("Decay", "1.5"),
        ("Low cut", "200 Hz"),
        ("Decay", "9 s"),
    ] {
        let set = json!({ "device": reverb, "param": param, "value": value });
        assert_eq!(ok(&client, "param_set", set).await["name"], json!(param));
    }
    ok(&client, "undo", json!({})).await;
    let params = ok(&client, "params_read", read).await;
    assert_eq!(shown(&params, "Type"), "Plate");
    assert_eq!(
        shown(&params, "Decay"),
        "1.50 s",
        "the undo took back one call"
    );
    assert_eq!(shown(&params, "Low cut"), "200 Hz");

    // A new delay has neutral new values. One call is one undo step.
    let added = ok(
        &client,
        "device_add",
        json!({ "key": "effect:delay", "track": synth }),
    )
    .await;
    let delay = added["new_devices"][0]["device"].as_u64().unwrap();
    let read = json!({ "device": delay });
    let params = ok(&client, "params_read", read.clone()).await;
    assert_eq!(shown(&params, "Right time"), "100 %");
    assert_eq!(shown(&params, "Character"), "Tape");
    for (param, value) in [
        ("Sync", "1/8"),
        ("Triplet", "On"),
        ("Right time", "150 %"),
        ("Mod rate", "0.4 Hz"),
        ("Drive", "40 %"),
        ("Drive", "90 %"),
    ] {
        let set = json!({ "device": delay, "param": param, "value": value });
        assert_eq!(ok(&client, "param_set", set).await["name"], json!(param));
    }
    ok(&client, "undo", json!({})).await;
    let params = ok(&client, "params_read", read).await;
    assert_eq!(shown(&params, "Triplet"), "On");
    assert_eq!(shown(&params, "Right time"), "150 %");
    assert_eq!(shown(&params, "Mod rate"), "0.40 Hz");
    assert_eq!(
        shown(&params, "Drive"),
        "40 %",
        "the undo took back one call"
    );

    let help = client
        .read_resource(ReadResourceRequestParams::new("sounder://console-help"))
        .await
        .unwrap();
    assert!(!help.contents.is_empty());

    let saved = ok(&client, "project_save", json!({})).await;
    assert!(PathBuf::from(saved["saved"].as_str().unwrap()).is_file());

    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn typed_tools_and_long_render_with_progress_and_cancel() {
    let home = home("progress");
    let progress = ProgressLog::default();
    let client = start_with(&home, progress.clone()).await;

    ok(
        &client,
        "scale_set",
        json!({ "root": "D", "scale": "minor" }),
    )
    .await;
    let synth = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let clip = ok(
        &client,
        "clip_create",
        json!({ "track": synth["track"], "bar": 1, "bars": 8 }),
    )
    .await;
    let made = ok(
        &client,
        "notes_generate",
        json!({ "clip": clip["clip"], "generate": { "kind": "chords", "degrees": [1, 6, 4, 5] } }),
    )
    .await;
    assert_eq!(made["new_notes"].as_array().unwrap().len(), 12, "{made}");
    let changed = ok(
        &client,
        "notes_transform",
        json!({ "clip": clip["clip"], "transform": { "kind": "strum", "beats": 0.125 } }),
    )
    .await;
    assert_eq!(changed["tool"], json!("Strum"));

    // A long render sends progress messages with a rising value up to 1.
    let render = ok(
        &client,
        "render",
        json!({ "range": "1-16", "tail_seconds": 0.0 }),
    )
    .await;
    assert_eq!(
        render["seconds"].as_f64().unwrap().round(),
        32.0,
        "{render}"
    );
    let values = progress.values();
    assert!(!values.is_empty(), "no progress message");
    assert!(values.windows(2).all(|w| w[0] < w[1]), "{values:?}");
    assert!(values.iter().all(|v| (0.0..=1.0).contains(v)), "{values:?}");

    // A cancelled render stops and leaves no file.
    let renders = data_dir(&home).join("agent/Renders");
    let files_before = std::fs::read_dir(&renders).map_or(0, Iterator::count);
    let before = progress.values().len();
    let mut params = CallToolRequestParams::new("render");
    params.arguments = json!({ "range": "1-290", "tail_seconds": 0.0 })
        .as_object()
        .cloned();
    let handle = client
        .send_cancellable_request(
            ClientRequest::CallToolRequest(CallToolRequest::new(params)),
            PeerRequestOptions::no_options(),
        )
        .await
        .unwrap();
    let started = std::time::Instant::now();
    while progress.values().len() == before {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "no progress before the cancel"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    handle.cancel(Some("test".into())).await.unwrap();
    // The server stays usable, and the render stops soon.
    let started = std::time::Instant::now();
    loop {
        let count = progress.values().len();
        tokio::time::sleep(Duration::from_millis(600)).await;
        if progress.values().len() == count {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the render did not stop"
        );
    }
    let last = *progress.values().last().unwrap();
    assert!(last < 0.9, "the render ran to {last}");
    ok(&client, "project_info", json!({})).await;
    let files_after = std::fs::read_dir(&renders).map_or(0, Iterator::count);
    assert_eq!(
        files_after, files_before,
        "the cancelled render left a file"
    );

    client.cancel().await.unwrap();
}

#[tokio::test]
async fn companion_tools_answer_without_a_person() {
    // `--mcp` has no window: no person asks tasks. The companion tools still
    // answer, and the tasks resource is an empty list.
    let home = home("companion");
    let client = start(&home).await;

    let next = ok(&client, "task_next", json!({ "wait_seconds": 0 })).await;
    assert!(next["task"].is_null(), "{next}");
    assert!(next["message"].as_str().unwrap().contains("task_next"));
    let error = fails(&client, "task_done", json!({ "task": 1, "report": "x" })).await;
    assert!(error.contains("No task 1"), "{error}");
    let error = fails(&client, "proposal_begin", json!({ "task": 1 })).await;
    assert!(error.contains("No task 1"), "{error}");
    let error = fails(&client, "context_read", json!({})).await;
    assert!(error.contains("task_next"), "{error}");
    let tasks = client
        .read_resource(ReadResourceRequestParams::new("sounder://tasks"))
        .await
        .unwrap();
    let rmcp::model::ResourceContents::TextResourceContents { text, .. } = &tasks.contents[0]
    else {
        panic!("a text resource");
    };
    assert_eq!(text.trim(), "[]");

    client.cancel().await.unwrap();
}

/// Phase 194: an agent leaves its findings as notes, and they stay in the file.
#[tokio::test]
async fn an_agent_leaves_and_reads_notes() {
    let home = home("notes");
    let client = start(&home).await;
    ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let song = data_dir(&home).join("notes.sounder");
    ok(&client, "project_save", json!({ "path": song })).await;
    let add = json!({ "action": "add", "text": "the bass covers\nthe kick", "bar": 9, "track": 1 });
    let added = ok(&client, "notes", add).await;
    assert_eq!(added["added"], 1, "{added}");
    let note = &added["items"][0];
    assert_eq!(note["text"], "the bass covers the kick");
    assert_eq!((&note["bar"], &note["track"]), (&json!(9), &json!(1)));
    assert_eq!(note["by_agent"], true);
    // A note is no undo step: the undo takes the track away, and the note stays.
    ok(&client, "undo", json!({})).await;
    let list = ok(&client, "notes", json!({ "action": "list" })).await;
    assert_eq!(list["items"][0]["text"], "the bass covers the kick");
    assert_eq!(list["items"][0]["track"], json!(null), "{list}");
    ok(&client, "redo", json!({})).await;
    ok(&client, "notes", json!({ "action": "done", "note": 1 })).await;
    ok(&client, "project_save", json!({})).await;
    ok(&client, "project_new", json!({})).await;
    let none = ok(&client, "notes", json!({ "action": "list" })).await;
    assert_eq!(none["items"], json!([]));
    ok(&client, "project_open", json!({ "path": song })).await;
    let list = ok(&client, "notes", json!({ "action": "list" })).await;
    assert_eq!(list["items"][0]["done"], true, "{list}");
    assert_eq!(list["items"][0]["track"], 1);
    for (args, reason) in [
        (json!({ "action": "add" }), "Give `text`"),
        (json!({ "action": "add", "text": " " }), "no text"),
        (
            json!({ "action": "add", "text": "x", "bar": 0 }),
            "`bar` must be",
        ),
        (
            json!({ "action": "add", "text": "x", "track": 7 }),
            "does not exist",
        ),
        (json!({ "action": "done" }), "Give `note`"),
        (json!({ "action": "remove", "note": 5 }), "no note 5"),
    ] {
        let text = fails(&client, "notes", args).await;
        assert!(text.contains(reason), "{text}");
    }
    let left = ok(&client, "notes", json!({ "action": "remove", "note": 1 })).await;
    assert_eq!(left["items"], json!([]));
    client.cancel().await.unwrap();
}

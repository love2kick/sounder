//! The MCP server from the side of an agent: an `rmcp` client starts
//! `sounder --mcp --no-audio`, makes a song, renders it and reads the analysis.
//! The safety limits are tested through the same client.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use rmcp::ClientHandler;
use rmcp::model::{
    CallToolRequest, CallToolRequestParams, CallToolResult, ClientRequest,
    ProgressNotificationParam, ReadResourceRequestParams,
};
use rmcp::service::{NotificationContext, PeerRequestOptions, RunningService};
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use sounder_test_dir::TestDir;

type Client = RunningService<RoleClient, ()>;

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

/// The home folder of one test, so the test does not touch the user files. The drop ends
/// the servers that still run, for example after a panic, and then removes the folder.
struct Home {
    /// The process IDs of the servers that this test started.
    servers: Mutex<Vec<u32>>,
    dir: TestDir,
}

/// Make an empty home folder.
fn home(name: &str) -> Home {
    Home {
        servers: Mutex::default(),
        dir: TestDir::new(&format!("mcp-{name}")),
    }
}

impl Deref for Home {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let servers = self.servers.get_mut();
        for pid in servers.unwrap_or_else(PoisonError::into_inner) {
            stop_server(*pid);
        }
    }
}

/// Kill the server `pid` and wait for its end, so that it writes no more files.
///
/// A panic drops the client, but the async runtime ends the server only after the drop of
/// the folder.
#[cfg(unix)]
fn stop_server(pid: u32) {
    /// Ask for the end of the child `pid`. `WNOWAIT` leaves the exit status to the runtime.
    fn wait(pid: u32, options: libc::c_int) -> bool {
        // SAFETY: `siginfo_t` is plain data, and zero is a valid value of it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let options = libc::WEXITED | libc::WNOWAIT | options;
        // SAFETY: `info` lives until the call returns.
        unsafe { libc::waitid(libc::P_PID, pid, &raw mut info, options) == 0 }
    }

    // A server that ended is no child any more: another process can have its number now.
    if wait(pid, libc::WNOHANG) {
        // SAFETY: `pid` is a child of this process, and nothing took its exit status.
        unsafe { libc::kill(pid.cast_signed(), libc::SIGKILL) };
        wait(pid, 0);
    }
}

/// The retries of [`TestDir`] wait for the server on this system.
#[cfg(not(unix))]
fn stop_server(_pid: u32) {}

/// Give the data folder of Sounder in the home folder of a test.
fn data_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Sounder")
    } else if cfg!(windows) {
        home.join("data").join("Sounder")
    } else {
        home.join("data/sounder")
    }
}

async fn start(home: &Home) -> Client {
    start_with(home, ()).await
}

async fn start_with<H: ClientHandler>(home: &Home, handler: H) -> RunningService<RoleClient, H> {
    let command = tokio::process::Command::new(env!("CARGO_BIN_EXE_sounder")).configure(|cmd| {
        cmd.args(["--mcp", "--no-audio"])
            .env("HOME", &*home.dir)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("APPDATA", home.join("config"))
            .env("LOCALAPPDATA", home.join("data"))
            // The audio cache of Sounder is in the temporary folder.
            .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, &*home.dir)))
            .env("RUST_LOG", "warn")
            .env_remove("CLAP_PATH");
    });
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::null())
        .spawn()
        .expect("start sounder --mcp");
    let server = transport.id().expect("the server runs");
    home.servers.lock().expect("the servers").push(server);
    handler
        .serve(transport)
        .await
        .expect("start the MCP session")
}

/// Call a tool and give the result.
async fn call<H: ClientHandler>(
    client: &RunningService<RoleClient, H>,
    tool: &str,
    args: Value,
) -> CallToolResult {
    let Value::Object(args) = args else {
        panic!("the arguments must be an object");
    };
    client
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(args))
        .await
        .expect("call the tool")
}

/// Give the text of a result.
fn text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect()
}

/// Call a tool that must work and give its JSON result.
async fn ok<H: ClientHandler>(
    client: &RunningService<RoleClient, H>,
    tool: &str,
    args: Value,
) -> Value {
    let result = call(client, tool, args).await;
    assert_ne!(result.is_error, Some(true), "{tool}: {}", text(&result));
    let text = text(&result);
    let value: Value = serde_json::from_str(&text).expect("each answer is JSON");
    assert_envelope(tool, &text, &value);
    // The tests read the value of the tool: the result, or the summary text
    // of a tool without a result.
    match &value["result"] {
        Value::Object(map) if map.is_empty() => value["summary"].clone(),
        Value::Object(map) if map.len() == 1 && map.contains_key("items") => map["items"].clone(),
        Value::Object(map) => {
            let mut map = map.clone();
            map.entry("summary").or_insert(value["summary"].clone());
            Value::Object(map)
        }
        result => result.clone(),
    }
}

/// Check the one answer shape of all tools: `summary`, `result` and
/// `messages` in this order, with a summary text.
fn assert_envelope(tool: &str, text: &str, value: &Value) {
    let keys: Vec<&String> = value.as_object().expect("an object").keys().collect();
    assert_eq!(keys.len(), 3, "{tool}: {text}");
    assert!(
        value["summary"].as_str().is_some_and(|s| !s.is_empty()),
        "{tool}: {text}"
    );
    assert!(value["result"].is_object(), "{tool}: {text}");
    assert!(value["messages"].is_array(), "{tool}: {text}");
    let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap_or(usize::MAX);
    assert!(
        at("summary") < at("result") && at("result") < at("messages"),
        "{tool}: the keys are in order: {text}"
    );
}

/// Call a tool that must fail and give the error text.
async fn fails(client: &Client, tool: &str, args: Value) -> String {
    let result = call(client, tool, args).await;
    assert_eq!(
        result.is_error,
        Some(true),
        "{tool} did not fail: {}",
        text(&result)
    );
    text(&result)
}

fn notes(list: &[(u8, f64, f64)]) -> Value {
    json!(
        list.iter()
            .map(
                |(pitch, start, length)| json!({ "pitch": pitch, "start": start, "length": length })
            )
            .collect::<Vec<_>>()
    )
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
async fn safety_limits_hold() {
    let home = home("safety");
    let client = start(&home).await;

    let outside = fails(&client, "project_open", json!({ "path": "/etc/passwd" })).await;
    assert!(outside.contains("does not let agents"), "{outside}");
    let parent = fails(
        &client,
        "analyze_file",
        json!({ "path": "../../etc/hosts" }),
    )
    .await;
    assert!(parent.contains(".."), "{parent}");
    let load = fails(&client, "console", json!({ "line": "load /etc/hosts" })).await;
    assert!(load.contains("does not let agents"), "{load}");
    let scan = fails(&client, "console", json!({ "line": "rescan" })).await;
    assert!(scan.contains("plugin scan"), "{scan}");
    fails(&client, "console", json!({ "line": "quit" })).await;
    fails(&client, "screenshot", json!({})).await;
    let click = fails(
        &client,
        "ui_click",
        json!({ "target": { "label": "Arrangement" } }),
    )
    .await;
    assert!(click.contains("needs the window"), "{click}");

    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let clip = ok(
        &client,
        "clip_create",
        json!({ "track": track["track"], "bar": 1 }),
    )
    .await;
    let many: Vec<(u8, f64, f64)> = (0..1001).map(|i| (60, f64::from(i) * 0.01, 0.01)).collect();
    let too_many = fails(
        &client,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": notes(&many) }),
    )
    .await;
    assert!(too_many.contains("1000"), "{too_many}");
    let long = fails(&client, "render", json!({ "range": "1-400" })).await;
    assert!(long.contains("At most 600"), "{long}");
    let unknown = fails(&client, "transport", json!({ "speed": 2 })).await;
    assert!(unknown.contains("Incorrect input"), "{unknown}");
    // Quantize audio needs an audio clip and a strength of 0 to 100 %.
    let midi = fails(
        &client,
        "clip_warp",
        json!({ "clip": clip["clip"], "quantize": "1/16" }),
    )
    .await;
    assert!(midi.contains("audio clips only"), "{midi}");
    let strength = fails(
        &client,
        "clip_warp",
        json!({ "clip": clip["clip"], "quantize": "1/16", "strength": 150 }),
    )
    .await;
    assert!(strength.contains("0 to 100"), "{strength}");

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

/// A frozen reverb holds its sound without an end. A render still ends after
/// its tail time.
#[tokio::test]
async fn a_render_with_a_frozen_reverb_ends() {
    let home = home("frozen_reverb");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(60, 0.0, 2.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:reverb", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    // The freeze starts while the note sounds.
    let points = json!([{ "beat": 0, "value": "Off" }, { "beat": 1.0, "value": "On" }]);
    let read = json!({ "device": device });
    let params = ok(&client, "params_read", read).await;
    let items = params.as_array().unwrap();
    let freeze = items.iter().find(|item| item["name"] == json!("Freeze"));
    let target = format!("d{device}:{}", freeze.unwrap()["param"]);
    let lane = json!({ "owner": track.to_string(), "target": target, "points": points });
    ok(&client, "automation_write", lane).await;
    let range = json!({ "range": "1-1", "tail_seconds": 3.0, "detail": true });
    let render = ok(&client, "render", range).await;
    assert_eq!(render["seconds"], json!(5.0), "{render}");
    // The sound holds up to the end of the file.
    let heard = &render["files"][0]["analysis"]["sound_end_seconds"];
    assert_eq!(*heard, json!(5.0), "{render}");
    let loudness = |bar: usize| {
        let bar = &render["detail"]["bars"][bar];
        bar["loudness_lufs"].as_f64().unwrap()
    };
    assert!((loudness(1) - loudness(2)).abs() < 1.0, "{render}");
    client.cancel().await.unwrap();
}

/// An agent shapes the impulse of a convolution reverb by the names of the
/// parameters. A shorter impulse gives a shorter tail in the render.
#[tokio::test]
async fn an_agent_shapes_the_impulse_of_a_convolution_reverb() {
    let home = home("impulse_shape");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(60, 0.0, 0.25)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:convolution", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let items = params.as_array().unwrap();
    let index = |name: &str| {
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}"))["param"].clone()
    };
    let (length, wet) = (index("Length"), index("Wet"));
    let range = json!({ "range": "1-1", "tail_seconds": 3.0 });
    let set = |param: &serde_json::Value, value: &str| json!({ "device": device, "param": param.to_string(), "value": value });
    ok(&client, "param_set", set(&wet, "100 %")).await;
    let mut ends = Vec::new();
    for value in ["100 %", "10 %"] {
        ok(&client, "param_set", set(&length, value)).await;
        let render = ok(&client, "render", range.clone()).await;
        let end = &render["files"][0]["analysis"]["sound_end_seconds"];
        ends.push(end.as_f64().unwrap());
    }
    assert!(ends[1] < ends[0] - 0.5, "{ends:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the side-chain filter of a compressor by its name: with the low
/// cut the detector does not hear a bass note, so the note stays loud.
#[tokio::test]
async fn an_agent_keeps_the_bass_out_of_the_detector_of_a_compressor() {
    let home = home("side_chain_filter");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:compressor", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let items = params.as_array().unwrap();
    let index = |name: &str| {
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}"))["param"].clone()
    };
    let set = |name: &str, value: &str| json!({ "device": device, "param": index(name).to_string(), "value": value });
    for (name, value) in [
        ("Threshold", "-50 dB"),
        ("Ratio", "20"),
        ("Detector", "RMS"),
        ("Auto release", "On"),
    ] {
        ok(&client, "param_set", set(name, value)).await;
    }
    let mut levels = Vec::new();
    for value in ["20 Hz", "2 kHz"] {
        ok(&client, "param_set", set("Side-chain low cut", value)).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[1] > levels[0] + 6.0, "{levels:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the side-chain low cut of a gate by its name: the detector does
/// not hear a bass note, so the gate stays closed.
#[tokio::test]
async fn an_agent_keeps_a_gate_closed_for_the_bass() {
    let home = home("gate_filter");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:gate", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let mut levels = Vec::new();
    for (name, value) in [("Range", "-20 dB"), ("Side-chain low cut", "2 kHz")] {
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
        let set = json!({ "device": device, "param": index, "value": value });
        ok(&client, "param_set", set).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[1] < levels[0] - 6.0, "{levels:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the new functions of the saturator and of the redux by their
/// names and with the texts of the values.
#[tokio::test]
async fn an_agent_sets_the_tone_of_a_saturator_and_a_redux() {
    let home = home("saturator_redux");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(48, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for (key, changes) in [
        (
            "effect:saturator",
            &[
                ("Tone after", "-6 dB"),
                ("DC filter", "On"),
                ("Curve", "Free"),
                ("Curve at 100 %", "0 %"),
            ][..],
        ),
        (
            "effect:redux",
            &[("Dither", "50 %"), ("High cut after", "200 Hz")],
        ),
    ] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        let device = added["new_devices"][0]["device"].clone();
        let before = loudness().await;
        for (name, value) in changes {
            let params = ok(&client, "params_read", json!({ "device": device })).await;
            let items = params.as_array().unwrap();
            let item = items.iter().find(|item| item["name"] == json!(name));
            let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
            let set = json!({ "device": device, "param": index, "value": value });
            ok(&client, "param_set", set).await;
        }
        let after = loudness().await;
        assert!((after - before).abs() > 0.5, "{key}: {before} {after}");
    }
    client.cancel().await.unwrap();
}

/// Set a parameter of a device by its name to a value text. Give the item of the new value.
async fn set_by_name(client: &Client, device: &Value, name: &str, value: &str) -> String {
    let find = async || {
        let params = ok(client, "params_read", json!({ "device": device })).await;
        let items = params.as_array().expect("a list");
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}")).clone()
    };
    let index = find().await["param"].to_string();
    let set = json!({ "device": device, "param": index, "value": value });
    ok(client, "param_set", set).await;
    find().await.to_string()
}

/// An agent sets the new types, the slope and the drive of the two filters by their names and
/// with the texts of the values.
#[tokio::test]
async fn an_agent_sets_the_type_and_the_slope_of_the_filters() {
    let home = home("filters");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(48, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for key in ["effect:filter", "effect:autofilter"] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        let device = added["new_devices"][0]["device"].clone();
        for changes in [
            &[("Cutoff", "300 Hz"), ("Slope", "24 dB"), ("Drive", "12 dB")][..],
            &[("Type", "Vowel"), ("Resonance", "50 %")],
        ] {
            let before = loudness().await;
            for (name, value) in changes {
                set_by_name(&client, &device, name, value).await;
            }
            let after = loudness().await;
            assert!((after - before).abs() > 0.5, "{key}: {before} {after}");
        }
    }
    client.cancel().await.unwrap();
}

/// An agent sets the compression up of a band by the names of its parameters: a
/// quiet bass note gets louder.
#[tokio::test]
async fn an_agent_lifts_a_quiet_band_with_the_multiband_compressor() {
    let home = home("multiband_up");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let add = |key: &str| json!({ "key": key, "track": track });
    // The gain of the first device makes the note quiet.
    let utility = ok(&client, "device_add", add("effect:utility")).await;
    let added = ok(&client, "device_add", add("effect:multiband")).await;
    let id = |added: &Value| added["new_devices"][0]["device"].clone();
    let (utility, device) = (id(&utility), id(&added));
    let mut levels = Vec::new();
    for (device, name, value) in [
        (&utility, "Gain", "-24 dB"),
        (&device, "Low up threshold", "-10 dB"),
        (&device, "Low threshold", "0 dB"),
        (&device, "Up floor", "-80 dB"),
        (&device, "Low up ratio", "8"),
        (&device, "Amount", "0 %"),
    ] {
        let params = ok(&client, "params_read", json!({ "device": device })).await;
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
        let set = json!({ "device": device, "param": index, "value": value });
        ok(&client, "param_set", set).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[4] > levels[3] + 6.0, "{levels:?}");
    assert!((levels[5] - levels[3]).abs() < 0.5, "{levels:?}");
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

/// An agent sets the new values of the grain delay, the filter delay, beat repeat, the time
/// shaper and the vocoder by their names, and hears them.
#[tokio::test]
async fn an_agent_sets_the_values_of_the_delays_and_the_time_effects() {
    let home = home("grain_and_filter_delay");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes(&[(48, 0.0, 4.0)]) });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for (key, changes) in [
        (
            "effect:vocoder",
            &[
                ("Carrier", "Noise"),
                ("Bands", "32"),
                ("Formant", "7 st"),
                ("Consonants", "50 %"),
                ("Consonant type", "Voice"),
                ("Band gain 3", "-36 dB"),
                ("Gain", "36 dB"),
            ][..],
        ),
        (
            "effect:beatrepeat",
            &[
                ("Triplet", "On"),
                ("Variation", "50 %"),
                ("Filter", "Band-pass"),
                ("Filter freq", "1000 Hz"),
                ("Filter Q", "2"),
                ("Mode", "Gate"),
            ],
        ),
        (
            "effect:timeshaper",
            &[
                ("Point 1 line", "Smooth"),
                ("Repeats", "x2"),
                ("Volume curve", "On"),
                ("Volume points", "1"),
                ("Volume point 1 level", "25 %"),
            ],
        ),
        (
            "effect:graindelay",
            &[
                ("Grains", "8"),
                ("Random pitch", "7 st"),
                ("Reverse", "50 %"),
                ("Spread", "100 %"),
                ("Mix", "100 %"),
            ],
        ),
        (
            "effect:filterdelay",
            &[
                ("Line 1 type", "High-pass"),
                ("Line 1 freq", "12000 Hz"),
                ("Line 3 type", "High-pass"),
                ("Line 3 freq", "12000 Hz"),
                ("Line 3 Q", "4"),
                ("Dry", "0 %"),
            ],
        ),
    ] {
        let before = loudness().await;
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        for (name, value) in changes {
            let device = &added["new_devices"][0]["device"];
            let now = set_by_name(&client, device, name, value).await;
            let start = value.split(' ').next().unwrap().trim_end_matches("000");
            assert!(now.contains(start), "{name}: {now}");
        }
        let after = loudness().await;
        assert!((before - after).abs() > 1.0, "{key}: {before} {after}");
    }
    client.cancel().await.unwrap();
}

/// An agent sets the new values of the chorus, the phaser and the auto pan by their names, also
/// the points of the drawn shape.
#[tokio::test]
async fn an_agent_draws_the_shape_of_an_auto_pan() {
    let home = home("lfo_effects");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes(&[(48, 0.0, 4.0)]) });
    ok(&client, "notes_write", clip).await;
    for (key, changes) in [
        (
            "effect:chorus",
            &[("Voices", "8"), ("Shape", "Triangle"), ("Spread", "200 %")][..],
        ),
        ("effect:phaser", &[("Shape", "Square")]),
    ] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        for (name, value) in changes {
            let device = &added["new_devices"][0]["device"];
            let now = set_by_name(&client, device, name, value).await;
            let number = value.trim_end_matches(" %");
            assert!(now.contains(number), "{name}: {now}");
        }
    }
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    let before = loudness().await;
    let add = json!({ "key": "effect:autopan", "track": track });
    let added = ok(&client, "device_add", add).await;
    // One point is a constant level of 25 %: -12 dB.
    for (name, value) in [
        ("Shape", "Drawn"),
        ("Points", "1"),
        ("Point 1 level", "25 %"),
        ("Line", "Smooth"),
        ("Soften", "10 ms"),
    ] {
        let device = &added["new_devices"][0]["device"];
        set_by_name(&client, device, name, value).await;
    }
    let fall = before - loudness().await;
    assert!((fall - 12.0).abs() < 1.5, "{fall}");
    client.cancel().await.unwrap();
}

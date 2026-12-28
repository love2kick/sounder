//! The safety limits.

use super::*;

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

/// The console commands with a path use only the folders of the agent (D200).
#[tokio::test(flavor = "current_thread")]
async fn console_files_stay_in_the_allowed_folders() {
    let home = home("console-files");
    let outside = TestDir::new("mcp-outside");
    let wave = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/bass_sounder_120.wav");
    let sound = outside.join("sound.wav");
    std::fs::copy(&wave, &sound).unwrap();
    let client = start(&home).await;
    let song = data_dir(&home).join("agent/song.sounder");
    std::fs::create_dir_all(song.parent().unwrap()).unwrap();
    ok(&client, "project_save", json!({ "path": song })).await;
    for line in ["miditrack patch", "miditrack synth2"] {
        ok(&client, "console", json!({ "line": line })).await;
    }
    let patch = "a.sounderpatch";
    ok(
        &client,
        "console",
        json!({ "line": format!("patch 1 save {patch}") }),
    )
    .await;
    let saved = data_dir(&home).join("agent").join(patch);
    assert!(saved.is_file());
    let (other, sound) = (outside.join(patch), sound.display());
    std::fs::copy(&saved, outside.join("b.sounderpatch")).unwrap();
    for line in [
        format!("patch 1 save {}", other.display()),
        format!("patch 1 load {}", outside.join("b.sounderpatch").display()),
        format!("patch 1 sample 1 {sound}"),
        format!("wavetable 2 1 import {sound}"),
        format!("ref {sound}"),
    ] {
        let error = fails(&client, "console", json!({ "line": line })).await;
        assert!(error.contains("does not let agents"), "{line}: {error}");
    }
    assert!(!other.exists());
    std::fs::copy(&wave, data_dir(&home).join("agent/own.wav")).unwrap();
    for line in ["patch 1 load a.sounderpatch", "ref own.wav"] {
        ok(&client, "console", json!({ "line": line })).await;
    }
    client.cancel().await.unwrap();
}

/// A file of the command line that does not exist stops the program with an error (D202).
#[test]
fn a_missing_file_of_the_command_line_is_an_error() {
    let home = TestDir::new("mcp-missing-file");
    let run = |file: &Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sounder"))
            .args(["--mcp", "--no-audio"])
            .arg(file)
            .env("HOME", &*home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("APPDATA", home.join("config"))
            .env("LOCALAPPDATA", home.join("data"))
            .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, &*home)))
            .env_remove("CLAP_PATH")
            .stdin(Stdio::null())
            .output()
            .expect("run sounder")
    };
    for file in ["halp", "song.sounder", "a/b.wav"] {
        let output = run(&home.join(file));
        let text = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{file}: {text}");
        assert!(text.contains("There is no file"), "{file}: {text}");
        assert!(text.contains(file.rsplit('/').next().unwrap()), "{text}");
    }
}

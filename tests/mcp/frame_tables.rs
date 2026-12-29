//! The frame tables of MDRC from an agent to the sound and back.

use super::*;

/// An agent writes an arpeggio from held keys, hears it in a render, undoes it with one step and
/// finds it in the console and in the saved project.
#[tokio::test(flavor = "current_thread")]
async fn an_agent_makes_a_sound_with_frame_tables() {
    let home = home("frame-tables");
    let client = start(&home).await;
    let track = ok(
        &client,
        "track_add",
        json!({ "kind": "midi", "instrument": "plugin:org.sounder.chip" }),
    )
    .await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(
        &client,
        "clip_create",
        json!({ "track": track, "bar": 1, "bars": 1 }),
    )
    .await;
    ok(
        &client,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": notes(&[(57, 0.0, 3.0)]) }),
    )
    .await;
    let tables = json!({ "frame_tables": {
        "wave": { "steps": ["N", "TP", "P"], "loop": 2 },
        "pitch": { "steps": [0, 12, "+7"], "loop": 1, "speed": 2 }
    } });
    ok(
        &client,
        "synth_patch_write",
        json!({ "track": track, "patch": tables }),
    )
    .await;
    let read = json!({ "track": track, "only_changed": true });
    let patch = ok(&client, "synth_patch_read", read.clone()).await;
    let on = &patch["frame_tables"];
    assert_eq!(on["pitch"]["steps"], json!(["+0", "+12", "+7"]), "{patch}");
    assert_eq!(on["wave"]["loop"], json!(2), "{patch}");
    let shown = ok(
        &client,
        "console",
        json!({ "line": format!("frametable {track}") }),
    )
    .await;
    assert!(
        shown.to_string().contains("N,TP,P speed=1 loop=2"),
        "{shown}"
    );

    let render = ok(
        &client,
        "render",
        json!({ "range": "1-1", "tail_seconds": 0 }),
    )
    .await;
    let peak = &render["files"][0]["analysis"]["peak_dbfs"];
    assert!(peak.as_f64().unwrap() > -40.0, "{render}");

    let wrong = fails(
        &client,
        "synth_patch_write",
        json!({ "track": track, "patch": { "frame_tables": { "pulse": { "steps": ["wide"] } } } }),
    )
    .await;
    assert!(wrong.contains("frame_tables.pulse.steps[0]"), "{wrong}");

    // The project file keeps the tables.
    let saved = ok(&client, "project_save", json!({})).await;
    let saved = saved["saved"].as_str().unwrap().to_owned();
    ok(&client, "console", json!({ "line": "undo" })).await;
    let patch = ok(&client, "synth_patch_read", read.clone()).await;
    assert_eq!(
        patch["frame_tables"]["pitch"]["steps"],
        json!([]),
        "{patch}"
    );
    ok(&client, "project_save", json!({})).await;
    ok(&client, "console", json!({ "line": "redo" })).await;
    ok(&client, "project_save", json!({})).await;
    ok(&client, "project_open", json!({ "path": saved })).await;
    let patch = ok(&client, "synth_patch_read", read).await;
    assert_eq!(&patch["frame_tables"], on);

    client.cancel().await.unwrap();
}

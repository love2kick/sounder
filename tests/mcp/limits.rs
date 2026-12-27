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

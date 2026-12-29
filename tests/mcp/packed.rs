//! A packed project in a real run: an agent packs a song, and another Sounder opens it.

use super::*;

#[tokio::test]
async fn an_agent_packs_a_song_and_another_home_opens_it() {
    let (first, second) = (home("pack-first"), home("pack-second"));
    let song = data_dir(&first).join("song.sounder");
    let client = start(&first).await;
    ok(&client, "track_add", json!({ "kind": "midi" })).await;
    ok(&client, "project_save", json!({ "path": song })).await;
    let packed = ok(&client, "project_pack", json!({ "path": "gift" })).await;
    let zip = data_dir(&first).join("gift.zip");
    assert_eq!(packed["packed"], json!(zip));
    assert_eq!(
        (&packed["files"], &packed["plugins"]),
        (&json!(0), &json!([]))
    );
    // An agent never replaces a file.
    let again = call(&client, "project_pack", json!({ "path": "gift.zip" })).await;
    assert_eq!(again.is_error, Some(true));
    client.cancel().await.unwrap();

    let copy = data_dir(&second).join("gift.zip");
    std::fs::create_dir_all(data_dir(&second)).unwrap();
    std::fs::copy(&zip, &copy).unwrap();
    let client = start(&second).await;
    let unpacked = ok(&client, "project_unpack", json!({ "path": copy })).await;
    let project = data_dir(&second).join("gift").join("gift.sounder");
    assert_eq!(unpacked["project"], json!(project));
    ok(&client, "project_open", json!({ "path": project })).await;
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"].as_array().unwrap().len(), 1);
    let text = std::fs::read_to_string(project).unwrap();
    assert!(!text.contains(&*first.to_string_lossy()));
    client.cancel().await.unwrap();
}

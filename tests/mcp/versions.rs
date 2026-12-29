//! The archive of versions in a real run: the program writes its last version before it ends.

use super::*;

/// Give the finished version files of all projects in the data folder `data`.
fn files(data: &Path) -> Vec<PathBuf> {
    let list = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten();
    list(data.join("archive"))
        .flat_map(|folder| list(folder.path()))
        .filter(|file| !file.file_name().to_string_lossy().starts_with('.'))
        .filter(|file| file.metadata().is_ok_and(|data| data.len() > 0))
        .map(|file| file.path())
        .collect()
}

#[tokio::test]
async fn a_run_leaves_versions_and_the_next_one_opens_them() {
    let home = home("versions");
    let data = data_dir(&home);
    let song = data.join("song.sounder");
    let client = start(&home).await;
    ok(&client, "track_add", json!({ "kind": "midi" })).await;
    ok(&client, "project_save", json!({ "path": song })).await;
    ok(&client, "track_add", json!({ "kind": "midi" })).await;
    // The agent leaves without a save.
    client.cancel().await.unwrap();
    // The client can come back before the server ends.
    for _ in 0..200 {
        if files(&data).len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let client = start(&home).await;
    ok(&client, "project_open", json!({ "path": song })).await;
    let list = ok(&client, "versions_list", json!({})).await;
    let items = list.as_array().expect("a list");
    let unsaved = items.iter().find(|item| item["saved"] == false);
    let unsaved = unsaved.expect("the close without a save");
    assert_eq!(
        (&unsaved["tracks"], &unsaved["project"]),
        (&json!(2), &json!("song"))
    );
    let args = json!({ "version": unsaved["version"] });
    let opened = ok(&client, "version_open", args).await;
    assert_eq!(opened["missing_files"], json!([]));
    let info = ok(&client, "project_info", json!({})).await;
    assert_eq!(info["tracks"].as_array().unwrap().len(), 2);
    // No tool takes the files of the archive.
    let file = files(&data).remove(0);
    let answer = call(&client, "project_open", json!({ "path": file })).await;
    assert_eq!(answer.is_error, Some(true));
    client.cancel().await.unwrap();
}

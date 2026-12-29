//! The versions for agents: a list and an open as a copy, inside the folders of the agent.

use super::*;
use crate::controller::NewTrack;
use crate::project_io::archive_dir;

/// Give the items of `versions_list` with the input `args`.
fn list(agent: &mut Agent, c: &mut Controller, args: Value) -> Vec<Value> {
    let Answer::Json(answer) = call(agent, c, "versions_list", args) else {
        panic!("a list");
    };
    answer.as_array().unwrap().clone()
}

#[test]
fn an_agent_lists_and_opens_the_versions_of_the_project() {
    let dir = sounder_test_dir::TestDir::new("agent-versions");
    let mut c = crate::controller::offline_controller();
    c.use_archive(&dir, false);
    c.add_track(NewTrack::Midi(None), None).unwrap();
    std::fs::create_dir(dir.join("a")).unwrap();
    let song = c.save_project(Some(dir.join("a/song"))).unwrap();
    c.add_track(NewTrack::Midi(None), None).unwrap();
    c.save_project(None).unwrap();
    // A copy of the project in a folder that the agent cannot use.
    std::fs::create_dir(dir.join("b")).unwrap();
    c.save_project(Some(dir.join("b/secret"))).unwrap();
    c.open_project(&song).unwrap();

    let mut agent = Agent::new(Roots::default());
    let items = list(&mut agent, &mut c, json!({}));
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(
        (&items[1]["reason"], &items[1]["tracks"]),
        (&json!("Save"), &json!(1))
    );
    let args = json!({ "version": items[1]["version"] });
    let answer = call(&mut agent, &mut c, "version_open", args);
    let Answer::Json(answer) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(answer["missing_files"], json!([]));
    assert_eq!((c.project().tracks().len(), c.project_path()), (1, None));
    for version in ["2020-01-01_00-00-00", "../../x", ""] {
        let args = json!({ "version": version });
        let answer = call(&mut agent, &mut c, "version_open", args);
        assert!(matches!(answer, Answer::Error(_)), "{version}: {answer:?}");
    }
    // The console has no way around the tools.
    for line in [
        "versions",
        "versions all",
        "openversion 2020-01-01_00-00-00",
        "keepversion x",
    ] {
        assert!(agent.console_command(&c, line).is_err(), "{line}");
    }
}

/// The folder of the archive is in the data folder, but no tool takes a file of it.
#[test]
fn the_folder_of_the_archive_is_closed() {
    let c = crate::controller::offline_controller();
    let agent = Agent::new(Roots {
        allowed: vec![archive_dir()],
    });
    let file = archive_dir().join("song 00000000000000aa/2026-12-17_18-30-05.sounder.gz");
    let error = agent.check_file(&c, &file).unwrap_err();
    assert!(error.contains("versions_list"), "{error}");
    assert!(
        agent
            .check_file(&c, &archive_dir().with_file_name("agent"))
            .is_ok()
    );
}

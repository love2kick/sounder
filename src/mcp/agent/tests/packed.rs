//! The packed project for agents: the tools and the console lines answer when the work is done.

use super::*;
use crate::console::{self, ConsoleCommand};

#[test]
fn console_lines_pack_and_unpack_and_name_the_files() {
    let dir = sounder_test_dir::TestDir::new("agent-pack");
    let mut c = crate::controller::offline_controller();
    c.stop_autosave();
    let mut agent = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    two_bar_song(&mut agent, &mut c);
    let depth = c.history_depth();
    let zip = dir.join("a gift.zip");
    let mut line = |agent: &mut Agent, word: &str| {
        let line = format!("{word} {}", zip.display());
        call(agent, &mut c, "console", json!({ "line": line }))
    };
    let answer = json_of(line(&mut agent, "pack"));
    let text = answer.as_str().unwrap();
    assert!(text.starts_with("Packed") && zip.is_file(), "{text}");
    let again = line(&mut agent, "packanyway");
    assert!(matches!(&again, Answer::Error(e) if e.contains("exists already")));
    let answer = json_of(line(&mut agent, "unpack"));
    let project = dir.join("a gift").join("a gift.sounder");
    assert!(
        answer
            .as_str()
            .unwrap()
            .contains(&*project.to_string_lossy())
    );
    assert!(project.is_file());
    // The open project stays.
    assert_eq!((c.history_depth(), c.project_path()), (depth, None));

    // The console of a person: the work runs in the background.
    let line = format!("unpack {}", zip.display());
    let command: ConsoleCommand = console::parse(&line).unwrap().unwrap();
    command.run(&mut c).unwrap();
    c.wait_pack(false);
    let second = dir.join("a gift 2").join("a gift.sounder");
    assert_eq!(c.take_unpacked(), Some(second));
}

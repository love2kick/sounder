use sounder_test_dir::TestDir;

use super::*;

/// The path of `file` in the extracted folder of an old version that is gone.
fn old(file: &str) -> PathBuf {
    let folder = if cfg!(windows) {
        r"C:\gone\sounder-0.6.2"
    } else {
        "/gone/sounder-0.6.2-linux-x86_64"
    };
    Path::new(folder).join(file)
}

#[test]
fn the_folders_are_next_to_the_program_in_the_bundle_or_in_the_source_tree() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
    let bundle = Path::new("/Applications/Sounder.app/Contents");
    assert_eq!(
        candidates(Some(&bundle.join("MacOS/sounder")), "demo"),
        [
            bundle.join("MacOS/demo"),
            bundle.join("Resources/demo"),
            PathBuf::from("/Applications/Sounder.app/demo"),
            source.clone(),
        ]
    );
    assert_eq!(candidates(None, "demo"), [source]);
    assert_eq!(find("no such folder", Path::is_dir), None);
    assert!(find("demo", Path::is_dir).is_some());
}

#[cfg(unix)]
#[test]
fn an_installed_program_uses_the_link_until_an_update_moves_it() {
    let app = TestDir::new("installed versions");
    for version in ["1", "2"] {
        std::fs::create_dir(app.join(version)).unwrap();
    }
    let link = app.join("current");
    let first = |version: &str| {
        candidates(Some(&app.join(version).join("sounder")), "demo")
            .first()
            .cloned()
    };
    assert_eq!(first("1"), Some(app.join("1/demo")), "no link");
    std::os::unix::fs::symlink("1", &link).unwrap();
    assert_eq!(first("1"), Some(link.join("demo")));
    // After an update, the program that runs keeps its own folders.
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("2", &link).unwrap();
    assert_eq!(first("1"), Some(app.join("1/demo")));
    assert_eq!(first("2"), Some(link.join("demo")));
}

#[test]
fn a_sound_of_an_old_folder_comes_from_this_program() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let hall = root.join("impulses/Hall.wav");
    assert_eq!(present(&hall), hall, "a file that is there stays");
    assert_eq!(present(&old("impulses/Hall.wav")), hall);
    // Another folder of the path can have the name of a program folder too.
    assert_eq!(present(&old("demo/impulses/Hall.wav")), hall);
    for file in [
        "impulses/My hall.wav",
        "sounds/Hall.wav",
        "impulses",
        "impulses/../Hall.wav",
    ] {
        assert_eq!(present(&old(file)), old(file), "{file}");
    }
}

#[test]
fn a_file_of_the_user_does_not_go_into_the_installation() {
    let dir = TestDir::new("installation");
    let song = dir.join("app/1/demo/song.sounder");
    std::fs::create_dir_all(song.parent().unwrap()).unwrap();
    assert!(!is_installed(&song));
    assert_eq!(check_save(&song), Ok(()));
    std::fs::write(dir.join("app").join(INSTALLED_MARK), "").unwrap();
    assert!(is_installed(&song));
    assert!(check_save(&song).unwrap_err().contains("another folder"));
    assert_eq!(check_save(&dir.join("song.sounder")), Ok(()));
}

#[test]
fn a_message_names_the_missing_parts() {
    // The folder `plugins` of a package (`scripts/build-plugins.sh`).
    let plugins = TestDir::new("plugins");
    assert!(!has_workstation_sounds(&plugins));
    std::fs::create_dir(plugins.join("Workstation.samples")).unwrap();
    std::fs::write(plugins.join("Workstation.samples/map.txt"), "").unwrap();
    assert!(has_workstation_sounds(&plugins));
    assert_eq!(missing_message(), None, "the source tree has all parts");
    assert_eq!(missing_parts(&[("a", true), ("b", true)]), None);
    let missing = missing_parts(&[("a", false), ("b", true), ("c", false)]);
    assert_eq!(missing.as_deref(), Some("a, c"));
}

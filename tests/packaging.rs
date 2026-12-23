//! Tests of the package scripts: the menu entry for Linux and the macOS bundle.
//! They write only into a scratch folder.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Make an empty scratch folder for one test.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("sounder {name} {}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

/// Give the command for a script of the source tree, with `home` as the home folder.
fn script(name: &str, home: &Path) -> Command {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let mut command = Command::new(scripts.join(name));
    command
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"));
    command
}

#[test]
fn the_menu_entry_installs_for_the_user_and_goes_away() {
    let home = scratch("desktop");
    let program = home.join("the $program");
    fs::write(&program, "").unwrap();
    let install = |argument: &Path| {
        let output = script("install-desktop.sh", &home).arg(argument).output();
        output.unwrap().status.success()
    };
    let files = [
        "applications/sounder.desktop",
        "mime/packages/sounder.xml",
        "icons/hicolor/16x16/apps/sounder.png",
        "icons/hicolor/512x512/apps/sounder.png",
        "icons/hicolor/scalable/apps/sounder.svg",
    ]
    .map(|file| home.join("data").join(file));
    assert!(!install(&program), "a file that is not a program");
    assert!(files.iter().all(|file| !file.exists()));

    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(install(&program));
    assert!(files.iter().all(|file| file.is_file()));
    let entry = fs::read_to_string(&files[0]).unwrap();
    let folder = home.display();
    let line = format!("Exec=\"{folder}/the \\\\$program\" %f");
    assert!(entry.lines().any(|l| l == line), "{entry}");

    assert!(install(Path::new("--remove")));
    assert!(files.iter().all(|file| !file.exists()));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn the_macos_bundle_has_the_program_its_folders_and_the_icon() {
    let stage = scratch("bundle");
    fs::write(stage.join("sounder"), "").unwrap();
    for folder in ["demo", "plugins", "presets", "impulses", "docs"] {
        fs::create_dir(stage.join(folder)).unwrap();
    }
    let mut command = script("macos-app.sh", &stage);
    let status = command.arg(&stage).arg("1.2.3").status().unwrap();
    assert!(status.success());
    let contents = stage.join("Sounder.app/Contents");
    assert!(contents.join("MacOS/sounder").is_file());
    for folder in ["demo", "plugins", "presets", "impulses"] {
        assert!(contents.join("Resources").join(folder).is_dir());
        assert!(!stage.join(folder).exists());
    }
    assert!(stage.join("docs").is_dir());
    let plist = fs::read_to_string(contents.join("Info.plist")).unwrap();
    assert!(plist.contains("<string>1.2.3</string>"));
    assert!(!plist.contains('@'));
    assert!(plist.contains("<key>CFBundleIconFile</key>\n  <string>sounder</string>"));
    assert!(contents.join("Resources/sounder.icns").is_file());
    fs::remove_dir_all(stage).unwrap();
}

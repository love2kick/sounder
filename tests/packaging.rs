//! Tests of the package scripts: the menu entry for Linux, the macOS bundle, the archives,
//! the licenses and the steps of the release workflow.
//! They write only into a scratch folder.
#![cfg(target_os = "linux")]

use sounder_test_dir::TestDir;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Make an empty scratch folder for one test.
fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("{name} folder"))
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
}

#[test]
fn the_macos_bundle_has_the_program_its_folders_and_the_icon() {
    let stage = scratch("bundle");
    fs::write(stage.join("sounder"), "").unwrap();
    for folder in ["demo", "plugins", "presets", "impulses", "docs"] {
        fs::create_dir(stage.join(folder)).unwrap();
    }
    let mut command = script("macos-app.sh", &stage);
    let status = command.arg(&*stage).arg("1.2.3").status().unwrap();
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
    // Finder opens a project with Sounder: the file type and its declaration.
    let project_type = "<string>org.sounder.project</string>";
    assert_eq!(plist.matches(project_type).count(), 2);
    assert!(plist.contains("<key>public.filename-extension</key>"));
    assert!(plist.contains("<string>sounder</string>\n        </array>"));
}

/// The version of this build. The release has the tag `v<VERSION>`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Put a program `name` with the shell script `body` into the folder `bin` of `home`.
fn fake_program(home: &Path, name: &str, body: &str) {
    let bin = home.join("bin");
    fs::create_dir_all(&bin).expect("a folder for the program");
    let file = bin.join(name);
    fs::write(&file, format!("#!/bin/sh\n{body}\n")).expect("the program file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("the right to run it");
}

/// Run a command with the programs of [`fake_program`] first in the path.
/// Gives the success and the text of both outputs.
fn run(command: &mut Command, home: &Path) -> (bool, String) {
    let path = std::env::var("PATH").expect("a path");
    let bin = home.join("bin");
    let output = command
        .env("PATH", format!("{}:{path}", bin.display()))
        .output()
        .expect("the script starts");
    let text = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8(text).expect("UTF-8"),
    )
}

/// Run `scripts/release.sh` with `arguments`.
fn release(home: &Path, arguments: &[&str]) -> (bool, String) {
    run(script("release.sh", home).args(arguments), home)
}

#[test]
fn windows_gets_a_zip_file_and_the_other_systems_a_tar_file() {
    let home = scratch("archive");
    let stage = home.join("sounder-1");
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("sounder"), "program").unwrap();
    // The computer of the tests can have no 7-Zip: this program tells its arguments.
    fake_program(&home, "7z", "echo \"$PWD $*\" >\"$HOME/arguments\"");
    let archive = |os: &str| {
        let (ok, text) = run(script("archive.sh", &home).arg(&stage).arg(os), &home);
        assert!(ok, "{text}");
        text.trim().to_owned()
    };

    let tar = home.join("sounder-1.tar.gz");
    assert_eq!(archive("linux"), tar.display().to_string());
    let list = Command::new("tar").arg("-tzf").arg(&tar).output().unwrap();
    assert_eq!(list.stdout, b"sounder-1/\nsounder-1/sounder\n");
    let list = Command::new("tar").arg("-tvzf").arg(&tar).output().unwrap();
    let list = String::from_utf8(list.stdout).unwrap();
    assert!(list.lines().all(|l| l.contains(" root/root ")), "{list}");

    let zip = home.join("sounder-1.zip");
    fs::write(&zip, "an old file").unwrap();
    assert_eq!(archive("windows"), zip.display().to_string());
    assert!(!zip.exists(), "7-Zip must not add to an old file");
    let arguments = fs::read_to_string(home.join("arguments")).unwrap();
    let folder = home.display();
    assert_eq!(
        arguments.trim(),
        format!("{folder} a -tzip -bso0 -bsp0 sounder-1.zip sounder-1")
    );
}

#[test]
fn the_package_names_the_license_of_each_crate() {
    let home = scratch("licenses");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/third-party-licenses.py");
    let (ok, text) = run(Command::new(&script).arg(&*home), &home);
    assert!(ok, "{text}");
    assert!(home.join("THIRD_PARTY_LICENSES_RUST.html").is_file());
    let text = fs::read_to_string(home.join("THIRD_PARTY_LICENSES.txt")).unwrap();
    for part in [
        "\negui 0.",
        "\nsymphonia 0.",
        "License: MPL-2.0\n",
        "Mozilla Public License Version 2.0",
        "SIL OPEN FONT LICENSE",
        "UBUNTU FONT LICENCE",
        "Music Synthesizer for Android",
        "demo/SOURCES.md",
    ] {
        assert!(text.contains(part), "{part}");
    }
    assert!(!text.contains("\nsounder"), "only the works of others");
    assert!(!text.contains("\ncriterion "), "only the linked crates");

    // A crate without a license stops the package.
    let manifest = home.join("Cargo.toml");
    let metadata = format!(
        r#"{{"packages": [{{"name": "odd", "version": "1.0.0", "source": "registry",
            "manifest_path": "{}", "license": null, "license_file": null}}]}}"#,
        manifest.display()
    );
    fs::write(home.join("metadata"), metadata).unwrap();
    let body = "if [ $1 = tree ]; then echo 'odd v1.0.0'; else cat \"$HOME/metadata\"; fi";
    fake_program(&home, "cargo", body);
    let empty = home.join("empty");
    fs::create_dir(&empty).unwrap();
    let mut command = Command::new(&script);
    command.arg(&empty).args(["--target", "x"]);
    command.env("HOME", &*home).env("CARGO", "cargo");
    fs::remove_file(home.join("THIRD_PARTY_LICENSES.txt")).unwrap();
    fs::remove_file(home.join("THIRD_PARTY_LICENSES_RUST.html")).unwrap();
    let (ok, text) = run(&mut command, &home);
    assert!(
        !ok && text.contains("odd 1.0.0 has no license data"),
        "{text}"
    );
}

#[test]
fn the_release_needs_the_tag_of_the_version_and_its_notes() {
    let home = scratch("release check");
    let tag = format!("v{VERSION}");
    let (ok, text) = release(&home, &["check", &tag]);
    assert!(ok, "{text}");
    assert!(release(&home, &["check"]).0);
    for wrong in [VERSION, "v0.0.1", "", "v"] {
        assert!(!release(&home, &["check", wrong]).0, "{wrong:?}");
    }

    // A source tree with a version that has no notes.
    let scripts = home.join("scripts");
    fs::create_dir(&scripts).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/release.sh");
    fs::copy(source, scripts.join("release.sh")).unwrap();
    fs::write(home.join("Cargo.toml"), "version = \"9.9.9\"\n").unwrap();
    let mut command = Command::new(scripts.join("release.sh"));
    let (ok, text) = run(command.args(["check", "v9.9.9"]), &home);
    assert!(
        !ok && text.contains("docs/release-notes/9.9.9.md"),
        "{text}"
    );
}

#[test]
fn the_draft_release_has_all_packages_and_a_published_release_stays() {
    let home = scratch("draft");
    let packages = home.join("packages");
    fs::create_dir(&packages).unwrap();
    let folder = packages.to_str().unwrap();
    let tag = format!("v{VERSION}");
    let package = |system: &str| packages.join(format!("sounder-{VERSION}-{system}"));
    fs::write(package("linux-x86_64.tar.gz"), "linux").unwrap();
    fs::write(package("macos-arm64.tar.gz"), "macos").unwrap();
    let (ok, text) = release(&home, &["sums", folder]);
    assert!(!ok && text.contains("no package for windows"), "{text}");
    fs::write(package("windows-x86_64.zip"), "windows").unwrap();
    assert!(release(&home, &["sums", folder]).0);
    let sums = fs::read_to_string(packages.join("SHA256SUMS.txt")).unwrap();
    assert_eq!(sums.lines().count(), 3);

    // `gh` writes its commands into a file. `view` gives the state of the release.
    let draft = |view: &str| {
        let body = format!("echo \"$*\" >>\"$HOME/log\"\nif [ \"$2\" = view ]; then {view}; fi");
        fake_program(&home, "gh", &body);
        fs::write(home.join("log"), "").unwrap();
        let (ok, text) = release(&home, &["draft", &tag, folder]);
        let log = fs::read_to_string(home.join("log")).unwrap();
        let changes: Vec<String> = log.lines().skip(1).map(str::to_owned).collect();
        (ok, changes, text)
    };
    let (ok, changes, text) = draft("echo 'release not found' >&2; exit 1");
    assert!(ok, "{text}");
    let start = format!("release create {tag} --draft --verify-tag ");
    assert!(
        changes.len() == 1 && changes[0].starts_with(&start),
        "{changes:?}"
    );
    for part in [
        "linux",
        "macos",
        "windows",
        "SHA256SUMS.txt",
        &format!("{VERSION}.md"),
    ] {
        assert!(changes[0].contains(part), "{part}: {changes:?}");
    }

    let (ok, changes, text) = draft("echo 'a notice' >&2; echo true");
    assert!(ok, "{text}");
    let start = format!("release upload {tag} --clobber ");
    assert!(
        changes.len() == 1 && changes[0].starts_with(&start),
        "{changes:?}"
    );

    for view in ["echo false", "echo 'HTTP 502' >&2; exit 1"] {
        let (ok, changes, _) = draft(view);
        assert!(!ok && changes.is_empty(), "{view}: {changes:?}");
    }
    fs::write(package("windows-x86_64.zip"), "changed").unwrap();
    assert!(!draft("echo true").0, "a file without its checksum");
}

/// `winit` must get the empty blur crate of `patches/`: the crate from crates.io brings code
/// with the license LGPL-2.1-or-later into the program. A new `winit` can ask for another version,
/// and Cargo then takes the original again.
#[test]
fn the_program_has_no_blur_code_with_the_lgpl() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    let crates: Vec<&str> = lock
        .split("[[package]]")
        .filter(|package| package.contains("name = \"wayland-protocols-plasma\""))
        .collect();
    assert_eq!(crates.len(), 1, "one version");
    assert!(!crates[0].contains("source = "), "{}", crates[0]);
}

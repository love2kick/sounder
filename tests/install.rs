//! Tests of the installation script for Linux (`scripts/install-desktop.sh`): the copy of the
//! package, the update, the removal and the menu entry.
//! They write only into a scratch folder.
#![cfg(target_os = "linux")]
// The helper functions of the tests are outside of the test functions.
#![allow(clippy::unwrap_used)]

use sounder_test_dir::TestDir;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The parts of the small package of the tests.
const PARTS: [&str; 10] = [
    "sounder",
    "demo",
    "presets",
    "impulses",
    "plugins",
    "docs",
    "scripts",
    "assets",
    "README.md",
    "package.txt",
];

/// A home folder with a space and a quote in its name. The drop makes the folders of the
/// installation writable, so the test folder can go away.
struct Home(TestDir);

impl Drop for Home {
    fn drop(&mut self) {
        let mut command = Command::new("chmod");
        let _ = command.args(["-R", "u+w"]).arg(&*self.0).status();
    }
}

impl Home {
    fn new(name: &str) -> Self {
        Self(TestDir::new(&format!("{name}'s folder")))
    }

    /// The data folder of the user.
    fn data(&self) -> PathBuf {
        self.0.join("my data")
    }

    /// The installation folder.
    fn app(&self) -> PathBuf {
        self.data().join("sounder/app")
    }

    /// The menu entry.
    fn entry(&self) -> PathBuf {
        self.data().join("applications/sounder.desktop")
    }

    /// Make an extracted package `version`. The program is a copy of `bash`:
    /// it needs no other file and can wait (`sleep` can be a link to a program with many names).
    fn package(&self, version: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let package = self.0.join(format!("Downloads (1)/sounder-{version}"));
        for folder in [
            "demo/audio",
            "presets",
            "impulses",
            "plugins",
            "docs",
            "scripts",
        ] {
            fs::create_dir_all(package.join(folder)).unwrap();
        }
        fs::write(package.join("demo/audio/kick.wav"), version).unwrap();
        fs::write(package.join("README.md"), version).unwrap();
        let bash = Command::new("sh").args(["-c", "command -v bash"]).output();
        let bash = String::from_utf8(bash.unwrap().stdout).unwrap();
        fs::copy(bash.trim(), package.join("sounder")).unwrap();
        let script = "scripts/install-desktop.sh";
        fs::copy(root.join(script), package.join(script)).unwrap();
        for assets in ["assets/icon", "assets/linux"] {
            fs::create_dir_all(package.join(assets)).unwrap();
            for file in fs::read_dir(root.join(assets)).unwrap() {
                let file = file.unwrap();
                fs::copy(file.path(), package.join(assets).join(file.file_name())).unwrap();
            }
        }
        let list = format!("sounder {version}\n{}\n", PARTS.join("\n"));
        fs::write(package.join("package.txt"), list).unwrap();
        package
    }

    /// Run the script in the folder `package`. Give its success and the text of its outputs.
    fn run(&self, package: &Path, arguments: &[&str]) -> (bool, String) {
        let output = Command::new(package.join("scripts/install-desktop.sh"))
            .args(arguments)
            .env("HOME", &*self.0)
            .env("XDG_DATA_HOME", self.data())
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    }

    /// Install the package and check that it worked.
    fn install(&self, package: &Path) -> String {
        let (ok, text) = self.run(package, &[]);
        assert!(ok, "{text}");
        text
    }

    /// The names in the installation folder.
    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.app()).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != ".lock" && name != "INSTALLED_BY_SOUNDER.txt")
            .collect();
        names.sort();
        names
    }

    /// The version that the link `current` leads to.
    fn current(&self) -> String {
        fs::read_to_string(self.app().join("current/README.md")).unwrap()
    }
}

/// A program that runs until the drop.
struct Running(Child);

impl Running {
    fn start(program: &Path) -> Self {
        let mut command = Command::new(program);
        // It waits for its input, which comes to its end with this value.
        let command = command.args(["-c", "read line"]).stdin(Stdio::piped());
        Self(command.spawn().unwrap())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_installed_copy_works_without_the_download() {
    let home = Home::new("install");
    let package = home.package("1.0.0");
    fs::write(package.join("my song.sounder"), "a file of the user").unwrap();
    let text = home.install(&package);
    assert!(text.contains("You can delete the download"), "{text}");
    fs::remove_dir_all(&package).unwrap();

    assert_eq!(home.names(), ["1.0.0", "current"]);
    let current = home.app().join("current");
    for part in PARTS {
        assert!(current.join(part).exists(), "{part}");
    }
    assert!(!current.join("my song.sounder").exists());
    assert_eq!(home.current(), "1.0.0");
    let program = current.join("sounder");
    let run = Command::new(&program)
        .args(["-c", "true"])
        .status()
        .unwrap();
    assert!(run.success(), "the copy starts");
    let entry = fs::read_to_string(home.entry()).unwrap();
    let line = format!("Exec=\"{}\" %f", program.display());
    assert!(entry.lines().any(|l| l == line), "{entry}");
    // A file of the user cannot get into the folders that an update deletes.
    assert!(fs::write(current.join("demo/song.sounder"), "").is_err());

    // The script of the copy writes a lost menu entry again, and removes all.
    fs::remove_file(home.entry()).unwrap();
    home.install(&current);
    assert!(home.entry().is_file());
    assert_eq!(home.names(), ["1.0.0", "current"]);
    let song = home.data().join("sounder/song.sounder");
    fs::write(&song, "a file of the user").unwrap();
    let (ok, text) = home.run(&current, &["--remove"]);
    assert!(ok, "{text}");
    assert!(!home.app().exists() && !home.entry().exists());
    assert!(song.is_file());
}

#[test]
fn an_update_replaces_the_old_version_and_waits_for_a_program_that_runs() {
    let home = Home::new("update");
    home.install(&home.package("1.0.0"));
    let program = home.app().join("current/sounder");
    let running = Running::start(&program);
    let text = home.install(&home.package("1.1.0"));
    assert!(text.contains("still runs"), "{text}");
    assert_eq!(home.current(), "1.1.0");
    assert_eq!(home.names(), ["1.0.0", "1.1.0", "current"]);
    let sound = home.app().join("1.0.0/demo/audio/kick.wav");
    assert_eq!(fs::read_to_string(sound).unwrap(), "1.0.0");

    let new = Running::start(&program);
    let (ok, text) = home.run(&home.app().join("current"), &["--remove"]);
    assert!(!ok && text.contains("Sounder runs"), "{text}");
    assert_eq!(home.current(), "1.1.0");
    drop((running, new));

    // The same version again: a new copy, and the old ones go away.
    home.install(&home.package("1.1.0"));
    assert_eq!(home.names(), ["1.1.0-2", "current"]);
    assert_eq!(home.current(), "1.1.0");
}

#[test]
fn a_copy_that_stops_in_the_middle_leaves_the_old_version() {
    let home = Home::new("stop");
    home.install(&home.package("1.0.0"));
    let package = home.package("1.1.0");
    // A file without the right to read it stops the copy. The user `root` can read it.
    let kick = package.join("demo/audio/kick.wav");
    fs::set_permissions(&kick, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&kick).is_err() {
        let (ok, text) = home.run(&package, &[]);
        assert!(!ok, "{text}");
        assert_eq!(home.names(), ["1.0.0", "current"]);
        assert_eq!(home.current(), "1.0.0");
    }
    fs::set_permissions(&kick, fs::Permissions::from_mode(0o644)).unwrap();

    // A package without a part changes nothing.
    fs::rename(package.join("impulses"), package.join("other")).unwrap();
    let (ok, text) = home.run(&package, &[]);
    assert!(!ok && text.contains("impulses is missing"), "{text}");
    assert_eq!(home.current(), "1.0.0");
    fs::rename(package.join("other"), package.join("impulses")).unwrap();

    // What a killed script leaves goes away with the next run.
    fs::create_dir(home.app().join("partial.abc")).unwrap();
    symlink("nowhere", home.app().join("current.new")).unwrap();
    home.install(&package);
    assert_eq!(home.names(), ["1.1.0", "current"]);
    assert_eq!(home.current(), "1.1.0");
}

#[test]
fn a_folder_that_is_no_installation_stays() {
    let home = Home::new("other");
    let package = home.package("1.0.0");
    let song = home.app().join("song.sounder");
    fs::create_dir_all(home.app()).unwrap();
    fs::write(&song, "a file of the user").unwrap();
    for arguments in [&[][..], &["--remove"]] {
        let (ok, text) = home.run(&package, arguments);
        assert!(!ok && text.contains("is not an installation"), "{text}");
        assert_eq!(home.names(), ["song.sounder"]);
    }

    // A link to another folder is no installation too.
    let music = home.0.join("music");
    fs::rename(home.app(), &music).unwrap();
    symlink(&music, home.app()).unwrap();
    for arguments in [&[][..], &["--remove"]] {
        assert!(!home.run(&package, arguments).0);
        assert_eq!(home.names(), ["song.sounder"]);
    }

    // The removal keeps files that the script did not make.
    fs::remove_file(home.app()).unwrap();
    home.install(&package);
    fs::write(&song, "a file of the user").unwrap();
    let (ok, text) = home.run(&package, &["--remove"]);
    assert!(ok && text.contains("Other files stay"), "{text}");
    assert_eq!(home.names(), ["song.sounder"]);
}

#[test]
fn a_link_starts_the_program_at_its_place() {
    let home = Home::new("link");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let program = home.0.join("the $program");
    fs::write(&program, "").unwrap();
    let path = program.to_str().unwrap();
    let files = [
        "applications/sounder.desktop",
        "mime/packages/sounder.xml",
        "icons/hicolor/16x16/apps/sounder.png",
        "icons/hicolor/512x512/apps/sounder.png",
        "icons/hicolor/scalable/apps/sounder.svg",
    ]
    .map(|file| home.data().join(file));
    assert!(!home.run(root, &["--link", path]).0, "not a program");
    let (ok, text) = home.run(root, &[]);
    assert!(!ok && text.contains("--link"), "the source tree: {text}");
    assert!(!home.run(root, &[path]).0, "a path needs --link");
    assert!(files.iter().all(|file| !file.exists()));

    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let (ok, text) = home.run(root, &["--link", path]);
    assert!(ok, "{text}");
    assert!(files.iter().all(|file| file.is_file()));
    assert!(!home.app().exists(), "no copy");
    let entry = fs::read_to_string(&files[0]).unwrap();
    let line = format!("Exec=\"{}/the \\\\$program\" %f", home.0.display());
    assert!(entry.lines().any(|l| l == line), "{entry}");

    assert!(home.run(root, &["--remove"]).0);
    assert!(files.iter().all(|file| !file.exists()));
}

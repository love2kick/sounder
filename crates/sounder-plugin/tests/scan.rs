//! Tests of the plugin scan: folder search, broken files and the child process.
//!
//! A shell script takes the place of the scan process, so these tests need Unix.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sounder_model::PluginFormat;
use sounder_plugin::catalog::{self, ScanRequest, Scanner};
use sounder_plugin::folders::{FolderState, SearchFolder};

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sounder-test-scan-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the test folder can be made");
    dir
}

/// The lock of the tests that write and start scripts.
///
/// On Linux, a file that is open for write cannot start ("Text file busy").
/// A fork in another test thread copies the open file of a script that this
/// thread writes, until the child starts its own program. Then the start of
/// the script fails. One test at a time with scripts prevents this.
static SCRIPTS: Mutex<()> = Mutex::new(());

/// Take the lock of the script tests. A failed test does not block the others.
fn script_lock() -> MutexGuard<'static, ()> {
    SCRIPTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Write an executable shell script. Give its path.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("the script can be written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
        .expect("the script can be made executable");
    path
}

#[test]
fn broken_file_gives_scan_error_not_crash() {
    let dir = test_dir("broken");
    fs::write(dir.join("broken.clap"), "this is not a plugin").unwrap();
    let catalog = catalog::scan(std::slice::from_ref(&dir), &Scanner::InProcess, None, false);
    assert!(catalog.plugins().is_empty());
    assert_eq!(catalog.errors().len(), 1);
    assert_eq!(catalog.errors()[0].path, dir.join("broken.clap"));
}

#[test]
fn crash_in_child_process_gives_scan_error() {
    let _lock = script_lock();
    let dir = test_dir("crash");
    fs::write(dir.join("crash.clap"), "x").unwrap();
    // The child crashes like a plugin with a segmentation fault.
    let program = script(&dir, "crash.sh", "kill -SEGV $$");
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(5),
    };
    let catalog = catalog::scan(std::slice::from_ref(&dir), &scanner, None, false);
    assert!(catalog.plugins().is_empty());
    assert!(
        catalog.errors()[0].message.contains("stopped"),
        "{:?}",
        catalog.errors()
    );
}

#[test]
fn hanging_child_process_is_stopped() {
    let _lock = script_lock();
    let dir = test_dir("hang");
    fs::write(dir.join("hang.clap"), "x").unwrap();
    let program = script(&dir, "hang.sh", "sleep 10");
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_millis(200),
    };
    let catalog = catalog::scan(&[dir], &scanner, None, false);
    assert!(
        catalog.errors()[0].message.contains("did not answer"),
        "{:?}",
        catalog.errors()
    );
}

#[test]
fn child_result_is_read_and_cached() {
    let _lock = script_lock();
    let dir = test_dir("cache");
    let plugins = dir.join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let file = plugins.join("ok.clap");
    fs::write(&file, "x").unwrap();
    let counter = dir.join("count");
    let answer = format!(
        r#"Ok([(id: "org.example.a", name: "A", vendor: "V", version: "1", path: "{}", features: ["audio-effect"])])"#,
        file.display()
    );
    let program = script(
        &dir,
        "ok.sh",
        &format!("echo run >> {}\necho '{answer}'", counter.display()),
    );
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(5),
    };
    let cache = dir.join("cache.ron");
    let folders = [SearchFolder::own(plugins.clone(), PluginFormat::Clap)];
    let first = catalog::scan(
        std::slice::from_ref(&plugins),
        &scanner,
        Some(&cache),
        false,
    );
    assert_eq!(first.plugins().len(), 1);
    assert_eq!(first.find("org.example.a").unwrap().name, "A");
    // The start reads only the cache: the same catalog, without the child.
    assert_eq!(catalog::cached(Some(&cache), &folders), first);
    assert_eq!(
        catalog::cached(Some(&dir.join("none.ron")), &folders)
            .plugins()
            .len(),
        0
    );

    // A folder that left the lists gives nothing, also before the next scan.
    assert!(catalog::cached(Some(&cache), &[]).plugins().is_empty());

    // The second scan uses the cache: the child does not run again.
    let second = catalog::scan(
        std::slice::from_ref(&plugins),
        &scanner,
        Some(&cache),
        false,
    );
    assert_eq!(second, first);
    assert_eq!(fs::read_to_string(&counter).unwrap().lines().count(), 1);

    // A rescan ignores the cache.
    catalog::scan(std::slice::from_ref(&plugins), &scanner, Some(&cache), true);
    assert_eq!(fs::read_to_string(&counter).unwrap().lines().count(), 2);

    // A rescan of one file reads only that file, and the progress names each file.
    let other = plugins.join("other.clap");
    fs::write(&other, "x").unwrap();
    catalog::scan(
        std::slice::from_ref(&plugins),
        &scanner,
        Some(&cache),
        false,
    );
    assert_eq!(fs::read_to_string(&counter).unwrap().lines().count(), 3);
    let mut seen = Vec::new();
    catalog::scan_with(
        &ScanRequest {
            folders: &folders,
            scanner: &scanner,
            cache: Some(&cache),
            rescan: &|path| path == file,
            cancel: &AtomicBool::new(false),
        },
        &mut |p| seen.push((p.done, p.total, p.path.to_owned())),
    );
    assert_eq!(fs::read_to_string(&counter).unwrap().lines().count(), 4);
    seen.sort();
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[0].0, seen[0].1, seen[1].0), (0, 2, 1));
    assert!(seen.iter().any(|(_, _, path)| *path == file));
}

/// Give the text of a scan process for one plugin `id` in `file`.
fn answer(file: &Path, id: &str) -> String {
    format!(
        r#"(id: "{id}", name: "{id}", vendor: "V", version: "1", path: "{}", features: [])"#,
        file.display()
    )
}

/// P-2, P-3: each folder has its number of plugins, duplicates and failed
/// files, and a folder that is gone has its warning.
#[test]
fn the_scan_reports_each_folder() {
    let _lock = script_lock();
    let dir = test_dir("reports");
    let (one, two) = (dir.join("one"), dir.join("two"));
    for (folder, name) in [(&one, "a"), (&two, "a"), (&two, "b"), (&two, "bad")] {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(format!("{name}.clap")), "x").unwrap();
    }
    // The ID of a plugin is the name of its file: "a" is in both folders.
    let line = answer(Path::new("$2"), "$name").replace('"', "\\\"");
    let program = script(
        &dir,
        "ids.sh",
        &format!("name=$(basename \"$2\" .clap)\n[ $name = bad ] && exit 3\necho \"Ok([{line}])\""),
    );
    let folders = [&one, &two, &dir.join("gone")]
        .map(|path| SearchFolder::own(path.clone(), PluginFormat::Clap));
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(5),
    };
    let request = ScanRequest {
        folders: &folders,
        scanner: &scanner,
        cache: None,
        rescan: &|_| false,
        cancel: &AtomicBool::new(false),
    };
    let result = catalog::scan_with(&request, &mut |_| {}).unwrap();
    let numbers: Vec<_> = result
        .folders
        .iter()
        .map(|f| (f.plugins, f.duplicates, f.failed))
        .collect();
    assert_eq!(numbers, [(1, 0, 0), (1, 1, 1), (0, 0, 0)]);
    assert_eq!(result.folders[2].state, FolderState::Missing);
    assert_eq!(result.catalog.plugins().len(), 2);
}

/// A file with hundreds of plugins gives more text than a pipe holds.
#[test]
fn a_long_child_result_does_not_hang() {
    let _lock = script_lock();
    let dir = test_dir("long");
    let file = dir.join("many.clap");
    fs::write(&file, "x").unwrap();
    let all: Vec<_> = (0..1_500)
        .map(|n| answer(&file, &format!("org.example.{n}")))
        .collect();
    let text = dir.join("answer.txt");
    fs::write(&text, format!("Ok([{}])\n", all.join(","))).unwrap();
    assert!(fs::metadata(&text).unwrap().len() > 100_000);
    let program = script(&dir, "long.sh", &format!("cat {}", text.display()));
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(5),
    };
    let catalog = catalog::scan(&[dir], &scanner, None, false);
    assert!(catalog.errors().is_empty(), "{:?}", catalog.errors());
    assert_eq!(catalog.plugins().len(), 1_500);
}

/// A cancelled scan stops its child at once and keeps the files that it read.
#[test]
fn a_cancelled_scan_stops_and_keeps_its_results() {
    let _lock = script_lock();
    let dir = test_dir("cancel");
    for name in ["a.clap", "b.clap"] {
        fs::write(dir.join(name), "x").unwrap();
    }
    let line = answer(&dir.join("a.clap"), "org.example.a");
    let program = script(
        &dir,
        "slow.sh",
        &format!("case $2 in *b.clap) sleep 20;; esac\necho 'Ok([{line}])'"),
    );
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(30),
    };
    let folders = [SearchFolder::own(dir.clone(), PluginFormat::Clap)];
    let cache = dir.join("cache.ron");
    let cancel = AtomicBool::new(false);
    let request = ScanRequest {
        folders: &folders,
        scanner: &scanner,
        cache: Some(&cache),
        rescan: &|_| false,
        cancel: &cancel,
    };
    let started = std::time::Instant::now();
    let result = catalog::scan_with(&request, &mut |p| {
        cancel.store(p.done == 1, Ordering::Relaxed);
    });
    assert_eq!(result, None);
    assert!(started.elapsed() < Duration::from_secs(10));
    let kept = catalog::cached(Some(&cache), &folders);
    assert!(kept.find("org.example.a").is_some());
    assert!(kept.errors().is_empty(), "the stopped file is not an error");
}

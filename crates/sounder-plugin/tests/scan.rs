//! Tests of the plugin scan: folder search, broken files and the child process.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sounder_plugin::catalog::{self, Scanner};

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
fn finds_clap_files_in_sub_folders() {
    let dir = test_dir("find");
    fs::create_dir_all(dir.join("vendor/sub")).unwrap();
    fs::write(dir.join("a.clap"), "x").unwrap();
    fs::write(dir.join("vendor/sub/b.CLAP"), "x").unwrap();
    fs::write(dir.join("vendor/readme.txt"), "x").unwrap();
    let files = catalog::find_files(&[dir.clone(), dir.join("missing")]);
    assert_eq!(files, [dir.join("a.clap"), dir.join("vendor/sub/b.CLAP")]);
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
    let first = catalog::scan(
        std::slice::from_ref(&plugins),
        &scanner,
        Some(&cache),
        false,
    );
    assert_eq!(first.plugins().len(), 1);
    assert_eq!(first.find("org.example.a").unwrap().name, "A");
    // The start reads only the cache: the same catalog, without the child.
    assert_eq!(catalog::cached(Some(&cache)), first);
    assert_eq!(
        catalog::cached(Some(&dir.join("none.ron"))).plugins().len(),
        0
    );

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
        &[plugins],
        &scanner,
        Some(&cache),
        &|path| path == file,
        &mut |p| seen.push((p.done, p.total, p.path.to_owned())),
    );
    assert_eq!(fs::read_to_string(&counter).unwrap().lines().count(), 4);
    seen.sort();
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[0].0, seen[0].1, seen[1].0), (0, 2, 1));
    assert!(seen.iter().any(|(_, _, path)| *path == file));
}

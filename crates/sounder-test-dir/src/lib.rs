//! Folders for tests that remove themselves.
//!
//! This crate is only a dev-dependency: the program never links it. A test makes each
//! folder with [`TestDir`]. Its drop removes the folder, also when the test panics. Data
//! that a test process shares and never drops goes into [`process_dir`].
//!
//! Bind the guard to a name that lives until the end of the test (`let dir = …`, not
//! `let _ = …`), and before the things that write into the folder: Rust drops the last
//! value first.

use std::ffi::c_int;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::{env, fs, io, process, thread};

/// The number of times that a removal starts, with [`REMOVE_PAUSE`] between them.
const REMOVE_TRIES: u32 = 100;

/// The pause before the next try of a removal.
const REMOVE_PAUSE: Duration = Duration::from_millis(20);

/// A new empty folder in the temporary folder of the system. The drop removes it.
#[derive(Debug)]
#[must_use = "the folder goes away with this value"]
pub struct TestDir(PathBuf);

impl TestDir {
    /// Make the folder `sounder-test-<name>-<process>-<number>`.
    ///
    /// # Panics
    ///
    /// Panics if the system cannot make the folder.
    pub fn new(name: &str) -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("sounder-test-{name}-{}-{number}", process::id()));
        // An older process with the same number that was killed can have left its folder.
        remove(&path);
        fs::create_dir_all(&path)
            .unwrap_or_else(|e| panic!("cannot make the test folder {}: {e}", path.display()));
        Self(path)
    }
}

impl Deref for TestDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// A value that uses a [`TestDir`], for example a window that shows its files.
///
/// It works as the value. The drop ends the value first, then it removes the folder.
#[derive(Debug)]
pub struct WithDir<T> {
    // The order of the fields is the order of the drops.
    value: T,
    dir: TestDir,
}

impl<T> WithDir<T> {
    /// Keep `dir` as long as `value`.
    pub fn new(value: T, dir: TestDir) -> Self {
        Self { value, dir }
    }

    /// Give the folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl<T> Deref for WithDir<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for WithDir<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

/// Give the one folder that all tests of this process share. The end of the process removes it.
///
/// Use it for statics and caches: Rust never drops a static. A process that a signal kills
/// leaves the folder.
///
/// # Panics
///
/// Panics if the system cannot make the folder.
pub fn process_dir() -> &'static Path {
    static DIR: OnceLock<TestDir> = OnceLock::new();

    extern "C" fn remove_at_exit() {
        if let Some(dir) = DIR.get() {
            remove(dir);
        }
    }

    unsafe extern "C" {
        /// Call `function` at the end of the process (C standard library).
        safe fn atexit(function: extern "C" fn()) -> c_int;
    }

    DIR.get_or_init(|| {
        assert_eq!(atexit(remove_at_exit), 0, "no place for an exit function");
        TestDir::new("process")
    })
}

/// Remove `path` with all its content.
///
/// A thread or a process that ends can still write into the folder, so an error starts the
/// removal again. The last error is only a message: a panic here would hide the failed test.
fn remove(path: &Path) {
    for _ in 1..REMOVE_TRIES {
        if try_remove(path).is_ok() {
            return;
        }
        thread::sleep(REMOVE_PAUSE);
    }
    if let Err(e) = try_remove(path) {
        eprintln!("cannot remove the test folder {}: {e}", path.display());
    }
}

/// Remove `path` one time. A folder that is not there is no error.
fn try_remove(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::process::Command;

    /// The variable that starts [`leaves_nothing_but_a_failure`] with its panics.
    const FAIL: &str = "SOUNDER_TEST_DIR_FAIL";

    #[test]
    fn a_folder_goes_away_with_its_content_also_after_a_panic() {
        let dir = TestDir::new("drop");
        let path = dir.to_path_buf();
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/file"), "x").unwrap();
        let other = TestDir::new("drop");
        assert_ne!(other.0, dir.0, "each folder is new");
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _dir = dir;
            panic!("the test fails");
        }));
        assert!(result.is_err() && !path.exists() && other.exists());
    }

    #[test]
    fn a_folder_that_is_gone_and_a_late_writer_are_no_errors() {
        let gone = TestDir::new("gone");
        fs::remove_dir_all(&gone).unwrap();
        drop(gone);

        let dir = TestDir::new("late");
        let path = dir.to_path_buf();
        let writer = thread::spawn({
            let path = path.clone();
            move || (0..500).for_each(|n| drop(fs::write(path.join(format!("{n}")), "x")))
        });
        drop(dir);
        writer.join().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_value_ends_before_its_folder() {
        struct Writer(PathBuf);
        impl Drop for Writer {
            fn drop(&mut self) {
                fs::write(&self.0, "the last words").unwrap();
            }
        }
        let dir = TestDir::new("value");
        let path = dir.to_path_buf();
        let writer = WithDir::new(Writer(dir.join("end")), dir);
        assert_eq!(writer.dir(), path);
        assert_eq!(writer.0, path.join("end"));
        drop(writer);
        assert!(!path.exists());
    }

    /// The child of [`a_failed_test_process_leaves_nothing`]. In a usual run it does nothing.
    #[test]
    fn leaves_nothing_but_a_failure() {
        if env::var_os(FAIL).is_none() {
            return;
        }
        let dir = TestDir::new("fails");
        fs::write(dir.join("file"), "x").unwrap();
        fs::write(process_dir().join("file"), "x").unwrap();
        panic!("two folders exist");
    }

    #[test]
    fn a_failed_test_process_leaves_nothing() {
        let temp = TestDir::new("temp");
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::leaves_nothing_but_a_failure"])
            .args(["--test-threads", "2"])
            .env(FAIL, "1")
            // The names of the temporary folder on Unix and on Windows.
            .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, &temp.0)))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(!output.status.success(), "{text}");
        assert!(text.contains("two folders exist"), "{text}");
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
    }

    /// Each folder of a test comes from this crate: a new `temp_dir()` in a test leaves its
    /// folder again. Program code that needs the temporary folder is in the list.
    #[test]
    fn only_program_code_uses_the_temporary_folder() {
        const PROGRAM: [(&str, usize); 6] = [
            ("crates/sounder-plugin/src/isolation/remote.rs", 1),
            ("crates/sounder-workstation/examples/make_samples.rs", 1),
            ("src/controller/mod.rs", 1),
            ("src/main.rs", 1),
            ("src/project_io.rs", 1),
            ("src/sample_info.rs", 1),
        ];
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = Vec::new();
        let mut folders = ["src", "tests", "crates"].map(|f| root.join(f)).to_vec();
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if !path.ends_with("sounder-test-dir") {
                        folders.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let uses = fs::read_to_string(&path).unwrap();
                    let uses = uses.matches("temp_dir()").count();
                    if uses > 0 {
                        let name = path.strip_prefix(&root).unwrap();
                        found.push((name.to_string_lossy().replace('\\', "/"), uses));
                    }
                }
            }
        }
        found.sort();
        assert_eq!(found, PROGRAM.map(|(name, uses)| (name.to_owned(), uses)));
    }
}

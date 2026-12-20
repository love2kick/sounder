//! Tests of the built-in plugins: scan without files, load by path, duplicate files.
//!
//! The test plugins of `sounder-test-plugins` play the built-in plugins here.
//! The registration holds for the whole test program, so all tests use the
//! same list.

use std::fs;
use std::path::PathBuf;

use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{BuiltinPlugin, PluginHost, builtin};
use sounder_test_plugins::TestEntry;

/// The sample rate of the tests.
const RATE: u32 = 48_000;

/// The plugin path of the built-in test plugins. No file is there.
fn builtin_path() -> PathBuf {
    std::env::temp_dir().join("sounder-test-builtin/plugins/Test.clap")
}

fn register() {
    builtin::register(vec![BuiltinPlugin::new::<TestEntry>(builtin_path())]);
}

/// Give the plugin file of the test plugins next to the test program.
fn plugin_file() -> PathBuf {
    let exe = std::env::current_exe().expect("the test program has a path");
    let name = format!(
        "{}sounder_test_plugins{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let deps = exe.parent().expect("the test program is in a folder");
    [deps.join(&name), deps.parent().unwrap_or(deps).join(&name)]
        .into_iter()
        .find(|path| path.is_file())
        .expect("Cargo builds the test plugin file")
}

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sounder-test-builtin-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the test folder can be made");
    dir
}

#[test]
fn scan_lists_builtin_plugins_without_files() {
    register();
    assert!(!builtin_path().exists());
    let catalog = catalog::scan(&[test_dir("empty")], &Scanner::InProcess, None, false);
    assert!(catalog.errors().is_empty());
    assert!(catalog.duplicates().is_empty());
    let sine = catalog
        .find("org.sounder.test.sine")
        .expect("the built-in sine is in the catalog");
    assert_eq!(sine.path, builtin_path());
    assert!(builtin::is_builtin(&sine.path));
}

#[test]
fn builtin_instrument_plays_from_its_path() {
    register();
    let catalog = catalog::scan(&[], &Scanner::InProcess, None, false);
    let mut host = PluginHost::new(catalog);
    let (plugin, params) = host
        .describe("org.sounder.test.sine")
        .expect("the built-in sine describes itself");
    let model = InstrumentModel {
        kind: InstrumentKind::Plugin,
        params,
        samples: Vec::new(),
        plugin: Some(plugin),
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
    };
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.note_on(69, 100);
    let peak = (0..4_800).fold(0.0_f32, |peak, _| peak.max(synth.next_frame().0.abs()));
    assert!(peak > 0.05, "peak {peak}");
}

#[test]
fn file_with_builtin_ids_is_a_duplicate() {
    register();
    let dir = test_dir("duplicate");
    let copy = dir.join("Test.clap");
    fs::copy(plugin_file(), &copy).expect("the test plugin file can be copied");
    let catalog = catalog::scan(std::slice::from_ref(&dir), &Scanner::InProcess, None, false);
    assert_eq!(catalog.duplicates(), [copy]);
    // Each plugin is in the catalog one time, from the built-in entry.
    let sines: Vec<_> = catalog
        .plugins()
        .iter()
        .filter(|p| p.id == "org.sounder.test.sine")
        .collect();
    assert_eq!(sines.len(), 1);
    assert_eq!(sines[0].path, builtin_path());
}

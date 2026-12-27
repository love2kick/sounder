//! Shared parts of the plugin host tests: a host with the test plugins.

use std::path::{Path, PathBuf};

use clack_host::prelude::PluginEntry;
use sounder_model::{DeviceId, DeviceKind, DeviceModel, InstrumentKind, InstrumentModel};
use sounder_plugin::{Catalog, PluginHost, catalog};
use sounder_test_plugins::TestEntry;

/// The sample rate of the tests.
pub const RATE: u32 = 48_000;

/// The fake path of the test plugin file. The host never loads it from disk.
pub fn test_path() -> PathBuf {
    PathBuf::from("/sounder-tests/sounder-test.clap")
}

/// Make a host that knows the test plugins.
pub fn host() -> PluginHost {
    let entry = PluginEntry::load_from_clack::<TestEntry>(c"/sounder-tests/sounder-test.clap")
        .expect("the test entry loads");
    let plugins =
        catalog::describe_entry(&entry, &test_path()).expect("the test entry has plugins");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&test_path()), entry);
    host
}

/// Make the model of a plugin device with the description of the host.
pub fn device(host: &mut PluginHost, id: u32, plugin_id: &str) -> DeviceModel {
    let (plugin, params) = host
        .describe(plugin_id)
        .expect("the plugin describes itself");
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(id),
        kind: DeviceKind::Plugin,
        params,
        bypass: false,
        plugin: Some(plugin),
        rack: None,
        impulse: None,
        patch: None,
    }
}

/// Make the model of a plugin instrument with the description of the host.
pub fn instrument(host: &mut PluginHost, plugin_id: &str) -> InstrumentModel {
    let (plugin, params) = host
        .describe(plugin_id)
        .expect("the plugin describes itself");
    InstrumentModel {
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
        compare: None,
    }
}

//! Tests that the forms of a running plugin give the same results: a CLAP plugin and a VST3
//! plugin, each in the program and in a plugin process.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use sounder_engine::PluginProvider;
use sounder_model::{DeviceId, DeviceKind, DeviceModel};
use sounder_plugin::{Catalog, HostProgram, Owner, PluginHost, PluginStatus, Scanner, catalog};
use sounder_test_dir::{TestDir, WithDir};
use sounder_test_plugins::{GAIN_ID, VST3_GAIN_CID, add_vst3_bundle, library_file};

const RATE: u32 = 48_000;
const OWNER: Owner = Owner::Device(DeviceId(1));

/// The gain effects: ID, and a value of the first parameter that is not its start value.
const PLUGINS: [(&str, f32); 2] = [(GAIN_ID, -12.0), (VST3_GAIN_CID, 0.75)];

/// Make a host with the CLAP and the VST3 test plugins.
fn host() -> WithDir<PluginHost> {
    let folder = TestDir::new("forms");
    add_vst3_bundle(&library_file(), &folder).unwrap();
    let mut plugins = catalog::scan_file(&library_file()).unwrap();
    let vst3 = catalog::scan(&[folder.to_path_buf()], &Scanner::InProcess, None, false);
    plugins.extend(vst3.plugins().iter().cloned());
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.set_host_program(Some(HostProgram {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        args: Vec::new(),
    }));
    WithDir::new(host, folder)
}

fn device(host: &mut PluginHost, plugin: &str, isolated: bool) -> DeviceModel {
    let (mut plugin, params) = host.describe(plugin).unwrap();
    plugin.isolated = isolated;
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(1),
        kind: DeviceKind::Plugin,
        params,
        bypass: false,
        plugin: Some(plugin),
        rack: None,
        impulse: None,
        patch: None,
    }
}

#[test]
fn a_state_goes_from_one_form_to_the_others() {
    for (plugin, value) in PLUGINS {
        let mut host = host();
        let mut model = device(&mut host, plugin, false);
        model.params[0] = value;
        let _effect = host.effect(&model, RATE);
        // The VST3 processor gets the value with its first block, the project has it now.
        let state = host.base_state(OWNER, &model.params).unwrap();
        let state = match plugin {
            GAIN_ID => state,
            _ => {
                let mut state = state;
                // `SVS3`, the length of the component state, then the gain.
                state[8..16].copy_from_slice(&f64::from(value).to_le_bytes());
                state
            }
        };
        let (described, values) = host.describe_state(plugin, &state).unwrap();
        assert_eq!(values[0], value, "{plugin}");
        assert_eq!(described.state.as_ref(), Some(&state), "{plugin}");
        for isolated in [false, true] {
            let mut other = self::host();
            let model = device(&mut other, plugin, isolated);
            let _effect = other.effect(&model, RATE);
            assert_eq!(other.is_isolated(OWNER), isolated);
            assert_ne!(other.live_state(OWNER).as_ref(), Some(&state));
            assert_eq!(other.load_preset_state(OWNER, &state).unwrap(), values);
            assert_eq!(other.live_state(OWNER).as_ref(), Some(&state));
            assert_eq!(other.dropouts(OWNER).is_some(), isolated);
        }
    }
}

#[test]
fn a_bad_state_gives_the_same_error() {
    let mut host = host();
    let error = host.describe_state(VST3_GAIN_CID, b"bad").unwrap_err();
    for isolated in [false, true] {
        let model = device(&mut host, VST3_GAIN_CID, isolated);
        let _effect = host.effect(&model, RATE);
        let before = host.live_state(OWNER);
        assert_eq!(host.load_preset_state(OWNER, b"bad"), Err(error.clone()));
        assert_eq!(host.live_state(OWNER), before);
        assert_eq!(host.status(OWNER), Some(PluginStatus::Running));
        host.retire(OWNER);
        assert!(host.load_preset_state(OWNER, b"bad").is_err());
    }
}

#[test]
fn a_preset_file_needs_a_vst3_plugin() {
    let mut host = host();
    let file = host.dir().join("clap.vstpreset");
    for isolated in [false, true] {
        let model = device(&mut host, GAIN_ID, isolated);
        let _effect = host.effect(&model, RATE);
        let error = host.export_vstpreset(OWNER, &model.params, &file);
        assert!(error.unwrap_err().to_string().contains("VST3"));
        assert!(!file.exists());
        host.retire(OWNER);
    }
}

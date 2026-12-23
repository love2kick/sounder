//! Tests of VST3 plugins with the VST3 test plugins of `sounder-test-plugins`.
//!
//! Each test makes a bundle folder `SounderTest.vst3` in a temporary folder
//! with a link to the library that Cargo builds for these tests. The global
//! allocator stops the process if code inside `assert_no_alloc` allocates.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::midi::ControlKind;
use sounder_dsp::{Device, Instrument};
use sounder_engine::PluginProvider;
use sounder_model::{
    DeviceId, DeviceKind, DeviceModel, InstrumentKind, InstrumentModel, PluginFormat, TrackId,
};
use sounder_plugin::isolation::lag_blocks;
use sounder_plugin::{BLOCK_FRAMES, HostProgram, Owner, PluginHost, Scanner, catalog};
use sounder_test_plugins::{VST3_GAIN_CID, VST3_GAIN_LATENCY, VST3_SINE_CID};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;

/// The parameter indices of the VST3 gain effect: gain and mode.
const GAIN: usize = 0;
const MODE: usize = 1;

/// Give the library of the test plugins next to the test program.
fn library() -> PathBuf {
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

/// Make a folder `name` with the bundle `SounderTest.vst3`. Give the folder.
fn bundle_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("sounder-vst3-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let binary = folder.join(format!(
        "SounderTest.vst3/Contents/{}-linux",
        std::env::consts::ARCH
    ));
    fs::create_dir_all(&binary).expect("the bundle folder can be made");
    std::os::unix::fs::symlink(library(), binary.join("SounderTest.so"))
        .expect("the bundle gets a link to the library");
    folder
}

/// Make a host with the VST3 test plugins of the folder `name`.
fn host(name: &str) -> PluginHost {
    let folder = bundle_folder(name);
    let catalog = catalog::scan(&[folder], &Scanner::InProcess, None, false);
    assert!(catalog.errors().is_empty(), "{:?}", catalog.errors());
    let mut host = PluginHost::new(catalog);
    host.set_host_program(Some(HostProgram {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        args: Vec::new(),
    }));
    assert!(!host.set_audio_block(BLOCK_FRAMES as u32));
    host
}

fn device(host: &mut PluginHost, id: u32, isolated: bool) -> DeviceModel {
    let (mut plugin, params) = host
        .describe(VST3_GAIN_CID)
        .expect("the plugin describes itself");
    plugin.isolated = isolated;
    DeviceModel {
        modulation: Vec::new(),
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

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host
        .describe(VST3_SINE_CID)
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
    }
}

/// The test signal at frame `n`.
fn signal(n: usize) -> f32 {
    ((n as f32) * 0.05).sin() * 0.5
}

fn run(effect: &mut dyn Device, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    run_into(effect, &mut out);
    out
}

/// Process the test signal into `out` without an allocation.
fn run_into(effect: &mut dyn Device, out: &mut [f32]) {
    for (n, sample) in out.iter_mut().enumerate() {
        *sample = effect.process(signal(n), signal(n)).0;
    }
}

#[test]
fn scan_finds_effect_and_instrument_in_bundle() {
    let folder = bundle_folder("scan");
    let in_process = catalog::scan(
        std::slice::from_ref(&folder),
        &Scanner::InProcess,
        None,
        false,
    );
    let isolated = catalog::scan(
        &[folder],
        &Scanner::Isolated {
            program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
            timeout: Duration::from_secs(10),
        },
        None,
        false,
    );
    assert_eq!(
        in_process, isolated,
        "the child process gives the same result"
    );
    let plugins = in_process.plugins();
    assert_eq!(plugins.len(), 3, "{plugins:?}");
    let gain = in_process.find(VST3_GAIN_CID).unwrap();
    let sine = in_process.find(VST3_SINE_CID).unwrap();
    assert_eq!(gain.format, PluginFormat::Vst3);
    assert_eq!(gain.name, "Sounder Test VST3 Gain");
    assert_eq!(gain.vendor, "Sounder");
    assert!(!gain.is_instrument());
    assert!(sine.is_instrument());
}

#[test]
fn broken_bundle_is_a_scan_error() {
    let folder = std::env::temp_dir().join(format!("sounder-vst3-broken-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("Empty.vst3/Contents")).unwrap();
    let catalog = catalog::scan(&[folder], &Scanner::InProcess, None, false);
    assert!(catalog.plugins().is_empty());
    assert!(
        catalog.errors()[0].message.contains("no binary"),
        "{:?}",
        catalog.errors()
    );
}

#[test]
fn effect_describes_parameters_with_steps_units_and_sections() {
    let mut host = host("describe");
    let (plugin, values) = host.describe(VST3_GAIN_CID).unwrap();
    assert_eq!(plugin.format, PluginFormat::Vst3);
    assert_eq!(plugin.params.len(), 2);
    let gain = &plugin.params[GAIN];
    assert_eq!((gain.name.as_str(), gain.unit.as_str()), ("Gain", "x"));
    assert!(!gain.stepped);
    let mode = &plugin.params[MODE];
    assert!(mode.stepped);
    assert_eq!(mode.max, 2.0);
    assert_eq!(mode.steps, ["Normal", "Mute", "Invert"]);
    // The sections come from the units of the controller (`IUnitInfo`).
    assert_eq!(gain.module, "Output");
    assert_eq!(mode.module, "Output/Character");
    assert_eq!(values, [0.5, 0.0]);
    assert!(plugin.state.is_some());
}

#[test]
fn effect_processes_with_latency_parameters_and_no_allocation() {
    let mut host = host("effect");
    let mut model = device(&mut host, 1, false);
    let mut effect = host.effect(&model, RATE);
    let latency = BLOCK_FRAMES + VST3_GAIN_LATENCY;
    assert_eq!(effect.latency() as usize, latency);
    let frames = 20 * BLOCK_FRAMES;
    let mut out = vec![0.0; frames];
    assert_no_alloc(|| run_into(effect.as_mut(), &mut out));
    for n in 0..frames - latency {
        assert_eq!(out[n + latency], signal(n), "gain 1 at frame {n}");
    }

    // Gain 0.25 is the factor 0.5. Mode 2 inverts.
    model.params[GAIN] = 0.25;
    effect.set_param(GAIN, 0.25);
    assert_no_alloc(|| {
        effect.set_param(MODE, 2.0);
        run_into(effect.as_mut(), &mut out);
    });
    let n = frames - 1 - latency;
    assert!(
        (out[frames - 1] + 0.5 * signal(n)).abs() < 1e-6,
        "{}",
        out[frames - 1]
    );
}

#[test]
fn instrument_plays_notes_and_maps_midi_controllers() {
    let mut host = host("instrument");
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let peak = |synth: &mut dyn Instrument, frames: usize| {
        (0..frames)
            .map(|_| synth.next_frame().0.abs())
            .fold(0.0f32, f32::max)
    };
    assert_eq!(peak(synth.as_mut(), 4 * BLOCK_FRAMES), 0.0);
    assert_no_alloc(|| synth.note_on(69, 100));
    let loud = peak(synth.as_mut(), 8 * BLOCK_FRAMES);
    assert!(loud > 0.05, "{loud}");
    // CC 7 is mapped to the volume.
    assert_no_alloc(|| synth.control(ControlKind::Cc(7), 0));
    peak(synth.as_mut(), 2 * BLOCK_FRAMES);
    assert_eq!(
        peak(synth.as_mut(), 4 * BLOCK_FRAMES),
        0.0,
        "volume 0 is silent"
    );
    synth.control(ControlKind::Cc(7), 127);
    peak(synth.as_mut(), 2 * BLOCK_FRAMES);
    assert!(peak(synth.as_mut(), 4 * BLOCK_FRAMES) > 0.05);
    synth.note_off(69);
    peak(synth.as_mut(), 2 * BLOCK_FRAMES);
    assert_eq!(
        peak(synth.as_mut(), 4 * BLOCK_FRAMES),
        0.0,
        "note off stops the note"
    );
}

#[test]
fn controller_gets_the_values_that_sounder_sets() {
    let mut host = host("sync");
    let model = device(&mut host, 1, false);
    let _effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(1));
    host.sync_param(owner, GAIN, 0.25);
    host.sync_param(owner, MODE, 2.0);
    assert_eq!(host.controller_values(owner).unwrap(), [0.25, 2.0]);
    // An owner without a plugin is no error.
    host.sync_param(Owner::Device(DeviceId(9)), GAIN, 0.5);
    assert_eq!(host.controller_values(Owner::Device(DeviceId(9))), None);
}

#[test]
fn state_round_trips_through_project_and_vstpreset() {
    let mut first = host("state");
    let model = device(&mut first, 1, false);
    let mut effect = first.effect(&model, RATE);
    effect.set_param(GAIN, 0.75);
    effect.set_param(MODE, 1.0);
    run(effect.as_mut(), 4 * BLOCK_FRAMES);
    let owner = Owner::Device(DeviceId(1));
    let state = first.live_state(owner).expect("the plugin gives a state");

    // A preset file has the same state.
    let file = std::env::temp_dir().join(format!("sounder-vst3-{}.vstpreset", std::process::id()));
    first.export_vstpreset(owner, &[0.75, 1.0], &file).unwrap();
    let bytes = fs::read(&file).unwrap();
    assert_eq!(&bytes[..4], b"VST3");
    assert_eq!(&bytes[8..40], VST3_GAIN_CID.as_bytes());

    // A new instance with the saved state has the same values.
    let mut other = host("state-load");
    let mut model = device(&mut other, 2, false);
    let mut fresh = other.effect(&model, RATE);
    run(fresh.as_mut(), BLOCK_FRAMES);
    let owner2 = Owner::Device(DeviceId(2));
    assert_eq!(
        other.load_preset_state(owner2, &state).unwrap(),
        [0.75, 1.0]
    );
    model.plugin.as_mut().unwrap().state = Some(state);
    assert_eq!(other.import_vstpreset(owner2, &file).unwrap(), [0.75, 1.0]);
    fs::remove_file(&file).unwrap();
    assert!(
        other
            .import_vstpreset(owner2, Path::new("/nonexistent.vstpreset"))
            .is_err()
    );
}

#[test]
fn a_state_has_the_project_values_while_automation_moves_them() {
    for isolated in [false, true] {
        let mut host = host(if isolated { "base-own" } else { "base" });
        let mut model = device(&mut host, 1, isolated);
        model.params = vec![0.25, 1.0];
        let owner = Owner::Device(DeviceId(1));
        let mut effect = host.effect(&model, RATE);
        run(effect.as_mut(), 6 * BLOCK_FRAMES);
        assert!(host.wait_idle(owner, Duration::from_secs(5)));
        let before = host.base_state(owner, &model.params).unwrap();
        effect.set_param(GAIN, 0.75);
        host.sync_param(owner, GAIN, 0.75);
        run(effect.as_mut(), 6 * BLOCK_FRAMES);
        assert!(host.wait_idle(owner, Duration::from_secs(5)));
        assert_ne!(host.live_state(owner).unwrap(), before);
        assert_eq!(host.base_state(owner, &model.params).unwrap(), before);
        if !isolated {
            assert_eq!(host.controller_values(owner).unwrap()[GAIN], 0.75);
        }
    }
}

#[test]
fn isolated_effect_matches_in_process_effect() {
    let mut host = host("isolated");
    let local_model = device(&mut host, 1, false);
    let remote_model = device(&mut host, 2, true);
    let mut local = host.effect(&local_model, RATE);
    let mut remote = host.effect(&remote_model, RATE);
    let owner = Owner::Device(DeviceId(2));
    assert!(host.is_isolated(owner));
    let shift = lag_blocks(BLOCK_FRAMES as u32) as usize * BLOCK_FRAMES;
    assert_eq!(remote.latency() as usize, local.latency() as usize + shift);
    let blocks = 30;
    let local_out = run(local.as_mut(), blocks * BLOCK_FRAMES);
    let mut remote_out = Vec::new();
    for b in 0..blocks {
        for n in b * BLOCK_FRAMES..(b + 1) * BLOCK_FRAMES {
            remote_out.push(remote.process(signal(n), signal(n)).0);
        }
        assert!(
            host.wait_idle(owner, Duration::from_secs(5)),
            "the plugin process answers"
        );
    }
    assert!(local_out.iter().any(|s| s.abs() > 0.1));
    for n in 0..blocks * BLOCK_FRAMES - shift {
        assert_eq!(remote_out[n + shift], local_out[n], "frame {n}");
    }
    // The state comes from the plugin process.
    assert!(host.live_state(owner).is_some());
}

#[test]
fn vstpreset_works_for_a_plugin_in_its_own_process() {
    let mut host = host("isolated-preset");
    let mut model = device(&mut host, 3, true);
    model.params[GAIN] = 0.25;
    let mut effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(3));
    assert!(host.is_isolated(owner));
    run(effect.as_mut(), 4 * BLOCK_FRAMES);
    assert!(host.wait_idle(owner, Duration::from_secs(5)));
    let file = std::env::temp_dir().join(format!(
        "sounder-vst3-isolated-{}.vstpreset",
        std::process::id()
    ));
    host.export_vstpreset(owner, &model.params, &file).unwrap();
    assert_eq!(&fs::read(&file).unwrap()[8..40], VST3_GAIN_CID.as_bytes());

    effect.set_param(GAIN, 0.9);
    run(effect.as_mut(), 4 * BLOCK_FRAMES);
    assert!(host.wait_idle(owner, Duration::from_secs(5)));
    let values = host.import_vstpreset(owner, &file).unwrap();
    assert_eq!(values[GAIN], 0.25);
    fs::remove_file(&file).unwrap();
}

#[test]
fn note_bend_goes_to_the_plugin_as_a_tuning_note_expression() {
    let mut host = host("expression");
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    // Count the rising zero crossings in `frames` frames.
    let crossings = |synth: &mut dyn Instrument, frames: usize| {
        let mut last = 0.0f32;
        (0..frames)
            .filter(|_| {
                let value = synth.next_frame().0;
                let rising = last <= 0.0 && value > 0.0;
                last = value;
                rising
            })
            .count()
    };
    synth.note_on(69, 100);
    crossings(synth.as_mut(), 4 * BLOCK_FRAMES);
    let plain = crossings(synth.as_mut(), RATE as usize / 10);
    // One octave up: 12 of the 48 MPE semitones above the center.
    let bend = sounder_core::midi::BEND_CENTER + sounder_core::midi::BEND_CENTER / 4;
    assert_no_alloc(|| synth.control(ControlKind::NoteBend(69), bend));
    crossings(synth.as_mut(), 4 * BLOCK_FRAMES);
    let bent = crossings(synth.as_mut(), RATE as usize / 10);
    assert!((43..=45).contains(&plain), "{plain}");
    assert!((87..=89).contains(&bent), "{bent}");
    // A bend of another note changes nothing.
    synth.control(ControlKind::NoteBend(60), sounder_core::midi::BEND_CENTER);
    crossings(synth.as_mut(), 4 * BLOCK_FRAMES);
    assert!((87..=89).contains(&crossings(synth.as_mut(), RATE as usize / 10)));
}

#[test]
fn effect_gets_the_side_chain_input_on_its_aux_bus() {
    let mut host = host("side");
    let model = device(&mut host, 4, false);
    let mut effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(4));
    assert!(host.takes_sidechain(owner));
    let mut last = 0.0;
    assert_no_alloc(|| {
        for _ in 0..4 * BLOCK_FRAMES {
            effect.set_sidechain(0.25, 0.25);
            last = effect.process(0.0, 0.0).0;
        }
    });
    // The test effect adds its side-chain input to the output.
    assert!((last - 0.25).abs() < 1e-6, "{last}");
    // A plugin in its own process has no side-chain input yet.
    let isolated = device(&mut host, 5, true);
    let _remote = host.effect(&isolated, RATE);
    assert!(!host.takes_sidechain(Owner::Device(DeviceId(5))));
}

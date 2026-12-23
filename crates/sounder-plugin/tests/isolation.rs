//! Tests of isolated plugins: the plugins run in a plugin process.
//!
//! The plugin process is the test program `sounder-plugin-host`, and the
//! plugin file is the `cdylib` of `sounder-test-plugins` that Cargo builds
//! for these tests. The global allocator stops the process if code inside
//! `assert_no_alloc` allocates.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_dsp::Device;
use sounder_engine::PluginProvider;
use sounder_model::{DeviceId, DeviceKind, DeviceModel, InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::isolation::lag_blocks;
use sounder_plugin::{
    BLOCK_FRAMES, Catalog, HostProgram, Owner, ParamEdit, PluginHost, PluginStatus, catalog,
};
use sounder_test_plugins::{FAULT_EDIT_LEVEL, FAULT_EXIT_CODE, FAULT_ID, GAIN_ID};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;

/// The longest wait for the plugin process in a test.
const WAIT: Duration = Duration::from_secs(5);

/// The parameter index of the gain in the test gain plugin.
const GAIN: usize = 0;

/// The parameter index of the fault switch in the test fault plugin.
const FAULT: usize = 0;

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

/// The audio callback size of the tests: one plugin block.
const CALLBACK: u32 = BLOCK_FRAMES as u32;

/// Make a host with the test plugin file and the test plugin process.
fn host() -> PluginHost {
    let plugins = catalog::scan_file(&plugin_file()).expect("the test plugin file loads");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.set_host_program(Some(HostProgram {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        args: Vec::new(),
    }));
    // No plugin runs yet, so no plugin process must start again.
    assert!(!host.set_audio_block(CALLBACK));
    host
}

fn device(host: &mut PluginHost, id: u32, plugin_id: &str, isolated: bool) -> DeviceModel {
    let (mut plugin, params) = host
        .describe(plugin_id)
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

/// The test signal at frame `n`.
fn signal(n: usize) -> f32 {
    ((n as f32) * 0.05).sin() * 0.5
}

/// Process one block of the test signal from frame `start`, then wait for the
/// plugin process. Give the left output.
fn block(host: &PluginHost, owner: Owner, effect: &mut dyn Device, start: usize) -> Vec<f32> {
    let out = (start..start + BLOCK_FRAMES)
        .map(|n| effect.process(signal(n), signal(n)).0)
        .collect();
    assert!(host.wait_idle(owner, WAIT), "the plugin process answers");
    out
}

/// Poll the host until the plugin of `owner` crashed, while the audio goes on.
fn wait_for_crash(host: &mut PluginHost, owner: Owner, effect: &mut dyn Device) -> String {
    let start = Instant::now();
    let mut frame = 0;
    while start.elapsed() < WAIT {
        for _ in 0..BLOCK_FRAMES {
            effect.process(signal(frame), signal(frame));
            frame += 1;
        }
        host.poll();
        if let Some(PluginStatus::Crashed(reason)) = host.status(owner) {
            return reason;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the host did not see the crash");
}

#[test]
fn isolated_effect_matches_in_process_effect_one_block_later() {
    let mut host = host();
    let mut local_model = device(&mut host, 1, GAIN_ID, false);
    let mut remote_model = device(&mut host, 2, GAIN_ID, true);
    local_model.params[GAIN] = -6.0;
    remote_model.params[GAIN] = -6.0;
    let mut local = host.effect(&local_model, RATE);
    let mut remote = host.effect(&remote_model, RATE);
    let owner = Owner::Device(DeviceId(2));
    assert!(host.is_isolated(owner));
    assert!(!host.is_isolated(Owner::Device(DeviceId(1))));
    let shift = (lag_blocks(CALLBACK) as usize) * BLOCK_FRAMES;
    assert_eq!(remote.latency() as usize, local.latency() as usize + shift);

    let blocks = 30;
    let local_out: Vec<f32> = (0..blocks * BLOCK_FRAMES)
        .map(|n| local.process(signal(n), signal(n)).0)
        .collect();
    let remote_out: Vec<f32> = (0..blocks)
        .flat_map(|b| block(&host, owner, remote.as_mut(), b * BLOCK_FRAMES))
        .collect();
    assert!(local_out.iter().any(|s| s.abs() > 0.1));
    for n in 0..blocks * BLOCK_FRAMES - shift {
        assert_eq!(remote_out[n + shift], local_out[n], "frame {n}");
    }
    assert_eq!(host.dropouts(owner), Some(0));
    assert_eq!(host.status(owner), Some(PluginStatus::Running));
}

#[test]
fn new_callback_size_starts_plugin_processes_again() {
    let mut host = host();
    let model = device(&mut host, 7, GAIN_ID, true);
    let effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(7));
    assert!(host.is_isolated(owner));
    assert!(!host.set_audio_block(CALLBACK), "the same lag");
    assert!(host.set_audio_block(1024), "a new lag");
    assert!(!host.is_isolated(owner), "the old process is retired");
    drop(effect);
    let effect = host.effect(&model, RATE);
    let shift = lag_blocks(1024) * BLOCK_FRAMES as u32;
    assert!(effect.latency() > shift);
}

#[test]
fn state_and_presets_go_through_the_plugin_process() {
    let mut host = host();
    let model = device(&mut host, 3, GAIN_ID, true);
    let _effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(3));
    let state = host
        .live_state(owner)
        .expect("the plugin process gives the state");
    let mut changed = state.clone();
    // The test gain plugin saves the gain as the first little-endian f64.
    changed[..8].copy_from_slice(&(-12.0f64).to_le_bytes());
    let values = host.load_preset_state(owner, &changed).unwrap();
    assert_eq!(values[GAIN], -12.0);
    assert_eq!(host.live_state(owner), Some(changed));
}

/// Run 6 blocks and wait for the plugin process.
fn run_blocks(host: &PluginHost, owner: Owner, effect: &mut dyn Device) {
    for b in 0..6 {
        block(host, owner, effect, b * BLOCK_FRAMES);
    }
}

#[test]
fn a_state_keeps_the_project_values_and_a_report_of_automation_is_no_edit() {
    const LEVEL: usize = 1;
    for isolated in [false, true] {
        let mut host = host();
        let mut model = device(&mut host, 7, FAULT_ID, isolated);
        model.params = vec![4.0, 28.0];
        let owner = Owner::Device(DeviceId(7));
        let mut effect = host.effect(&model, RATE);
        run_blocks(&host, owner, effect.as_mut());
        let before = host.base_state(owner, &model.params).unwrap();

        // Automation moves the level, and the plugin reports each value.
        for level in [30.0, 40.0, 45.0] {
            effect.set_param(LEVEL, level);
            run_blocks(&host, owner, effect.as_mut());
        }
        assert_ne!(host.live_state(owner).unwrap(), before);
        assert_eq!(host.base_state(owner, &model.params).unwrap(), before);
        assert_eq!(host.take_changes(), [], "isolated: {isolated}");
        // The sound keeps the automation value.
        assert_eq!(host.live_state(owner).unwrap()[8..], 45.0_f64.to_le_bytes());

        // An edit of the plugin itself is a new value of the project.
        effect.set_param(FAULT, 5.0);
        run_blocks(&host, owner, effect.as_mut());
        let start = Instant::now();
        let mut changes = Vec::new();
        while changes.is_empty() && start.elapsed() < WAIT {
            changes = host.take_changes();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(changes.len(), 1, "isolated: {isolated}");
        assert_eq!(changes[0].owner, owner);
        assert_eq!(changes[0].change.index, LEVEL);
        let ParamEdit::Value(value) = changes[0].change.edit else {
            panic!("a value, not {:?}", changes[0].change.edit);
        };
        assert_eq!(f64::from(value), FAULT_EDIT_LEVEL);
        let edited = host.base_state(owner, &[4.0, value]);
        assert_eq!(edited.unwrap()[8..], FAULT_EDIT_LEVEL.to_le_bytes());
    }
}

#[test]
fn crash_of_isolated_plugin_keeps_sounder_running_and_restart_works() {
    let mut host = host();
    let mut model = device(&mut host, 4, FAULT_ID, true);
    let owner = Owner::Device(DeviceId(4));
    let mut effect = host.effect(&model, RATE);
    let start = (0..4)
        .flat_map(|b| block(&host, owner, effect.as_mut(), b * BLOCK_FRAMES))
        .collect::<Vec<_>>();
    assert!(
        start.iter().any(|s| s.abs() > 0.1),
        "the fault effect passes the signal"
    );

    effect.set_param(FAULT, 1.0);
    let reason = wait_for_crash(&mut host, owner, effect.as_mut());
    assert!(reason.contains("stopped"), "{reason}");
    assert!(reason.contains(&FAULT_EXIT_CODE.to_string()), "{reason}");
    // After the crash each block is a dropout: the effect gives its dry input, one block late.
    let dry: Vec<f32> = (0..BLOCK_FRAMES * 2)
        .map(|n| effect.process(signal(n), signal(n)).0)
        .collect();
    assert_eq!(
        &dry[BLOCK_FRAMES..],
        &(0..BLOCK_FRAMES).map(signal).collect::<Vec<_>>()[..]
    );
    assert!(host.dropouts(owner).unwrap() > 0);

    let state = host.restart(owner, &model.params);
    assert!(state.is_some(), "the last state stays");
    model.plugin.as_mut().unwrap().state = state;
    model.params[FAULT] = 0.0;
    drop(effect);
    let mut effect = host.effect(&model, RATE);
    assert_eq!(host.status(owner), Some(PluginStatus::Running));
    let again = (0..4)
        .flat_map(|b| block(&host, owner, effect.as_mut(), b * BLOCK_FRAMES))
        .collect::<Vec<_>>();
    assert!(again.iter().any(|s| s.abs() > 0.1), "the new process plays");
}

#[test]
fn hang_of_isolated_plugin_stops_its_process() {
    let mut host = host();
    host.set_hang_timeout(Duration::from_millis(300));
    let model = device(&mut host, 5, FAULT_ID, true);
    let owner = Owner::Device(DeviceId(5));
    let mut effect = host.effect(&model, RATE);
    block(&host, owner, effect.as_mut(), 0);
    effect.set_param(FAULT, 2.0);
    let reason = wait_for_crash(&mut host, owner, effect.as_mut());
    assert!(reason.contains("stopped answering"), "{reason}");
}

#[test]
fn isolated_processor_does_not_allocate() {
    let mut host = host();
    let model = device(&mut host, 6, GAIN_ID, true);
    let owner = Owner::Device(DeviceId(6));
    let mut effect = host.effect(&model, RATE);
    for b in 0..20 {
        assert_no_alloc(|| {
            for n in b * BLOCK_FRAMES..(b + 1) * BLOCK_FRAMES {
                if n % 37 == 0 {
                    effect.set_param(GAIN, -((n % 12) as f32));
                }
                effect.process(signal(n), signal(n));
            }
        });
        assert!(host.wait_idle(owner, WAIT));
    }
}

#[test]
fn isolated_instrument_takes_the_audio_input_of_its_track() {
    let mut host = host();
    let (mut plugin, params) = host.describe(GAIN_ID).unwrap();
    plugin.isolated = true;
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
    let owner = Owner::Instrument(TrackId(1));
    let mut instrument = host.instrument(TrackId(1), &model, RATE);
    assert!(host.is_isolated(owner));
    assert!(
        instrument.takes_audio_input(),
        "the gain plugin has an input port"
    );
    let gain = 10f32.powf(model.params[GAIN] / 20.0);
    let mut last = 0.0;
    for _ in 0..12 {
        for _ in 0..BLOCK_FRAMES {
            last = instrument.next_frame_input((0.5, 0.5)).0;
        }
        assert!(host.wait_idle(owner, WAIT));
    }
    assert!((last - 0.5 * gain).abs() < 1e-3, "{last}");
}

#[test]
fn restart_request_of_an_isolated_plugin_reaches_the_host() {
    let mut host = host();
    let model = device(&mut host, 8, FAULT_ID, true);
    let owner = Owner::Device(DeviceId(8));
    let mut effect = host.effect(&model, RATE);
    effect.set_param(FAULT, 3.0);
    let start = Instant::now();
    let mut frame = 0;
    loop {
        assert!(start.elapsed() < WAIT, "no restart request");
        frame += BLOCK_FRAMES;
        block(&host, owner, effect.as_mut(), frame);
        let (_, restarts) = host.poll();
        if restarts.contains(&owner) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(host.status(owner), Some(PluginStatus::Running));
}

#[test]
fn isolated_plugin_gives_new_parameter_descriptions() {
    let mut host = host();
    let mut model = device(&mut host, 9, GAIN_ID, true);
    let fresh = model.plugin.as_ref().unwrap().params.clone();
    model.plugin.as_mut().unwrap().params[0].name = "Old name".into();
    let _effect = host.effect(&model, RATE);
    let updates = host.take_param_updates();
    assert_eq!(updates, vec![(Owner::Device(DeviceId(9)), fresh)]);
}

use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::PluginHost;

use super::*;

/// The Sounder synths: ID and name.
const SYNTHS: [(&str, &str); 6] = [
    (sounder_sketch::ID, "Sketch"),
    (sounder_mono::ID, "Mono"),
    (sounder_mdrc::ID, "MDRC"),
    (sounder_supernova::ID, "Supernova"),
    (sounder_fm6::ID, "FM6"),
    (sounder_workstation::ID, "Workstation"),
];

#[cfg(unix)]
#[test]
fn the_start_takes_the_cache_and_the_scan_runs_in_the_background() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    // P-2: a scan that takes 1 s for each file does not hold the start.
    register_builtin_synths();
    let dir = sounder_test_dir::TestDir::new("start-scan");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    for name in ["a.clap", "b.clap"] {
        std::fs::write(plugins.join(name), "x").unwrap();
    }
    let program = dir.join("slow-scan.sh");
    std::fs::write(
        &program,
        "#!/bin/sh\nsleep 1\necho 'Err(\"not a plugin\")'\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cache = dir.join("cache");
    let importer = crate::importer::Importer::new(cache.clone(), 60.0).unwrap();
    let mut controller = Controller::new(
        sounder_io::audio::OutputRequest::default(),
        importer,
        Some(cache.clone()),
    );
    controller.set_plugin_scan_source(
        vec![plugins],
        Scanner::Isolated {
            program,
            timeout: Duration::from_secs(10),
        },
    );

    let started = Instant::now();
    controller.start_with_plugin_cache();
    let ready = started.elapsed();
    assert!(ready < Duration::from_millis(100), "ready after {ready:?}");
    assert!(controller.plugin_scan_running());
    // The Sounder synths need no scan.
    assert!(controller.plugin_catalog().find(sounder_mono::ID).is_some());

    let mut total = None;
    while controller.plugin_scan_running() && started.elapsed() < Duration::from_secs(20) {
        controller.handle_plugins();
        total = controller.plugin_scan_progress().map(|p| p.total).or(total);
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!controller.plugin_scan_running());
    assert_eq!(total, Some(2));
    assert_eq!(controller.plugin_catalog().errors().len(), 2);
    assert!(
        controller
            .take_notices()
            .iter()
            .any(|n| n.text.starts_with("Plugin scan:"))
    );
    // The next start finds the result in the cache.
    let folders = controller.plugin_scan.search_list();
    let cached = catalog::cached(Some(&scan_cache_file(&cache)), &folders);
    assert_eq!(cached.errors().len(), 2);
}

#[test]
fn builtin_synths_are_in_the_catalog_and_play_without_plugin_files() {
    register_builtin_synths();
    let catalog = catalog::scan(&[], &Scanner::InProcess, None, false);
    let mut host = PluginHost::new(catalog);
    for (index, (id, name)) in SYNTHS.into_iter().enumerate() {
        let info = host
            .catalog()
            .find(id)
            .expect("the synth is in the catalog");
        assert_eq!(info.name, name);
        assert!(info.is_instrument());
        assert!(builtin::is_builtin(&info.path), "{}", info.path.display());
        let (plugin, params) = host.describe(id).expect("the synth describes itself");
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
            compare: None,
        };
        let mut synth = host.instrument(TrackId(index as u32 + 1), &model, 48_000);
        // P-1: the Sounder synths are part of the program, so the workers can run them.
        assert!(!synth.needs_audio_thread(), "{name}");
        synth.note_on(60, 110);
        let peak = (0..24_000).fold(0.0_f32, |peak, _| {
            let (left, right) = synth.next_frame();
            peak.max(left.abs()).max(right.abs())
        });
        assert!(peak > 0.01, "{name} peak {peak}");
    }
}

#[test]
fn rack_chain_plays_a_plugin_and_a_copy_gets_its_own_instance() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_model::{ChainInstrument, DeviceId, RackOwner};

    register_builtin_synths();
    let mut host = PluginHost::new(catalog::scan(&[], &Scanner::InProcess, None, false));
    let (plugin, params) = host.describe(sounder_mono::ID).unwrap();
    let chain = ChainInstrument {
        kind: InstrumentKind::Plugin,
        params,
        plugin: Some(plugin),
        id: Some(DeviceId(900)),
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    };
    let mut synth = host.chain_instrument(DeviceId(900), &chain, 48_000);
    synth.note_on(48, 110);
    let peak = (0..24_000).fold(0.0_f32, |peak, _| peak.max(synth.next_frame().0.abs()));
    assert!(peak > 0.01, "peak {peak}");

    let mut controller = offline_controller();
    controller
        .plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let track = controller
        .add_track(NewTrack::Midi(Some(rack)), None)
        .unwrap();
    let owner = RackOwner::Instrument(track);
    if controller.project.rack(owner).unwrap().chains.is_empty() {
        controller.add_rack_chain(owner).unwrap();
    }
    controller
        .set_chain_plugin(track, 0, sounder_mono::ID)
        .unwrap();
    let chain_id = |c: &Controller, track| {
        c.project.rack(RackOwner::Instrument(track)).unwrap().chains[0]
            .instrument
            .as_ref()
            .and_then(|i| i.id)
            .unwrap()
    };
    let id = chain_id(&controller, track);
    assert_eq!(
        controller.project.chain_instrument_place(id),
        Some((track, 0))
    );
    assert!(controller.plugin_ref(Owner::Chain(id)).is_some());
    assert!(controller.plugin_owners().contains(&Owner::Chain(id)));
    controller.set_chain_plugin_param(id, 0, 0.5).unwrap();
    let copy = controller.project.duplicate_track(track).unwrap();
    assert_ne!(chain_id(&controller, copy), id);
    controller.undo().unwrap();
    controller.undo().unwrap();
    assert!(controller.project.chain_instrument(id).is_none());
}

#[test]
fn restart_with_defaults_clears_the_state_and_the_values() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    register_builtin_synths();
    let mut controller = offline_controller();
    controller
        .plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let choice = InstrumentChoice::Plugin(sounder_mono::ID.into());
    let track = controller
        .add_track(NewTrack::Midi(Some(choice)), None)
        .unwrap();
    let owner = Owner::Instrument(track);
    let defaults: Vec<f32> = controller
        .plugin_ref(owner)
        .unwrap()
        .params
        .iter()
        .map(|p| p.default)
        .collect();
    let changed = {
        let params = controller.plugin_params_mut(owner).unwrap();
        params[0] = if params[0] == defaults[0] {
            0.25
        } else {
            defaults[0]
        };
        params.clone()
    };
    controller.plugin_ref_mut(owner).unwrap().state = Some(vec![1, 2, 3]);

    controller.restart_plugin_defaults(owner).unwrap();
    assert_eq!(controller.plugin_ref(owner).unwrap().state, None);
    assert_eq!(controller.plugin_params_mut(owner).unwrap(), &defaults);
    controller.undo().unwrap();
    assert_eq!(controller.plugin_params_mut(owner).unwrap(), &changed);
    assert!(
        controller
            .restart_plugin_defaults(Owner::Instrument(TrackId(999)))
            .is_err()
    );
}

/// A project from an older Sounder has fewer parameters of a synth: a
/// new version adds parameters at the end (the inserts of Supernova).
#[test]
fn a_saved_plugin_gets_the_new_parameters_of_its_version() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    register_builtin_synths();
    let mut controller = offline_controller();
    controller
        .plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let choice = InstrumentChoice::Plugin(sounder_supernova::ID.into());
    let track = controller
        .add_track(NewTrack::Midi(Some(choice)), None)
        .unwrap();
    let owner = Owner::Instrument(track);
    let full = controller.plugin_ref(owner).unwrap().params.len();
    let old = full - 12;
    controller
        .plugin_ref_mut(owner)
        .unwrap()
        .params
        .truncate(old);
    controller.plugin_params_mut(owner).unwrap().truncate(old);
    controller.plugins.retire(owner);
    // The offline controller has no engine: compile a graph to start the instance.
    drop(controller.compile_graph(48_000));
    controller.handle_plugins();
    let plugin = controller.plugin_ref(owner).unwrap();
    assert_eq!(plugin.params.len(), full);
    assert_eq!(plugin.params[old].name, "Insert 1 type");
    assert_eq!(controller.plugin_params_mut(owner).unwrap().len(), full);
}

#[test]
fn automated_plugin_values_are_sent_once_for_each_change() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    register_builtin_synths();
    let mut controller = offline_controller();
    controller
        .plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let choice = InstrumentChoice::Plugin(sounder_mono::ID.into());
    let track = controller
        .add_track(NewTrack::Midi(Some(choice)), None)
        .unwrap();
    let owner = Owner::Instrument(track);
    let param = &controller.plugin_ref(owner).unwrap().params[0];
    let (low, high) = (param.min, param.max);
    controller
        .draw_automation(
            AutomationOwner::Track(track),
            AutomationTarget::Instrument(0),
            &[(0.0, low), (960.0, high)],
            false,
        )
        .unwrap();
    controller.sync_automated_plugins();
    assert_eq!(controller.plugin_links.synced((owner, 0)), Some(low));
    controller.settings.position = 960.0;
    controller.sync_automated_plugins();
    assert_eq!(controller.plugin_links.synced((owner, 0)), Some(high));
}

/// D211: the new instance with the owner of an old one gets its first value.
#[test]
fn another_project_forgets_the_automated_values_of_the_plugins() {
    let mut controller = crate::controller::offline_controller();
    let param = (Owner::Device(sounder_model::DeviceId(1)), 0);
    assert!(controller.plugin_links.sync(param, 0.5));
    assert!(!controller.plugin_links.sync(param, 0.5));
    controller.new_project();
    assert!(controller.plugin_links.sync(param, 0.5));
}

/// The values of MDRC are the same after a save and an open, and a turned knob makes no new
/// graph: the notes go on.
#[test]
fn an_mdrc_track_saves_and_loads_and_its_knobs_make_no_new_graph() {
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_mdrc::index;

    register_builtin_synths();
    let dir = sounder_test_dir::TestDir::new("mdrc-project");
    let controller = || {
        let mut controller = offline_controller();
        controller
            .plugins
            .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
        controller
    };
    let mut first = controller();
    let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.into());
    let track = first.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    let owner = Owner::Instrument(track);
    let graphs = first.rebuilds.len();
    let changes = [
        (index::OSC[0] + index::WAVE, 8.0),
        (index::CUTOFF, 0.25),
        (index::VOICE_MODE, 3.0),
        (index::CHIP, 1.0),
        (index::HARD_RESTART, 2.0),
        (index::TABLE_START, 1.0),
        (index::LEVEL, -12.5),
    ];
    for (at, value) in changes {
        first.set_instrument_param(track, at, value).unwrap();
    }
    assert_eq!(first.rebuilds.len(), graphs, "no new graph");
    let values = first.plugin_params_mut(owner).unwrap().clone();
    let path = first.save_project(Some(dir.join("song"))).unwrap();

    let mut second = controller();
    second.open_project(&path).unwrap();
    assert_eq!(second.plugin_params_mut(owner).unwrap(), &values);
    for (at, value) in changes {
        assert_eq!(values[at], value);
    }
    assert_eq!(second.plugin_ref(owner).unwrap().id, sounder_mdrc::ID);
}

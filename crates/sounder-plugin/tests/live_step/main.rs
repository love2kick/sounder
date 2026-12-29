//! Tests of the live step of the sequencer of Mono, in the Sounder process and
//! from a plugin process, and of the live values of MDRC.
//!
//! This program is also the plugin process of its own test, with Mono as a
//! built-in plugin. Therefore it has its own `main`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_dsp::{Instrument, TransportInfo};
use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{
    BLOCK_FRAMES, BuiltinPlugin, HostProgram, Owner, PLUGIN_HOST_FLAG, PluginHost, builtin,
    isolation,
};
use sounder_synths::SynthEntry;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
const TRACK: TrackId = TrackId(1);

/// The longest wait for the plugin process.
const WAIT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let mono = PathBuf::from("/sounder-tests/plugins/Mono.clap");
    builtin::register(vec![
        BuiltinPlugin::new::<SynthEntry<sounder_mono::Mono>>(mono),
        BuiltinPlugin::new::<SynthEntry<sounder_sketch::Sketch>>(
            "/sounder-tests/Sketch.clap".into(),
        ),
        BuiltinPlugin::new::<SynthEntry<sounder_mdrc::Mdrc>>("/sounder-tests/MDRC.clap".into()),
    ]);
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(flag), Some(file)) if flag == PLUGIN_HOST_FLAG => {
            match isolation::run_child(Path::new(&file)) {
                Ok(()) => return ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        (Some(flag), _) if flag == "--list" => {
            println!("live_step: test");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    the_steps_come_out_of_the_synth(false);
    the_steps_come_out_of_the_synth(true);
    a_synth_without_a_sequencer_has_no_step();
    the_live_values_come_out_of_mdrc();
    println!("live_step: ok");
    ExitCode::SUCCESS
}

fn host() -> PluginHost {
    let mut host = PluginHost::new(catalog::scan(&[], &Scanner::InProcess, None, false));
    host.set_host_program(Some(HostProgram {
        program: std::env::current_exe().expect("the test program has a path"),
        args: Vec::new(),
    }));
    host
}

/// Give the synth `id` with the state `state`, in its own process with `isolated`.
fn model(
    host: &mut PluginHost,
    id: &str,
    state: Option<String>,
    isolated: bool,
) -> InstrumentModel {
    let (mut plugin, mut params) = host.describe(id).expect("the synth describes itself");
    plugin.isolated = isolated;
    if let Some(state) = state {
        params[sounder_mono::index::SEQUENCER] = 1.0;
        plugin.state = Some(state.into_bytes());
    }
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

/// Play `count` plugin blocks from frame `start` at 120 BPM. The audio thread does not allocate.
fn play(host: &PluginHost, synth: &mut dyn Instrument, start: usize, count: usize) {
    let transport = TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    for block in 0..count {
        let frame = (start + block * BLOCK_FRAMES) as u32;
        assert_no_alloc(|| {
            synth.set_transport(&transport.advanced(frame));
            for _ in 0..BLOCK_FRAMES {
                synth.next_frame();
            }
        });
        assert!(host.wait_idle(Owner::Instrument(TRACK), WAIT));
    }
}

/// Wait until the host gives the step `wanted`: a plugin process reports it in its own time.
fn wait_for_step(host: &mut PluginHost, wanted: Option<usize>) {
    let start = Instant::now();
    while host.live_step(Owner::Instrument(TRACK)) != wanted {
        let step = host.live_step(Owner::Instrument(TRACK));
        assert!(start.elapsed() < WAIT, "step {step:?}, not {wanted:?}");
        host.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn the_steps_come_out_of_the_synth(isolated: bool) {
    /// The frames of a 16th note at 120 BPM.
    const STEP: usize = RATE as usize / 8;
    let preset = sounder_mono::kit_presets()
        .into_iter()
        .find(|p| p.name == "Seq Acid Line")
        .expect("a sequencer preset");
    let state =
        sounder_synths::kit::replace_kit(&sounder_mono::preset_state(&preset.changes), &preset.kit);
    let mut host = host();
    let model = model(&mut host, sounder_mono::ID, Some(state), isolated);
    let mut synth = host.instrument(TRACK, &model, RATE);
    assert_eq!(host.is_isolated(Owner::Instrument(TRACK)), isolated);
    play(&host, synth.as_mut(), 0, 2);
    wait_for_step(&mut host, None);
    synth.note_on(45, 100);
    // To the middle of each step.
    let blocks = STEP / BLOCK_FRAMES;
    let mut played = 2;
    for step in 0..3 {
        let end = step * blocks + blocks / 2;
        play(&host, synth.as_mut(), played * BLOCK_FRAMES, end - played);
        played = end;
        wait_for_step(&mut host, Some(step));
    }
    synth.release_all();
    play(&host, synth.as_mut(), played * BLOCK_FRAMES, 4);
    wait_for_step(&mut host, None);
}

fn a_synth_without_a_sequencer_has_no_step() {
    let mut host = host();
    let model = model(&mut host, sounder_sketch::ID, None, false);
    let mut synth = host.instrument(TRACK, &model, RATE);
    synth.note_on(60, 100);
    play(&host, synth.as_mut(), 0, 4);
    assert_eq!(host.live_step(Owner::Instrument(TRACK)), None);
}

/// The host reads the values of MDRC. The first read asks for them. A plugin in its own process
/// has none.
fn the_live_values_come_out_of_mdrc() {
    use sounder_mdrc::LiveSound;
    let owner = Owner::Instrument(TRACK);
    for isolated in [false, true] {
        let mut host = host();
        let model = model(&mut host, sounder_mdrc::ID, None, isolated);
        let mut synth = host.instrument(TRACK, &model, RATE);
        let mut values = vec![0.0; LiveSound::VALUES];
        synth.note_on(60, 100);
        play(&host, synth.as_mut(), 0, 20);
        assert_eq!(host.live_values(owner, &mut values), None, "no read yet");
        play(&host, synth.as_mut(), 0, 20);
        let count = host.live_values(owner, &mut values);
        assert_eq!(count.is_some(), !isolated);
        if !isolated {
            let live = LiveSound::from_values(&values).expect("all values");
            assert!(live.is_sounding() && live.sounding[0] && !live.sounding[1]);
            assert_eq!(host.live_values(owner, &mut values), count);
        }
    }
    let mut host = host();
    let model = model(&mut host, sounder_sketch::ID, None, false);
    let mut synth = host.instrument(TRACK, &model, RATE);
    for _ in 0..2 {
        play(&host, synth.as_mut(), 0, 20);
        assert_eq!(host.live_values(owner, &mut [0.0; 8]), None);
    }
}

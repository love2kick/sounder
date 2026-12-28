use sounder_dsp::effects::utility;
use sounder_dsp::param::defaults;
use sounder_model::{DeviceKind, DeviceModel};

use super::*;
use crate::devices::device_params;
use crate::plugins::NoPlugins;

const RATE: u32 = 48_000;

fn utility(id: u32, gain_db: f32) -> DeviceModel {
    let mut params = defaults(device_params(DeviceKind::Utility));
    params[utility::GAIN] = gain_db;
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(id),
        kind: DeviceKind::Utility,
        params,
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

fn chain(devices: Vec<DeviceModel>) -> RackChain {
    let mut chain = RackChain::new("c");
    chain.devices = devices;
    chain
}

fn settle(rack: &mut Rack, input: f32) -> f32 {
    let mut out = 0.0;
    for _ in 0..20 {
        let mut block = [(input, input); 128];
        rack.process_block(&mut block);
        out = block[127].0;
    }
    out
}

#[test]
fn audio_rack_adds_chains_and_mixes_with_input() {
    // Two chains at -6 dB each: 0.5 + 0.5 = 1.
    let model = RackModel {
        chains: vec![
            chain(vec![utility(1, -6.0206)]),
            chain(vec![utility(2, -6.0206)]),
        ],
        ..RackModel::default()
    };
    let mut params = defaults(&PARAMS);
    let mut rack = Rack::effects(&model, &params, RATE, &mut NoPlugins);
    assert!((settle(&mut rack, 0.5) - 0.5).abs() < 1e-3);
    // Mix 0 gives the input.
    params[MIX] = 0.0;
    rack.set_param(MIX, 0.0);
    assert!((settle(&mut rack, 0.25) - 0.25).abs() < 1e-4);
}

#[test]
fn rack_without_chains_passes_the_input() {
    let mut rack = Rack::effects(
        &RackModel::default(),
        &defaults(&PARAMS),
        RATE,
        &mut NoPlugins,
    );
    assert_eq!(settle(&mut rack, 0.3), 0.3);
}

#[test]
fn selector_and_solo_choose_chains() {
    let mut low = chain(vec![utility(1, 0.0)]);
    low.selector = Zone { low: 0, high: 63 };
    let mut high = chain(vec![utility(2, -6.0206)]);
    high.selector = Zone { low: 64, high: 127 };
    let model = RackModel {
        chains: vec![low, high],
        ..RackModel::default()
    };
    let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
    assert!((settle(&mut rack, 1.0) - 1.0).abs() < 1e-3);
    rack.set_param(SELECTOR, 100.0);
    assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
    // Automation moves the selector, and the restore gives the model value back.
    rack.automate_param(SELECTOR, 10.0);
    assert!((settle(&mut rack, 1.0) - 1.0).abs() < 1e-3);
    rack.restore_param(SELECTOR);
    assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
}

#[test]
fn macro_sets_mapped_parameter() {
    let model = RackModel {
        chains: vec![chain(vec![utility(7, 0.0)])],
        maps: vec![MacroMap {
            index: 2,
            target: MacroTarget::Device(DeviceId(7), utility::GAIN),
            min: 0.0,
            max: -12.041,
        }],
        ..RackModel::default()
    };
    let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
    rack.set_param(2, 0.5);
    assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
}

#[test]
fn latency_compensation_aligns_chains() {
    use sounder_dsp::effects::compressor;
    let mut params = defaults(device_params(DeviceKind::Compressor));
    params[compressor::LOOKAHEAD] = 0.001; // 48 frames
    params[compressor::THRESHOLD] = 0.0;
    let slow = DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(3),
        kind: DeviceKind::Compressor,
        params,
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    };
    let model = RackModel {
        chains: vec![chain(vec![slow]), chain(Vec::new())],
        ..RackModel::default()
    };
    let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
    assert_eq!(rack.latency(), 48);
    let mut block = [(0.0, 0.0); 64];
    block[0] = (0.25, 0.25);
    rack.process_block(&mut block);
    // Both chains give the impulse at frame 48: the sum, not two echoes.
    assert_eq!(block[47].0, 0.0);
    assert!(block[48].0 > 0.4, "{}", block[48].0);
}

#[test]
fn instrument_rack_routes_notes_by_zones() {
    let synth = ChainInstrument {
        kind: InstrumentKind::Synth,
        params: defaults(&sounder_dsp::synth::PARAMS),
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    };
    let mut low = RackChain::new("low");
    low.instrument = Some(synth.clone());
    low.keys = Zone { low: 0, high: 59 };
    let mut high = RackChain::new("high");
    high.instrument = Some(synth);
    high.keys = Zone { low: 60, high: 127 };
    let model = RackModel {
        chains: vec![low, high],
        ..RackModel::default()
    };
    let mut rack = Rack::instruments(&model, &defaults(&PARAMS), &[], RATE, &mut NoPlugins);
    rack.note_on(48, 100);
    assert_eq!(rack.chains[0].held, 1 << 48);
    assert_eq!(rack.chains[1].held, 0);
    let mut peak = 0.0_f32;
    for _ in 0..10 {
        for _ in 0..MAX_BLOCK {
            assert_eq!(rack.next_frame(), (0.0, 0.0));
        }
        let mut out = [(0.0, 0.0); MAX_BLOCK];
        rack.render_block(&mut out);
        peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
    }
    assert!(peak > 0.01);
    assert_eq!(rack.active_voices(), 1);
    rack.note_off(48);
    assert_eq!(rack.chains[0].held, 0);
}

#[test]
fn chain_sampler_plays_its_sample_and_a_new_sample_makes_a_new_sampler() {
    let sampler = ChainInstrument {
        kind: InstrumentKind::Sampler,
        params: defaults(&sounder_dsp::sampler::PARAMS),
        plugin: None,
        id: None,
        sample: Some(1),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    };
    let mut chain = RackChain::new("sampler");
    chain.instrument = Some(sampler);
    let model = RackModel {
        chains: vec![chain],
        ..RackModel::default()
    };
    let buffer = |value: f32| {
        Some(Arc::new(AudioBuffer::new(
            RATE,
            vec![vec![value; 4_800], vec![value; 4_800]],
        )))
    };
    let samples = [None, buffer(0.5)];
    let play = |rack: &mut Rack| {
        rack.note_on(60, 127);
        let mut peak = 0.0_f32;
        for _ in 0..2 {
            for _ in 0..MAX_BLOCK {
                rack.next_frame();
            }
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            rack.render_block(&mut out);
            peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
        }
        peak
    };
    let mut rack = Rack::instruments(&model, &defaults(&PARAMS), &samples, RATE, &mut NoPlugins);
    assert!(play(&mut rack) > 0.1);
    let mut silent = Rack::instruments(&model, &defaults(&PARAMS), &[None], RATE, &mut NoPlugins);
    assert_eq!(play(&mut silent), 0.0);
    // A graph with another sample keeps its own sampler.
    let other = [None, buffer(0.25)];
    let mut next = Rack::instruments(&model, &defaults(&PARAMS), &other, RATE, &mut NoPlugins);
    let sampler = next.chains[0].sample;
    next.take_state_from(&mut rack);
    assert_eq!(next.chains[0].sample, sampler);
    assert_ne!(next.chains[0].sample, rack.chains[0].sample);
}

#[test]
fn chain_plugin_without_an_id_is_silent_and_not_a_plugin() {
    let mut chain = RackChain::new("plugin");
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Plugin,
        params: Vec::new(),
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    });
    let model = RackModel {
        chains: vec![chain],
        ..RackModel::default()
    };
    let rack = Rack::instruments(&model, &defaults(&PARAMS), &[], RATE, &mut NoPlugins);
    assert!(rack.chains[0].instrument.is_none());
    assert!(!rack.has_plugin());
}

/// Before phase 138 a parameter change did not reach the drum machine: a
/// knob, MIDI learn and automation worked only after the next graph build.
#[test]
fn a_parameter_change_reaches_the_drum_machine() {
    use sounder_dsp::drums::{LEVEL, mute_param, pad_param, params};
    let machine = DrumMachine::new(RATE as f32, &defaults(params()), Default::default());
    let mut rack = Rack::drums(machine, &[], RATE, &mut NoPlugins);
    let hit = |rack: &mut Rack| {
        rack.note_on(36, 127);
        let mut out = [(0.0, 0.0); MAX_BLOCK];
        for _ in 0..MAX_BLOCK {
            rack.next_frame();
        }
        rack.render_block(&mut out);
        out.iter().fold(0.0_f32, |p, f| p.max(f.0.abs()))
    };
    let full = hit(&mut rack);
    rack.set_param(pad_param(0, LEVEL), -40.0);
    assert!(hit(&mut rack) < full * 0.5);
    rack.release_all();
    rack.set_param(mute_param(0), 1.0);
    for _ in 0..8 {
        hit(&mut rack);
    }
    assert_eq!(hit(&mut rack), 0.0);
}

#[test]
fn a_silent_drum_machine_skips_the_rest_of_the_block() {
    use sounder_dsp::drums::{OUTPUT, pad_param, params};
    let play = |skips: bool| {
        let mut values = defaults(params());
        values[pad_param(0, OUTPUT)] = 1.0;
        let machine = DrumMachine::new(RATE as f32, &values, std::array::from_fn(|_| None));
        let chains = vec![vec![utility(1, -6.0)]];
        let mut rack = Rack::drums(machine, &chains, RATE, &mut NoPlugins);
        let (mut samples, mut skipped) = (Vec::new(), 0);
        for block in 0..600 {
            if block == 0 || block == 590 {
                rack.note_on(36, 127);
            }
            rack.next_frame();
            if skips && rack.skip_silence_frames(MAX_BLOCK - 1) {
                skipped += 1;
            } else {
                (1..MAX_BLOCK).for_each(|_| _ = rack.next_frame());
            }
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            rack.render_block(&mut out);
            samples.extend(out);
        }
        (samples, skipped)
    };
    let ((full, _), (skipping, skipped)) = (play(false), play(true));
    assert!(skipped > 100, "{skipped}");
    assert!(full == skipping);
}

#[test]
fn drum_pad_chain_changes_only_its_pad() {
    use sounder_dsp::drums::{OUTPUT, pad_param, params};
    let peak_of = |chains: &[Vec<DeviceModel>], note: u8| {
        let mut values = defaults(params());
        values[pad_param(0, OUTPUT)] = 1.0;
        let machine = DrumMachine::new(RATE as f32, &values, std::array::from_fn(|_| None));
        let mut rack = Rack::drums(machine, chains, RATE, &mut NoPlugins);
        rack.note_on(note, 127);
        let mut peak = 0.0_f32;
        for _ in 0..8 {
            for _ in 0..MAX_BLOCK {
                rack.next_frame();
            }
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            rack.render_block(&mut out);
            peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
        }
        peak
    };
    // Pad 1 has a chain at -36 dB.
    let quiet = vec![vec![utility(1, -36.0)]];
    let kick = peak_of(&[], 36);
    assert!(kick > 0.05);
    assert!(
        peak_of(&quiet, 36) < kick * 0.05,
        "the kick goes through its chain"
    );
    let snare = peak_of(&[], 38);
    assert!(
        (peak_of(&quiet, 38) - snare).abs() < 1e-6,
        "the snare plays to the main output"
    );
}

/// A parameter goes to the instrument with the ID, and changes its sound in the running rack.
#[test]
fn a_parameter_reaches_the_instrument_of_a_chain_by_its_id() {
    let synth = |id| ChainInstrument {
        kind: InstrumentKind::Synth,
        params: defaults(&sounder_dsp::synth::PARAMS),
        plugin: None,
        id: Some(DeviceId(id)),
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    };
    let chains = [(1, 0, 59), (2, 60, 127)].map(|(id, low, high)| {
        let mut chain = RackChain::new("synth");
        chain.instrument = Some(synth(id));
        chain.keys = Zone { low, high };
        chain
    });
    let model = RackModel {
        chains: chains.into(),
        ..RackModel::default()
    };
    let mut rack = Rack::instruments(&model, &defaults(&PARAMS), &[], RATE, &mut NoPlugins);
    let play = |rack: &mut Rack, pitch: u8| {
        rack.note_on(pitch, 100);
        let mut sum = 0.0;
        for _ in 0..40 {
            for _ in 0..MAX_BLOCK {
                rack.next_frame();
            }
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            rack.render_block(&mut out);
            sum += out.iter().map(|frame| frame.0.abs()).sum::<f32>();
        }
        rack.note_off(pitch);
        sum
    };
    let low = play(&mut rack, 40);
    assert!(low > 0.0);
    let volume = sounder_dsp::synth::VOLUME;
    let silent = sounder_dsp::synth::PARAMS[volume].min;
    assert!(rack.set_device_param(DeviceId(1), volume, silent));
    assert!(!rack.set_device_param(DeviceId(3), volume, silent));
    for _ in 0..2 {
        play(&mut rack, 40);
    }
    assert!(play(&mut rack, 40) < 0.05 * low, "the first synth is quiet");
    assert!(play(&mut rack, 70) > 0.0, "the second one plays as before");
}

//! Tests of the runtime: each module against a reference, the voices, the
//! loops, the sub-patches, the swap and the costs.

use sounder_dsp::filter::{LadderCoefficients, SvfCoefficients, damping};
use sounder_dsp::{Adsr, Device, Instrument, Ladder, Svf, WaveOscillator, Waveform};

use super::*;
use crate::factory;
use crate::library::ModuleKind;
use crate::model::{Graph, ModuleId, Patch, PatchKind};

const RATE: f32 = 48_000.0;

/// Make an effect patch: `build` adds modules between the input and the
/// output and gives the module whose output goes to both sides.
fn effect(build: impl FnOnce(&mut Graph, ModuleId) -> (ModuleId, &'static str)) -> Patch {
    let mut patch = Patch::new(PatchKind::Effect, "Test");
    let input = patch.graph.add(ModuleKind::AudioIn).unwrap();
    let out = patch.graph.add(ModuleKind::AudioOut).unwrap();
    let (last, port) = build(&mut patch.graph, input);
    patch.graph.connect_named(last, port, out, "L").unwrap();
    patch.graph.connect_named(last, port, out, "R").unwrap();
    patch
}

/// Add a module with parameter values.
fn add(graph: &mut Graph, kind: ModuleKind, params: &[(&str, f32)]) -> ModuleId {
    let id = graph.add(kind).unwrap();
    for (name, value) in params {
        graph
            .module_mut(id)
            .unwrap()
            .set_param("t", name, *value)
            .unwrap();
    }
    id
}

/// Run `input` through an effect patch and give the left output.
fn run(patch: &Patch, input: &[f32]) -> Vec<f32> {
    crate::compile(patch).unwrap();
    let mut device = PatchEffect::new(patch, RATE, &[0.5; KNOBS]);
    let mut frames: Vec<(f32, f32)> = input.iter().map(|x| (*x, *x)).collect();
    // Parts of different lengths: the result must not depend on them.
    let mut start = 0;
    for length in [1, 63, 64, 100, 7].iter().cycle() {
        if start >= frames.len() {
            break;
        }
        let end = (start + length).min(frames.len());
        device.process_frames(&mut frames[start..end]);
        start = end;
    }
    frames.iter().map(|f| f.0).collect()
}

/// A test signal: a chirp with a step.
fn signal(count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| {
            let t = i as f32 / RATE;
            0.6 * (std::f32::consts::TAU * (100.0 + 3_000.0 * t) * t).sin()
                + if i > count / 2 { 0.2 } else { 0.0 }
        })
        .collect()
}

fn assert_close(a: &[f32], b: &[f32], tolerance: f32) {
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!((x - y).abs() <= tolerance, "frame {i}: {x} against {y}");
    }
}

#[test]
fn the_oscillator_is_the_wave_oscillator_of_sounder() {
    for (wave, step) in [
        (Waveform::Saw, 0.0),
        (Waveform::Square, 1.0),
        (Waveform::Sine, 3.0),
    ] {
        let patch = effect(|g, _| {
            let pitch = add(g, ModuleKind::Constant, &[("Value", 69.0)]);
            let osc = add(g, ModuleKind::Osc, &[("Wave", step), ("Tune", 12.0)]);
            g.connect_named(pitch, "Out", osc, "Pitch").unwrap();
            (osc, "Out")
        });
        let out = run(&patch, &[0.0; 500]);
        let mut reference = WaveOscillator::new(0.0);
        let expected: Vec<f32> = (0..500)
            .map(|_| reference.next_sample(wave, 880.0 / RATE))
            .collect();
        assert_close(&out, &expected, 1e-4);
    }
}

#[test]
fn the_filters_are_the_filters_of_sounder() {
    let input = signal(4_000);
    let svf = effect(|g, input| {
        let filter = add(
            g,
            ModuleKind::Filter,
            &[("Cutoff", 800.0), ("Resonance", 0.4)],
        );
        g.connect_named(input, "L", filter, "In").unwrap();
        (filter, "Out")
    });
    let c = SvfCoefficients::fast(800.0, damping(0.4), RATE);
    let mut reference = Svf::new();
    let expected: Vec<f32> = input
        .iter()
        .map(|x| reference.process_with(*x, &c).low)
        .collect();
    assert_close(&run(&svf, &input), &expected, 1e-6);

    let ladder = effect(|g, input| {
        let filter = add(
            g,
            ModuleKind::Filter,
            &[("Type", 4.0), ("Cutoff", 1_200.0), ("Resonance", 0.7)],
        );
        g.connect_named(input, "L", filter, "In").unwrap();
        (filter, "Out")
    });
    let c = LadderCoefficients::new(1_200.0, 0.7, RATE);
    let mut reference = Ladder::default();
    let expected: Vec<f32> = input
        .iter()
        .map(|x| reference.process_with(*x, &c))
        .collect();
    assert_close(&run(&ladder, &input), &expected, 1e-6);
}

#[test]
fn the_cutoff_input_moves_the_cutoff_in_semitones() {
    let input = signal(2_000);
    let patch = effect(|g, input| {
        let octave = add(g, ModuleKind::Constant, &[("Value", 12.0)]);
        let filter = add(g, ModuleKind::Filter, &[("Type", 2.0), ("Cutoff", 500.0)]);
        g.connect_named(input, "L", filter, "In").unwrap();
        g.connect_named(octave, "Out", filter, "Cutoff").unwrap();
        (filter, "Out")
    });
    let c = SvfCoefficients::fast(1_000.0, damping(0.2), RATE);
    let mut reference = Svf::new();
    let expected: Vec<f32> = input
        .iter()
        .map(|x| reference.process_with(*x, &c).high)
        .collect();
    assert_close(&run(&patch, &input), &expected, 1e-5);
}

#[test]
fn the_adsr_is_the_envelope_of_sounder() {
    let patch = effect(|g, input| {
        let env = add(
            g,
            ModuleKind::Adsr,
            &[
                ("Attack", 0.002),
                ("Decay", 0.01),
                ("Sustain", 0.5),
                ("Release", 0.01),
            ],
        );
        g.connect_named(input, "L", env, "Gate").unwrap();
        (env, "Out")
    });
    let gate: Vec<f32> = (0..3_000)
        .map(|i| if i < 1_500 { 1.0 } else { 0.0 })
        .collect();
    let mut reference = Adsr::new(RATE, 0.002, 0.01, 0.5, 0.01);
    let expected: Vec<f32> = gate
        .iter()
        .enumerate()
        .map(|(i, _)| {
            if i == 0 {
                reference.gate_on();
            }
            if i == 1_500 {
                reference.gate_off();
            }
            reference.next_level()
        })
        .collect();
    assert_close(&run(&patch, &gate), &expected, 1e-6);
}

#[test]
fn math_modules_follow_their_formulas() {
    let input = signal(600);
    type Case = (ModuleKind, &'static [(&'static str, f32)], fn(f32) -> f32);
    let cases: [Case; 8] = [
        (ModuleKind::Scale, &[("Gain", -2.0), ("Offset", 0.5)], |x| {
            x * -2.0 + 0.5
        }),
        (ModuleKind::Clip, &[("Min", -0.3), ("Max", 0.4)], |x| {
            x.clamp(-0.3, 0.4)
        }),
        (
            ModuleKind::Curve,
            &[("Mode", 0.0), ("Amount", 1.0 / 3.0)],
            |x| x.signum() * x.abs().powf(2.0),
        ),
        (ModuleKind::Curve, &[("Mode", 4.0)], |x| {
            10f32.powf(x / 20.0)
        }),
        (ModuleKind::Gate, &[("Threshold", 0.1)], |x| {
            f32::from(u8::from(x > 0.1))
        }),
        (ModuleKind::Slew, &[("Time", 0.0001)], |_| f32::NAN),
        (ModuleKind::Add, &[], |x| x),
        (ModuleKind::Multiply, &[], |_| 0.0),
    ];
    for (kind, params, f) in cases {
        let patch = effect(|g, input| {
            let module = add(g, kind, params);
            g.connect_named(input, "L", module, "1").unwrap();
            (module, "Out")
        });
        let out = run(&patch, &input);
        if kind == ModuleKind::Slew {
            let coefficient = (-1.0 / (0.0001 * RATE)).exp();
            let mut value = 0.0;
            let expected: Vec<f32> = input
                .iter()
                .map(|x| {
                    value = x + (value - x) * coefficient;
                    value
                })
                .collect();
            assert_close(&out, &expected, 1e-6);
            continue;
        }
        let expected: Vec<f32> = input.iter().map(|x| f(*x)).collect();
        assert_close(&out, &expected, 1e-4);
    }
}

#[test]
fn compare_select_mix_and_logic_follow_their_formulas() {
    let input = signal(400);
    let patch = |kind: ModuleKind, mode: f32| {
        effect(|g, input| {
            let half = add(g, ModuleKind::Constant, &[("Value", 0.25)]);
            let module = add(g, kind, &[]);
            if !kind.params().is_empty() {
                g.module_mut(module).unwrap().params[0] = mode;
            }
            let (a, b) = if kind == ModuleKind::Select {
                ("2", "1")
            } else {
                ("1", "2")
            };
            g.connect_named(input, "L", module, a).unwrap();
            g.connect_named(half, "Out", module, b).unwrap();
            if kind == ModuleKind::Select {
                g.connect_named(input, "L", module, "3").unwrap();
            }
            (module, "Out")
        })
    };
    let bool_ = |b: bool| f32::from(u8::from(b));
    let out = run(&patch(ModuleKind::Compare, 1.0), &input);
    let expected: Vec<f32> = input.iter().map(|x| bool_(*x < 0.25)).collect();
    assert_close(&out, &expected, 0.0);
    // The selector is 0.25: A.
    let out = run(&patch(ModuleKind::Select, 0.0), &input);
    assert_close(&out, &input, 0.0);
    let out = run(&patch(ModuleKind::Mix, 0.5), &input);
    let expected: Vec<f32> = input.iter().map(|x| x + (0.25 - x) * 0.5).collect();
    assert_close(&out, &expected, 1e-6);
    // XOR with a high B: NOT A.
    let out = run(&patch(ModuleKind::Logic, 2.0), &input);
    let expected: Vec<f32> = input.iter().map(|x| bool_(*x <= 0.0)).collect();
    assert_close(&out, &expected, 0.0);
    let out = run(&patch(ModuleKind::Subtract, 0.0), &input);
    let expected: Vec<f32> = input.iter().map(|x| x - 0.25).collect();
    assert_close(&out, &expected, 1e-6);
}

/// A pulse train: high for `width` frames of each `period`.
fn pulses(count: usize, period: usize, width: usize) -> Vec<f32> {
    (0..count)
        .map(|i| if i % period < width { 1.0 } else { 0.0 })
        .collect()
}

#[test]
fn events_count_divide_trigger_and_hold() {
    let clock = pulses(1_000, 100, 10);
    let one = |kind: ModuleKind, params: &[(&str, f32)]| {
        let patch = effect(|g, input| {
            let module = add(g, kind, params);
            g.connect_named(input, "L", module, "1").unwrap();
            (module, "Out")
        });
        run(&patch, &clock)
    };
    let triggers = one(ModuleKind::Trigger, &[]);
    let at: Vec<usize> = (0..1_000).filter(|i| triggers[*i] == 1.0).collect();
    assert_eq!(at, [0, 100, 200, 300, 400, 500, 600, 700, 800, 900]);
    let counts = one(ModuleKind::Counter, &[("Max", 3.0)]);
    assert_eq!(
        [counts[0], counts[150], counts[250], counts[350]],
        [1.0, 2.0, 0.0, 1.0]
    );
    let divided = one(ModuleKind::ClockDivider, &[("Divide", 3.0)]);
    let starts: Vec<usize> = (1..1_000)
        .filter(|i| divided[*i] == 1.0 && divided[i - 1] == 0.0)
        .collect();
    assert_eq!(divided[0], 1.0);
    assert_eq!(starts, [300, 600, 900]);

    let input = signal(1_000);
    let patch = effect(|g, input| {
        let clock = add(g, ModuleKind::Clock, &[("Rate", 375.0), ("Sync", 0.0)]);
        let hold = add(g, ModuleKind::SampleHold, &[]);
        g.connect_named(input, "L", hold, "In").unwrap();
        g.connect_named(clock, "Out", hold, "Trigger").unwrap();
        (hold, "Out")
    });
    let out = run(&patch, &input);
    // The clock rises at frame 0 and each 128 frames.
    for (i, x) in out.iter().enumerate() {
        assert_eq!(*x, input[i / 128 * 128], "frame {i}");
    }
}

#[test]
fn the_clock_and_the_step_sequencer_play_steps() {
    let patch = effect(|g, _| {
        let clock = add(g, ModuleKind::Clock, &[("Rate", 375.0), ("Sync", 0.0)]);
        let seq = add(
            g,
            ModuleKind::StepSeq,
            &[
                ("Steps", 3.0),
                ("Step 1", 0.1),
                ("Step 2", 0.2),
                ("Step 3", 0.3),
            ],
        );
        g.connect_named(clock, "Out", seq, "Clock").unwrap();
        (seq, "Value")
    });
    let out = run(&patch, &[0.0; 900]);
    let steps: Vec<f32> = (0..7).map(|i| out[i * 128 + 64]).collect();
    assert_eq!(steps, [0.1, 0.2, 0.3, 0.1, 0.2, 0.3, 0.1]);
}

#[test]
fn the_delay_moves_an_impulse_and_feeds_back() {
    let patch = effect(|g, input| {
        let delay = add(
            g,
            ModuleKind::Delay,
            &[("Time", 0.001), ("Feedback", 0.5), ("Mix", 1.0)],
        );
        g.connect_named(input, "L", delay, "In").unwrap();
        (delay, "Out")
    });
    let mut input = vec![0.0; 200];
    input[0] = 1.0;
    let out = run(&patch, &input);
    let peaks: Vec<(usize, f32)> = out
        .iter()
        .enumerate()
        .filter(|(_, x)| x.abs() > 1e-6)
        .map(|(i, x)| (i, *x))
        .collect();
    assert_eq!(peaks, [(48, 1.0), (96, 0.5), (144, 0.25), (192, 0.125)]);
}

#[test]
fn an_effect_module_is_the_sounder_effect() {
    let input = signal(3_000);
    let patch = effect(|g, input| {
        let reverb = add(g, ModuleKind::Reverb, &[]);
        g.connect_named(input, "L", reverb, "L").unwrap();
        g.connect_named(input, "R", reverb, "R").unwrap();
        (reverb, "L")
    });
    let params = sounder_dsp::param::defaults(&sounder_dsp::effects::reverb::CLASSIC_PARAMS);
    let mut reference = sounder_dsp::effects::reverb::Classic::new(RATE, &params);
    let expected: Vec<f32> = input.iter().map(|x| reference.process(*x, *x).0).collect();
    assert_close(&run(&patch, &input), &expected, 1e-6);
}

#[test]
fn noise_and_wavetable_make_sound_in_range() {
    let white = effect(|g, _| (add(g, ModuleKind::Noise, &[]), "Out"));
    let out = run(&white, &[0.0; 4_800]);
    let mean = out.iter().sum::<f32>() / out.len() as f32;
    assert!(mean.abs() < 0.05, "{mean}");
    assert!(out.iter().all(|x| (-1.0..=1.0).contains(x)));
    for kind in 1..9 {
        let noise = effect(|g, _| (add(g, ModuleKind::Noise, &[("Type", kind as f32)]), "Out"));
        let out = run(&noise, &[0.0; 4_800]);
        assert!(out.iter().any(|x| x.abs() > 0.01), "noise type {kind}");
    }

    let table = effect(|g, _| {
        let pitch = add(g, ModuleKind::Constant, &[("Value", 57.0)]);
        let osc = add(g, ModuleKind::Wavetable, &[("Table", 2.0)]);
        g.connect_named(pitch, "Out", osc, "Pitch").unwrap();
        (osc, "Out")
    });
    let out = run(&table, &[0.0; 2_000]);
    let name = sounder_core::wavefactory::names().nth(2).unwrap().0;
    let bank = sounder_dsp::wavebank::bank(&sounder_core::wavefactory::table(name).unwrap());
    let increment = 220.0 / RATE;
    let expected: Vec<f32> = (0..2_000)
        .map(|i| bank.sample((i as f32 * increment).fract(), 0.0, increment))
        .collect();
    assert_close(&out, &expected, 2e-3);
}

#[test]
fn a_core_module_runs_its_code() {
    let input = signal(1_000);
    let patch = effect(|g, input| {
        let core = add(g, ModuleKind::Core, &[]);
        g.module_mut(core)
            .unwrap()
            .set_code("in x; out y; param k = 0.1; state s; s = s + (x - s) * k; y = s;")
            .unwrap();
        g.connect_named(input, "L", core, "x").unwrap();
        (core, "y")
    });
    let mut s = 0.0;
    let expected: Vec<f32> = input
        .iter()
        .map(|x| {
            s += (x - s) * 0.1;
            s
        })
        .collect();
    assert_close(&run(&patch, &input), &expected, 1e-6);
}

#[test]
fn a_cable_loop_reads_the_block_before() {
    let patch = effect(|g, _| {
        let one = add(g, ModuleKind::Constant, &[("Value", 1.0)]);
        let sum = add(g, ModuleKind::Add, &[]);
        g.connect_named(one, "Out", sum, "A").unwrap();
        g.connect_named(sum, "Out", sum, "B").unwrap();
        (sum, "Out")
    });
    let mut device = PatchEffect::new(&patch, RATE, &[0.5; KNOBS]);
    for block in 1..5 {
        let mut frames = [(0.0, 0.0); BLOCK];
        device.process_frames(&mut frames);
        assert!(frames.iter().all(|f| f.0 == block as f32), "block {block}");
    }
}

#[test]
fn knobs_are_the_device_parameters() {
    let patch = effect(|g, _| {
        (
            add(
                g,
                ModuleKind::Knob,
                &[("Knob", 3.0), ("Min", -2.0), ("Max", 2.0)],
            ),
            "Out",
        )
    });
    let mut device = PatchEffect::new(&patch, RATE, &[0.5; KNOBS]);
    assert_eq!(device.process(0.0, 0.0), (0.0, 0.0));
    device.set_param(2, 1.0);
    assert_eq!(device.process(0.0, 0.0), (2.0, 2.0));
}

/// Render `frames` frames of an instrument in parts of 128 frames, as the engine does.
fn render(synth: &mut PatchSynth, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let mut part = [(0.0, 0.0); 128];
    for _ in 0..frames.div_ceil(128) {
        part.fill((0.0, 0.0));
        for _ in 0..128 {
            synth.next_frame();
        }
        synth.render_block(&mut part);
        out.extend(part.iter().map(|f| f.0));
    }
    out.truncate(frames);
    out
}

#[test]
fn the_factory_synth_plays_voices_that_end() {
    let patch = factory::subtractive();
    let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
    assert!(!synth.can_sleep(), "the vibrato LFO runs free");
    synth.note_on(48, 100);
    synth.note_on(55, 100);
    let held = render(&mut synth, 9_600);
    assert_eq!(synth.active_voices(), 2);
    let level = held[4_800..].iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    assert!(level > 0.05 && level < 1.5, "{level}");
    synth.note_off(48);
    synth.note_off(55);
    render(&mut synth, 48_000);
    assert_eq!(synth.active_voices(), 0);
    // Eight voices: a ninth note takes the oldest.
    for note in 0..9 {
        synth.note_on(40 + note, 90);
        render(&mut synth, 256);
    }
    assert_eq!(synth.active_voices(), 8);
}

#[test]
fn a_note_starts_at_its_frame() {
    let mut patch = Patch::new(PatchKind::Instrument, "Gate");
    let voice = patch.graph.add(ModuleKind::VoiceIn).unwrap();
    let out = patch.graph.add(ModuleKind::AudioOut).unwrap();
    patch.graph.connect_named(voice, "Gate", out, "L").unwrap();
    let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
    let mut part = [(0.0, 0.0); 100];
    for frame in 0..100 {
        if frame == 37 {
            synth.note_on(60, 100);
        }
        if frame == 80 {
            synth.note_off(60);
        }
        synth.next_frame();
    }
    synth.render_block(&mut part);
    let gate: Vec<f32> = part.iter().map(|f| f.0).collect();
    assert!(gate[..37].iter().all(|x| *x == 0.0));
    assert!(gate[37..80].iter().all(|x| *x == 1.0));
    assert!(gate[80..].iter().all(|x| *x == 0.0));
}

#[test]
fn a_sub_patch_sounds_like_its_flat_graph() {
    let flat = effect(|g, input| {
        let filter = add(g, ModuleKind::Filter, &[("Cutoff", 600.0)]);
        g.connect_named(input, "L", filter, "In").unwrap();
        (filter, "Out")
    });
    let nested = effect(|g, input| {
        let sub = g.add(ModuleKind::SubPatch).unwrap();
        let inner = g.graph_at_mut(&[sub]).unwrap();
        let port_in = inner.add(ModuleKind::SubIn).unwrap();
        let filter = add(inner, ModuleKind::Filter, &[("Cutoff", 600.0)]);
        let port_out = inner.add(ModuleKind::SubOut).unwrap();
        inner.connect_named(port_in, "Out", filter, "In").unwrap();
        inner.connect_named(filter, "Out", port_out, "In").unwrap();
        g.connect_named(input, "L", sub, "In 1").unwrap();
        (sub, "Out 1")
    });
    let input = signal(2_000);
    assert_eq!(run(&flat, &input), run(&nested, &input));
}

/// A sine instrument patch: the voice pitch into a sine, the gate as level.
fn sine_patch(tune: f32) -> Patch {
    let mut patch = Patch::new(PatchKind::Instrument, "Sine");
    let g = &mut patch.graph;
    let voice = g.add(ModuleKind::VoiceIn).unwrap();
    let osc = add(g, ModuleKind::Osc, &[("Wave", 3.0), ("Tune", tune)]);
    let env = add(g, ModuleKind::Adsr, &[("Attack", 0.001), ("Sustain", 1.0)]);
    let vca = g.add(ModuleKind::Multiply).unwrap();
    let out = g.add(ModuleKind::AudioOut).unwrap();
    g.connect_named(voice, "Pitch", osc, "Pitch").unwrap();
    g.connect_named(voice, "Gate", env, "Gate").unwrap();
    g.connect_named(osc, "Out", vca, "A").unwrap();
    g.connect_named(env, "Out", vca, "B").unwrap();
    g.connect_named(vca, "Out", out, "L").unwrap();
    patch
}

/// The largest step from one frame to the next.
fn largest_step(signal: &[f32]) -> f32 {
    signal
        .windows(2)
        .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()))
}

#[test]
fn a_swap_of_the_same_structure_takes_the_values_without_a_fade() {
    let mut running = PatchSynth::new(&sine_patch(0.0), RATE, &[0.5; KNOBS]);
    running.note_on(69, 127);
    render(&mut running, 4_800);
    let mut fresh = PatchSynth::new(&sine_patch(12.0), RATE, &[0.5; KNOBS]);
    running.take_from(&mut fresh);
    assert!(!running.slot.fading);
    let out = render(&mut running, 4_800);
    // One octave up: 880 Hz has twice the zero crossings of 440 Hz.
    let crossings = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    assert!((87..=89).contains(&crossings), "{crossings}");
}

#[test]
fn a_new_structure_fades_in_with_the_held_notes_and_no_click() {
    let mut running = PatchSynth::new(&sine_patch(0.0), RATE, &[0.5; KNOBS]);
    running.note_on(57, 127);
    let before = render(&mut running, 4_800);
    let mut other = sine_patch(0.0);
    let noise = other.graph.add(ModuleKind::Constant).unwrap();
    other
        .graph
        .connect_named(noise, "Out", ModuleId(5), "R")
        .unwrap();
    let mut fresh = PatchSynth::new(&other, RATE, &[0.5; KNOBS]);
    running.take_from(&mut fresh);
    assert!(running.slot.fading);
    let after = render(&mut running, 4_800);
    assert!(!running.slot.fading);
    assert_eq!(running.active_voices(), 1, "the held note plays on");
    let normal = largest_step(&before[1_000..]);
    let swap = largest_step(&after);
    assert!(swap < normal * 1.5, "{swap} against {normal}");
    assert!(after[2_000..].iter().any(|x| x.abs() > 0.5));
    // The engine that went out goes back to the fresh instance on the next change.
    let mut again = PatchSynth::new(&sine_patch(3.0), RATE, &[0.5; KNOBS]);
    running.take_from(&mut again);
    assert!(again.slot.current.is_some());
}

/// Measure the time of `seconds` of sound of an instrument with `voices`
/// notes held, in nanoseconds for each frame and voice.
fn cost(synth: &mut dyn Instrument, voices: u8, seconds: f32) -> f64 {
    for note in 0..voices {
        synth.note_on(48 + note * 3, 100);
    }
    let frames = (RATE * seconds) as usize;
    let mut part = [(0.0, 0.0); 256];
    let start = std::time::Instant::now();
    for _ in 0..frames / 256 {
        for frame in part.iter_mut() {
            *frame = synth.next_frame();
        }
        synth.render_block(&mut part);
    }
    start.elapsed().as_nanos() as f64 / frames as f64 / f64::from(voices)
}

/// The cost per voice of the factory synth against the default Synth v2.
/// Run it in release: `cargo test -p sounder-patch --release cost_per_voice -- --ignored --nocapture`.
#[test]
#[ignore = "a timing measure, not a check"]
fn cost_per_voice() {
    let mut patch = PatchSynth::new(&factory::subtractive(), RATE, &[0.5; KNOBS]);
    let params = sounder_dsp::param::defaults(&sounder_dsp::synth2::PARAMS);
    let mut synth2 = sounder_dsp::Synth2::new(RATE, &params);
    for _ in 0..2 {
        let patch_cost = cost(&mut patch, 8, 2.0);
        let synth2_cost = cost(&mut synth2, 8, 2.0);
        println!(
            "per voice and frame: patch {patch_cost:.1} ns, Synth v2 {synth2_cost:.1} ns, \
             patch voice = {:.2} % of one core at 48 kHz",
            patch_cost * 48_000.0 / 1e7
        );
    }
}

/// The compile time of a patch of 500 modules and the engine build time.
/// Run it in release: `cargo test -p sounder-patch --release compile_time -- --ignored --nocapture`.
#[test]
#[ignore = "a timing measure, not a check"]
fn compile_time() {
    let patch = crate::compile::tests::large_patch(500);
    for _ in 0..3 {
        let start = std::time::Instant::now();
        let program = crate::compile(&patch).unwrap();
        let compiled = start.elapsed();
        let engine = Engine::new(&program, RATE, &Samples::default());
        println!(
            "500 modules: compile {compiled:?}, engine {:?}, {} nodes",
            start.elapsed() - compiled,
            engine.nodes.len()
        );
    }
}

/// Give the peak of a signal.
fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0_f32, |m, x| m.max(x.abs()))
}

#[test]
fn an_operator_is_a_sine_with_phase_modulation() {
    let mut patch = Patch::new(PatchKind::Instrument, "Operator");
    let op = add(&mut patch.graph, ModuleKind::Operator, &[("Ratio", 2.0)]);
    let out = patch.graph.add(ModuleKind::AudioOut).unwrap();
    patch.graph.connect_named(op, "Out", out, "L").unwrap();
    let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
    let wave = render(&mut synth, 480);
    // Pitch 60 at ratio 2: 523.25 Hz.
    let hz = 2.0 * 440.0 * 2.0_f32.powf(-9.0 / 12.0);
    let expected: Vec<f32> = (1..=480)
        .map(|i| (std::f32::consts::TAU * hz * (i - 1) as f32 / RATE).sin())
        .collect();
    assert_close(&wave, &expected, 2e-3);
    // A modulator makes more harmonics: the wave is no more a sine.
    let modulator = add(&mut patch.graph, ModuleKind::Operator, &[]);
    patch
        .graph
        .connect_named(modulator, "Out", op, "PM")
        .unwrap();
    let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
    let modulated = render(&mut synth, 480);
    assert!(
        modulated
            .iter()
            .zip(&expected)
            .any(|(a, b)| (a - b).abs() > 0.3)
    );
    assert!(peak(&modulated) <= 1.0 + 1e-3);
}

#[test]
fn the_spectral_processor_gives_back_its_input_and_shifts_it() {
    let input = signal(8_192);
    let plain = run(
        &effect(|graph, input| {
            let spectral = add(graph, ModuleKind::Spectral, &[("Blur", 0.0)]);
            graph.connect_named(input, "L", spectral, "In").unwrap();
            (spectral, "Out")
        }),
        &input,
    );
    // The output is the input after one frame of latency.
    let latency = super::modules::SPECTRAL_SIZE;
    assert_close(
        &plain[latency + 2_048..],
        &input[2_048..input.len() - latency],
        2e-3,
    );
    let sine: Vec<f32> = (0..16_384)
        .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin())
        .collect();
    let shifted = run(
        &effect(|graph, input| {
            let spectral = add(
                graph,
                ModuleKind::Spectral,
                &[("Blur", 0.0), ("Shift", 12.0)],
            );
            graph.connect_named(input, "L", spectral, "In").unwrap();
            (spectral, "Out")
        }),
        &sine,
    );
    // An octave up: twice as many zero crossings.
    let crossings = |s: &[f32]| s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let tail = &shifted[8_192..];
    let ratio = crossings(tail) as f32 / crossings(&sine[8_192..]) as f32;
    assert!((ratio - 2.0).abs() < 0.1, "{ratio}");
}

#[test]
fn grains_play_a_sample_or_the_input() {
    let mut patch = Patch::new(PatchKind::Instrument, "Grains");
    let voice = patch.graph.add(ModuleKind::VoiceIn).unwrap();
    let grain = add(
        &mut patch.graph,
        ModuleKind::Grain,
        &[("Source", 1.0), ("Size", 0.05), ("Density", 40.0)],
    );
    let out = patch.graph.add(ModuleKind::AudioOut).unwrap();
    patch
        .graph
        .connect_named(voice, "Pitch", grain, "Pitch")
        .unwrap();
    patch.graph.connect_named(grain, "L", out, "L").unwrap();
    // Without a sample and without an input: silence.
    let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
    synth.note_on(60, 100);
    assert_eq!(peak(&render(&mut synth, 4_800)), 0.0);
    let tone: Vec<f32> = (0..48_000)
        .map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / RATE).sin())
        .collect();
    let sample = std::sync::Arc::new(sounder_core::buffer::AudioBuffer::new(48_000, vec![tone]));
    let mut extras = Extras::default();
    extras.samples[0] = Some(sample);
    let mut synth = PatchSynth::with_extras(&patch, RATE, &[0.5; KNOBS], &extras);
    synth.note_on(72, 100);
    let played = render(&mut synth, 9_600);
    let level = peak(&played[4_800..]);
    assert!(level > 0.2 && level < 2.0, "{level}");
    // An octave up: 440 Hz, about twice as many crossings as the sample.
    let crossings = played[4_800..]
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!((30..=60).contains(&crossings), "{crossings}");
}

#[test]
fn the_factory_patches_compile_and_make_sound() {
    for patch in factory::all() {
        crate::compile(&patch).unwrap_or_else(|e| panic!("{}: {e}", patch.name));
        assert!(!patch.panel.is_empty(), "{}", patch.name);
        let level = match patch.kind {
            PatchKind::Instrument => {
                let mut synth = PatchSynth::new(&patch, RATE, &[0.5; KNOBS]);
                synth.note_on(60, 100);
                peak(&render(&mut synth, 48_000))
            }
            PatchKind::Effect => peak(&run(&patch, &signal(48_000))),
        };
        assert!(level > 0.05 && level < 2.0, "{}: {level}", patch.name);
    }
}

#[test]
fn a_display_probe_gets_the_module_output() {
    let mut patch = sine_patch(0.0);
    let osc = patch.graph.modules[1].id;
    patch.panel.push(crate::panel::PanelItem {
        source: Some(crate::panel::Source {
            module: osc.to_string(),
            output: 0,
        }),
        ..crate::panel::PanelItem::new(crate::panel::Control::Scope)
    });
    let probes = std::sync::Arc::new(crate::probe::Probes::default());
    let extras = Extras {
        probes: Some(std::sync::Arc::clone(&probes)),
        ..Extras::default()
    };
    let mut synth = PatchSynth::with_extras(&patch, RATE, &[0.5; KNOBS], &extras);
    synth.note_on(69, 100);
    render(&mut synth, 4_800);
    assert!(probes.value(0).is_some());
    assert!(peak(&probes.points(0)) > 0.5);
}

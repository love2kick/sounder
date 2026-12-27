//! Benchmarks of the built-in devices: one block of 512 stereo frames.
//!
//! Run with `cargo bench -p sounder-dsp`. The throughput is in frames per second.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::effects::drawn_shape::LineKind;
use sounder_dsp::effects::{
    auto_filter, auto_pan, beat_repeat, clipper, compressor, distortion, echo, ensemble, eq,
    filter, filter_delay, glue, grain_delay, limiter, multiband, overdrive, phaser, redux, reverb,
    saturator, time_shaper, utility, vocoder,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{
    AutoFilter, AutoPan, BeatRepeat, Clipper, Compressor, Device, Distortion, DrumMachine, Echo,
    Ensemble, Eq, FilterDelay, FilterEffect, Glue, GrainDelay, Instrument, LimiterEffect,
    Multiband, Overdrive, Phaser, Redux, Reverb, Saturator, Synth, Synth2, TimeShaper,
    TransportInfo, Utility, Vocoder, drums, synth, synth2,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 512;

/// Give a block of noise from a fixed seed.
fn noise() -> (Vec<f32>, Vec<f32>) {
    let mut state = 0x1234_5678_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let left = (0..BLOCK).map(|_| next()).collect();
    let right = (0..BLOCK).map(|_| next()).collect();
    (left, right)
}

fn bench_device(c: &mut Criterion, name: &str, mut device: Box<dyn Device>) {
    let (left, right) = noise();
    let mut group = c.benchmark_group("devices");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let (mut l, mut r) = (left.clone(), right.clone());
        b.iter(|| {
            l.copy_from_slice(&left);
            r.copy_from_slice(&right);
            device.process_block(black_box(&mut l), black_box(&mut r));
        });
    });
    group.finish();
}

/// Measure the EQ as the engine runs it (`process_frames`). `moves` tells if a
/// frequency moves during each block. `part` is the number of frames of one
/// call: the engine makes calls of 32 frames while automation runs.
fn bench_eq(c: &mut Criterion, name: &str, params: &[f32], part: usize, moves: bool) {
    let (left, right) = noise();
    let input: Vec<(f32, f32)> = left.into_iter().zip(right).collect();
    let mut device = Eq::new(RATE, params);
    let mut group = c.benchmark_group("eq");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let mut frames = input.clone();
        let mut up = false;
        b.iter(|| {
            if moves {
                up = !up;
                device.set_param(2, if up { 2_000.0 } else { 500.0 });
            }
            frames.copy_from_slice(&input);
            for part in frames.chunks_mut(part) {
                device.process_frames(black_box(part));
            }
        });
    });
    group.finish();
}

fn equalizer(c: &mut Criterion) {
    flush_denormals();
    // The values of an EQ in a project from before the free points.
    let old = [
        100.0, 3.0, 500.0, -4.0, 1.0, 3_000.0, 2.0, 1.0, 8_000.0, 3.0, 0.0,
    ];
    bench_eq(c, "old 4 bands", &old, BLOCK, false);
    bench_eq(c, "old 4 bands, 32 frames", &old, 32, false);
    bench_eq(c, "ramp", &old, BLOCK, true);
    let points = |kind: eq::PointType| {
        let mut values = eq::start_values(5);
        for (n, place) in eq::POINT.iter().enumerate() {
            values[place.freq] = 60.0 * 2.0_f32.powi(n as i32);
            values[place.gain] = 3.0;
            values[place.kind] = kind.value();
            values[place.state] = eq::STATE_ON;
        }
        values
    };
    bench_eq(c, "8 bells", &points(eq::PointType::Bell), BLOCK, false);
    bench_eq(
        c,
        "8 cuts 48",
        &points(eq::PointType::HighCut48),
        BLOCK,
        false,
    );
}

/// Measure the distortion as the engine runs it. The values are for bands with
/// the type `Soft`, without a filter. `moves` changes the drive in each block.
fn bench_distortion(
    c: &mut Criterion,
    name: &str,
    changes: &[(usize, f32)],
    mono: bool,
    moves: bool,
) {
    use distortion::{BAND, COUNT, Kind};
    let (left, right) = noise();
    let right = if mono { left.clone() } else { right };
    let input: Vec<(f32, f32)> = left.into_iter().zip(right).collect();
    let mut params = defaults(&distortion::PARAMS);
    params[COUNT] = 3.0;
    params[BAND[0].kind] = Kind::Soft.value();
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Distortion::new(RATE, &params);
    let mut group = c.benchmark_group("distortion");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let mut frames = input.clone();
        let mut up = false;
        b.iter(|| {
            if moves {
                up = !up;
                for band in BAND {
                    device.set_param(band.drive, if up { 20.0 } else { 10.0 });
                }
            }
            frames.copy_from_slice(&input);
            device.process_frames(black_box(&mut frames));
        });
    });
    group.finish();
}

/// The function that gives the parameter of a band.
type Place = fn(&distortion::BandParams) -> usize;

fn distortions(c: &mut Criterion) {
    use distortion::{BAND, COUNT, Kind, MIX, STATE_BYPASS, STATE_MUTE};
    flush_denormals();
    let clean = Kind::Clean.value();
    let one = (COUNT, 0.0);
    bench_distortion(c, "1 band", &[one], false, false);
    // The three other bands have values, but do not run.
    let others = [one, (BAND[1].kind, 4.0), (BAND[2].filter, 1.0)];
    bench_distortion(c, "1 band of 4", &others, false, false);
    bench_distortion(
        c,
        "1 band clean",
        &[one, (BAND[0].kind, clean)],
        false,
        false,
    );
    let two = [(COUNT, 1.0), (BAND[0].kind, clean)];
    bench_distortion(c, "2 bands, 1 clean", &two, false, false);
    bench_distortion(c, "4 bands", &[], false, false);
    bench_distortion(c, "4 bands 50 % mix", &[(MIX, 0.5)], false, false);
    let filters = BAND.map(|band| (band.filter, 1.0));
    bench_distortion(c, "4 bands and filters", &filters, false, false);
    bench_distortion(c, "mono 4 bands", &[], true, false);
    bench_distortion(c, "4 bands, drive moves", &[], false, true);
    let fourfold = (distortion::OVERSAMPLING, 1.0);
    bench_distortion(c, "1 band 4x", &[one, fourfold], false, false);
    bench_distortion(c, "4 bands 4x", &[fourfold], false, false);
    bench_distortion(c, "4 bands 4x, drive moves", &[fourfold], false, true);
    // The functions around the curve, alone and all together.
    let each = |list: &[(Place, f32)]| -> Vec<(usize, f32)> {
        BAND.iter()
            .flat_map(|band| list.iter().map(|(index, value)| (index(band), *value)))
            .collect()
    };
    let gate = each(&[(|b| b.gate, -30.0)]);
    let dynamics = each(&[(|b| b.dynamics, -0.6)]);
    let feedback = each(&[(|b| b.feedback, 0.5)]);
    let short = each(&[(|b| b.feedback, 0.5), (|b| b.feedback_freq, 1_024.0)]);
    let width = each(&[(|b| b.width, 1.5)]);
    let mut full = [&gate[..], &dynamics, &feedback, &width].concat();
    bench_distortion(c, "4 bands, gate", &gate, false, false);
    bench_distortion(c, "4 bands, dynamics", &dynamics, false, false);
    bench_distortion(c, "4 bands, feedback", &feedback, false, false);
    bench_distortion(c, "4 bands, feedback 1024 Hz", &short, false, false);
    bench_distortion(c, "4 bands, width", &width, false, false);
    bench_distortion(c, "4 bands, all functions", &full, false, false);
    full.extend([(COUNT, 0.0), (BAND[0].kind, clean)]);
    bench_distortion(c, "1 band clean, all functions", &full, false, false);
    let quiet = [(BAND[1].state, STATE_BYPASS), (BAND[2].state, STATE_MUTE)];
    bench_distortion(c, "4 bands, 2 off", &quiet, false, false);
    for kind in Kind::ALL.into_iter().skip(1) {
        let changes = BAND.map(|band| (band.kind, kind.value()));
        bench_distortion(
            c,
            &format!("4 bands {}", kind.name()),
            &changes,
            false,
            false,
        );
    }
}

/// Measure the reverb as the engine runs it. `values` are changes of a wet
/// hall. `moves` changes Size in each block.
fn bench_reverb(c: &mut Criterion, name: &str, changes: &[(usize, f32)], moves: bool) {
    let (left, right) = noise();
    let input: Vec<(f32, f32)> = left.into_iter().zip(right).collect();
    let mut params = reverb::start_values();
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Reverb::new(RATE, &params);
    let mut group = c.benchmark_group("reverb");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let mut frames = input.clone();
        let mut up = false;
        b.iter(|| {
            if moves {
                up = !up;
                device.set_param(reverb::SIZE, if up { 0.6 } else { 0.7 });
            }
            frames.copy_from_slice(&input);
            device.process_frames(black_box(&mut frames));
        });
    });
    group.finish();
}

fn reverbs(c: &mut Criterion) {
    use reverb::{
        BALANCE, DAMPING, DUCKING, FREEZE, HIGH_CUT, Kind, LOW_CUT, LOW_DECAY, MODULATION, TYPE,
    };
    flush_denormals();
    let classic = [(TYPE, Kind::Classic.value()), (DAMPING, 0.5)];
    bench_reverb(c, "classic", &classic, false);
    bench_reverb(c, "hall", &[], false);
    bench_reverb(c, "hall, no modulation", &[(MODULATION, 0.0)], false);
    bench_reverb(c, "hall, tail only", &[(BALANCE, 1.0)], false);
    bench_reverb(c, "hall, early only", &[(BALANCE, -1.0)], false);
    bench_reverb(c, "hall, frozen", &[(FREEZE, 1.0)], false);
    let all = [
        (LOW_CUT, 100.0),
        (HIGH_CUT, 8_000.0),
        (DUCKING, 0.5),
        (LOW_DECAY, 1.5),
        (MODULATION, 1.0),
    ];
    bench_reverb(c, "hall, all on", &all, false);
    bench_reverb(c, "hall, size moves", &[], true);
    bench_reverb(c, "ambience", &[(TYPE, Kind::Ambience.value())], false);
}

/// Measure the delay as the engine runs it. `moves` changes Time in each block.
fn bench_delay(c: &mut Criterion, name: &str, changes: &[(usize, f32)], moves: bool) {
    let (left, right) = noise();
    let input: Vec<(f32, f32)> = left.into_iter().zip(right).collect();
    let mut params = defaults(&echo::PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Echo::new(RATE, &params);
    let mut group = c.benchmark_group("delay");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let mut frames = input.clone();
        let mut up = false;
        b.iter(|| {
            if moves {
                up = !up;
                device.set_param(echo::RIGHT_TIME, if up { 1.4 } else { 1.5 });
            }
            frames.copy_from_slice(&input);
            device.process_frames(black_box(&mut frames));
        });
    });
    group.finish();
}

fn delays(c: &mut Criterion) {
    use echo::{
        CHARACTER, DIFFUSION, DRIVE, DUCKING, FREEZE, MODULATION, REVERSE, RIGHT_TIME, WIDTH,
    };
    flush_denormals();
    let two = [(RIGHT_TIME, 1.5), (WIDTH, 0.7)];
    let tape = [(DRIVE, 0.5), (MODULATION, 0.3)];
    bench_delay(c, "defaults", &[], false);
    bench_delay(c, "two times", &two, false);
    bench_delay(c, "tape", &tape, false);
    bench_delay(c, "diffusion", &[(DIFFUSION, 0.8)], false);
    bench_delay(c, "reverse", &[(REVERSE, 1.0)], false);
    bench_delay(c, "freeze", &[(FREEZE, 1.0)], false);
    let mut all = [&two[..], &tape].concat();
    all.extend([(DIFFUSION, 0.8), (DUCKING, 0.5)]);
    bench_delay(c, "all on", &all, false);
    let digital = [(CHARACTER, 1.0), (RIGHT_TIME, 1.5), (WIDTH, 0.7)];
    bench_delay(c, "time moves, digital", &digital, true);
}

fn devices(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    let mut compressor_params = defaults(&compressor::PARAMS);
    compressor_params[compressor::LOOKAHEAD] = 0.005;
    bench_device(c, "eq", Box::new(Eq::new(RATE, &defaults(&eq::PARAMS))));
    bench_device(
        c,
        "compressor",
        Box::new(Compressor::new(RATE, &compressor_params)),
    );
    bench_device(
        c,
        "delay",
        Box::new(Echo::new(RATE, &defaults(&echo::PARAMS))),
    );
    bench_device(
        c,
        "reverb",
        Box::new(Reverb::new(RATE, &defaults(&reverb::PARAMS))),
    );
    bench_device(
        c,
        "filter",
        Box::new(FilterEffect::new(RATE, &defaults(&filter::PARAMS))),
    );
    bench_device(
        c,
        "utility",
        Box::new(Utility::new(RATE, &defaults(&utility::PARAMS))),
    );

    // A time shaper with a playing transport.
    let shaper = |pattern: f32| -> Box<dyn Device> {
        let mut params = defaults(&time_shaper::PARAMS);
        params[time_shaper::PATTERN] = pattern;
        let mut device = TimeShaper::new(RATE, &params);
        device.set_transport(&TransportInfo {
            playing: true,
            beats_per_frame: 2.0 / f64::from(RATE),
            ..TransportInfo::default()
        });
        Box::new(device)
    };

    // The effects of phase 31, each with its default values. Beat repeat
    // runs with a playing transport, so it records and repeats.
    let new_effects: [(&str, Box<dyn Device>); 31] = [
        (
            "limiter",
            Box::new(LimiterEffect::new(RATE, &defaults(&limiter::PARAMS))),
        ),
        ("glue", Box::new(Glue::new(RATE, &defaults(&glue::PARAMS)))),
        (
            "multiband",
            Box::new(Multiband::new(RATE, &defaults(&multiband::PARAMS))),
        ),
        (
            "saturator",
            Box::new(Saturator::new(RATE, &defaults(&saturator::PARAMS))),
        ),
        ("saturator 50 % mix", {
            let mut params = defaults(&saturator::PARAMS);
            params[saturator::MIX] = 0.5;
            Box::new(Saturator::new(RATE, &params))
        }),
        ("saturator with all functions", {
            let mut params = defaults(&saturator::PARAMS);
            params[saturator::CURVE] = saturator::FREE;
            params[saturator::POINT] = -0.5;
            params[saturator::TONE_BEFORE] = 6.0;
            params[saturator::TONE_AFTER] = -6.0;
            params[saturator::DC_FILTER] = 1.0;
            Box::new(Saturator::new(RATE, &params))
        }),
        ("overdrive 50 % mix", {
            let mut params = defaults(&overdrive::PARAMS);
            params[overdrive::MIX] = 0.5;
            Box::new(Overdrive::new(RATE, &params))
        }),
        (
            "clipper 2x",
            Box::new(Clipper::new(RATE, &defaults(&clipper::PARAMS))),
        ),
        ("clipper 4x", {
            let mut params = defaults(&clipper::PARAMS);
            params[clipper::OVERSAMPLING] = 1.0;
            Box::new(Clipper::new(RATE, &params))
        }),
        ("time shaper stutter", shaper(7.0)),
        ("time shaper half-time", shaper(3.0)),
        (
            "overdrive",
            Box::new(Overdrive::new(RATE, &defaults(&overdrive::PARAMS))),
        ),
        (
            "redux",
            Box::new(Redux::new(RATE, &defaults(&redux::PARAMS))),
        ),
        ("redux with all functions", {
            let mut params = defaults(&redux::PARAMS);
            params[redux::CUT_BEFORE] = 5_000.0;
            params[redux::CUT_AFTER] = 5_000.0;
            params[redux::DITHER] = 1.0;
            Box::new(Redux::new(RATE, &params))
        }),
        (
            "auto filter",
            Box::new(AutoFilter::new(RATE, &defaults(&auto_filter::PARAMS))),
        ),
        ("auto filter with all functions", {
            let mut params = defaults(&auto_filter::PARAMS);
            params[auto_filter::SLOPE] = 1.0;
            params[auto_filter::DRIVE] = 12.0;
            params[auto_filter::ENV_AMOUNT] = 2.0;
            params[auto_filter::PHASE] = 90.0;
            Box::new(AutoFilter::new(RATE, &params))
        }),
        ("filter with vowels and drive", {
            let mut params = defaults(&filter::PARAMS);
            params[filter::TYPE] = 6.0;
            params[filter::DRIVE] = 12.0;
            Box::new(FilterEffect::new(RATE, &params))
        }),
        (
            "auto pan",
            Box::new(AutoPan::new(RATE, &defaults(&auto_pan::PARAMS))),
        ),
        ("chorus-ensemble", {
            let mut params = defaults(&ensemble::PARAMS);
            params[ensemble::MODE] = 1.0;
            Box::new(Ensemble::new(RATE, &params))
        }),
        (
            "phaser",
            Box::new(Phaser::new(RATE, &defaults(&phaser::PARAMS))),
        ),
        ("chorus with 8 voices", {
            let mut params = defaults(&ensemble::PARAMS);
            params[ensemble::MODE] = 1.0;
            params[ensemble::VOICES] = 8.0;
            Box::new(Ensemble::new(RATE, &params))
        }),
        ("auto pan with a drawn shape", {
            let mut params = defaults(&auto_pan::PARAMS);
            params[auto_pan::SHAPE] = auto_pan::DRAWN;
            params[auto_pan::LINE] = 1.0;
            params[auto_pan::SOFTEN] = 0.01;
            for (index, value) in
                auto_pan::DRAWING.point_changes(&[[0.1, 0.0], [0.4, 1.0], [0.7, 0.3]])
            {
                params[index] = value;
            }
            Box::new(AutoPan::new(RATE, &params))
        }),
        ("beat repeat", {
            let mut device = BeatRepeat::new(RATE, &defaults(&beat_repeat::PARAMS));
            device.set_transport(&TransportInfo {
                playing: true,
                beats_per_frame: 2.0 / f64::from(RATE),
                ..TransportInfo::default()
            });
            Box::new(device)
        }),
        ("beat repeat with a filter", {
            let mut params = defaults(&beat_repeat::PARAMS);
            for (index, value) in [
                (beat_repeat::GRID, 0.0),
                (beat_repeat::GATE, 16.0),
                (beat_repeat::DECAY, 0.1),
                (beat_repeat::PITCH_DECAY, 1.0),
                (beat_repeat::TRIPLET, 1.0),
                (beat_repeat::FILTER, 1.0),
            ] {
                params[index] = value;
            }
            let mut device = BeatRepeat::new(RATE, &params);
            device.set_transport(&TransportInfo {
                playing: true,
                beats_per_frame: 2.0 / f64::from(RATE),
                ..TransportInfo::default()
            });
            Box::new(device)
        }),
        ("time shaper smooth curve and volume", {
            let mut device = shaper(time_shaper::DRAWN as f32);
            let point = |time, value| time_shaper::CurvePoint::new(time, value, LineKind::Smooth);
            let points = [point(0.0, 0.0), point(0.5, 0.2), point(1.0, 0.1)];
            for curve in [time_shaper::TIME_CURVE, time_shaper::VOLUME_CURVE] {
                for (index, value) in time_shaper::point_params(&curve, &points) {
                    device.set_param(index, value);
                }
            }
            device.set_param(time_shaper::VOLUME_ON, 1.0);
            device
        }),
        (
            "grain delay",
            Box::new(GrainDelay::new(RATE, &defaults(&grain_delay::PARAMS))),
        ),
        ("grain delay 8 grains", {
            let mut params = defaults(&grain_delay::PARAMS);
            for (index, value) in [
                (grain_delay::GRAINS, 2.0),
                (grain_delay::RANDOM_PITCH, 12.0),
                (grain_delay::SPREAD, 1.0),
            ] {
                params[index] = value;
            }
            Box::new(GrainDelay::new(RATE, &params))
        }),
        (
            "filter delay",
            Box::new(FilterDelay::new(RATE, &defaults(&filter_delay::PARAMS))),
        ),
        ("vocoder 16 bands", {
            let mut params = defaults(&vocoder::PARAMS);
            params[vocoder::CARRIER] = 1.0;
            Box::new(Vocoder::new(RATE, &params))
        }),
        ("vocoder 32 bands", {
            let mut params = defaults(&vocoder::PARAMS);
            params[vocoder::CARRIER] = 1.0;
            params[vocoder::BANDS] = 3.0;
            Box::new(Vocoder::new(RATE, &params))
        }),
        ("vocoder 32 bands with all functions", {
            let mut params = defaults(&vocoder::PARAMS);
            for (index, value) in [
                (vocoder::CARRIER, 1.0),
                (vocoder::BANDS, 3.0),
                (vocoder::FORMANT, 5.0),
                (vocoder::SPREAD, 1.0),
                (vocoder::CONSONANTS, 1.0),
                (vocoder::GATE, -40.0),
            ] {
                params[index] = value;
            }
            Box::new(Vocoder::new(RATE, &params))
        }),
    ];
    for (name, device) in new_effects {
        bench_device(c, name, device);
    }

    // The synth with an eight-note chord.
    let mut synth = Synth::new(RATE, &defaults(&synth::PARAMS));
    for pitch in [48, 52, 55, 59, 60, 64, 67, 71] {
        synth.note_on(pitch, 100);
    }
    bench_device(c, "synth 8 voices", Box::new(synth));
    synth2_voices(c);

    drum_machine(c);
}

/// The synth version 2 with 32 voices and 4 unison copies: the default sound
/// (two oscillators, one filter), and a full sound (three oscillators, two
/// filters, an LFO on the cutoff, oversampling).
fn synth2_voices(c: &mut Criterion) {
    use synth2::{
        AMOUNT, CUTOFF, FILTER_TYPE, FILTER2, LEVEL, OVERSAMPLE, POLYPHONY, SOURCE, SRC_LFO1,
        TARGET, UNISON_VOICES, osc_param, slot_param,
    };
    let mut values = defaults(&synth2::PARAMS);
    values[POLYPHONY] = 8.0;
    values[UNISON_VOICES] = 3.0;
    let start = |values: &[f32]| {
        let mut synth = Synth2::new(RATE, values);
        for pitch in 40..72 {
            synth.note_on(pitch, 100);
        }
        Box::new(synth)
    };
    bench_device(c, "synth2 32 voices unison 4", start(&values));
    values[osc_param(2, LEVEL)] = 0.5;
    values[FILTER2 + FILTER_TYPE] = 3.0;
    values[FILTER2 + CUTOFF] = 200.0;
    values[slot_param(3, SOURCE)] = SRC_LFO1 as f32;
    values[slot_param(3, TARGET)] = 23.0;
    values[slot_param(3, AMOUNT)] = 0.2;
    values[OVERSAMPLE] = 1.0;
    bench_device(c, "synth2 32 voices unison 4 full", start(&values));

    // The full sound with the Mod kit: two drawn LFOs, a DAHDSR envelope, a
    // lane, a route on an audio-rate target and a route on a route amount.
    let mods = synth2_mods();
    let mut synth = Synth2::with_mods(RATE, &values, &mods);
    for pitch in 40..72 {
        synth.note_on(pitch, 100);
    }
    bench_device(c, "synth2 32 voices unison 4 full kit", Box::new(synth));
    synth2_heavy_route(c, &values);
    synth2_parts(c);
    synth2_unison_16(c);
}

/// The parts of the synth version 2 that the other benchmarks do not reach,
/// with 32 voices: sine oscillators, the formant and the vowel filter, a
/// parameter ramp that never ends, and the crush of the distortion.
fn synth2_parts(c: &mut Criterion) {
    use synth2::{
        CUTOFF, DIST_MODE, DRIVE_AMOUNT, DRIVE_ON, FILTER_TYPE, FILTER1, POLYPHONY, UNISON_VOICES,
        WAVE, osc_param,
    };
    let mut base = defaults(&synth2::PARAMS);
    base[POLYPHONY] = 8.0;
    let start = |changes: &[(usize, f32)]| {
        let mut values = base.clone();
        for (index, value) in changes {
            values[*index] = *value;
        }
        let mut synth = Synth2::new(RATE, &values);
        for pitch in 40..72 {
            synth.note_on(pitch, 100);
        }
        synth
    };
    let sine = [
        (UNISON_VOICES, 3.0),
        (osc_param(0, WAVE), 3.0),
        (osc_param(1, WAVE), 3.0),
    ];
    bench_device(c, "synth2 32 voices unison 4 sine", Box::new(start(&sine)));
    let formant = start(&[(FILTER1 + FILTER_TYPE, 8.0)]);
    bench_device(c, "synth2 32 voices formant", Box::new(formant));
    let vowel = start(&[(FILTER1 + FILTER_TYPE, 15.0)]);
    bench_device(c, "synth2 32 voices vowel", Box::new(vowel));
    let ramp = Ramping {
        synth: start(&[(UNISON_VOICES, 3.0)]),
        index: FILTER1 + CUTOFF,
        values: [900.0, 1_100.0],
    };
    bench_device(c, "synth2 32 voices unison 4 ramp", Box::new(ramp));
    let crush = [(DRIVE_ON, 1.0), (DRIVE_AMOUNT, 0.5), (DIST_MODE, 4.0)];
    let mut one = Synth2::new(RATE, &{
        let mut values = base.clone();
        for (index, value) in crush {
            values[index] = value;
        }
        values
    });
    one.note_on(60, 100);
    bench_device(c, "synth2 1 voice crush", Box::new(one));
}

/// A synth version 2 with a knob that moves in each block: a ramp runs all the time.
struct Ramping {
    synth: Synth2,
    index: usize,
    values: [f32; 2],
}

impl Device for Ramping {
    fn set_param(&mut self, index: usize, value: f32) {
        self.synth.set_param(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.synth.process(left, right)
    }

    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.values.swap(0, 1);
        self.synth.set_param(self.index, self.values[0]);
        self.synth.process_block(left, right);
    }
}

/// The full sound of [`synth2_voices`] with a heavy voice route: a diode
/// ladder, oscillator 1 through filter 1, a fold and filter 2, oscillator 2
/// through a comb, the noise through a shifter and a delay, a loop from
/// filter 2 back into filter 1 and filter 1 into the phase of oscillator 3.
fn synth2_heavy_route(c: &mut Criterion, values: &[f32]) {
    use sounder_core::route::{Link, Node, RoutePatch};
    use synth2::{FILTER_TYPE, FILTER1, INSERT_TYPE, NOISE_LEVEL, insert_param};
    let mut values = values.to_vec();
    values[FILTER1 + FILTER_TYPE] = 10.0;
    values[NOISE_LEVEL] = 0.2;
    for (n, kind) in [4.0, 6.0, 7.0, 9.0].into_iter().enumerate() {
        values[insert_param(n, INSERT_TYPE)] = kind;
    }
    let link = |from, to, level| Link {
        level,
        ..Link::new(from, to)
    };
    let route = RoutePatch {
        links: vec![
            link(Node::Osc(0), Node::Filter(0), 1.0),
            link(Node::Filter(0), Node::Insert(0), 1.0),
            link(Node::Insert(0), Node::Filter(1), 1.0),
            link(Node::Filter(1), Node::Out, 1.0),
            link(Node::Osc(1), Node::Insert(1), 1.0),
            link(Node::Insert(1), Node::Out, 1.0),
            link(Node::Noise, Node::Insert(2), 1.0),
            link(Node::Insert(2), Node::Insert(3), 1.0),
            link(Node::Insert(3), Node::Out, 0.5),
            link(Node::Filter(1), Node::Filter(0), 0.3),
            link(Node::Filter(0), Node::Osc(2), 0.4),
            link(Node::Osc(2), Node::Out, 1.0),
        ],
        ..RoutePatch::default()
    };
    let mut synth = Synth2::with_route(
        RATE,
        &values,
        &sounder_modkit::ModPatch::default(),
        &sounder_core::wave::WavePatch::default(),
        &route,
    );
    for pitch in 40..72 {
        synth.note_on(pitch, 100);
    }
    bench_device(c, "synth2 32 voices unison 4 heavy route", Box::new(synth));
}

/// The synth version 2 with 32 voices and 16 unison copies: the default
/// sound, a user table on oscillators 1 and 2, then two warps on
/// oscillator 1 (Bend + and Spectral LP) and a warp spread.
fn synth2_unison_16(c: &mut Criterion) {
    use synth2::{
        POLYPHONY, SHAPE, TABLE, UNISON_VOICES, UNISON_WARP_SPREAD, USER_TABLE, WARP1_AMOUNT,
        WARP1_MODE, WARP2_AMOUNT, WARP2_MODE, WAVE, osc_param, warp_param,
    };
    let mut values = defaults(&synth2::PARAMS);
    values[POLYPHONY] = 8.0;
    values[UNISON_VOICES] = 15.0;
    let start = |values: &[f32], waves: &sounder_core::wave::WavePatch| {
        let mods = sounder_modkit::ModPatch::default();
        let mut synth = Synth2::with_patch(RATE, values, &mods, waves);
        for pitch in 40..72 {
            synth.note_on(pitch, 100);
        }
        Box::new(synth)
    };
    let none = sounder_core::wave::WavePatch::default();
    bench_device(c, "synth2 32 voices unison 16", start(&values, &none));
    for osc in 0..2 {
        values[osc_param(osc, WAVE)] = 4.0;
        values[osc_param(osc, TABLE)] = USER_TABLE as f32;
        values[osc_param(osc, SHAPE)] = 0.4;
    }
    bench_device(
        c,
        "synth2 32 voices unison 16 table",
        start(&values, &bench_table()),
    );
    values[warp_param(0, WARP1_MODE)] = 2.0;
    values[warp_param(0, WARP1_AMOUNT)] = 0.5;
    values[warp_param(0, WARP2_MODE)] = 15.0;
    values[warp_param(0, WARP2_AMOUNT)] = 0.3;
    values[UNISON_WARP_SPREAD] = 0.5;
    bench_device(
        c,
        "synth2 32 voices unison 16 table warps",
        start(&values, &bench_table()),
    );
}

/// A user table of 64 frames from a sine to a bright wave, on oscillators 1 and 2.
fn bench_table() -> sounder_core::wave::WavePatch {
    use sounder_core::wave::{FRAME_SIZE, TableData, WavePatch};
    let samples = (0..64 * FRAME_SIZE)
        .map(|n| {
            let (frame, x) = (n / FRAME_SIZE, (n % FRAME_SIZE) as f32 / FRAME_SIZE as f32);
            (1..=1 + frame * 4)
                .map(|h| (std::f32::consts::TAU * h as f32 * x).sin() / h as f32)
                .sum::<f32>()
        })
        .collect();
    let table = TableData::new("Bench", samples).map(std::sync::Arc::new);
    WavePatch {
        tables: [table.clone(), table, None],
        ..WavePatch::default()
    }
}

/// The Mod kit patch of the synth benchmark.
fn synth2_mods() -> sounder_modkit::ModPatch {
    use sounder_modkit::{EnvDef, LaneDef, LfoDef, ModPatch, Route, Source, Target};
    use synth2::{AMP_LEVEL, CUTOFF, FILTER1, FINE, SHAPE, osc_param};
    let param = |index: usize| index as u16;
    ModPatch {
        routes: vec![
            Route::new(Source::Lfo(2), param(FILTER1 + CUTOFF), 0.3),
            Route {
                target: Target::Route(0),
                ..Route::new(Source::Env(3), 0, 0.2)
            },
            Route {
                bipolar: true,
                curve: 0.4,
                aux: Source::ModWheel,
                ..Route::new(Source::Lane(0), param(osc_param(0, SHAPE)), 0.5)
            },
            Route::new(Source::Lfo(3), param(AMP_LEVEL), -0.3),
            Route::new(Source::Lfo(3), param(osc_param(1, FINE)), 0.1),
            Route::new(Source::Velocity, param(osc_param(2, FINE)), 0.1),
            Route::new(Source::Key, param(FILTER1 + CUTOFF), 0.1),
            Route::new(Source::Random, param(osc_param(0, FINE)), 0.05),
        ],
        lfos: vec![LfoDef::default(), LfoDef::default()],
        envelopes: vec![EnvDef::default()],
        lanes: vec![LaneDef::default()],
        ..ModPatch::default()
    }
}

/// The drum machine with all 16 pads: each block starts all pads again, so
/// all voices play in each measured block.
fn drum_machine(c: &mut Criterion) {
    let mut params = defaults(drums::params());
    for pad in 0..drums::PADS {
        // A low-pass filter on each pad: the most expensive path.
        params[drums::pad_param(pad, drums::FILTER)] = 1.0;
        params[drums::pad_param(pad, drums::CHOKE)] = 0.0;
    }
    let mut machine = DrumMachine::new(RATE, &params, Default::default());
    let (left, right) = noise();
    let mut group = c.benchmark_group("devices");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function("drum machine 16 pads", |b| {
        let (mut l, mut r) = (left.clone(), right.clone());
        b.iter(|| {
            for pad in 0..drums::PADS {
                machine.note_on(drums::FIRST_NOTE + pad as u8, 100);
            }
            machine.process_block(black_box(&mut l), black_box(&mut r));
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = equalizer, distortions, reverbs, delays, devices
}
criterion_main!(benches);

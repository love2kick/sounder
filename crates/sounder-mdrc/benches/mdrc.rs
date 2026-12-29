//! Benchmarks of MDRC: one block of 512 stereo frames at 48 kHz (10.67 ms).

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_mdrc::{
    ChipBank, Clock, OutputRegisters, RateConverter, Version, VoiceRegisters, Waves,
};

const RATE: f64 = 48_000.0;
const FRAMES: usize = 512;

/// Three held voices with the same waves and three pitches.
fn voices(waves: Waves) -> [VoiceRegisters; 3] {
    [110.0, 277.2, 659.3].map(|hz| VoiceRegisters {
        frequency: Clock::Pal.register(hz),
        pulse_width: 1_024,
        waves,
        gate: true,
        attack: 2,
        decay: 9,
        sustain: 10,
        release: 8,
        ..VoiceRegisters::default()
    })
}

/// All voices through the filter with the output of the computer.
const FILTERED: OutputRegisters = OutputRegisters {
    cutoff: 1_200,
    resonance: 10,
    routes: [true; 3],
    low: true,
    band: false,
    high: false,
    volume: 15,
    volume_clicks: true,
    computer_output: true,
    character: 0.0,
    noise_floor: 0.0,
};

fn bench_bank(
    c: &mut Criterion,
    name: &str,
    chips: usize,
    version: Version,
    voices: [VoiceRegisters; 3],
    output: OutputRegisters,
) {
    let mut bank = ChipBank::new(chips, version, RATE);
    for chip in 0..chips {
        let chip = bank.chip_mut(chip).expect("the chip exists");
        chip.set_output(output);
        for (index, voice) in voices.into_iter().enumerate() {
            chip.set_voice(index, voice);
        }
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    c.bench_function(name, |b| b.iter(|| bank.render(&mut left, &mut right)));
}

fn bank(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    let (old, new) = (Version::Mos6581, Version::Mos8580);
    let plain = OutputRegisters::default();
    bench_bank(c, "mdrc idle, 8 chips", 8, old, Default::default(), plain);
    for (name, waves) in [
        ("triangle", Waves::TRIANGLE),
        ("saw", Waves::SAW),
        ("pulse", Waves::PULSE),
        ("noise", Waves::NOISE),
        ("saw+pulse", Waves::SAW | Waves::PULSE),
        ("noise+pulse", Waves::NOISE | Waves::PULSE),
    ] {
        let name = format!("mdrc 1 chip, {name}");
        bench_bank(c, &name, 1, old, voices(waves), plain);
    }
    let synced = voices(Waves::TRIANGLE).map(|voice| VoiceRegisters {
        ring: true,
        sync: true,
        ..voice
    });
    bench_bank(
        c,
        "mdrc 1 chip, triangle, ring and sync",
        1,
        old,
        synced,
        plain,
    );
    bench_bank(
        c,
        "mdrc 1 chip, 8580, saw",
        1,
        new,
        voices(Waves::SAW),
        plain,
    );
    let mut mixed = voices(Waves::PULSE);
    mixed[1].waves = Waves::SAW | Waves::PULSE;
    mixed[2].waves = Waves::NOISE;
    bench_bank(c, "mdrc 1 chip, mixed", 1, old, mixed, plain);
    bench_bank(c, "mdrc 8 chips, mixed", 8, old, mixed, plain);
    let hiss = OutputRegisters {
        noise_floor: 1.0,
        ..FILTERED
    };
    let slowest = voices(Waves::NOISE | Waves::PULSE);
    for (name, version, voices, output) in [
        ("6581 filter", old, mixed, FILTERED),
        ("8580 filter", new, mixed, FILTERED),
        ("6581 filter, noise floor", old, mixed, hiss),
        ("6581 filter, noise+pulse", old, slowest, FILTERED),
    ] {
        for chips in [1, 8] {
            let name = format!("mdrc {chips} chips, {name}");
            bench_bank(c, &name, chips, version, voices, output);
        }
    }
    bench_bank(c, "mdrc 8 chips, saw", 8, old, voices(Waves::SAW), plain);
}

fn converter(c: &mut Criterion) {
    flush_denormals();
    let mut converter = RateConverter::new(Clock::Pal.sample_rate(), RATE);
    let input = vec![0.5; 1_024];
    let mut left = [0.0; 64];
    let mut right = [0.0; 64];
    c.bench_function("mdrc rate converter, 512 frames", |b| {
        b.iter(|| {
            for _ in 0..FRAMES / 64 {
                let input = &black_box(&input)[..converter.input_len(64)];
                converter.convert([input, input], [&mut left, &mut right]);
            }
        });
    });
}

criterion_group!(benches, converter, bank);
criterion_main!(benches);

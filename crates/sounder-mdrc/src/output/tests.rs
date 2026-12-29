use super::*;

/// Give the output for a constant level of each voice.
fn render(output: &mut Output, levels: [f32; VOICES], count: usize) -> Vec<f32> {
    let voices = levels.map(|level| [level; CHUNK]);
    let sounding = levels != [0.0; VOICES];
    let mut out = vec![0.0; count];
    let mut left = &mut out[..];
    output.start();
    while !left.is_empty() {
        output.wake();
        let count = left.len().min(output.room());
        let (part, later) = left.split_at_mut(count);
        output.render(&voices, part, sounding, !sounding);
        left = later;
    }
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// Change the volume of a silent chip and give the peak of the output.
fn click(version: Version, volumes: [u8; 2], clicks: bool) -> f32 {
    let mut output = Output::new(version, 0);
    let mut registers = OutputRegisters {
        volume: volumes[0],
        volume_clicks: clicks,
        ..OutputRegisters::default()
    };
    output.set_registers(registers);
    assert_eq!(peak(&render(&mut output, [0.0; 3], 1_000)), 0.0);
    registers.volume = volumes[1];
    output.set_registers(registers);
    peak(&render(&mut output, [0.0; 3], 1_000))
}

#[test]
fn a_volume_step_of_a_silent_chip_clicks() {
    // 0.72 V for a voice swing of 1.05 V.
    let full = click(Version::Mos6581, [0, 15], true);
    assert!((full - 0.72 / 0.525 / 3.0).abs() < 0.001, "{full}");
    for volume in 0..15 {
        let one = click(Version::Mos6581, [volume, volume + 1], true);
        assert!((one - full / 15.0).abs() < 0.001, "{one}");
    }
    assert!(click(Version::Mos8580, [0, 15], true) < full / 40.0);
    for version in Version::ALL {
        assert_eq!(click(version, [15, 0], false), 0.0);
    }
}

#[test]
fn a_volume_change_during_a_sound_jumps_or_glides() {
    for (clicks, step) in [(true, 0.3), (false, 0.001)] {
        let mut output = Output::new(Version::Mos8580, 0);
        let mut registers = OutputRegisters {
            volume_clicks: clicks,
            ..OutputRegisters::default()
        };
        output.set_registers(registers);
        let mut out = render(&mut output, [1.0; 3], 100);
        registers.volume = 7;
        output.set_registers(registers);
        out.extend(render(&mut output, [1.0; 3], 3_000));
        let steps = out.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        let highest = steps.fold(0.0, f32::max);
        assert_eq!(highest > step, clicks, "{highest}");
    }
}

#[test]
fn settings_of_a_silent_chip_make_no_sound() {
    let mut output = Output::new(Version::Mos6581, 0);
    render(&mut output, [0.0; 3], 10);
    let mut registers = OutputRegisters::default();
    for step in 0..40_u16 {
        registers.cutoff = step * 50;
        registers.resonance = step as u8 % 16;
        registers.routes = [step % 2 == 0, step % 3 == 0, step % 5 == 0];
        registers.low = step % 3 == 1;
        registers.high = step % 4 == 1;
        registers.computer_output = step % 7 < 3;
        registers.character = f32::from(step % 3) - 1.0;
        output.set_registers(registers);
        output.set_version(Version::ALL[usize::from(step / 2 % 2)]);
        output.set_clock([Clock::Pal, Clock::Ntsc][usize::from(step / 3 % 2)]);
        assert_eq!(peak(&render(&mut output, [0.0; 3], 300)), 0.0);
    }
}

#[test]
fn the_routes_select_the_voices_for_the_filter() {
    // The low output follows a constant input with the other sign.
    let levels = [0.9, 0.5, 0.2];
    for bits in 0..8_u8 {
        let routes = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0];
        for low in [false, true] {
            let mut output = Output::new(Version::Mos8580, 0);
            output.set_registers(OutputRegisters {
                cutoff: 2_047,
                routes,
                low,
                ..OutputRegisters::default()
            });
            let out = render(&mut output, levels, 150);
            let expected: f32 = levels
                .iter()
                .zip(routes)
                .map(|(level, routed)| match (routed, low) {
                    (false, _) => *level,
                    (true, true) => -level,
                    (true, false) => 0.0,
                })
                .sum();
            // The high-pass at 5 Hz takes up to 2 % in this time.
            assert!((out[149] * 3.0 - expected).abs() < 0.04, "{bits} {low}");
        }
    }
}

#[test]
fn the_output_rests_after_the_sound_and_wakes_without_a_jump() {
    let mut output = Output::new(Version::Mos6581, 0);
    let registers = OutputRegisters {
        cutoff: 600,
        resonance: 15,
        routes: [true; 3],
        low: true,
        computer_output: true,
        ..OutputRegisters::default()
    };
    output.set_registers(registers);
    assert!(output.is_resting());
    let first = render(&mut output, [0.6; 3], 2_000);
    assert!(peak(&first) > 0.3 && !output.is_resting());
    // One second is enough for the slowest filter, 5 Hz.
    let end = render(
        &mut output,
        [0.0; 3],
        250_000 / CHECK * CHECK + CHECK - 2_000 % CHECK,
    );
    assert!(output.is_resting());
    assert!(peak(&end[end.len() - CHECK..]) < 1e-6);
    // The second sound is equal to the first one: nothing is left in the states.
    assert_eq!(render(&mut output, [0.6; 3], 2_000), first);
}

#[test]
fn a_chip_with_a_noise_floor_does_not_rest() {
    let mut output = Output::new(Version::Mos6581, 0);
    let mut registers = OutputRegisters {
        noise_floor: 1.0,
        computer_output: true,
        ..OutputRegisters::default()
    };
    output.set_registers(registers);
    let out = render(&mut output, [0.0; 3], 100 * CHECK);
    assert!(!output.is_resting());
    let power = out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32;
    // Relative to a full pulse voice, up to half the rate of the chip.
    let level = 10.0 * (power * 9.0).log10();
    assert!((-60.0..-40.0).contains(&level), "{level} dB");
    registers.noise_floor = f32::NAN;
    output.set_registers(registers);
    render(&mut output, [0.0; 3], 1_000 * CHECK);
    assert!(output.is_resting());
}

#[test]
fn registers_with_too_many_bits_use_their_low_bits() {
    let render = |high_bits: bool| {
        let mut output = Output::new(Version::Mos6581, 0);
        output.set_registers(OutputRegisters {
            cutoff: if high_bits { 0xF800 } else { 0 } | 900,
            resonance: if high_bits { 0xF0 } else { 0 } | 9,
            volume: if high_bits { 0xF0 } else { 0 } | 11,
            routes: [true; 3],
            band: true,
            ..OutputRegisters::default()
        });
        render(&mut output, [0.7; 3], 500)
    };
    assert_eq!(render(true), render(false));
}

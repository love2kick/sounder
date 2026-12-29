use super::*;
use crate::waves;

/// A voice with an open gate, the fastest attack and full sustain.
fn held(waves: Waves, frequency: u16) -> VoiceRegisters {
    VoiceRegisters {
        frequency,
        pulse_width: 1_024,
        waves,
        gate: true,
        sustain: 15,
        ..VoiceRegisters::default()
    }
}

/// Give `count` samples of the voices after the attack, without the filters of the output.
fn samples(chip: &mut Chip, count: usize) -> Vec<f32> {
    // The attack takes 255 × 9 cycles.
    let start = 600;
    let mut out = vec![0.0; start + count];
    for out in out.chunks_mut(CHUNK) {
        let mut voices = [[0.0; CHUNK]; VOICES];
        if chip.is_silent() {
            chip.rest_envelopes(out.len());
        } else {
            chip.render_voices(&mut voices, out.len());
        }
        for (at, out) in out.iter_mut().enumerate() {
            *out = (voices[0][at] + voices[1][at] + voices[2][at]) / 3.0;
        }
    }
    out.split_off(start)
}

#[test]
fn a_sample_is_the_average_of_four_cycles() {
    let mut chip = Chip::new(Version::Mos8580);
    let step = 30_011_u32;
    chip.set_voice(1, held(Waves::SAW, step as u16));
    let out = samples(&mut chip, 500);
    for (sample, first) in out.iter().zip((2_401_u32..).step_by(4)) {
        let cycles = (first..first + 4).map(|cycle| {
            let phase = step.wrapping_mul(cycle) & 0xFF_FFFF;
            f64::from(waves::saw(phase)) / 4095.0 * 2.0 - 1.0
        });
        let expected = cycles.sum::<f64>() / 4.0 / 3.0;
        assert!((f64::from(*sample) - expected).abs() < 1e-6);
    }
}

#[test]
fn each_voice_takes_ring_and_sync_from_the_voice_before() {
    for voice in 0..VOICES {
        for other in 0..VOICES {
            if other == voice {
                continue;
            }
            let render = |ring, sync| {
                let mut chip = Chip::new(Version::Mos8580);
                let own = VoiceRegisters {
                    ring,
                    sync,
                    ..held(Waves::TRIANGLE, 7_001)
                };
                chip.set_voice(voice, own);
                // Only the phase of the other voice acts: it has no wave.
                chip.set_voice(other, held(Waves::OFF, 5_003));
                samples(&mut chip, 2_000)
            };
            let plain = render(false, false);
            let source = other == (voice + 2) % 3;
            assert_eq!(render(true, false) != plain, source, "ring {voice} {other}");
            assert_eq!(render(false, true) != plain, source, "sync {voice} {other}");
        }
    }
}

#[test]
fn the_test_bit_holds_the_phase_and_starts_the_noise_again() {
    let mut chip = Chip::new(Version::Mos6581);
    let noise = held(Waves::NOISE, 40_000);
    chip.set_voice(0, noise);
    let first = samples(&mut chip, 3_000);
    assert_ne!(samples(&mut chip, 3_000), first);
    let test = VoiceRegisters {
        test: true,
        ..noise
    };
    chip.set_voice(0, test);
    let held = samples(&mut chip, 100);
    assert!(held.iter().all(|x| *x == held[0]));
    assert_eq!(chip.phases[0], 0);
    chip.set_voice(0, noise);
    assert_eq!(samples(&mut chip, 3_000), first);
}

#[test]
fn a_voice_without_a_wave_is_silent() {
    let mut chip = Chip::new(Version::Mos6581);
    chip.set_voice(0, held(Waves::OFF, 9_000));
    assert!(samples(&mut chip, 500).iter().all(|x| *x == 0.0));
    assert!(!chip.is_silent());
}

#[test]
fn a_chip_with_closed_envelopes_stops() {
    let mut chip = Chip::new(Version::Mos6581);
    assert!(chip.is_silent() && chip.is_resting());
    let mut voice = held(Waves::SAW, 9_000);
    chip.set_voice(2, voice);
    assert!(!chip.is_silent() && !chip.is_resting());
    chip.render(&mut [0.0; 700]);
    voice.gate = false;
    chip.set_voice(2, voice);
    chip.render(&mut [0.0; 2_600]);
    // The voices are at their end, the high-pass of the output is not.
    assert!(chip.is_silent() && !chip.is_resting());
    let phases = chip.phases;
    chip.render(&mut vec![0.0; 200_000]);
    assert!(chip.is_resting());
    let mut out = [1.0; 100];
    chip.render(&mut out);
    assert!(out.iter().all(|x| x.to_bits() == 0));
    assert_eq!(chip.phases, phases);
}

#[test]
fn all_waves_of_both_versions_stay_in_range() {
    for version in Version::ALL {
        for bits in 0..16 {
            let mut chip = Chip::new(version);
            for (voice, frequency) in [2_000, 9_001, 65_535].into_iter().enumerate() {
                let registers = VoiceRegisters {
                    ring: true,
                    sync: voice == 1,
                    ..held(Waves::from_bits(bits), frequency)
                };
                chip.set_voice(voice, registers);
            }
            let out = samples(&mut chip, 5_000);
            assert!(
                out.iter().all(|x| x.abs() <= 1.0 + 1e-6),
                "{version:?} {bits}"
            );
            let moves = out.iter().any(|x| *x != out[0]);
            // Noise with another wave can stop.
            assert_eq!(moves || bits > 8, bits != 0, "{version:?} {bits}");
        }
    }
}

#[test]
fn registers_with_too_many_bits_use_their_low_bits() {
    let mut wide = Chip::new(Version::Mos6581);
    let mut narrow = Chip::new(Version::Mos6581);
    let voice = held(Waves::PULSE, 5_000);
    narrow.set_voice(0, voice);
    let voice = VoiceRegisters {
        pulse_width: voice.pulse_width | 0xF000,
        sustain: 0xFF,
        attack: 0xF0,
        ..voice
    };
    wide.set_voice(0, voice);
    assert_eq!(samples(&mut wide, 1_000), samples(&mut narrow, 1_000));
}

#[test]
fn a_resting_chip_clicks_when_its_volume_changes() {
    let mut chip = Chip::new(Version::Mos6581);
    let mut peak = |volume| {
        chip.set_output(OutputRegisters {
            volume,
            ..OutputRegisters::default()
        });
        let mut out = [0.0_f32; 500];
        chip.render(&mut out);
        out.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()))
    };
    // The first settings of a new chip are no change.
    assert_eq!(peak(10), 0.0);
    assert!(peak(0) > 0.25);
}

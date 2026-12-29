//! Tests of the probe on a chip that plays.

use super::*;
use crate::picture::WavePicture;
use crate::{Chip, OutputRegisters, Version};

/// Play the voices (frequency register, waves) for `samples` samples in chunks of `block`.
fn play(voices: [(u16, Waves); VOICES], samples: usize, block: usize) -> (Probe, Vec<f32>) {
    let mut chip = Chip::new(Version::Mos8580);
    chip.set_output(OutputRegisters::default());
    for (voice, (frequency, waves)) in voices.into_iter().enumerate() {
        let registers = VoiceRegisters {
            frequency,
            pulse_width: 1_024,
            waves,
            gate: waves != Waves::OFF,
            sustain: 15,
            ..VoiceRegisters::default()
        };
        chip.set_voice(voice, registers);
    }
    let mut probe = Probe::new();
    let mut out = vec![0.0; samples];
    for part in out.chunks_mut(block) {
        chip.render_with(part, Some(&mut probe));
    }
    (probe, out)
}

/// Give the pictures.
fn pictures(probe: &mut Probe) -> Vec<Option<[f32; SCOPE_POINTS]>> {
    let mut all = Vec::new();
    probe.take(|_, points| all.push(points.copied()));
    all
}

#[test]
fn a_picture_starts_with_a_period_and_shows_two() {
    // About 440 Hz and 110 Hz at the clock of PAL.
    let voices = [(7_493, Waves::SAW), (1_873, Waves::PULSE), (0, Waves::OFF)];
    let (mut probe, _) = play(voices, 40_000, 700);
    // The attack is over: the next pictures have the full level.
    let shown = pictures(&mut probe);
    assert!(shown[0].is_some() && shown[1].is_some() && shown[3].is_some());
    for (voice, waves) in [(0, Waves::SAW), (1, Waves::PULSE)] {
        let (mut chip, mut probe) = (Chip::new(Version::Mos8580), Probe::new());
        let registers = VoiceRegisters {
            frequency: voices[voice].0,
            pulse_width: 1_024,
            waves,
            gate: true,
            sustain: 15,
            ..VoiceRegisters::default()
        };
        chip.set_voice(0, registers);
        chip.render(&mut vec![0.0; 10_000]);
        chip.render_with(&mut vec![0.0; 20_000], Some(&mut probe));
        let live = pictures(&mut probe)[0].unwrap();
        let picture = WavePicture {
            version: Version::Mos8580,
            waves,
            width: 0.25,
            ring: false,
            sync: false,
            source: 1.0,
        };
        // The edges can be one point apart.
        let far = live.iter().zip(picture.points());
        let far = far
            .filter(|(live, wave)| (*live - wave).abs() > 0.1)
            .count();
        assert!(far <= 6, "{waves:?}: {far}");
    }
}

#[test]
fn the_size_of_the_blocks_does_not_change_a_picture() {
    let voices = [
        (7_493, Waves::TRIANGLE),
        (3_100, Waves::NOISE),
        (900, Waves::SAW),
    ];
    let (mut large, sound) = play(voices, 30_000, 30_000);
    let (mut small, same) = play(voices, 30_000, 7);
    assert_eq!(sound, same);
    let pairs = pictures(&mut large).into_iter().zip(pictures(&mut small));
    for (large, small) in pairs {
        let (large, small) = (large.unwrap(), small.unwrap());
        // The start can be one sample apart.
        let far = large
            .iter()
            .zip(&small)
            .filter(|(a, b)| (*a - *b).abs() > 0.1);
        assert!(far.count() <= 6);
    }
}

#[test]
fn a_voice_without_a_pitch_gives_a_picture_too() {
    let voices = [(0, Waves::PULSE), (0, Waves::OFF), (0, Waves::OFF)];
    let (mut probe, _) = play(voices, 60_000, 512);
    assert!(pictures(&mut probe)[0].is_some());
    probe.clear();
    assert!(pictures(&mut probe).iter().all(Option::is_none));
}

#[test]
fn the_source_gives_the_period_of_a_synced_voice() {
    let mut registers = [VoiceRegisters {
        frequency: 1_000,
        waves: Waves::SAW,
        ..VoiceRegisters::default()
    }; VOICES];
    assert_eq!(clock_voice(1, &registers), 1);
    registers[1].ring = true;
    assert_eq!(clock_voice(1, &registers), 1, "no triangle");
    registers[1].sync = true;
    assert_eq!(clock_voice(1, &registers), 0);
    registers[0].sync = true;
    assert_eq!(clock_voice(1, &registers), 2);
    registers[2].frequency = 0;
    assert_eq!(clock_voice(1, &registers), 0);
}

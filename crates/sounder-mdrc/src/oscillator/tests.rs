use super::*;
use crate::tables::Version;

const CYCLES: usize = CHUNK_CYCLES;

fn motions(steps: [u32; VOICES], sync: [bool; VOICES]) -> [Motion; VOICES] {
    std::array::from_fn(|voice| Motion {
        step: steps[voice],
        sync: sync[voice],
    })
}

/// Run the phases from `phases` for `chunks` chunks and give the phases of each voice.
fn run(mut phases: [u32; VOICES], motions: &[Motion; VOICES], chunks: usize) -> [Vec<u32>; VOICES] {
    let mut all = [const { Vec::new() }; VOICES];
    let mut out = [[0; CYCLES]; VOICES];
    for _ in 0..chunks {
        run_phases(&mut phases, motions, &mut out, CYCLES);
        for (all, out) in all.iter_mut().zip(&out) {
            all.extend_from_slice(out);
        }
    }
    all
}

#[test]
fn the_phase_adds_its_step_at_each_cycle_with_and_without_the_sync_path() {
    let steps = [1, 7_493, 65_535];
    let plain = run([5, 0, 0xFF_FFFF], &motions(steps, [false; 3]), 40);
    // Voice 1 has sync, but its source (voice 3) rests.
    let other = run(
        [5, 0, 0xFF_FFFF],
        &motions([1, 7_493, 0], [true, false, false]),
        40,
    );
    for (voice, start) in [5_u64, 0, 0xFF_FFFF].into_iter().enumerate() {
        for (phase, count) in plain[voice].iter().zip(1_u64..) {
            let expected = (start + u64::from(steps[voice]) * count) % (1 << 24);
            assert_eq!(u64::from(*phase), expected);
        }
    }
    assert_eq!(plain[..2], other[..2]);
}

#[test]
fn sync_starts_the_wave_at_the_exact_cycle() {
    // Voice 2 follows voice 1 with the ratio 3:2.
    let (source, synced) = (40_000_u32, 60_000_u32);
    let sync = [false, true, false];
    let phases = run([0; 3], &motions([source, synced, 0], sync), 30);
    let rises: Vec<usize> = (0..9_u32)
        .map(|period| ((period * 2 + 1) << 23).div_ceil(source) as usize - 1)
        .filter(|cycle| *cycle < phases[1].len())
        .collect();
    assert!(rises.len() > 8);
    let resets: Vec<usize> = (0..phases[1].len())
        .filter(|at| phases[1][*at] == 0)
        .collect();
    assert_eq!(resets, rises);
    assert_eq!(phases[1][rises[0] + 1], synced);
}

#[test]
fn a_source_that_goes_to_0_in_the_same_cycle_still_resets_the_next_voice() {
    let below = TOP_BIT - 1;
    let mut phases = [below, 1_000, below];
    let mut out = [[0; CYCLES]; VOICES];
    let motions = motions([10, 10, 10], [true, true, false]);
    run_phases(&mut phases, &motions, &mut out, 1);
    assert_eq!(phases, [0, 0, TOP_BIT + 9]);
}

#[test]
fn a_full_circle_of_sync_resets_all_voices_together() {
    let mut phases = [TOP_BIT - 1; VOICES];
    let mut out = [[0; CYCLES]; VOICES];
    run_phases(&mut phases, &motions([1; 3], [true; 3]), &mut out, 2);
    assert_eq!(phases, [1; 3]);
}

/// Write the lines of one voice for all `phases`, without ring modulation.
fn lines(waves: Waves, width: u32, phases: &[u32], noise: &mut Noise) -> Vec<u32> {
    let settings = WaveSettings {
        waves,
        width,
        ring: None,
    };
    let tables = Tables::of(Version::Mos8580);
    let mut before = phases[0];
    let mut all = Vec::new();
    for phases in phases.chunks(CYCLES) {
        let mut lines = [0; CYCLES];
        let lines = &mut lines[..phases.len()];
        write_wave(&settings, before, phases, noise, tables, lines);
        before = phases[phases.len() - 1];
        all.extend_from_slice(lines);
    }
    all
}

#[test]
fn the_noise_steps_when_phase_bit_19_rises() {
    let step = 50_000_u32;
    let phases = &run([0; 3], &motions([step, 0, 0], [false; 3]), 60)[0];
    let lines = lines(Waves::NOISE, 0, phases, &mut Noise::new());
    let mut noise = Noise::new();
    let mut steps = 0;
    for (line, count) in lines.iter().zip(1_u64..) {
        // Bit 19 rises one time in each 2^20 of the phase.
        let due = (u64::from(step) * count + (1 << 19)) >> 20;
        while steps < due {
            noise.step();
            steps += 1;
        }
        assert_eq!(*line, noise.lines(), "cycle {count}");
    }
    assert!(steps > 300);
}

#[test]
fn a_wave_with_noise_empties_the_register() {
    let phases = &run([TOP_BIT; 3], &motions([60_000, 0, 0], [false; 3]), 200)[0];
    let mut noise = Noise::new();
    // The pulse is 1 in the second half of the period, where the phases start.
    let mixed = lines(Waves::NOISE | Waves::PULSE, 2_048, phases, &mut noise);
    assert!(mixed[..100].iter().any(|x| *x != 0));
    assert!(mixed[mixed.len() / 2..].iter().all(|x| *x == 0));
    // The noise alone stays silent then, until the register starts again.
    assert!(
        lines(Waves::NOISE, 0, phases, &mut noise)
            .iter()
            .all(|x| *x == 0)
    );
    assert!(
        lines(Waves::NOISE, 0, phases, &mut Noise::new())
            .iter()
            .any(|x| *x != 0)
    );
}

#[test]
fn the_pulse_cuts_the_combined_waves() {
    let phases = &run([0; 3], &motions([9_001, 0, 0], [false; 3]), 30)[0];
    for waves in [5, 6, 7].map(Waves::from_bits) {
        for (line, phase) in lines(waves, 2_048, phases, &mut Noise::new())
            .iter()
            .zip(phases)
        {
            assert!(*line == 0 || phase >> 12 >= 2_048, "{waves:?}");
        }
    }
}

#[test]
fn a_pulse_that_is_always_1_leaves_the_noise_alone() {
    let phases = &run([0; 3], &motions([60_000, 0, 0], [false; 3]), 50)[0];
    let mixed = lines(Waves::NOISE | Waves::PULSE, 0, phases, &mut Noise::new());
    assert_eq!(mixed, lines(Waves::NOISE, 0, phases, &mut Noise::new()));
}

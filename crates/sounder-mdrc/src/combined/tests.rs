use super::*;
use crate::tables::{Tables, Version};

const TRI_SAW: Waves = Waves::from_bits(3);
const TRI_PULSE: Waves = Waves::from_bits(5);
const SAW_PULSE: Waves = Waves::from_bits(6);
const ALL: Waves = Waves::from_bits(7);

/// Give the lines of one period.
fn period(version: Version, waves: Waves) -> Vec<u32> {
    let table = Tables::of(version).combined.of(waves).unwrap();
    (0..4096).map(|top| table.lines(top << 12, 0)).collect()
}

/// Give the average, 0 to 1.
fn average(lines: &[u32]) -> f64 {
    lines.iter().map(|x| f64::from(*x)).sum::<f64>() / lines.len() as f64 / 4095.0
}

/// Give the level of a partial of one period.
fn partial(lines: &[u32], number: u32) -> f64 {
    let step = f64::from(number) * std::f64::consts::TAU / lines.len() as f64;
    let parts = lines.iter().zip(0..).fold((0.0, 0.0), |(re, im), (x, at)| {
        let angle = step * f64::from(at);
        (
            re + f64::from(*x) * angle.cos(),
            im + f64::from(*x) * angle.sin(),
        )
    });
    parts.0.hypot(parts.1)
}

#[test]
fn the_6581_loses_the_top_saw_bit_and_sounds_an_octave_higher() {
    for waves in [TRI_SAW, SAW_PULSE, ALL] {
        let lines = period(Version::Mos6581, waves);
        assert!(lines.iter().all(|x| x >> 11 == 0), "{waves:?}");
        assert!(lines[..2048] == lines[2048..], "{waves:?}");
        assert!(partial(&lines, 2) > 0.0);
    }
}

#[test]
fn triangle_with_pulse_keeps_its_octave() {
    for version in Version::ALL {
        let lines = period(version, TRI_PULSE);
        assert!(partial(&lines, 1) > 4.0 * partial(&lines, 2), "{version:?}");
    }
}

#[test]
fn the_8580_is_louder() {
    for waves in CombinedWaves::SETS {
        let [old, new] = Version::ALL.map(|version| average(&period(version, waves)));
        assert!(new > 1.1 * old && old > 0.02, "{waves:?}: {old} {new}");
    }
}

#[test]
fn no_line_is_1_when_a_wave_alone_has_0_there() {
    for version in Version::ALL {
        for waves in CombinedWaves::SETS {
            for (lines, top) in period(version, waves).into_iter().zip(0..) {
                let phase = top << 12;
                // The fold of the triangle can be lost with the saw, so the triangle is not a
                // limit there.
                let limit = if waves.has(Waves::SAW) {
                    waves::saw(phase)
                } else {
                    waves::triangle(phase, 0)
                };
                assert_eq!(lines & !limit, 0, "{version:?} {waves:?} at {top}");
            }
        }
    }
}

#[test]
fn ring_modulation_turns_the_triangle_part() {
    for version in Version::ALL {
        let combined = &Tables::of(version).combined;
        let table = combined.of(TRI_PULSE).unwrap();
        for top in 0..2048 {
            let turned = table.lines(top << 12, 0x80_0000);
            assert_eq!(turned, table.lines((top | 2048) << 12, 0));
        }
        let table = combined.of(SAW_PULSE).unwrap();
        assert_eq!(table.lines(0xFF_0000, 0x80_0000), table.lines(0xFF_0000, 0));
    }
}

#[test]
fn the_solution_fulfils_the_network() {
    let network = Network::MOS_6581;
    let pull = std::array::from_fn(|line| 0.5 + line as f64);
    let current = std::array::from_fn(|line| if line % 3 == 0 { 0.5 } else { 0.0 });
    let (next, common) = (0.7, 0.3);
    let voltages = network.solve(&pull, &current, next, common);
    // The point of the pulse from its own balance.
    let point = (network.up + common * voltages.iter().sum::<f64>()) / (network.up + common * 12.0);
    for line in 0..LINES {
        let mut flow = current[line] - pull[line] * voltages[line];
        flow += common * (point - voltages[line]);
        for other in [line.wrapping_sub(1), line + 1] {
            if let Some(other) = voltages.get(other) {
                flow += next * (other - voltages[line]);
            }
        }
        assert!(flow.abs() < 1e-12, "line {line}: {flow}");
    }
}

/// A change of the model must be a decision: presets sound different after it.
#[test]
fn the_tables_have_their_checksums() {
    let sums = Version::ALL.map(|version| {
        let tables = &Tables::of(version).combined;
        let values = CombinedWaves::SETS
            .iter()
            .flat_map(|waves| tables.of(*waves).unwrap().0.iter());
        // The hash FNV-1a.
        values.fold(0xCBF2_9CE4_8422_2325_u64, |hash, value| {
            (hash ^ u64::from(*value)).wrapping_mul(0x100_0000_01B3)
        })
    });
    assert_eq!(
        sums,
        [0x00C7_71D7_E3A2_3DDB, 0xD493_8742_7CAF_DF25],
        "{sums:#X?}"
    );
}

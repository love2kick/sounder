use super::*;

/// Give the whole curve of the 6581.
fn curve(character: f32) -> Vec<f64> {
    let registers = 0..=HIGHEST_REGISTER;
    registers
        .map(|register| Version::Mos6581.cutoff_hz(register, character))
        .collect()
}

#[test]
fn the_8580_is_a_straight_line() {
    let hz = |register| Version::Mos8580.cutoff_hz(register, 0.7);
    assert!((hz(0) - 30.0).abs() < 0.01);
    assert!((hz(2_047) - 12_000.0).abs() < 0.01);
    for register in 0..2_047 {
        let step = hz(register + 1) - hz(register);
        assert!((step - 5.85).abs() < 0.01, "{register}: {step}");
    }
}

#[test]
fn the_6581_has_its_floor_and_its_top_for_each_character() {
    for (character, top) in [(-1.0, 6_000.0), (0.0, 12_600.0), (1.0, 20_000.0)] {
        let curve = curve(character);
        println!(
            "{character}: {:?}",
            [0, 256, 512, 768, 1_023, 1_024, 1_280, 1_536, 1_792, 2_047]
                .map(|at| curve[at].round())
        );
        assert!((200.0..240.0).contains(&curve[0]), "{}", curve[0]);
        assert!((curve[2_047] / top - 1.0).abs() < 0.001);
        // The lower part of the range is nearly flat.
        assert!(curve[256] < 1.3 * curve[0]);
    }
}

#[test]
fn a_brighter_6581_has_a_higher_cutoff_at_each_register() {
    let curves = [-1.0, -0.5, 0.0, 0.5, 1.0].map(curve);
    for pair in curves.windows(2) {
        let higher = pair[0]
            .iter()
            .zip(&pair[1])
            .all(|(dark, bright)| dark < bright);
        assert!(higher);
    }
}

#[test]
fn the_curve_of_the_6581_goes_down_in_the_middle() {
    let curve = curve(0.0);
    let ratio = curve[1_024] / curve[1_023];
    assert!((0.75..0.9).contains(&ratio), "{ratio}");
}

#[test]
fn wrong_settings_stay_in_range() {
    let version = Version::Mos6581;
    assert_eq!(
        version.cutoff_hz(0x7FF, f32::NAN),
        version.cutoff_hz(0x7FF, 0.0)
    );
    assert_eq!(version.cutoff_hz(0x7FF, 9.0), version.cutoff_hz(0x7FF, 1.0));
    assert_eq!(
        version.cutoff_hz(0xF923, 0.0),
        version.cutoff_hz(0x123, 0.0)
    );
}

#[test]
fn soft_plus_is_exact_far_from_0() {
    assert!((soft_plus(0.0) - std::f64::consts::LN_2).abs() < 1e-12);
    assert_eq!(soft_plus(1_000.0), 1_000.0);
    assert_eq!(soft_plus(-1_000.0), 0.0);
}

#[test]
fn a_frequency_gives_its_register_back() {
    for version in Version::ALL {
        for character in [-1.0, 0.0, 1.0] {
            for register in [0, 300, 1_024, 1_500, 2_047] {
                let hz = version.cutoff_hz(register, character);
                let found = version.cutoff_register(hz, character);
                assert_eq!(
                    version.cutoff_hz(found, character),
                    hz,
                    "{version:?} {register}"
                );
            }
        }
    }
}

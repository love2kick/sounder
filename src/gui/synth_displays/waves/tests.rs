use super::*;

#[test]
fn the_scope_finds_one_period_of_a_steady_wave() {
    let period = 100;
    let wave: Vec<f32> = (0..1_000)
        .map(|n| (std::f32::consts::TAU * (n as f32 + 0.5) / period as f32).sin())
        .collect();
    let found = one_period(&wave).unwrap();
    assert_eq!(found.len(), period);
    assert!(found[0] > 0.0 && found[found.len() - 1] < 0.0);
    let points = resample(found, 64);
    assert_eq!(points.len(), 64);
    assert!((points[0] - found[0]).abs() < 1e-6);
    // Noise with no steady period gives no period.
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..1_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        })
        .collect();
    assert!(one_period(&noise).is_none());
}

#[test]
fn named_waves_have_their_shapes() {
    assert_eq!(named_wave("saw", 0.5, 0.0), 1.0);
    assert_eq!(named_wave("square", 0.1, 0.4), 1.0);
    assert_eq!(named_wave("pulse", 0.1, 0.4), -1.0);
    assert!((named_wave("triangle", 0.5, 0.5) - 1.0).abs() < 1e-6);
    assert!((named_wave("sine", 0.5, 0.25) - 1.0).abs() < 1e-6);
    let noise = named_wave("noise", 0.5, 0.3);
    assert!((-1.0..=1.0).contains(&noise));
    // The supersaw is a ramp with the steps of its side saws.
    let cycle: Vec<f32> = (0..128)
        .map(|n| named_wave("supersaw", 0.5, n as f32 / 128.0))
        .collect();
    let steps = cycle.windows(2).filter(|w| w[1] - w[0] > 0.05).count();
    assert_eq!(steps, 6);
    assert!(cycle[0] > 0.5 && cycle[120] < -0.5);
}

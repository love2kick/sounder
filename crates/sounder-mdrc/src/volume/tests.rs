use super::*;

#[test]
fn the_volume_has_16_equal_steps() {
    assert_eq!(gain(0), 0.0);
    assert_eq!(gain(HIGHEST_VOLUME), 1.0);
    for volume in 0..15 {
        assert!((gain(volume + 1) - gain(volume) - 1.0 / 15.0).abs() < 1e-12);
    }
}

#[test]
fn a_glide_is_a_straight_line_that_ends_at_the_target() {
    let mut volume = Volume::new(1.0);
    volume.glide_to(0.25);
    let mut samples = vec![1.0; VOLUME_GLIDE as usize + 100];
    for part in samples.chunks_mut(77) {
        volume.apply(part);
    }
    assert!(!volume.is_gliding());
    assert!(
        samples[VOLUME_GLIDE as usize - 1..]
            .iter()
            .all(|x| (x - 0.25).abs() < 1e-12)
    );
    let step = 0.75 / f64::from(VOLUME_GLIDE);
    for pair in samples[..VOLUME_GLIDE as usize].windows(2) {
        assert!((pair[0] - pair[1] - step).abs() < 1e-9);
    }
}

#[test]
fn a_new_target_during_a_glide_makes_no_jump() {
    let mut volume = Volume::new(0.0);
    volume.glide_to(1.0);
    let mut first = [1.0; 1_000];
    volume.apply(&mut first);
    volume.glide_to(0.0);
    let mut second = [1.0; 1_000];
    volume.apply(&mut second);
    assert!((second[0] - first[999]).abs() < 0.001);
}

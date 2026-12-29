//! Tests of the calculated pictures.

use super::*;
use crate::filter::Filter;

fn wave(waves: Waves) -> WavePicture {
    WavePicture {
        version: Version::Mos8580,
        waves,
        width: 0.25,
        ring: false,
        sync: false,
        source: 1.0,
    }
}

/// The jumps of more than half the height.
fn jumps(points: &[f32]) -> usize {
    let steps = points.windows(2);
    steps.filter(|pair| (pair[1] - pair[0]).abs() > 1.0).count()
}

#[test]
fn the_waves_have_two_periods() {
    let saw = wave(Waves::SAW).points();
    assert!(saw[0] < -0.95 && saw[95] > 0.95 && saw[96] < -0.95 && saw[191] > 0.95);
    let triangle = wave(Waves::TRIANGLE).points();
    assert!(triangle[48] > 0.95 && triangle[96] < -0.95 && triangle[144] > 0.95);
    let pulse = wave(Waves::PULSE).points();
    assert_eq!(pulse.iter().filter(|point| **point < 0.0).count(), 48);
    assert_eq!(jumps(&pulse), 3);
    let noise = wave(Waves::NOISE).points();
    assert!(jumps(&noise) >= 3);
    assert_eq!(wave(Waves::OFF).points(), [0.0; SCOPE_POINTS]);
    // A combined wave is not the sum of its waves: the lines of the chip pull each other down.
    let both = wave(Waves::TRIANGLE | Waves::SAW).points();
    assert!(both.iter().zip(&saw).any(|(both, saw)| both < &(saw - 0.2)));
}

#[test]
fn sync_and_ring_show_the_period_of_the_source() {
    let sync = WavePicture {
        sync: true,
        source: 0.36,
        ..wave(Waves::SAW)
    };
    // Two periods of the source with 2.8 own periods in each one: four ends and two new starts.
    assert_eq!(jumps(&sync.points()), 6);
    let ring = WavePicture {
        ring: true,
        source: 0.5,
        ..wave(Waves::TRIANGLE)
    };
    assert_ne!(ring.points(), wave(Waves::TRIANGLE).points());
    // Without the triangle the ring modulation changes nothing.
    let saw = WavePicture {
        ring: true,
        ..wave(Waves::SAW)
    };
    assert_eq!(saw.points(), wave(Waves::SAW).points());
}

#[test]
fn the_curve_is_the_gain_of_the_filter() {
    const RATE: f64 = 246_312.0;
    let version = Version::Mos8580;
    for outputs in [
        [true, false, false],
        [false, true, false],
        [true, false, true],
    ] {
        for resonance in [0.0, 1.0] {
            let picture = FilterPicture::new(version, 1_000.0, resonance, outputs);
            for hz in [200.0, 1_300.0, 5_000.0] {
                let tuning = crate::filter::Tuning {
                    speed: (std::f64::consts::PI * 1_000.0 / RATE).tan(),
                    damping: picture.damping,
                    outputs: outputs.map(|on| f64::from(u8::from(on))),
                    offset: 0.0,
                };
                let mut filter = Filter::new(Model::of(version), tuning);
                let mut peak = 0.0_f64;
                for chunk in 0..3_000 {
                    let mut samples = std::array::from_fn(|n| {
                        let time = (chunk * crate::chip::CHUNK + n) as f64 / RATE;
                        (std::f64::consts::TAU * f64::from(hz) * time).sin()
                    });
                    filter.run(&mut samples, crate::chip::CHUNK);
                    if chunk > 1_500 {
                        peak = samples.iter().fold(peak, |peak, x| peak.max(x.abs()));
                    }
                }
                let measured = 20.0 * peak.log10() as f32;
                let shown = picture.db(hz);
                assert!((shown - measured).abs() < 0.2, "{hz}: {shown}, {measured}");
            }
        }
    }
    let closed = FilterPicture::new(version, 1_000.0, 0.0, [false; 3]);
    assert_eq!(closed.db(1_000.0), LOWEST_DB as f32);
}
